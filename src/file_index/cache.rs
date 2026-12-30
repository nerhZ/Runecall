use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::changes::*;
use super::paths::*;
use crate::model::FileEntry;

pub(super) const CACHE_MAGIC: &[u8; 8] = b"RNCIDX9\0";
/// Previous cache magics that stay recognizable as intact-but-stale. They never load (load
/// paths gate on `CACHE_MAGIC` alone), but `valid_cache_format_bytes` accepts them so
/// `save_cache` can replace them after a rescan instead of refusing forever. Bumped whenever
/// compiled-in scan rules (such as the built-in ignore defaults) change the indexed set.
pub(super) const STALE_CACHE_MAGICS: &[&[u8; 8]] = &[b"RNCIDX8\0", b"RNCIDX7\0", b"RNCIDX6\0"];
pub(super) const LEGACY_CACHE_VERSION: u32 = 2;

/// Whether the bytes carry the current or a known stale cache magic.
pub(super) fn any_cache_magic(bytes: &[u8]) -> bool {
    bytes.starts_with(CACHE_MAGIC)
        || STALE_CACHE_MAGICS
            .iter()
            .any(|magic| bytes.starts_with(*magic))
}

#[derive(Serialize, Deserialize)]
pub(super) struct LegacyFileIndexCache {
    pub(super) version: u32,
    pub(super) roots: Vec<String>,
    pub(super) files: Vec<String>,
}

pub(super) fn push_varint(out: &mut Vec<u8>, mut value: u32) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(super) fn push_varint_u64(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(super) fn take_varint_u64(bytes: &[u8], pos: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        if shift >= 64 {
            return None;
        }
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
}

pub(super) fn take_varint(bytes: &[u8], pos: &mut usize) -> Option<u32> {
    let mut value = 0u32;
    let mut shift = 0u32;
    loop {
        let byte = *bytes.get(*pos)?;
        *pos += 1;
        if shift >= 32 {
            return None;
        }
        value |= u32::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
        shift += 7;
    }
}

#[cfg(unix)]
pub(super) fn cache_path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(windows)]
pub(super) fn cache_path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().into_owned().into_bytes()
}

#[cfg(unix)]
pub(super) fn cache_path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes.to_vec())))
}

#[cfg(windows)]
pub(super) fn cache_path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    String::from_utf8(bytes.to_vec()).ok().map(PathBuf::from)
}

pub(super) fn encode_binary_cache(
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<Vec<u8>, String> {
    let root_bytes: Vec<Vec<u8>> = roots.iter().map(|root| cache_path_bytes(root)).collect();
    let root_keys = sorted_root_keys(roots);
    let mut exclude_bytes: Vec<Vec<u8>> = options
        .excludes
        .iter()
        .map(|path| cache_path_bytes(path))
        .collect();
    exclude_bytes.sort();
    exclude_bytes.dedup();
    let mut key_buf = String::new();
    let mut selected: Vec<&FileEntry> = Vec::with_capacity(files.len());
    for file in files {
        normalized_path_key_into(&file.path, &mut key_buf);
        if root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key_buf, root))
        {
            selected.push(file);
        }
    }
    let file_count =
        u32::try_from(selected.len()).map_err(|_| "File index is too large to cache".to_owned())?;
    let mut out = Vec::with_capacity(selected.len().saturating_mul(21) + 64);
    out.extend_from_slice(CACHE_MAGIC);
    push_varint(&mut out, root_bytes.len() as u32);
    for root in &root_bytes {
        let len = u32::try_from(root.len())
            .map_err(|_| "File search root is too long to cache".to_owned())?;
        push_varint(&mut out, len);
        out.extend_from_slice(root);
    }
    out.push(u8::from(options.include_system));
    push_varint(&mut out, exclude_bytes.len() as u32);
    for exclude in &exclude_bytes {
        let len = u32::try_from(exclude.len())
            .map_err(|_| "Excluded folder path is too long to cache".to_owned())?;
        push_varint(&mut out, len);
        out.extend_from_slice(exclude);
    }
    push_varint(&mut out, file_count);
    let mut previous: Vec<u8> = Vec::new();
    for file in selected {
        let raw = cache_path_bytes(&file.path);
        let bytes = raw.as_slice();
        let mut prefix = 0usize;
        let max_prefix = previous.len().min(bytes.len());
        while prefix < max_prefix && previous[prefix] == bytes[prefix] {
            prefix += 1;
        }
        let suffix = &bytes[prefix..];
        push_varint(&mut out, prefix as u32);
        push_varint(&mut out, suffix.len() as u32);
        out.extend_from_slice(suffix);
        out.push(file.rank);
        push_varint_u64(&mut out, file.modified);
        previous.clear();
        previous.extend_from_slice(bytes);
    }
    Ok(out)
}

pub(super) fn decode_binary_header(bytes: &[u8]) -> Option<(Vec<PathBuf>, FileScanOptions, usize)> {
    // Accepts current and known-stale magics; load paths gate on `CACHE_MAGIC` themselves so
    // stale caches are validated for replaceability but never loaded.
    if !any_cache_magic(bytes) {
        return None;
    }
    let mut pos = CACHE_MAGIC.len();
    let root_count = take_varint(bytes, &mut pos)? as usize;
    if root_count > 64 {
        return None;
    }
    let mut cached_roots = Vec::with_capacity(root_count);
    for _ in 0..root_count {
        let len = take_varint(bytes, &mut pos)? as usize;
        let end = pos.checked_add(len)?;
        let raw = bytes.get(pos..end)?;
        pos = end;
        cached_roots.push(cache_path_from_bytes(raw)?);
    }
    let include_system = match *bytes.get(pos)? {
        0 => false,
        1 => true,
        _ => return None,
    };
    pos += 1;
    let exclude_count = take_varint(bytes, &mut pos)? as usize;
    if exclude_count > 1024 {
        return None;
    }
    let mut cached_excludes = Vec::with_capacity(exclude_count);
    for _ in 0..exclude_count {
        let len = take_varint(bytes, &mut pos)? as usize;
        let end = pos.checked_add(len)?;
        let raw = bytes.get(pos..end)?;
        pos = end;
        cached_excludes.push(cache_path_from_bytes(raw)?);
    }
    Some((
        cached_roots,
        FileScanOptions {
            include_system,
            excludes: cached_excludes,
        },
        pos,
    ))
}

pub(super) fn decode_binary_cache(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    let (cached_roots, cached_options, mut pos) = decode_binary_header(bytes)?;
    let root_keys = sorted_root_keys(roots);
    if sorted_root_keys(&cached_roots) != root_keys
        || cached_options.include_system != options.include_system
        || sorted_root_keys(&cached_options.excludes) != sorted_root_keys(&options.excludes)
    {
        return None;
    }
    let file_count = take_varint(bytes, &mut pos)? as usize;
    if file_count > bytes.len().saturating_sub(pos) {
        return None;
    }
    let mut files = Vec::with_capacity(file_count);
    let mut previous = Vec::<u8>::new();
    for _ in 0..file_count {
        let prefix = take_varint(bytes, &mut pos)? as usize;
        let suffix_len = take_varint(bytes, &mut pos)? as usize;
        if prefix > previous.len() {
            return None;
        }
        let end = pos.checked_add(suffix_len)?;
        let suffix = bytes.get(pos..end)?;
        pos = end;
        let rank = *bytes.get(pos)?;
        pos += 1;
        let modified = take_varint_u64(bytes, &mut pos)?;
        let mut raw = Vec::with_capacity(prefix + suffix_len);
        raw.extend_from_slice(&previous[..prefix]);
        raw.extend_from_slice(suffix);
        let path = cache_path_from_bytes(&raw)?;
        let key = normalized_path_key(&path);
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            return None;
        }
        previous.clear();
        previous.extend_from_slice(&raw);
        files.push(FileEntry::from_path_with_meta(path, Some(rank), modified));
    }
    if pos != bytes.len() {
        return None;
    }
    let exclude_keys = sorted_root_keys(&options.excludes);
    files.retain(|file| !path_is_excluded(&file.path, &exclude_keys));
    Some(files)
}

pub(super) fn decode_legacy_json_cache(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    let cache: LegacyFileIndexCache = serde_json::from_slice(bytes).ok()?;
    if cache.version != LEGACY_CACHE_VERSION {
        return None;
    }
    let cached_roots: Vec<PathBuf> = cache.roots.iter().map(PathBuf::from).collect();
    if sorted_root_keys(&cached_roots) != sorted_root_keys(roots) {
        return None;
    }
    let root_keys = sorted_root_keys(roots);
    let exclude_keys = sorted_root_keys(&options.excludes);
    // Legacy caches predate the built-in defaults, so no negation of them can exist yet;
    // filter default-excluded entries instead of letting stale rules survive the upgrade.
    let defaults = DefaultStacks::new(roots, options.include_system);
    let mut files = Vec::with_capacity(cache.files.len());
    for path in cache.files.into_iter().map(PathBuf::from) {
        let key = normalized_path_key(&path);
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            return None;
        }
        // Exclusions remain a filter for backwards compatibility, but an
        // entry outside every declared root makes the cache invalid.
        if !path_is_excluded(&path, &exclude_keys)
            && (defaults.is_empty() || !defaults.excludes(&path, false))
        {
            files.push(FileEntry::from_path(path));
        }
    }
    sort_and_dedup(&mut files);
    Some(files)
}

fn validate_binary_cache(bytes: &[u8], expected: Option<(&[PathBuf], &FileScanOptions)>) -> bool {
    let Some((cached_roots, cached_options, mut pos)) = decode_binary_header(bytes) else {
        return false;
    };
    let root_keys = if let Some((roots, options)) = expected {
        let keys = sorted_root_keys(roots);
        if sorted_root_keys(&cached_roots) != keys
            || cached_options.include_system != options.include_system
            || sorted_root_keys(&cached_options.excludes) != sorted_root_keys(&options.excludes)
        {
            return false;
        }
        keys
    } else {
        sorted_root_keys(&cached_roots)
    };
    let Some(file_count) = take_varint(bytes, &mut pos).map(|v| v as usize) else {
        return false;
    };
    if file_count > bytes.len().saturating_sub(pos) {
        return false;
    }
    let mut previous = Vec::<u8>::new();
    let mut raw = Vec::<u8>::new();
    let mut key = String::new();
    for _ in 0..file_count {
        let (Some(prefix), Some(suffix_len)) = (
            take_varint(bytes, &mut pos).map(|v| v as usize),
            take_varint(bytes, &mut pos).map(|v| v as usize),
        ) else {
            return false;
        };
        if prefix > previous.len() {
            return false;
        }
        let Some(end) = pos.checked_add(suffix_len) else {
            return false;
        };
        let Some(suffix) = bytes.get(pos..end) else {
            return false;
        };
        pos = end;
        if bytes.get(pos).is_none() {
            return false;
        }
        pos += 1;
        if take_varint_u64(bytes, &mut pos).is_none() {
            return false;
        }
        raw.clear();
        raw.extend_from_slice(&previous[..prefix]);
        raw.extend_from_slice(suffix);
        let Some(path) = cache_path_from_bytes(&raw) else {
            return false;
        };
        normalized_path_key_into(&path, &mut key);
        if !root_keys
            .iter()
            .any(|root| key_is_same_or_child(&key, root))
        {
            return false;
        }
        std::mem::swap(&mut previous, &mut raw);
    }
    pos == bytes.len()
}

pub(crate) fn valid_cache_bytes(
    bytes: &[u8],
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> bool {
    if bytes.starts_with(CACHE_MAGIC) {
        validate_binary_cache(bytes, Some((roots, options)))
    } else {
        decode_legacy_json_cache(bytes, roots, options).is_some()
    }
}

/// Validate a cache using the roots/options encoded in the cache itself. This
/// distinguishes a stale but intact cache from damaged or unrelated bytes when
/// deciding whether a save may replace an existing file.
pub(super) fn valid_cache_format_bytes(bytes: &[u8]) -> bool {
    if any_cache_magic(bytes) {
        validate_binary_cache(bytes, None)
    } else {
        let Ok(cache) = serde_json::from_slice::<LegacyFileIndexCache>(bytes) else {
            return false;
        };
        let roots: Vec<PathBuf> = cache.roots.iter().map(PathBuf::from).collect();
        decode_legacy_json_cache(bytes, &roots, &FileScanOptions::default()).is_some()
    }
}

/// Migrate only a complete cache for the current roots and scan options.
pub(crate) fn migrate_cache_if_plaintext(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Result<bool, String> {
    if roots.is_empty() {
        return Ok(false);
    }
    crate::secure_store::migrate_file_if_plaintext_with_validator(path, |bytes| {
        valid_cache_bytes(bytes, roots, options)
    })
}

/// Load a cached index plus whether it came from the legacy JSON format.
pub fn load_cache_with_legacy(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<(Vec<FileEntry>, bool)> {
    if roots.is_empty() {
        return None;
    }
    let bytes = crate::secure_store::read_bytes_with_validator(path, |bytes| {
        valid_cache_bytes(bytes, roots, options)
    })
    .ok()??;
    if bytes.starts_with(CACHE_MAGIC) {
        decode_binary_cache(&bytes, roots, options).map(|files| (files, false))
    } else {
        decode_legacy_json_cache(&bytes, roots, options).map(|files| (files, true))
    }
}

/// Load a cached index when the version and effective root set match.
pub fn load_cache(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
) -> Option<Vec<FileEntry>> {
    load_cache_with_legacy(path, roots, options).map(|(files, _)| files)
}

/// Cache file holding files found by an elevated privileged-route scan.
pub fn privileged_cache_path(index_cache: &Path) -> PathBuf {
    let name = index_cache
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file-index.json".to_owned());
    let privileged_name = match name.strip_suffix(".json") {
        Some(stem) => format!("{stem}-privileged.json"),
        None => format!("{name}-privileged"),
    };
    index_cache.with_file_name(privileged_name)
}

/// Serialize and encrypt a file index cache without touching the disk.
pub fn encode_cache(
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<Vec<u8>, String> {
    let bytes = encode_binary_cache(roots, options, files)?;
    crate::secure_store::encrypt_bytes(&bytes)
}

pub(crate) fn ensure_cache_replaceable(path: &Path) -> Result<(), String> {
    let existing = crate::secure_store::read_bytes_with_validator(path, valid_cache_format_bytes)
        .map_err(|err| {
        format!(
            "refusing to replace damaged file index cache {}: {err}",
            path.display()
        )
    })?;
    if existing.is_some_and(|bytes| !valid_cache_format_bytes(&bytes)) {
        return Err(format!(
            "refusing to replace invalid file index cache {}",
            path.display()
        ));
    }
    Ok(())
}

/// Persist the index with its root set so stale roots are ignored on the next startup.
/// Existing damaged or unrecognized files are preserved rather than replaced.
pub fn save_cache(
    path: &Path,
    roots: &[PathBuf],
    options: &FileScanOptions,
    files: &[FileEntry],
) -> Result<(), String> {
    let encrypted = encode_cache(roots, options, files)?;
    ensure_cache_replaceable(path)?;
    crate::config::write_atomic_bytes(path, &encrypted)
}
