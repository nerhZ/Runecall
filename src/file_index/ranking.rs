use std::path::Path;
use std::sync::OnceLock;

pub(super) fn starts_with_ascii_case_insensitive(text: &str, prefix: &str) -> bool {
    text.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[cfg(test)]
pub(super) fn file_extension_rank(name: &str) -> Option<u8> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    let ext = &name[dot + 1..];
    if ext.is_ascii() && ext.len() <= 16 {
        let mut buf = [0u8; 16];
        for (slot, byte) in buf.iter_mut().zip(ext.bytes()) {
            *slot = byte.to_ascii_lowercase();
        }
        let lower = std::str::from_utf8(&buf[..ext.len()]).ok()?;
        Some(extension_rank(lower))
    } else {
        Some(extension_rank(&ext.to_ascii_lowercase()))
    }
}

#[cfg(test)]
pub(super) fn extension_rank(ext: &str) -> u8 {
    match ext {
        // Pictures first: screenshots, photos, design exports.
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "ico"
        | "heic" | "avif" | "psd" => 0,
        // Documents and readable text.
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "markdown"
        | "csv" | "tsv" | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "tex" => 1,
        // Source code, configuration, and structured data.
        "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "json" | "toml"
        | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "c"
        | "h" | "cc" | "cpp" | "cxx" | "hpp" | "cs" | "java" | "kt" | "kts" | "go" | "rb"
        | "php" | "swift" | "m" | "mm" | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1"
        | "psm1" | "bat" | "cmd" | "sql" | "r" | "dart" | "vue" | "svelte" | "ini" | "cfg"
        | "conf" | "env" | "gradle" | "cmake" => 2,
        // Media and archives.
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "mp4" | "mkv" | "mov" | "avi"
        | "webm" | "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" => 3,
        // Game/cache/system blobs stay searchable but rank below documents and code.
        "bin" | "dat" | "pak" | "dll" | "exe" | "sys" | "msi" | "cab" | "dmp" | "pdb" | "obj"
        | "lib" | "a" | "o" | "class" | "pyc" | "pyo" | "so" | "db" | "sqlite" | "sqlite3"
        | "cache" | "idx" | "bak" | "tmp" | "old" | "lock" => 6,
        _ => 4,
    }
}

pub(super) fn extensionless_rank(name: &str) -> Option<u8> {
    const DOCS: &[&str] = &[
        "readme",
        "license",
        "licence",
        "changelog",
        "notes",
        "todo",
        "authors",
        "copying",
    ];
    const BUILDS: &[&str] = &[
        "makefile",
        "dockerfile",
        "justfile",
        "procfile",
        "gemfile",
        "rakefile",
    ];
    if DOCS.iter().any(|word| name.eq_ignore_ascii_case(word)) {
        Some(1)
    } else if BUILDS.iter().any(|word| name.eq_ignore_ascii_case(word)) {
        Some(2)
    } else {
        None
    }
}

pub(super) fn looks_generated_stem(name: &str) -> bool {
    let stem = match name.rfind('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    };
    let trimmed = stem.trim_matches(|ch: char| matches!(ch, '#' | '-' | '_' | ' ' | '.'));
    let len = trimmed.chars().count();
    if len < 4 {
        return false;
    }
    let mut alnum = 0usize;
    let mut letters = 0usize;
    let mut digits = 0usize;
    let mut vowels = 0usize;
    let mut hexish = true;
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            alnum += 1;
            if ch.is_ascii_digit() {
                digits += 1;
            } else {
                letters += 1;
                if matches!(ch.to_ascii_lowercase(), 'a' | 'e' | 'i' | 'o' | 'u') {
                    vowels += 1;
                }
            }
            if !ch.is_ascii_hexdigit() {
                hexish = false;
            }
        } else if !matches!(ch, '-' | '_' | ' ') {
            hexish = false;
        }
    }
    if alnum == 0 {
        return true;
    }
    if digits == 0 {
        return false;
    }
    if letters == 0 {
        return digits >= 4;
    }
    if len >= 8 && hexish && digits >= 4 {
        return true;
    }
    if len >= 12 && digits >= 3 && letters >= 3 && vowels <= 1 {
        return true;
    }
    digits * 10 >= alnum * 6 && len >= 6
}

pub(super) static USER_CONTENT_PREFIXES: OnceLock<Vec<String>> = OnceLock::new();

/// Directory prefix formatted exactly like [`FileEntry::search`] so it can be matched with
/// `starts_with` on every platform.
pub(super) fn rank_dir_prefix(path: &Path) -> String {
    let mut key = crate::model::normalized_lower_path_text(path);
    let separator = if cfg!(windows) { '\\' } else { '/' };
    if !key.ends_with('\\') && !key.ends_with('/') {
        key.push(separator);
    }
    key
}

pub(super) fn user_content_prefixes() -> &'static [String] {
    USER_CONTENT_PREFIXES
        .get_or_init(|| {
            let mut prefixes = Vec::new();
            let push_prefix = |prefixes: &mut Vec<String>, path: &Path| {
                let key = rank_dir_prefix(path);
                if !prefixes.contains(&key) {
                    prefixes.push(key);
                }
            };
            if let Some(dirs) = directories::UserDirs::new() {
                for dir in [
                    dirs.desktop_dir(),
                    dirs.document_dir(),
                    dirs.download_dir(),
                    dirs.picture_dir(),
                    dirs.video_dir(),
                    dirs.audio_dir(),
                ]
                .into_iter()
                .flatten()
                {
                    push_prefix(&mut prefixes, dir);
                }
                let onedrive = dirs.home_dir().join("OneDrive");
                if onedrive.is_dir() {
                    push_prefix(&mut prefixes, &onedrive);
                }
            }
            prefixes
        })
        .as_slice()
}

pub(super) fn dir_slice_lower(path_lower: &str) -> &str {
    match (path_lower.rfind('/'), path_lower.rfind('\\')) {
        (Some(slash), Some(backslash)) => &path_lower[..=slash.max(backslash)],
        (Some(index), None) | (None, Some(index)) => &path_lower[..=index],
        (None, None) => "",
    }
}

pub(super) fn is_user_content_path(dir_lower: &str) -> bool {
    if dir_lower.is_empty() {
        return false;
    }
    if user_content_prefixes()
        .iter()
        .any(|prefix| dir_lower.starts_with(prefix.as_str()))
    {
        return true;
    }
    dir_lower
        .split(['\\', '/'])
        .filter(|seg| !seg.is_empty())
        .any(|seg| {
            matches!(
                seg,
                "desktop"
                    | "documents"
                    | "downloads"
                    | "pictures"
                    | "videos"
                    | "music"
                    | "onedrive"
            )
        })
}

pub(super) fn is_noise_path(dir_lower: &str) -> bool {
    if dir_lower.is_empty() {
        return false;
    }
    #[cfg(not(windows))]
    if ["/usr/", "/lib/", "/lib64/", "/var/", "/etc/", "/opt/"]
        .iter()
        .any(|prefix| dir_lower.starts_with(prefix))
    {
        return true;
    }
    let mut prev: Option<&str> = None;
    for seg in dir_lower.split(['\\', '/']).filter(|seg| !seg.is_empty()) {
        if matches!(
            seg,
            "windows"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "appdata"
                | "perflogs"
                | "recovery"
                | "msocache"
                | "windowsapps"
                | "winsxs"
                | "steamlibrary"
                | "steamapps"
                | "curseforge"
                | "epic games"
                | "riot games"
                | "node_modules"
                | "__pycache__"
                | "site-packages"
                | "dist-packages"
                | "dart-sdk"
                | "rustup"
                | "nuget"
                | "gradle"
                | "gpucache"
                | "code cache"
                | "shadercache"
                | "cacheddata"
                | "cache"
                | "caches"
                | "temp"
                | "tmp"
                | "textures"
                | "shaders"
                | "locales"
                | "my games"
                | "saved games"
                | "electronic arts"
                | "rockstar games"
                | "paradox interactive"
                | "wargaming.net"
                | "ubisoft"
                | "blizzard"
        ) {
            return true;
        }
        if let Some(p) = prev
            && matches!(
                (p, seg),
                ("android", "sdk")
                    | ("cargo", "registry")
                    | ("obs-studio", "data")
                    | ("resources", "app")
                    | ("target", "debug")
                    | ("target", "release")
            )
        {
            return true;
        }
        prev = Some(seg);
    }
    false
}

pub(super) fn path_extension_lower(name: &str) -> Option<String> {
    let dot = name.rfind('.')?;
    if dot == 0 || dot + 1 >= name.len() {
        return None;
    }
    Some(name[dot + 1..].to_ascii_lowercase())
}

pub(super) fn is_camera_named(name: &str) -> bool {
    ["img_", "dsc_", "pxl_", "vid_", "screenshot"]
        .iter()
        .any(|prefix| starts_with_ascii_case_insensitive(name, prefix))
}

/// Path-aware relevance ranking for indexed files: lower is more useful (`0..=15`).
/// Documents, user images, and source code in user folders rank highest; OS, app, game,
/// SDK, cache, and asset directories are heavily demoted but remain searchable.
pub fn file_search_rank_for_path(path_lower: &str, name: &str) -> u8 {
    let dir_lower = dir_slice_lower(path_lower);
    let in_user_content = is_user_content_path(dir_lower);
    let is_noise = is_noise_path(dir_lower);
    let camera_named = is_camera_named(name);

    let base: u8 = match path_extension_lower(name).as_deref() {
        Some(
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "md" | "markdown"
            | "csv" | "tsv" | "rtf" | "odt" | "ods" | "odp" | "epub" | "mobi" | "tex",
        ) => 0,
        Some(
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "heic"
            | "avif" | "psd",
        ) => {
            if (in_user_content && !is_noise) || camera_named {
                0
            } else {
                2
            }
        }
        Some("ico") => 3,
        Some(
            "rs" | "py" | "pyw" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "json" | "toml"
            | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sass" | "less" | "c"
            | "h" | "cc" | "cpp" | "cxx" | "hpp" | "cs" | "java" | "kt" | "kts" | "go" | "rb"
            | "php" | "swift" | "m" | "mm" | "lua" | "sh" | "bash" | "zsh" | "fish" | "ps1"
            | "psm1" | "bat" | "cmd" | "sql" | "r" | "dart" | "vue" | "svelte" | "ini" | "cfg"
            | "conf" | "env" | "gradle" | "cmake",
        ) => 1,
        Some(
            "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" | "mp4" | "mkv" | "mov" | "avi"
            | "webm" | "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz",
        ) => 2,
        Some(
            "bin" | "dat" | "pak" | "dll" | "exe" | "sys" | "msi" | "cab" | "dmp" | "pdb" | "obj"
            | "lib" | "a" | "o" | "class" | "pyc" | "pyo" | "so" | "db" | "sqlite" | "sqlite3"
            | "cache" | "idx" | "bak" | "tmp" | "old" | "lock",
        ) => 6,
        Some(_) => 3,
        None => match extensionless_rank(name) {
            Some(1) => 0,
            Some(2) => 1,
            _ => 4,
        },
    };

    let path_mod: u8 = if is_noise {
        6
    } else if in_user_content {
        0
    } else {
        1
    };

    let depth = dir_lower
        .bytes()
        .filter(|byte| matches!(byte, b'\\' | b'/'))
        .count();
    let depth_mod: u8 = if depth > 9 {
        2
    } else if depth > 6 {
        1
    } else {
        0
    };

    let gen_mod: u8 = if !camera_named && looks_generated_stem(name) {
        3
    } else {
        0
    };

    base.saturating_add(path_mod)
        .saturating_add(depth_mod)
        .saturating_add(gen_mod)
        .min(15)
}

/// Relevance ranking for indexed files: lower is more useful. Images, documents, and source
/// files rank above generated/game blobs, but every indexed file remains searchable.
#[cfg(test)]
pub fn file_search_rank(name: &str) -> u8 {
    let base = match file_extension_rank(name) {
        Some(ext) => ext,
        None => extensionless_rank(name).unwrap_or(5),
    };
    if !is_camera_named(name) && looks_generated_stem(name) {
        (base + 3).min(9)
    } else {
        base
    }
}

/// Multiplier applied to fuzzy match scores so useful files sort ahead of junk for broad queries.
#[cfg(test)]
pub fn file_search_weight(name: &str) -> f32 {
    file_search_weight_for_rank(file_search_rank(name))
}

/// Weight for a precomputed [`file_search_rank_for_path`], avoiding a second rank calculation.
pub fn file_search_weight_for_rank(rank: u8) -> f32 {
    match rank {
        0 => 3.4,
        1 => 3.0,
        2 => 2.6,
        3 => 2.2,
        4 => 1.8,
        5 => 1.4,
        6 => 0.9,
        7 => 0.45,
        8 => 0.38,
        9 => 0.30,
        10 => 0.24,
        11 => 0.18,
        _ => 0.12,
    }
}

/// True when `query` starts with the file-search prefix (`f `), including the pending form
/// with no follow-up query yet.
pub fn has_file_prefix(query: &str) -> bool {
    query.trim_start().to_ascii_lowercase().starts_with("f ")
}

/// True when `query` starts a file search with both the `f ` prefix and a non-empty follow-up
/// query (`f report`). Bare `f` and the empty prefix (`f `) return `false` so typing the prefix
/// does not enumerate every indexed file until a query is typed.
pub fn has_explicit_file_prefix(query: &str) -> bool {
    let trimmed = query.trim_start();
    trimmed.to_ascii_lowercase().starts_with("f ") && !trimmed[2..].trim().is_empty()
}

/// Whether `query` uses the file-search prefix (`f `).
pub fn file_prefix_len(query: &str) -> Option<usize> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "f" {
        return Some(trimmed.len());
    }
    if lower.starts_with("f ") {
        return Some(2);
    }
    None
}

/// The portion of a file query after its prefix, with leading whitespace trimmed.
pub fn file_query_needle(query: &str) -> Option<&str> {
    let prefix = file_prefix_len(query)?;
    Some(query.trim_start()[prefix..].trim())
}
