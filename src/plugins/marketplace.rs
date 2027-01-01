//! Plugin Marketplace registry, SHA-256 verification, and pure-Rust ZIP installer.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use flate2::read::DeflateDecoder;
use minisign_verify::{PublicKey, Signature};
use runecall_plugin_proto::manifest::{
    PermissionsSpec, PluginManifest, PreferenceKind, PreferenceSpec,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type ManifestPermissions = PermissionsSpec;

pub const REGISTRY_PUBLIC_KEY: &str = include_str!("../../minisign.pub");
pub const MAX_SIGNATURE_BYTES: usize = 16 * 1024;
pub const MAX_REGISTRY_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_EXTRACT_ENTRIES: usize = 200;
pub const MAX_EXTRACT_TOTAL_BYTES: u64 = 100 * 1024 * 1024;
pub const REGISTRY_TIMEOUT_SECS: u64 = 15;
pub const ARCHIVE_TIMEOUT_SECS: u64 = 60;

const LOCAL_SIG: u32 = 0x0403_4b50;
const CENTRAL_SIG: u32 = 0x0201_4b50;
const EOCD_SIG: u32 = 0x0605_4b50;
const MAX_ZIP_COMMENT: usize = u16::MAX as usize;

static STAGING_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RegistryIndex {
    pub schema_version: u32,
    pub updated_at: Option<String>,
    pub plugins: Vec<MarketplacePlugin>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketplacePlugin {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub verified: bool,
    pub description: String,
    pub homepage: Option<String>,
    pub icon_url: Option<String>,
    pub default_keyword: Option<String>,
    pub default_hotkey: Option<String>,
    pub permissions: ManifestPermissions,
    /// Directory-relevant preference schema as advertised by the registry. `None`
    /// means the registry entry does not declare preferences, so install/update
    /// reviews cannot display or verify preference-schema changes for that entry.
    #[serde(default)]
    pub preferences: Option<Vec<PreferenceSpec>>,
    pub artifacts: BTreeMap<String, MarketplaceArtifact>,
}

impl MarketplacePlugin {
    pub fn artifact_for_current_platform(&self) -> Option<&MarketplaceArtifact> {
        self.artifacts.get(current_target_key())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MarketplaceArtifact {
    pub url: String,
    pub sha256: String,
    pub size_bytes: Option<u64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MarketplaceInstallRequest {
    pub plugin_id: String,
    pub expected_version: Option<String>,
    pub max_allowed_surface: Option<ApprovedPluginSurface>,
    pub url: String,
    pub sha256: String,
    pub plugins_dir: PathBuf,
}

pub fn is_verified_marketplace_plugin(registry_url: &str, plugin: &MarketplacePlugin) -> bool {
    requires_registry_signature(registry_url)
        && (plugin.verified || is_verified_plugin_author(&plugin.author))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingPluginPermissionUpdate {
    pub plugin_id: String,
    pub plugin_name: String,
    pub current_version: String,
    pub new_version: String,
    pub added_permissions: Vec<String>,
}

/// Returns human-readable labels for permissions requested by `candidate` that are not
/// already granted by `installed`. Filesystem paths use the host platform's case and
/// whitespace semantics; other permission values retain trimmed, case-insensitive comparison.
fn display_permission_path(path: &str) -> String {
    if path.is_empty() || path.trim() != path || path.chars().any(char::is_control) {
        format!("{path:?}")
    } else if path.starts_with("$PREF_") {
        format!(
            "{path} (directory preference variable; active only after the user selects a folder in Settings)"
        )
    } else {
        path.to_owned()
    }
}

pub fn newly_added_permissions(
    installed: &ManifestPermissions,
    candidate: &ManifestPermissions,
) -> Vec<String> {
    let contains_ci = |haystack: &[String], needle: &str| {
        let needle = needle.trim();
        haystack
            .iter()
            .any(|item| item.trim().eq_ignore_ascii_case(needle))
    };
    let contains_path = |haystack: &[String], needle: &str| {
        if cfg!(windows) {
            contains_ci(haystack, needle)
        } else {
            haystack.iter().any(|item| item == needle)
        }
    };
    let mut added = Vec::new();
    if candidate.clipboard && !installed.clipboard {
        added.push("Clipboard".to_owned());
    }
    for host in &candidate.network {
        if !contains_ci(&installed.network, host) {
            added.push(format!("Network ({})", host.trim()));
        }
    }
    for provider in &candidate.oauth {
        if !contains_ci(&installed.oauth, provider) {
            added.push(format!("OAuth ({})", provider.trim()));
        }
    }
    for path in &candidate.fs_read {
        if !contains_path(&installed.fs_read, path) {
            added.push(format!("Files read ({})", display_permission_path(path)));
        }
    }
    for scheme in &candidate.open_uri {
        if !contains_ci(&installed.open_uri, scheme) {
            added.push(format!("Open URI ({})", scheme.trim()));
        }
    }
    for key in &candidate.registry_read {
        if !contains_ci(&installed.registry_read, key) {
            added.push(format!("Registry read ({})", key.trim()));
        }
    }
    added
}

/// The security-relevant schema of one preference: kind, secret flag, and default.
/// Changes to any of these can alter whether a preference can become a filesystem
/// read root, so install/update reviews and auto-update hold-back compare them.
#[derive(Clone, Debug, PartialEq)]
pub struct DirectoryPreferenceSchema {
    pub kind: PreferenceKind,
    pub secret: bool,
    pub default: Option<serde_json::Value>,
}

impl DirectoryPreferenceSchema {
    fn of(preference: &PreferenceSpec) -> Self {
        Self {
            kind: preference.kind,
            secret: preference.is_effective_secret(),
            default: preference.default.clone(),
        }
    }

    /// True when this schema can act as a filesystem read root (non-secret directory).
    fn is_directory_root(&self) -> bool {
        self.kind == PreferenceKind::Directory && !self.secret
    }
}

/// The permission surface a user approved for a plugin: declared permissions plus the
/// preference schema. `preferences` is `None` when the source (for example a registry
/// entry) did not declare preferences, in which case schema comparison is skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct ApprovedPluginSurface {
    pub permissions: ManifestPermissions,
    pub preferences: Option<BTreeMap<String, DirectoryPreferenceSchema>>,
}

impl ApprovedPluginSurface {
    pub fn from_manifest(manifest: &PluginManifest) -> Self {
        Self {
            permissions: manifest.permissions.clone(),
            preferences: Some(directory_preference_schema_map(&manifest.preferences)),
        }
    }

    pub fn from_registry(plugin: &MarketplacePlugin) -> Self {
        Self {
            permissions: plugin.permissions.clone(),
            preferences: plugin
                .preferences
                .as_deref()
                .map(directory_preference_schema_map),
        }
    }
}

pub fn directory_preference_schema_map(
    preferences: &[PreferenceSpec],
) -> BTreeMap<String, DirectoryPreferenceSchema> {
    preferences
        .iter()
        .map(|preference| {
            (
                preference.key.clone(),
                DirectoryPreferenceSchema::of(preference),
            )
        })
        .collect()
}

/// Labels for directory-preference schema changes in `candidate` relative to
/// `installed` that can create or alter a filesystem read root. Removals and changes
/// between two non-directory kinds are not listed (they cannot grant new access).
pub fn newly_added_directory_preferences(
    installed: &BTreeMap<String, DirectoryPreferenceSchema>,
    candidate: &BTreeMap<String, DirectoryPreferenceSchema>,
) -> Vec<String> {
    let mut added = Vec::new();
    for (key, candidate_schema) in candidate {
        match installed.get(key) {
            None => {
                if candidate_schema.is_directory_root() {
                    added.push(format!("Directory preference '{key}' (new)"));
                }
            }
            Some(installed_schema) => {
                if installed_schema == candidate_schema {
                    continue;
                }
                if !installed_schema.is_directory_root() && !candidate_schema.is_directory_root() {
                    continue;
                }
                if installed_schema.kind != candidate_schema.kind {
                    added.push(format!(
                        "Directory preference '{key}' (kind changed from {:?} to {:?})",
                        installed_schema.kind, candidate_schema.kind
                    ));
                } else if installed_schema.secret != candidate_schema.secret {
                    added.push(format!(
                        "Directory preference '{key}' (secret flag changed)"
                    ));
                } else {
                    added.push(format!("Directory preference '{key}' (default changed)"));
                }
            }
        }
    }
    added
}

/// Combined review labels for a candidate plugin: newly added permissions plus
/// directory-preference schema changes. `candidate_preferences` is `None` when the
/// source did not declare preferences (registry entries may omit them); the
/// extraction-time check always passes the parsed manifest's preferences.
pub fn newly_added_permission_surface(
    installed: &ApprovedPluginSurface,
    candidate_permissions: &ManifestPermissions,
    candidate_preferences: Option<&[PreferenceSpec]>,
) -> Vec<String> {
    let mut added = newly_added_permissions(&installed.permissions, candidate_permissions);
    if let (Some(installed_preferences), Some(candidate_preferences)) =
        (&installed.preferences, candidate_preferences)
    {
        added.extend(newly_added_directory_preferences(
            installed_preferences,
            &directory_preference_schema_map(candidate_preferences),
        ));
    }
    added
}

pub fn parse_registry_index(raw: &str) -> Result<RegistryIndex, String> {
    let index: RegistryIndex =
        serde_json::from_str(raw).map_err(|err| format!("invalid plugin registry JSON: {err}"))?;
    let mut seen = HashSet::new();
    for plugin in &index.plugins {
        let key = plugin.id.trim().to_ascii_lowercase();
        if !key.is_empty() && !seen.insert(key) {
            return Err(format!("duplicate plugin id `{}` in registry", plugin.id));
        }
    }
    Ok(index)
}

pub fn current_target_key() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "windows-x86_64",
        ("windows", "aarch64") => "windows-aarch64",
        ("windows", "x86") => "windows-x86",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        ("linux", "x86") => "linux-x86",
        _ => "unknown",
    }
}

fn current_manifest_platform() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else {
        std::env::consts::OS
    }
}

pub fn version_is_newer(installed: &str, candidate: &str) -> bool {
    match (parse_semver_tuple(installed), parse_semver_tuple(candidate)) {
        (Some(installed), Some(candidate)) => candidate > installed,
        (None, Some(_)) => true,
        (Some(_), None) | (None, None) => false,
    }
}

fn parse_semver_tuple(version: &str) -> Option<(u64, u64, u64)> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next().unwrap_or_default();
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

pub fn verify_sha256(bytes: &[u8], expected_hex: &str) -> Result<(), String> {
    let expected = expected_hex.trim();
    if expected.len() != 64 || !expected.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("expected SHA-256 must be exactly 64 hexadecimal characters".to_owned());
    }
    let digest = Sha256::digest(bytes);
    let actual = crate::plugins::artwork::hex_encode(&digest);
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "SHA-256 checksum mismatch (expected {expected}, got {actual})"
        ))
    }
}

pub fn is_verified_plugin_author(author: &str) -> bool {
    matches!(
        author.trim().to_ascii_lowercase().as_str(),
        "runecall" | "nerhz" | "runecall / nerhz"
    )
}

pub fn display_plugin_author(author: &str) -> String {
    if author.trim().eq_ignore_ascii_case("runecall") {
        "Runecall / Nerhz".to_owned()
    } else {
        author.to_owned()
    }
}

pub fn validate_marketplace_url(raw_url: &str) -> Result<url::Url, String> {
    let url = url::Url::parse(raw_url).map_err(|err| format!("invalid marketplace URL: {err}"))?;
    if !url.username().is_empty() || url.password().is_some() {
        return Err("marketplace URLs with embedded credentials are not allowed".to_owned());
    }
    let Some(host) = url.host_str() else {
        return Err("marketplace URL has no host".to_owned());
    };
    match url.scheme() {
        "https" => Ok(url),
        "http" if host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") => Ok(url),
        "http" => Err(
            "only https:// marketplace URLs are allowed, except http://127.0.0.1 and http://localhost"
                .to_owned(),
        ),
        other => Err(format!("unsupported marketplace URL scheme `{other}`")),
    }
}

pub fn requires_registry_signature(registry_url: &str) -> bool {
    registry_url
        .trim()
        .eq_ignore_ascii_case(crate::model::DEFAULT_PLUGIN_REGISTRY_URL)
}

pub fn registry_signature_url(registry_url: &str) -> Result<String, String> {
    let mut url = validate_marketplace_url(registry_url)?;
    let path = url.path().to_owned();
    url.set_path(&format!("{path}.minisig"));
    Ok(url.into())
}

pub fn verify_registry_signature_with_key(
    index_bytes: &[u8],
    signature_text: &str,
    public_key_text: &str,
) -> Result<(), String> {
    let public_key = PublicKey::decode(public_key_text.trim())
        .map_err(|err| format!("invalid registry public key: {err}"))?;
    let signature = Signature::decode(signature_text.trim())
        .map_err(|err| format!("invalid registry signature: {err}"))?;
    public_key
        .verify(index_bytes, &signature, true)
        .map_err(|err| format!("registry signature check failed: {err}"))
}

pub fn verify_registry_signature(index_bytes: &[u8], signature_text: &str) -> Result<(), String> {
    verify_registry_signature_with_key(index_bytes, signature_text, REGISTRY_PUBLIC_KEY)
}

struct ZipCentralEntry {
    raw_name: String,
    path: String,
    is_dir: bool,
    method: u16,
    crc: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_offset: u64,
}

fn le_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn le_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn find_eocd(bytes: &[u8]) -> Option<usize> {
    if bytes.len() < 22 {
        return None;
    }
    let earliest = bytes.len().saturating_sub(22 + MAX_ZIP_COMMENT);
    let signature = EOCD_SIG.to_le_bytes();
    for position in (earliest..=bytes.len() - 22).rev() {
        if bytes.get(position..position + 4) == Some(signature.as_slice()) {
            let comment_len = le_u16(bytes, position + 20).unwrap_or(u16::MAX) as usize;
            if position + 22 + comment_len <= bytes.len() {
                return Some(position);
            }
        }
    }
    None
}

fn normalize_zip_entry_name(raw: &str) -> Result<(String, bool), String> {
    if raw.contains('\0') {
        return Err("archive entry contains a null byte".to_owned());
    }
    let slashes = raw.replace('\\', "/");
    if slashes.starts_with('/') {
        return Err(format!("archive entry has an absolute path: `{raw}`"));
    }
    let bytes = slashes.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return Err(format!("archive entry has a Windows drive prefix: `{raw}`"));
    }
    let is_dir = slashes.ends_with('/');
    let trimmed = slashes.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(format!("archive entry has an empty path: `{raw}`"));
    }
    let mut parts = Vec::new();
    for segment in trimmed.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(format!("archive entry escapes the plugin folder: `{raw}`"));
        }
        if segment.contains(':') {
            return Err(format!(
                "archive entry contains a forbidden drive or stream separator: `{raw}`"
            ));
        }
        parts.push(segment);
    }
    Ok((parts.join("/"), is_dir))
}

fn parse_central_directory(bytes: &[u8]) -> Result<Vec<ZipCentralEntry>, String> {
    let eocd_pos =
        find_eocd(bytes).ok_or_else(|| "ZIP archive is missing its end record".to_owned())?;
    let disk = le_u16(bytes, eocd_pos + 4).unwrap_or(0);
    let central_disk = le_u16(bytes, eocd_pos + 6).unwrap_or(0);
    let entries_on_disk = le_u16(bytes, eocd_pos + 8).unwrap_or(0);
    let total_entries = le_u16(bytes, eocd_pos + 10).unwrap_or(0) as usize;
    let central_size = le_u32(bytes, eocd_pos + 12).unwrap_or(0) as usize;
    let central_offset = le_u32(bytes, eocd_pos + 16).unwrap_or(0) as usize;
    if disk != 0 || central_disk != 0 || entries_on_disk as usize != total_entries {
        return Err("multi-disk ZIP archives are not supported".to_owned());
    }
    if total_entries > MAX_EXTRACT_ENTRIES {
        return Err(format!(
            "ZIP archive has too many entries ({total_entries}; limit {MAX_EXTRACT_ENTRIES})"
        ));
    }
    let central_end = central_offset
        .checked_add(central_size)
        .ok_or_else(|| "ZIP central directory size overflow".to_owned())?;
    if central_end > eocd_pos || central_end > bytes.len() {
        return Err("ZIP central directory is out of bounds".to_owned());
    }
    let mut cursor = central_offset;
    let mut entries = Vec::with_capacity(total_entries);
    let mut seen = HashSet::new();
    let mut declared_total = 0u64;
    for _ in 0..total_entries {
        if cursor.checked_add(46).is_none_or(|end| end > central_end) {
            return Err("ZIP central directory is truncated".to_owned());
        }
        if le_u32(bytes, cursor) != Some(CENTRAL_SIG) {
            return Err("ZIP central directory entry has an invalid signature".to_owned());
        }
        let flags = le_u16(bytes, cursor + 8).unwrap_or(0);
        if flags & 0x0001 != 0 || flags & 0x0040 != 0 {
            return Err("encrypted ZIP entries are not supported".to_owned());
        }
        let method = le_u16(bytes, cursor + 10).unwrap_or(0);
        if method != 0 && method != 8 {
            return Err(format!(
                "unsupported ZIP compression method {method} (expected stored or deflate)"
            ));
        }
        let crc = le_u32(bytes, cursor + 16).unwrap_or(0);
        let compressed_size = le_u32(bytes, cursor + 20).unwrap_or(0) as u64;
        let uncompressed_size = le_u32(bytes, cursor + 24).unwrap_or(0) as u64;
        let name_len = le_u16(bytes, cursor + 28).unwrap_or(0) as usize;
        let extra_len = le_u16(bytes, cursor + 30).unwrap_or(0) as usize;
        let comment_len = le_u16(bytes, cursor + 32).unwrap_or(0) as usize;
        let disk_start = le_u16(bytes, cursor + 34).unwrap_or(0);
        let external_attrs = le_u32(bytes, cursor + 38).unwrap_or(0);
        let local_offset = le_u32(bytes, cursor + 42).unwrap_or(0) as u64;
        if disk_start != 0 {
            return Err("multi-disk ZIP entries are not supported".to_owned());
        }
        let record_end = cursor
            .checked_add(46)
            .and_then(|value| value.checked_add(name_len))
            .and_then(|value| value.checked_add(extra_len))
            .and_then(|value| value.checked_add(comment_len))
            .ok_or_else(|| "ZIP central directory entry size overflow".to_owned())?;
        if record_end > central_end {
            return Err("ZIP central directory entry is truncated".to_owned());
        }
        let name_bytes = &bytes[cursor + 46..cursor + 46 + name_len];
        let raw_name = std::str::from_utf8(name_bytes)
            .map_err(|_| "ZIP entry name is not valid UTF-8".to_owned())?
            .to_owned();
        let unix_mode = (external_attrs >> 16) & 0xFFFF;
        if unix_mode & 0xF000 == 0xA000 {
            return Err(format!("ZIP entry is a symbolic link: `{raw_name}`"));
        }
        let (path, name_is_dir) = normalize_zip_entry_name(&raw_name)?;
        let attr_is_dir = external_attrs & 0x10 != 0;
        let is_dir = name_is_dir || attr_is_dir;
        let key = path.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(format!("ZIP archive contains duplicate path `{path}`"));
        }
        if !is_dir {
            declared_total = declared_total
                .checked_add(uncompressed_size)
                .ok_or_else(|| "ZIP archive uncompressed size overflow".to_owned())?;
            if declared_total > MAX_EXTRACT_TOTAL_BYTES {
                return Err(format!(
                    "ZIP archive expands beyond the {} MiB limit",
                    MAX_EXTRACT_TOTAL_BYTES / (1024 * 1024)
                ));
            }
        }
        entries.push(ZipCentralEntry {
            raw_name,
            path,
            is_dir,
            method,
            crc,
            compressed_size,
            uncompressed_size,
            local_offset,
        });
        cursor = record_end;
    }
    if cursor != central_end {
        return Err("ZIP central directory has trailing data".to_owned());
    }
    Ok(entries)
}

fn stream_zip_entry_to_file(
    bytes: &[u8],
    entry: &ZipCentralEntry,
    target: &Path,
    total_extracted: &mut u64,
    scratch: &mut [u8],
) -> Result<(), String> {
    use std::io::Write;
    let local_offset = usize::try_from(entry.local_offset)
        .map_err(|_| "ZIP local header offset is too large".to_owned())?;
    if local_offset
        .checked_add(30)
        .is_none_or(|end| end > bytes.len())
    {
        return Err(format!(
            "ZIP local header for `{}` is out of bounds",
            entry.path
        ));
    }
    if le_u32(bytes, local_offset) != Some(LOCAL_SIG) {
        return Err(format!(
            "ZIP local header for `{}` has an invalid signature",
            entry.path
        ));
    }
    let local_flags = le_u16(bytes, local_offset + 6).unwrap_or(0);
    if local_flags & 0x0001 != 0 || local_flags & 0x0040 != 0 {
        return Err("encrypted ZIP entries are not supported".to_owned());
    }
    let local_method = le_u16(bytes, local_offset + 8).unwrap_or(0);
    if local_method != entry.method {
        return Err(format!(
            "ZIP local and central compression methods differ for `{}`",
            entry.path
        ));
    }
    let local_name_len = le_u16(bytes, local_offset + 26).unwrap_or(0) as usize;
    let local_extra_len = le_u16(bytes, local_offset + 28).unwrap_or(0) as usize;
    let local_name_start = local_offset + 30;
    let local_name_end = local_name_start
        .checked_add(local_name_len)
        .ok_or_else(|| "ZIP local header name overflow".to_owned())?;
    let data_start = local_name_end
        .checked_add(local_extra_len)
        .ok_or_else(|| "ZIP local header extra-field overflow".to_owned())?;
    if data_start > bytes.len() {
        return Err(format!(
            "ZIP local header for `{}` is truncated",
            entry.path
        ));
    }
    let local_name = bytes
        .get(local_name_start..local_name_end)
        .ok_or_else(|| "ZIP local header name is out of bounds".to_owned())?;
    if local_name != entry.raw_name.as_bytes() {
        return Err(format!(
            "ZIP local and central entry names differ for `{}`",
            entry.path
        ));
    }
    let compressed_size = usize::try_from(entry.compressed_size)
        .map_err(|_| "ZIP compressed entry is too large".to_owned())?;
    let data_end = data_start
        .checked_add(compressed_size)
        .ok_or_else(|| "ZIP entry data size overflow".to_owned())?;
    if data_end > bytes.len() {
        return Err(format!(
            "ZIP compressed data for `{}` is truncated",
            entry.path
        ));
    }
    let compressed = &bytes[data_start..data_end];
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    let mut file = fs::File::create(target)
        .map_err(|err| format!("could not write {}: {err}", target.display()))?;
    let mut hasher = crc32fast::Hasher::new();
    let mut written = 0u64;
    match entry.method {
        0 => {
            if entry.compressed_size != entry.uncompressed_size {
                return Err(format!(
                    "stored ZIP entry `{}` has mismatched sizes",
                    entry.path
                ));
            }
            let remaining = MAX_EXTRACT_TOTAL_BYTES.saturating_sub(*total_extracted);
            if compressed.len() as u64 > remaining {
                return Err(format!(
                    "ZIP archive expands beyond the {} MiB limit",
                    MAX_EXTRACT_TOTAL_BYTES / (1024 * 1024)
                ));
            }
            hasher.update(compressed);
            file.write_all(compressed)
                .map_err(|err| format!("could not write {}: {err}", target.display()))?;
            written = compressed.len() as u64;
        }
        8 => {
            let remaining = MAX_EXTRACT_TOTAL_BYTES.saturating_sub(*total_extracted);
            let mut decoder = DeflateDecoder::new(compressed);
            loop {
                let n = decoder
                    .read(scratch)
                    .map_err(|err| format!("could not inflate `{}`: {err}", entry.path))?;
                if n == 0 {
                    break;
                }
                written = written
                    .checked_add(n as u64)
                    .ok_or_else(|| "ZIP archive uncompressed size overflow".to_owned())?;
                if written > remaining {
                    return Err(format!(
                        "ZIP archive expands beyond the {} MiB limit",
                        MAX_EXTRACT_TOTAL_BYTES / (1024 * 1024)
                    ));
                }
                hasher.update(&scratch[..n]);
                file.write_all(&scratch[..n])
                    .map_err(|err| format!("could not write {}: {err}", target.display()))?;
            }
        }
        _ => unreachable!("method validated while parsing the central directory"),
    }
    if written != entry.uncompressed_size {
        return Err(format!(
            "ZIP entry `{}` has an unexpected uncompressed size",
            entry.path
        ));
    }
    if hasher.finalize() != entry.crc {
        return Err(format!(
            "ZIP entry `{}` failed its CRC-32 check",
            entry.path
        ));
    }
    *total_extracted = total_extracted
        .checked_add(written)
        .ok_or_else(|| "ZIP archive uncompressed size overflow".to_owned())?;
    if *total_extracted > MAX_EXTRACT_TOTAL_BYTES {
        return Err(format!(
            "ZIP archive expands beyond the {} MiB limit",
            MAX_EXTRACT_TOTAL_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

fn wrapper_prefix_central(entries: &[ZipCentralEntry]) -> Result<Option<String>, String> {
    if entries
        .iter()
        .any(|entry| !entry.is_dir && entry.path == "plugin.toml")
    {
        return Ok(None);
    }
    let mut common: Option<String> = None;
    for entry in entries {
        let mut parts = entry.path.split('/');
        let Some(first) = parts.next() else {
            continue;
        };
        let nested = parts.next().is_some();
        if !nested && !entry.is_dir {
            return Ok(None);
        }
        match &common {
            None => common = Some(first.to_owned()),
            Some(existing) if existing == first => {}
            Some(_) => return Ok(None),
        }
    }
    Ok(common.map(|name| format!("{name}/")))
}

fn unique_staging_suffix() -> String {
    let sequence = STAGING_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{}-{}", std::process::id(), nanos, sequence)
}

fn remove_path_if_exists(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {
            fs::remove_dir_all(path)
                .map_err(|err| format!("could not remove {}: {err}", path.display()))
        }
        Ok(_) => fs::remove_file(path)
            .map_err(|err| format!("could not remove {}: {err}", path.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("could not inspect {}: {err}", path.display())),
    }
}

/// Verify the archive SHA-256, safely extract it into staging, validate `plugin.toml`,
/// and atomically swap it into `plugins_dir/<expected_plugin_id>`.
#[allow(dead_code)]
pub fn extract_verified_plugin_zip(
    zip_bytes: &[u8],
    expected_plugin_id: &str,
    expected_sha256: &str,
    plugins_dir: &Path,
) -> Result<PathBuf, String> {
    extract_verified_plugin_zip_with_version(
        zip_bytes,
        expected_plugin_id,
        None,
        expected_sha256,
        plugins_dir,
    )
}

/// Same as [`extract_verified_plugin_zip`], also requiring `manifest.version` to match
/// `expected_version` when provided.
pub fn extract_verified_plugin_zip_with_version(
    zip_bytes: &[u8],
    expected_plugin_id: &str,
    expected_version: Option<&str>,
    expected_sha256: &str,
    plugins_dir: &Path,
) -> Result<PathBuf, String> {
    extract_verified_plugin_zip_with_constraints(
        zip_bytes,
        expected_plugin_id,
        expected_version,
        None,
        expected_sha256,
        plugins_dir,
    )
}

pub fn extract_verified_plugin_zip_with_constraints(
    zip_bytes: &[u8],
    expected_plugin_id: &str,
    expected_version: Option<&str>,
    max_allowed_surface: Option<&ApprovedPluginSurface>,
    expected_sha256: &str,
    plugins_dir: &Path,
) -> Result<PathBuf, String> {
    if !crate::plugins::valid_plugin_id(expected_plugin_id) {
        return Err("invalid plugin id".to_owned());
    }
    verify_sha256(zip_bytes, expected_sha256)?;
    extract_preverified_plugin_zip_with_constraints(
        zip_bytes,
        expected_plugin_id,
        expected_version,
        max_allowed_surface,
        plugins_dir,
    )
}

/// Extract a plugin ZIP whose SHA-256 digest was already verified by the caller, streaming
/// entries straight into staging to avoid buffering the full unpacked archive in memory.
pub(crate) fn extract_preverified_plugin_zip_with_constraints(
    zip_bytes: &[u8],
    expected_plugin_id: &str,
    expected_version: Option<&str>,
    max_allowed_surface: Option<&ApprovedPluginSurface>,
    plugins_dir: &Path,
) -> Result<PathBuf, String> {
    if !crate::plugins::valid_plugin_id(expected_plugin_id) {
        return Err("invalid plugin id".to_owned());
    }
    let central = parse_central_directory(zip_bytes)?;
    let strip_prefix = wrapper_prefix_central(&central)?;
    if !central.iter().any(|entry| {
        !entry.is_dir
            && strip_prefix
                .as_deref()
                .and_then(|prefix| entry.path.strip_prefix(prefix))
                .unwrap_or(entry.path.as_str())
                == "plugin.toml"
    }) {
        return Err(
            "ZIP archive does not contain plugin.toml at its root or a single wrapper folder"
                .to_owned(),
        );
    }
    fs::create_dir_all(plugins_dir)
        .map_err(|err| format!("could not create {}: {err}", plugins_dir.display()))?;
    let staging = plugins_dir.join(format!(
        ".staging-{expected_plugin_id}-{}",
        unique_staging_suffix()
    ));
    fs::create_dir(&staging)
        .map_err(|err| format!("could not create plugin staging folder: {err}"))?;
    let result = (|| -> Result<PathBuf, String> {
        let mut total_extracted = 0u64;
        let mut scratch = vec![0u8; 64 * 1024];
        for entry in &central {
            let relative = match &strip_prefix {
                Some(prefix) => {
                    if let Some(rest) = entry.path.strip_prefix(prefix) {
                        if rest.is_empty() {
                            continue;
                        }
                        rest
                    } else if entry.is_dir && entry.path == prefix.trim_end_matches('/') {
                        continue;
                    } else {
                        return Err(
                            "archive entries do not share a single wrapper folder".to_owned()
                        );
                    }
                }
                None => entry.path.as_str(),
            };
            let target = staging.join(relative);
            if entry.is_dir {
                fs::create_dir_all(&target)
                    .map_err(|err| format!("could not create {}: {err}", target.display()))?;
            } else {
                stream_zip_entry_to_file(
                    zip_bytes,
                    entry,
                    &target,
                    &mut total_extracted,
                    &mut scratch,
                )?;
            }
        }
        let manifest_path = staging.join("plugin.toml");
        let raw = fs::read_to_string(&manifest_path)
            .map_err(|err| format!("could not read plugin.toml: {err}"))?;
        let manifest: PluginManifest =
            toml::from_str(&raw).map_err(|err| format!("could not parse plugin.toml: {err}"))?;
        if let Err(errors) = manifest.validate() {
            let joined = errors
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ");
            return Err(format!("invalid plugin manifest: {joined}"));
        }
        if manifest.id != expected_plugin_id {
            return Err(format!(
                "plugin.toml declares id `{}` but the marketplace expected `{expected_plugin_id}`",
                manifest.id
            ));
        }
        if let Some(expected_ver) = expected_version.map(str::trim).filter(|v| !v.is_empty())
            && manifest.version.trim() != expected_ver
        {
            return Err(format!(
                "plugin.toml declares version `{}` but the marketplace expected `{expected_ver}`",
                manifest.version
            ));
        }
        if let Some(allowed) = max_allowed_surface {
            let added = newly_added_permission_surface(
                allowed,
                &manifest.permissions,
                Some(&manifest.preferences),
            );
            if !added.is_empty() {
                return Err(format!(
                    "plugin.toml requests additional permissions or preference-schema changes not approved for this install: {}",
                    added.join(", ")
                ));
            }
        }
        let platform = current_manifest_platform();
        let Some(relative_exe) = manifest.executable.for_platform(platform) else {
            return Err(format!(
                "plugin executable is not declared for platform `{platform}`"
            ));
        };
        let candidate = crate::plugins::join_relative_normalized(&staging, relative_exe);
        let canonical_staging = fs::canonicalize(&staging)
            .map_err(|err| format!("could not resolve plugin staging folder: {err}"))?;
        let canonical_exe = fs::canonicalize(&candidate)
            .map_err(|err| format!("could not resolve plugin executable: {err}"))?;
        if !canonical_exe.starts_with(&canonical_staging) || !canonical_exe.is_file() {
            return Err("plugin executable is missing or escapes the plugin folder".to_owned());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut perms = fs::metadata(&canonical_exe)
                .map_err(|err| format!("could not inspect plugin executable: {err}"))?
                .permissions();
            perms.set_mode(perms.mode() | 0o111);
            fs::set_permissions(&canonical_exe, perms)
                .map_err(|err| format!("could not mark plugin executable: {err}"))?;
        }
        let final_dir = plugins_dir.join(expected_plugin_id);
        let backup_dir = plugins_dir.join(format!(".backup-{expected_plugin_id}"));
        let final_exists = fs::symlink_metadata(&final_dir).is_ok();
        if final_exists {
            remove_path_if_exists(&backup_dir)?;
            fs::rename(&final_dir, &backup_dir).map_err(|err| {
                format!(
                    "could not move existing plugin {} aside: {err}",
                    final_dir.display()
                )
            })?;
            if let Err(err) = fs::rename(&staging, &final_dir) {
                let _ = fs::rename(&backup_dir, &final_dir);
                return Err(format!(
                    "could not activate plugin {}: {err}",
                    final_dir.display()
                ));
            }
            let _ = remove_path_if_exists(&backup_dir);
        } else {
            fs::rename(&staging, &final_dir).map_err(|err| {
                format!("could not activate plugin {}: {err}", final_dir.display())
            })?;
        }
        Ok(final_dir)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn push_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let mut hasher = crc32fast::Hasher::new();
            hasher.update(data);
            let crc = hasher.finalize();
            let name_bytes = name.as_bytes();
            push_u32(&mut out, LOCAL_SIG);
            push_u16(&mut out, 20);
            push_u16(&mut out, 0x0800);
            push_u16(&mut out, 0);
            push_u16(&mut out, 0);
            push_u16(&mut out, 0);
            push_u32(&mut out, crc);
            push_u32(&mut out, data.len() as u32);
            push_u32(&mut out, data.len() as u32);
            push_u16(&mut out, name_bytes.len() as u16);
            push_u16(&mut out, 0);
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(data);

            push_u32(&mut central, CENTRAL_SIG);
            push_u16(&mut central, 20);
            push_u16(&mut central, 20);
            push_u16(&mut central, 0x0800);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u32(&mut central, crc);
            push_u32(&mut central, data.len() as u32);
            push_u32(&mut central, data.len() as u32);
            push_u16(&mut central, name_bytes.len() as u16);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u16(&mut central, 0);
            push_u32(&mut central, 0);
            push_u32(&mut central, offset);
            central.extend_from_slice(name_bytes);
        }
        let central_offset = out.len() as u32;
        let central_size = central.len() as u32;
        out.extend_from_slice(&central);
        push_u32(&mut out, EOCD_SIG);
        push_u16(&mut out, 0);
        push_u16(&mut out, 0);
        push_u16(&mut out, entries.len() as u16);
        push_u16(&mut out, entries.len() as u16);
        push_u32(&mut out, central_size);
        push_u32(&mut out, central_offset);
        push_u16(&mut out, 0);
        out
    }

    fn manifest_bytes(id: &str, version: &str, exe: &str) -> Vec<u8> {
        format!(
            "id = \"{id}\"\nname = \"{id}\"\nversion = \"{version}\"\nprotocol = {}\ndescription = \"test\"\nauthor = \"Runecall\"\nexecutable = \"{exe}\"\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\nmode = \"view\"\n",
            runecall_plugin_proto::PROTOCOL_VERSION
        )
        .into_bytes()
    }

    fn sample_registry_json() -> &'static str {
        r#"{
            "schema_version": 1,
            "updated_at": "2026-01-01T00:00:00Z",
            "plugins": [
                {
                    "id": "example-plugin",
                    "name": "Example Plugin",
                    "version": "1.2.3",
                    "author": "Runecall",
                    "verified": true,
                    "description": "Example",
                    "permissions": {"network": ["api.example.com"], "clipboard": true},
                    "artifacts": {
                        "windows-x86_64": {
                            "url": "https://example.com/plugin.zip",
                            "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
                            "size_bytes": 123
                        }
                    }
                }
            ]
        }"#
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_fs_read_permission_review_is_case_sensitive() {
        let installed = ManifestPermissions {
            fs_read: vec!["/home/alice/Private".to_owned()],
            ..Default::default()
        };
        let case_changed = ManifestPermissions {
            fs_read: vec!["/home/alice/private".to_owned()],
            ..Default::default()
        };
        assert_eq!(
            newly_added_permissions(&installed, &case_changed),
            vec!["Files read (/home/alice/private)"]
        );
        let whitespace_changed = ManifestPermissions {
            fs_read: vec!["/home/alice/Private ".to_owned()],
            ..Default::default()
        };
        assert_eq!(
            newly_added_permissions(&installed, &whitespace_changed),
            vec!["Files read (\"/home/alice/Private \")"]
        );
    }

    #[test]
    fn registry_json_parses_and_defaults_optional_fields() {
        let index = parse_registry_index(sample_registry_json()).unwrap();
        assert_eq!(index.schema_version, 1);
        assert_eq!(index.plugins.len(), 1);
        let plugin = &index.plugins[0];
        assert_eq!(plugin.id, "example-plugin");
        assert!(plugin.verified);
        assert_eq!(plugin.permissions.network, vec!["api.example.com"]);
        assert!(plugin.permissions.clipboard);
        assert!(plugin.default_keyword.is_none());
        if current_target_key() == "windows-x86_64" {
            let artifact = plugin.artifact_for_current_platform().unwrap();
            assert_eq!(artifact.size_bytes, Some(123));
        }

        let partial = parse_registry_index(r#"{"plugins":[{"id":"minimal"}]}"#).unwrap();
        assert_eq!(partial.schema_version, 0);
        assert!(partial.updated_at.is_none());
        assert_eq!(partial.plugins[0].id, "minimal");
        assert!(partial.plugins[0].artifacts.is_empty());
        assert!(partial.plugins[0].artifact_for_current_platform().is_none());
    }

    #[test]
    fn semver_comparison_handles_prerelease_and_fallback() {
        assert!(version_is_newer("1.2.3", "1.2.4"));
        assert!(version_is_newer("1.2.9", "1.10.0"));
        assert!(!version_is_newer("2.0.0", "1.99.99"));
        assert!(!version_is_newer("1.2.3", "v1.2.3-beta"));
        assert!(version_is_newer("1.2.3", "v2.0.0"));
        assert!(!version_is_newer("not-semver", "also-not"));
        assert!(version_is_newer("nightly", "1.0.0"));
    }

    #[test]
    fn sha256_verification_matches_and_rejects_bad_input() {
        let bytes = b"verified plugin bytes";
        let digest = sha256_hex(bytes);
        assert_eq!(verify_sha256(bytes, &digest), Ok(()));
        assert_eq!(verify_sha256(bytes, &digest.to_ascii_uppercase()), Ok(()));
        assert!(
            verify_sha256(bytes, &"0".repeat(64))
                .unwrap_err()
                .contains("mismatch")
        );
        assert!(verify_sha256(bytes, "xyz").is_err());
        assert!(verify_sha256(bytes, &"g".repeat(64)).is_err());
    }

    #[test]
    fn verified_author_helpers_match_expected_names() {
        for verified in ["Runecall", "Nerhz", "Runecall / Nerhz", "  runecall  "] {
            assert!(is_verified_plugin_author(verified), "{verified:?}");
        }
        assert!(!is_verified_plugin_author("Someone Else"));
        assert_eq!(display_plugin_author("Runecall"), "Runecall / Nerhz");
        assert_eq!(display_plugin_author("Nerhz"), "Nerhz");
        assert_eq!(display_plugin_author("Someone Else"), "Someone Else");
    }

    #[test]
    fn extract_valid_flat_zip_installs_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let manifest = manifest_bytes("flat-plugin", "1.0.0", "flat.exe");
        let zip = stored_zip(&[
            ("plugin.toml", &manifest),
            ("flat.exe", b"fake exe"),
            ("assets/icon.txt", b"icon"),
        ]);
        let hash = sha256_hex(&zip);
        let installed =
            extract_verified_plugin_zip(&zip, "flat-plugin", &hash, &plugins_dir).unwrap();
        assert_eq!(installed, plugins_dir.join("flat-plugin"));
        assert!(installed.join("plugin.toml").is_file());
        assert!(installed.join("flat.exe").is_file());
        assert!(installed.join("assets/icon.txt").is_file());
    }

    #[test]
    fn extract_valid_deflate_zip_written_by_zip_writer() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let source = dir.path().join("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(
            source.join("plugin.toml"),
            manifest_bytes("deflate-plugin", "1.0.0", "deflate.exe"),
        )
        .unwrap();
        fs::write(
            source.join("deflate.exe"),
            b"fake exe payload repeated repeated repeated",
        )
        .unwrap();
        let archive = dir.path().join("plugin.zip");
        crate::zip_writer::compress_paths(
            &[source.join("plugin.toml"), source.join("deflate.exe")],
            &archive,
        )
        .unwrap();
        let zip = fs::read(&archive).unwrap();
        let hash = sha256_hex(&zip);
        let installed =
            extract_verified_plugin_zip(&zip, "deflate-plugin", &hash, &plugins_dir).unwrap();
        assert!(installed.join("plugin.toml").is_file());
        assert_eq!(
            fs::read(installed.join("deflate.exe")).unwrap(),
            b"fake exe payload repeated repeated repeated"
        );
    }

    #[test]
    fn extract_valid_single_wrapper_zip_strips_wrapper() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let manifest = manifest_bytes("wrapped-plugin", "1.0.0", "bin/wrapped.exe");
        let zip = stored_zip(&[
            ("wrapper/", b""),
            ("wrapper/plugin.toml", &manifest),
            ("wrapper/bin/wrapped.exe", b"fake exe"),
        ]);
        let hash = sha256_hex(&zip);
        let installed =
            extract_verified_plugin_zip(&zip, "wrapped-plugin", &hash, &plugins_dir).unwrap();
        assert!(installed.join("plugin.toml").is_file());
        assert!(installed.join("bin/wrapped.exe").is_file());
        assert!(!installed.join("wrapper").exists());
    }

    #[test]
    fn extract_rejects_zip_slip_absolute_and_duplicate_paths() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let manifest = manifest_bytes("bad-plugin", "1.0.0", "bad.exe");
        for bad_name in [
            "../evil.txt",
            "/absolute.txt",
            "C:/drive.txt",
            "a\\..\\b.txt",
        ] {
            let zip = stored_zip(&[("plugin.toml", &manifest), (bad_name, b"bad")]);
            let hash = sha256_hex(&zip);
            assert!(
                extract_verified_plugin_zip(&zip, "bad-plugin", &hash, &plugins_dir).is_err(),
                "expected rejection for {bad_name:?}"
            );
        }
        let duplicate = stored_zip(&[
            ("plugin.toml", &manifest),
            ("bad.exe", b"one"),
            ("bad.exe", b"two"),
        ]);
        let hash = sha256_hex(&duplicate);
        assert!(
            extract_verified_plugin_zip(&duplicate, "bad-plugin", &hash, &plugins_dir).is_err()
        );
    }

    #[test]
    fn extract_rejects_wrong_manifest_id_and_crc_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let wrong = manifest_bytes("other-plugin", "1.0.0", "plugin.exe");
        let zip = stored_zip(&[("plugin.toml", &wrong), ("plugin.exe", b"exe")]);
        let hash = sha256_hex(&zip);
        assert!(
            extract_verified_plugin_zip(&zip, "expected-plugin", &hash, &plugins_dir)
                .unwrap_err()
                .contains("declares id")
        );

        let manifest = manifest_bytes("crc-plugin", "1.0.0", "crc.exe");
        let mut bad_crc = stored_zip(&[("plugin.toml", &manifest), ("crc.exe", b"exe")]);
        let second_local_offset = 30 + "plugin.toml".len() + manifest.len();
        let data_offset = second_local_offset + 30 + "crc.exe".len();
        bad_crc[data_offset] ^= 0xFF;
        let hash = sha256_hex(&bad_crc);
        assert!(
            extract_verified_plugin_zip(&bad_crc, "crc-plugin", &hash, &plugins_dir)
                .unwrap_err()
                .contains("CRC-32")
        );
    }

    #[test]
    fn failed_update_preserves_existing_plugin_folder() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let existing = plugins_dir.join("update-plugin");
        fs::create_dir_all(&existing).unwrap();
        fs::write(existing.join("plugin.toml"), b"old manifest").unwrap();
        fs::write(existing.join("old.txt"), b"keep me").unwrap();

        let manifest = manifest_bytes("update-plugin", "2.0.0", "missing.exe");
        let zip = stored_zip(&[("plugin.toml", &manifest)]);
        let hash = sha256_hex(&zip);
        let err = extract_verified_plugin_zip(&zip, "update-plugin", &hash, &plugins_dir)
            .expect_err("missing executable should fail validation");
        assert!(!err.is_empty());
        assert_eq!(
            fs::read(existing.join("plugin.toml")).unwrap(),
            b"old manifest"
        );
        assert_eq!(fs::read(existing.join("old.txt")).unwrap(), b"keep me");
        let staged: Vec<_> = fs::read_dir(&plugins_dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with(".staging-"))
            .collect();
        assert!(staged.is_empty());
    }

    #[test]
    fn successful_update_replaces_existing_plugin_folder() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let existing = plugins_dir.join("update-ok");
        fs::create_dir_all(&existing).unwrap();
        fs::write(existing.join("old.txt"), b"old").unwrap();

        let manifest = manifest_bytes("update-ok", "2.0.0", "new.exe");
        let zip = stored_zip(&[("plugin.toml", &manifest), ("new.exe", b"new exe")]);
        let hash = sha256_hex(&zip);
        let installed =
            extract_verified_plugin_zip(&zip, "update-ok", &hash, &plugins_dir).unwrap();
        assert!(installed.join("new.exe").is_file());
        assert!(!installed.join("old.txt").exists());
        assert!(!plugins_dir.join(".backup-update-ok").exists());
    }

    #[test]
    fn validate_marketplace_url_enforces_https_or_loopback() {
        assert!(validate_marketplace_url("https://example.com/index.json").is_ok());
        assert!(validate_marketplace_url("http://127.0.0.1:8080/index.json").is_ok());
        assert!(validate_marketplace_url("http://localhost:8080/index.json").is_ok());
        assert!(validate_marketplace_url("http://example.com/index.json").is_err());
        assert!(validate_marketplace_url("https://user:pass@example.com/index.json").is_err());
        assert!(validate_marketplace_url("file:///tmp/index.json").is_err());
    }

    #[test]
    fn parse_registry_index_rejects_duplicate_plugin_ids() {
        let raw = r#"{
            "schema_version": 1,
            "plugins": [
                { "id": "demo", "name": "Demo One", "version": "1.0.0" },
                { "id": "DEMO", "name": "Demo Two", "version": "2.0.0" }
            ]
        }"#;
        let err = parse_registry_index(raw).unwrap_err();
        assert!(err.contains("duplicate plugin id"), "{err}");
    }

    #[test]
    fn extract_rejects_manifest_version_mismatch() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let manifest = manifest_bytes("ver-check", "1.0.0", "app.exe");
        let zip = stored_zip(&[("plugin.toml", &manifest), ("app.exe", b"bin")]);
        let hash = sha256_hex(&zip);
        let err = extract_verified_plugin_zip_with_version(
            &zip,
            "ver-check",
            Some("2.0.0"),
            &hash,
            &plugins_dir,
        )
        .unwrap_err();
        assert!(err.contains("version"), "{err}");
    }

    #[test]
    fn registry_minisign_verification_and_url_helpers() {
        assert!(PublicKey::decode(REGISTRY_PUBLIC_KEY.trim()).is_ok());
        assert!(requires_registry_signature(
            crate::model::DEFAULT_PLUGIN_REGISTRY_URL
        ));
        assert!(!requires_registry_signature(
            "https://example.com/custom-index.json"
        ));
        assert_eq!(
            registry_signature_url(crate::model::DEFAULT_PLUGIN_REGISTRY_URL).unwrap(),
            format!("{}.minisig", crate::model::DEFAULT_PLUGIN_REGISTRY_URL)
        );
        let pub_key = "untrusted comment: minisign public key E7620F1842B4E81F\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        let sig = "untrusted comment: signature from minisign secret key\nRUQf6LRCGA9i559r3g7V1qNyJDApGip8MfqcadIgT9CuhV3EMhHoN1mGTkUidF/z7SrlQgXdy8ofjb7bNJJylDOocrCo8KLzZwo=\ntrusted comment: timestamp:1556193335\tfile:test\ny/rUw2y8/hOUYjZU71eHp/Wo1KZ40fGy2VJEDl34XMJM+TX48Ss/17u3IvIfbVR1FkZZSNCisQbuQY+bHwhEBg==";
        assert!(verify_registry_signature_with_key(b"test", sig, pub_key).is_ok());
        assert!(verify_registry_signature_with_key(b"tampered", sig, pub_key).is_err());
        assert!(verify_registry_signature_with_key(b"test", "not a sig", pub_key).is_err());
    }

    #[test]
    fn newly_added_permissions_detects_only_escalations() {
        let installed = ManifestPermissions {
            network: vec!["api.spotify.com".into(), "accounts.spotify.com".into()],
            oauth: vec!["spotify".into()],
            fs_read: vec!["~/music".into()],
            open_uri: vec!["spotify:".into()],
            clipboard: true,
            registry_read: vec!["HKCU\\Software\\Test".into()],
        };
        assert!(newly_added_permissions(&installed, &installed).is_empty());

        let reduced = ManifestPermissions {
            network: vec!["API.SPOTIFY.COM".into()],
            oauth: vec![],
            fs_read: vec![],
            open_uri: vec![],
            clipboard: false,
            registry_read: vec![],
        };
        assert!(newly_added_permissions(&installed, &reduced).is_empty());

        let escalated = ManifestPermissions {
            network: vec!["api.spotify.com".into(), "evil.example".into()],
            oauth: vec!["spotify".into(), "github".into()],
            fs_read: vec!["~/music".into(), "~/Documents".into()],
            open_uri: vec!["spotify:".into(), "https:".into()],
            clipboard: true,
            registry_read: vec![
                "HKCU\\Software\\Test".into(),
                "HKCU\\Software\\Other".into(),
            ],
        };
        let added = newly_added_permissions(&installed, &escalated);
        assert_eq!(
            added,
            vec![
                "Network (evil.example)",
                "OAuth (github)",
                "Files read (~/Documents)",
                "Open URI (https:)",
                "Registry read (HKCU\\Software\\Other)",
            ]
        );

        let clipboard_added = ManifestPermissions {
            clipboard: true,
            ..ManifestPermissions::default()
        };
        assert_eq!(
            newly_added_permissions(&ManifestPermissions::default(), &clipboard_added),
            vec!["Clipboard"]
        );
    }

    #[test]
    fn extract_rejects_auto_update_manifest_permission_escalation() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let manifest_with_extra_perm = format!(
            "{}\n[permissions]\nclipboard = true\n",
            String::from_utf8(manifest_bytes("perm-check", "1.1.0", "app.exe")).unwrap()
        );
        let zip = stored_zip(&[
            ("plugin.toml", manifest_with_extra_perm.as_bytes()),
            ("app.exe", b"bin"),
        ]);
        let hash = sha256_hex(&zip);
        let allowed = ApprovedPluginSurface {
            permissions: ManifestPermissions::default(),
            preferences: Some(BTreeMap::new()),
        };
        let err = extract_verified_plugin_zip_with_constraints(
            &zip,
            "perm-check",
            Some("1.1.0"),
            Some(&allowed),
            &hash,
            &plugins_dir,
        )
        .unwrap_err();
        assert!(err.contains("additional permissions"), "{err}");
        assert!(err.contains("Clipboard"), "{err}");

        let allowed_with_clipboard = ApprovedPluginSurface {
            permissions: ManifestPermissions {
                clipboard: true,
                ..ManifestPermissions::default()
            },
            preferences: Some(BTreeMap::new()),
        };
        assert!(
            extract_verified_plugin_zip_with_constraints(
                &zip,
                "perm-check",
                Some("1.1.0"),
                Some(&allowed_with_clipboard),
                &hash,
                &plugins_dir,
            )
            .is_ok()
        );
    }

    fn dir_pref(
        key: &str,
        kind: PreferenceKind,
        secret: bool,
        default: Option<&str>,
    ) -> PreferenceSpec {
        PreferenceSpec {
            key: key.into(),
            title: key.into(),
            description: None,
            kind,
            required: false,
            secret,
            default: default.map(|value| serde_json::Value::String(value.to_owned())),
            options: Vec::new(),
        }
    }

    #[test]
    fn newly_added_directory_preferences_labels_schema_changes() {
        let installed = directory_preference_schema_map(&[
            dir_pref("vault_path", PreferenceKind::Directory, false, Some("")),
            dir_pref("note", PreferenceKind::Text, false, None),
        ]);

        // New directory preference.
        let candidate = directory_preference_schema_map(&[
            dir_pref("vault_path", PreferenceKind::Directory, false, Some("")),
            dir_pref("note", PreferenceKind::Text, false, None),
            dir_pref("extra_dir", PreferenceKind::Directory, false, None),
        ]);
        assert_eq!(
            newly_added_directory_preferences(&installed, &candidate),
            vec!["Directory preference 'extra_dir' (new)"]
        );

        // Kind change text -> directory (the silent-grant vector).
        let candidate = directory_preference_schema_map(&[
            dir_pref("vault_path", PreferenceKind::Directory, false, Some("")),
            dir_pref("note", PreferenceKind::Directory, false, None),
        ]);
        let labels = newly_added_directory_preferences(&installed, &candidate);
        assert_eq!(labels.len(), 1, "{labels:?}");
        assert!(labels[0].contains("'note'"), "{labels:?}");
        assert!(labels[0].contains("kind changed"), "{labels:?}");

        // Default change on a directory preference.
        let candidate = directory_preference_schema_map(&[
            dir_pref(
                "vault_path",
                PreferenceKind::Directory,
                false,
                Some("C:/default"),
            ),
            dir_pref("note", PreferenceKind::Text, false, None),
        ]);
        assert_eq!(
            newly_added_directory_preferences(&installed, &candidate),
            vec!["Directory preference 'vault_path' (default changed)"]
        );

        // Secret flag change on a directory preference.
        let candidate = directory_preference_schema_map(&[
            dir_pref("vault_path", PreferenceKind::Directory, true, Some("")),
            dir_pref("note", PreferenceKind::Text, false, None),
        ]);
        assert_eq!(
            newly_added_directory_preferences(&installed, &candidate),
            vec!["Directory preference 'vault_path' (secret flag changed)"]
        );

        // Non-directory schema changes and removals grant nothing new: no labels.
        let candidate = directory_preference_schema_map(&[dir_pref(
            "note",
            PreferenceKind::Text,
            false,
            Some("changed"),
        )]);
        assert!(newly_added_directory_preferences(&installed, &candidate).is_empty());
        // Identical schemas: no labels.
        assert!(newly_added_directory_preferences(&installed, &installed).is_empty());
    }

    #[test]
    fn permission_surface_combines_permissions_and_preference_schema() {
        let installed_manifest = PluginManifest {
            id: "perm-check".into(),
            name: "Perm Check".into(),
            version: "1.0.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "test".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: runecall_plugin_proto::manifest::ExecutableSpec::Single("app.exe".into()),
            commands: vec![runecall_plugin_proto::manifest::CommandSpec {
                id: "run".into(),
                title: "Run".into(),
                subtitle: None,
                mode: runecall_plugin_proto::manifest::CommandMode::View,
                keyword: None,
                keywords: Vec::new(),
                placeholder: None,
                icon: None,
                default_hotkey: None,
            }],
            permissions: ManifestPermissions::default(),
            preferences: vec![dir_pref("vault_path", PreferenceKind::Text, false, None)],
            keep_loaded: false,
            launch_on_startup: false,
        };
        let surface = ApprovedPluginSurface::from_manifest(&installed_manifest);

        // Candidate adds a fs_read root referencing a now-directory preference.
        let candidate_permissions = ManifestPermissions {
            fs_read: vec!["$PREF_VAULT_PATH".to_owned()],
            ..ManifestPermissions::default()
        };
        let candidate_preferences = vec![dir_pref(
            "vault_path",
            PreferenceKind::Directory,
            false,
            None,
        )];
        let labels = newly_added_permission_surface(
            &surface,
            &candidate_permissions,
            Some(&candidate_preferences),
        );
        assert!(
            labels.iter().any(|label| label.contains("Files read")),
            "{labels:?}"
        );
        assert!(
            labels.iter().any(|label| label.contains("kind changed")),
            "{labels:?}"
        );

        // Registry entries that do not declare preferences skip the schema comparison.
        let labels = newly_added_permission_surface(&surface, &candidate_permissions, None);
        assert!(
            labels.iter().all(|label| !label.contains("kind changed")),
            "{labels:?}"
        );
    }

    #[test]
    fn extract_rejects_directory_preference_schema_escalation() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        // Archive manifest: vault_path flips from text to directory and declares the root.
        let manifest_with_directory_pref = format!(
            "{}\n[[preferences]]\nkey = \"vault_path\"\ntitle = \"Vault\"\nkind = \"directory\"\n\n[permissions]\nfs_read = [\"$PREF_VAULT_PATH\"]\n",
            String::from_utf8(manifest_bytes("perm-check", "1.1.0", "app.exe")).unwrap()
        );
        let zip = stored_zip(&[
            ("plugin.toml", manifest_with_directory_pref.as_bytes()),
            ("app.exe", b"bin"),
        ]);
        let hash = sha256_hex(&zip);

        // Approved surface: vault_path was a text preference with no fs_read roots.
        let allowed = ApprovedPluginSurface {
            permissions: ManifestPermissions::default(),
            preferences: Some(directory_preference_schema_map(&[dir_pref(
                "vault_path",
                PreferenceKind::Text,
                false,
                None,
            )])),
        };
        let err = extract_verified_plugin_zip_with_constraints(
            &zip,
            "perm-check",
            Some("1.1.0"),
            Some(&allowed),
            &hash,
            &plugins_dir,
        )
        .unwrap_err();
        assert!(err.contains("preference-schema changes"), "{err}");
        assert!(err.contains("vault_path"), "{err}");

        // An approved surface that already includes the directory schema installs fine.
        let allowed_directory = ApprovedPluginSurface {
            permissions: ManifestPermissions {
                fs_read: vec!["$PREF_VAULT_PATH".to_owned()],
                ..ManifestPermissions::default()
            },
            preferences: Some(directory_preference_schema_map(&[dir_pref(
                "vault_path",
                PreferenceKind::Directory,
                false,
                None,
            )])),
        };
        assert!(
            extract_verified_plugin_zip_with_constraints(
                &zip,
                "perm-check",
                Some("1.1.0"),
                Some(&allowed_directory),
                &hash,
                &plugins_dir,
            )
            .is_ok()
        );

        // A surface without declared preferences skips schema comparison (registry
        // entries may omit preferences); the grant marker remains the backstop.
        let allowed_undeclared = ApprovedPluginSurface {
            permissions: ManifestPermissions {
                fs_read: vec!["$PREF_VAULT_PATH".to_owned()],
                ..ManifestPermissions::default()
            },
            preferences: None,
        };
        assert!(
            extract_verified_plugin_zip_with_constraints(
                &zip,
                "perm-check",
                Some("1.1.0"),
                Some(&allowed_undeclared),
                &hash,
                &plugins_dir,
            )
            .is_ok()
        );
    }
}
