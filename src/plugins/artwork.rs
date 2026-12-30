use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::UNIX_EPOCH;

use runecall_plugin_proto::manifest::PermissionsSpec;
use runecall_plugin_proto::ui::IconSource;
use sha2::{Digest, Sha256};

use super::permissions::{check_fs_read_path, check_network_url};

pub const MAX_ARTWORK_DOWNLOAD_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_ARTWORK_CACHE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_PLUGIN_ICON_SVG_BYTES: usize = 256 * 1024;
const CACHED_IMAGE_EXTENSIONS: &[&str] = &["jpg", "png", "webp", "gif", "bmp", "svg"];

pub(crate) fn sniff_image_extension(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Some("jpg");
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1A\n") {
        return Some("png");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("webp");
    }
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return Some("gif");
    }
    if bytes.starts_with(b"BM") {
        return Some("bmp");
    }
    let head = &bytes[..bytes.len().min(512)];
    let lower = String::from_utf8_lossy(head).to_ascii_lowercase();
    let trimmed = lower.trim_start_matches('\u{feff}').trim_start();
    if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg")) {
        return Some("svg");
    }
    None
}

fn decode_cached_artwork(
    path: &Path,
    max_width: u32,
    max_height: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    if let Some(decoded) = decode_svg_file(path, max_width.max(max_height)) {
        return Some(decoded);
    }
    crate::platform::load_image_thumbnail(path, max_width, max_height)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArtworkLifecycle {
    /// Plugin-view artwork is invalidated by launcher hides and preference changes.
    Plugin,
    /// Settings Marketplace artwork has an independent cache and survives those resets.
    Marketplace,
}

pub fn artwork_generation_is_stale(
    lifecycle: ArtworkLifecycle,
    generation: u64,
    latest_generation: u64,
) -> bool {
    lifecycle == ArtworkLifecycle::Plugin && generation < latest_generation
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginArtworkRequest {
    pub generation: u64,
    pub lifecycle: ArtworkLifecycle,
    pub plugin_id: String,
    pub key: String,
    pub source: IconSource,
    pub max_width: u32,
    pub max_height: u32,
    pub permissions: PermissionsSpec,
    pub cache_dir: PathBuf,
    pub plugin_dir: PathBuf,
    pub fs_vars: HashMap<String, PathBuf>,
    /// Manifest preferences, used to re-resolve directory-preference variables at
    /// execution time so a stale enqueue-time snapshot can never load artwork from a
    /// vault the user has since deselected.
    pub preferences: Vec<runecall_plugin_proto::manifest::PreferenceSpec>,
    /// Host plugin paths, used to re-read stored preferences and grants at execution.
    pub plugin_paths: crate::plugins::PluginPaths,
    pub priority: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginArtworkResult {
    pub generation: u64,
    pub lifecycle: ArtworkLifecycle,
    pub key: String,
    pub pixels: Option<(u32, u32, Vec<u8>)>,
}

pub const MARKETPLACE_ICON_SIZE: u32 = 64;
/// Marketplace requests use their lifecycle, not the plugin-view generation counter.
pub const MARKETPLACE_ARTWORK_GENERATION: u64 = 0;

pub(crate) fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = vec![0u8; bytes.len() * 2];
    for (i, &byte) in bytes.iter().enumerate() {
        out[i * 2] = HEX[(byte >> 4) as usize];
        out[i * 2 + 1] = HEX[(byte & 0x0f) as usize];
    }
    String::from_utf8(out).expect("hex bytes are ASCII")
}

/// Shared by the Marketplace view and request queue so they always use the same cache entry.
pub fn marketplace_icon_cache_key(plugin_id: &str, icon_url: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plugin_id.as_bytes());
    hasher.update([0]);
    hasher.update(artwork_size_bucket(MARKETPLACE_ICON_SIZE, MARKETPLACE_ICON_SIZE).as_bytes());
    hasher.update([0]);
    hasher.update(b"url:");
    hasher.update(icon_url.as_bytes());
    hex_encode(&hasher.finalize())
}

/// Validate a registry icon URL and return the exact host to use as its one-entry network
/// allowlist. The artwork loader repeats these checks at execution time.
pub fn marketplace_icon_network_host(icon_url: &str) -> Option<String> {
    let parsed = url::Url::parse(icon_url).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    parsed.host_str().map(str::to_ascii_lowercase)
}

fn feed_source_token(hasher: &mut Sha256, source: &IconSource) {
    match source {
        IconSource::Named(name) => {
            hasher.update(b"named:");
            hasher.update(name.as_bytes());
        }
        IconSource::File(path) => {
            hasher.update(b"file:");
            hasher.update(path.as_bytes());
        }
        IconSource::Url(url) => {
            hasher.update(b"url:");
            hasher.update(url.as_bytes());
        }
        IconSource::Emoji(emoji) => {
            hasher.update(b"emoji:");
            hasher.update(emoji.as_bytes());
        }
    }
}

pub fn artwork_size_bucket(max_width: u32, max_height: u32) -> &'static str {
    let max_dim = max_width.max(max_height);
    if max_dim <= 96 {
        "sm"
    } else if max_dim <= 360 {
        "md"
    } else {
        "lg"
    }
}

pub fn artwork_cache_key_for_bucket(plugin_id: &str, source: &IconSource, bucket: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(plugin_id.as_bytes());
    hasher.update([0]);
    hasher.update(bucket.as_bytes());
    hasher.update([0]);
    feed_source_token(&mut hasher, source);
    hex_encode(&hasher.finalize())
}

pub fn artwork_cache_key(
    plugin_id: &str,
    source: &IconSource,
    max_width: u32,
    max_height: u32,
) -> String {
    artwork_cache_key_for_bucket(
        plugin_id,
        source,
        artwork_size_bucket(max_width, max_height),
    )
}

pub fn url_cache_digest(url: &str) -> String {
    hex_encode(&Sha256::digest(url.as_bytes()))
}

fn curl_program() -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shell::system_binary(r"System32\curl.exe")
    }
    #[cfg(not(windows))]
    {
        PathBuf::from("curl")
    }
}

fn fetch_artwork_bytes(url: &str) -> Option<Vec<u8>> {
    let parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "https" || !parsed.username().is_empty() || parsed.password().is_some() {
        return None;
    }
    let mut command = Command::new(curl_program());
    command
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--globoff",
            "--proto",
            "=https",
            "--max-time",
            "10",
            "--max-filesize",
            &MAX_ARTWORK_DOWNLOAD_BYTES.to_string(),
            "--",
            parsed.as_str(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let mut bytes = Vec::new();
    let limit = MAX_ARTWORK_DOWNLOAD_BYTES as u64;
    if stdout
        .by_ref()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .is_err()
    {
        drop(stdout);
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    if bytes.len() > MAX_ARTWORK_DOWNLOAD_BYTES {
        drop(stdout);
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let status = child.wait().ok()?;
    if !status.success() {
        return None;
    }
    Some(bytes)
}

pub fn prune_artwork_cache(dir: &Path, max_bytes: u64) -> std::io::Result<()> {
    let mut files: Vec<(PathBuf, u64, std::time::SystemTime)> = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => return Err(err),
    };
    for entry in entries {
        let entry = entry?;
        let path = entry.path();
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
        files.push((path, metadata.len(), modified));
    }
    let mut total: u64 = files.iter().map(|(_, size, _)| *size).sum();
    if total <= max_bytes {
        return Ok(());
    }
    files.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    for (path, size, _) in files {
        if total <= max_bytes {
            break;
        }
        if fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(size);
        }
    }
    Ok(())
}

fn decode_svg_file(path: &Path, max_size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let is_svg = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
    if !is_svg {
        return None;
    }
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_PLUGIN_ICON_SVG_BYTES as u64 {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    let options = rune::SvgRasterOptions::new(max_size.clamp(16, 256));
    rune::svg_rgba_with_options(&bytes, &options).ok()
}

/// Detects monochrome light icons (such as `#ECEAE5` or `#FFFFFF` plugin SVGs) and
/// normalizes visible pixel RGB to pure white so callers can tint them cleanly with
/// `theme::ink()` on both light and dark themes.
pub fn normalize_monochrome_light_icon(rgba: &mut [u8]) -> bool {
    let mut visible = 0usize;
    for px in rgba.as_chunks::<4>().0 {
        if px[3] <= 16 {
            continue;
        }
        visible += 1;
        let min_c = px[0].min(px[1]).min(px[2]);
        let max_c = px[0].max(px[1]).max(px[2]);
        if min_c < 180 || max_c - min_c > 32 {
            return false;
        }
    }
    if visible == 0 {
        return false;
    }
    for px in rgba.as_chunks_mut::<4>().0 {
        if px[3] > 16 {
            px[0] = 255;
            px[1] = 255;
            px[2] = 255;
        }
    }
    true
}

/// Load a plugin manifest or command icon from inside `plugin_dir`, supporting SVG and raster
/// formats without permitting paths outside the plugin directory.
#[cfg(test)]
pub fn load_plugin_icon(
    plugin_dir: &Path,
    relative_icon: &str,
    max_size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let (width, height, rgba, _) = load_plugin_icon_themed(plugin_dir, relative_icon, max_size)?;
    Some((width, height, rgba))
}

/// Like [`load_plugin_icon`], also returning whether the icon was detected as monochrome light
/// and normalized to white alpha for runtime tinting.
pub fn load_plugin_icon_themed(
    plugin_dir: &Path,
    relative_icon: &str,
    max_size: u32,
) -> Option<(u32, u32, Vec<u8>, bool)> {
    let raw = Path::new(relative_icon);
    if raw.is_absolute()
        || relative_icon
            .split(['/', '\\'])
            .any(|segment| segment == "..")
    {
        return None;
    }
    let candidate = crate::plugins::join_relative_normalized(plugin_dir, relative_icon);
    let canonical = fs::canonicalize(&candidate).ok()?;
    let canonical_plugin_dir = fs::canonicalize(plugin_dir).ok()?;
    if !canonical.is_file() || !canonical.starts_with(&canonical_plugin_dir) {
        return None;
    }
    let size = max_size.max(1);
    let (width, height, mut rgba) = if let Some(decoded) = decode_svg_file(&canonical, size) {
        decoded
    } else {
        crate::platform::load_image_thumbnail(&canonical, size, size)?
    };
    let is_monochrome = normalize_monochrome_light_icon(&mut rgba);
    Some((width, height, rgba, is_monochrome))
}

pub fn load_artwork(request: &PluginArtworkRequest) -> Option<(u32, u32, Vec<u8>)> {
    let max_width = request.max_width.max(1);
    let max_height = request.max_height.max(1);
    match &request.source {
        IconSource::Named(_) | IconSource::Emoji(_) => None,
        IconSource::File(path) => {
            // Resolve built-in and directory-preference variables at execution time so
            // artwork never reads stale enqueue-time grants or blocks the UI thread.
            let mut fs_vars = if !request.plugin_dir.as_os_str().is_empty() {
                let mut defaults = crate::plugins::default_fs_vars(Some(&request.plugin_dir));
                defaults.extend(request.fs_vars.iter().map(|(k, v)| (k.clone(), v.clone())));
                defaults
            } else {
                request.fs_vars.clone()
            };
            let store = crate::plugins::store::PluginStore::new(request.plugin_paths.clone());
            crate::plugins::merge_preference_fs_vars(
                &mut fs_vars,
                &store,
                &request.plugin_id,
                &request.preferences,
            );
            let expanded_path = if path.contains('$') {
                crate::plugins::permissions::expand_vars(path, &fs_vars)
                    .unwrap_or_else(|| PathBuf::from(path))
            } else {
                PathBuf::from(path)
            };
            let candidate = if expanded_path.is_absolute() {
                crate::plugins::clean_display_path(&expanded_path)
            } else {
                crate::plugins::join_relative_normalized(
                    &request.plugin_dir,
                    &expanded_path.to_string_lossy(),
                )
            };
            let Ok(canonical) = fs::canonicalize(&candidate) else {
                return None;
            };
            if !canonical.is_file() {
                return None;
            }
            let canonical_plugin_dir = fs::canonicalize(&request.plugin_dir).ok();
            let inside_plugin_dir = canonical_plugin_dir
                .as_deref()
                .is_some_and(|plugin_dir| canonical.starts_with(plugin_dir));
            let allowed_by_fs_read =
                check_fs_read_path(&request.permissions, &expanded_path, &fs_vars).is_ok();
            if !inside_plugin_dir && !allowed_by_fs_read {
                return None;
            }
            if let Some(decoded) = decode_svg_file(&canonical, max_width.max(max_height)) {
                return Some(decoded);
            }
            crate::platform::load_image_thumbnail(&canonical, max_width, max_height)
        }
        IconSource::Url(url) => {
            check_network_url(&request.permissions, url).ok()?;
            let artwork_dir = request.cache_dir.join("artwork");
            let digest = url_cache_digest(url);
            let legacy = artwork_dir.join(format!("{digest}.bin"));
            if legacy.is_file() {
                let _ = fs::remove_file(&legacy);
            }
            for ext in CACHED_IMAGE_EXTENSIONS {
                let cache_path = artwork_dir.join(format!("{digest}.{ext}"));
                if cache_path.is_file() {
                    if let Some(decoded) = decode_cached_artwork(&cache_path, max_width, max_height)
                    {
                        return Some(decoded);
                    }
                    let _ = fs::remove_file(&cache_path);
                }
            }
            let bytes = fetch_artwork_bytes(url)?;
            let ext = sniff_image_extension(&bytes)?;
            let cache_path = artwork_dir.join(format!("{digest}.{ext}"));
            fs::create_dir_all(&artwork_dir).ok()?;
            crate::config::write_atomic_bytes(&cache_path, &bytes).ok()?;
            // Throttle full directory scans per directory during cold bursts so one
            // directory cannot starve another, while capping both write and byte overshoot.
            if should_prune_artwork_dir(&artwork_dir, bytes.len() as u64) {
                let _ = prune_artwork_cache(&artwork_dir, MAX_ARTWORK_CACHE_BYTES);
            }
            let decoded = decode_cached_artwork(&cache_path, max_width, max_height);
            if decoded.is_none() {
                let _ = fs::remove_file(&cache_path);
            }
            decoded
        }
    }
}

fn should_prune_artwork_dir(dir: &Path, written_bytes: u64) -> bool {
    const PRUNE_INTERVAL_WRITES: usize = 16;
    const PRUNE_INTERVAL_BYTES: u64 = 4 * 1024 * 1024;
    const MAX_TRACKED_DIRS: usize = 256;
    static STATE: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, (usize, u64)>>> =
        std::sync::OnceLock::new();
    let map = STATE.get_or_init(|| std::sync::Mutex::new(HashMap::new()));
    let Ok(mut guard) = map.lock() else {
        return true;
    };
    if let Some(entry) = guard.get_mut(dir) {
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(written_bytes);
        if entry.0 >= PRUNE_INTERVAL_WRITES || entry.1 >= PRUNE_INTERVAL_BYTES {
            *entry = (0, 0);
            return true;
        }
        false
    } else {
        if guard.len() >= MAX_TRACKED_DIRS {
            guard.clear();
        }
        guard.insert(dir.to_path_buf(), (0, 0));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_plugin_paths(dir: &Path) -> crate::plugins::PluginPaths {
        crate::plugins::PluginPaths {
            plugins_dir: dir.join("plugins"),
            cache_dir: dir.join("plugin-cache"),
            secrets_dir: dir.join("plugin-secrets"),
            index_dir: dir.join("plugin-index"),
            prefs_dir: dir.join("plugin-prefs"),
        }
    }

    fn permissions() -> PermissionsSpec {
        PermissionsSpec {
            network: vec!["api.example.com".into()],
            ..PermissionsSpec::default()
        }
    }

    #[test]
    fn marketplace_icon_cache_key_and_network_host_are_validated() {
        let url = "https://RAW.githubusercontent.com/nerhZ/Runecall-Steam/main/assets/steam.svg";
        assert_eq!(
            marketplace_icon_network_host(url).as_deref(),
            Some("raw.githubusercontent.com")
        );
        assert_eq!(
            marketplace_icon_cache_key("steam", url),
            artwork_cache_key(
                "steam",
                &IconSource::Url(url.to_owned()),
                MARKETPLACE_ICON_SIZE,
                MARKETPLACE_ICON_SIZE,
            )
        );
        assert_ne!(
            marketplace_icon_cache_key("steam", url),
            marketplace_icon_cache_key("steam", "https://example.com/other.svg")
        );
        for invalid in [
            "http://example.com/icon.png",
            "https://user@example.com/icon.png",
            "https://user:pass@example.com/icon.png",
            "https://",
            "not a url",
        ] {
            assert_eq!(
                marketplace_icon_network_host(invalid),
                None,
                "invalid registry icon URL {invalid:?}"
            );
        }
    }

    #[test]
    fn marketplace_artwork_ignores_plugin_view_generation() {
        assert!(artwork_generation_is_stale(ArtworkLifecycle::Plugin, 1, 2));
        assert!(!artwork_generation_is_stale(ArtworkLifecycle::Plugin, 2, 2));
        assert!(!artwork_generation_is_stale(
            ArtworkLifecycle::Marketplace,
            MARKETPLACE_ARTWORK_GENERATION,
            u64::MAX
        ));
    }

    #[test]
    fn url_permission_rejection_prevents_fetch_or_cache_write() {
        let dir = tempfile::tempdir().unwrap();
        let request = PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "evil".into(),
            source: IconSource::Url("https://evil.example.com/art.png".into()),
            max_width: 64,
            max_height: 64,
            permissions: permissions(),
            cache_dir: dir.path().to_path_buf(),
            plugin_dir: dir.path().join("plugin"),
            fs_vars: HashMap::new(),
            preferences: Vec::new(),
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        };
        assert!(load_artwork(&request).is_none());
        assert!(!dir.path().join("artwork").exists());
    }

    #[test]
    fn file_artwork_requires_plugin_dir_or_declared_fs_read_root() {
        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("plugin");
        let outside_dir = dir.path().join("outside");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();
        let png =
            crate::platform::png_util::encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        let inside = plugin_dir.join("icons").join("cover.png");
        fs::create_dir_all(inside.parent().unwrap()).unwrap();
        fs::write(&inside, &png).unwrap();
        let outside = outside_dir.join("secret.png");
        fs::write(&outside, &png).unwrap();

        let request = |source: IconSource, permissions: PermissionsSpec| PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "file".into(),
            source,
            max_width: 64,
            max_height: 64,
            permissions,
            cache_dir: dir.path().join("cache"),
            plugin_dir: plugin_dir.clone(),
            fs_vars: HashMap::from([("PLUGIN_DIR".to_owned(), plugin_dir.clone())]),
            preferences: Vec::new(),
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        };

        assert!(
            load_artwork(&request(
                IconSource::File(outside.display().to_string()),
                PermissionsSpec::default(),
            ))
            .is_none(),
            "outside file must be rejected without fs_read permission"
        );
        assert!(
            load_artwork(&request(
                IconSource::File(inside.display().to_string()),
                PermissionsSpec::default(),
            ))
            .is_some(),
            "file inside the plugin directory is allowed"
        );
        assert!(
            load_artwork(&request(
                IconSource::File("icons/cover.png".into()),
                PermissionsSpec::default(),
            ))
            .is_some(),
            "relative file path resolves inside the plugin directory"
        );
        assert!(
            load_artwork(&request(
                IconSource::File(outside.display().to_string()),
                PermissionsSpec {
                    fs_read: vec![outside_dir.display().to_string()],
                    ..PermissionsSpec::default()
                },
            ))
            .is_some(),
            "declared fs_read root allows files outside the plugin directory"
        );
    }

    #[test]
    fn cache_keys_are_deterministic_sha256_hex() {
        let source = IconSource::Url("https://api.example.com/art.png".into());
        let first = artwork_cache_key("art-plugin", &source, 64, 64);
        let second = artwork_cache_key("art-plugin", &source, 64, 64);
        assert_eq!(first, second);
        assert_eq!(first.len(), 64);
        assert!(first.chars().all(|ch| ch.is_ascii_hexdigit()));
        assert_ne!(
            first,
            artwork_cache_key(
                "art-plugin",
                &IconSource::Url("https://api.example.com/other.png".into()),
                64,
                64,
            )
        );
        assert_eq!(
            url_cache_digest("https://example.com/a"),
            url_cache_digest("https://example.com/a")
        );
        assert_ne!(
            url_cache_digest("https://example.com/a"),
            url_cache_digest("https://example.com/b")
        );
    }

    #[test]
    fn cache_keys_separate_size_buckets() {
        let source = IconSource::Url("https://api.example.com/art.png".into());
        assert_eq!(artwork_size_bucket(64, 64), "sm");
        assert_eq!(artwork_size_bucket(240, 360), "md");
        assert_eq!(artwork_size_bucket(480, 360), "lg");
        let sm = artwork_cache_key("art-plugin", &source, 64, 64);
        let md = artwork_cache_key("art-plugin", &source, 240, 360);
        let lg = artwork_cache_key("art-plugin", &source, 480, 360);
        assert_ne!(sm, md);
        assert_ne!(md, lg);
        assert_ne!(sm, lg);
    }

    #[test]
    fn file_artwork_expands_fs_vars_before_canonicalize() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        let plugin_dir = dir.path().join("plugin");
        fs::create_dir_all(&data_dir).unwrap();
        fs::create_dir_all(&plugin_dir).unwrap();
        let png =
            crate::platform::png_util::encode_png(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        fs::write(data_dir.join("cover.png"), &png).unwrap();
        let request = PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "var".into(),
            source: IconSource::File("$DATA_DIR/cover.png".into()),
            max_width: 64,
            max_height: 64,
            permissions: PermissionsSpec {
                fs_read: vec!["$DATA_DIR".into()],
                ..PermissionsSpec::default()
            },
            cache_dir: dir.path().join("cache"),
            plugin_dir,
            fs_vars: HashMap::from([("DATA_DIR".to_owned(), data_dir)]),
            preferences: Vec::new(),
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        };
        assert!(load_artwork(&request).is_some());
    }

    #[test]
    fn corrupt_cached_url_file_is_removed_when_undecodable() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://api.example.com/missing.png";
        let artwork_dir = dir.path().join("artwork");
        fs::create_dir_all(&artwork_dir).unwrap();
        let digest = url_cache_digest(url);
        let legacy_path = artwork_dir.join(format!("{digest}.bin"));
        let cache_path = artwork_dir.join(format!("{digest}.png"));
        fs::write(&legacy_path, b"legacy").unwrap();
        fs::write(&cache_path, b"<html>404 Not Found</html>").unwrap();
        let request = PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "corrupt".into(),
            source: IconSource::Url(url.into()),
            max_width: 64,
            max_height: 64,
            permissions: permissions(),
            cache_dir: dir.path().to_path_buf(),
            plugin_dir: dir.path().join("plugin"),
            fs_vars: HashMap::new(),
            preferences: Vec::new(),
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        };
        let _ = load_artwork(&request);
        assert!(
            !legacy_path.exists(),
            "legacy .bin cache file should be cleaned up"
        );
        assert!(
            !cache_path.exists()
                || crate::platform::load_image_thumbnail(&cache_path, 64, 64).is_some(),
            "corrupt cached artwork file should be removed"
        );
    }

    #[test]
    fn sniff_image_extension_detects_supported_formats_and_rejects_html() {
        assert_eq!(
            sniff_image_extension(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some("jpg")
        );
        assert_eq!(sniff_image_extension(b"\x89PNG\r\n\x1A\nrest"), Some("png"));
        assert_eq!(
            sniff_image_extension(b"RIFF\x00\x00\x00\x00WEBP"),
            Some("webp")
        );
        assert_eq!(sniff_image_extension(b"GIF89a..."), Some("gif"));
        assert_eq!(sniff_image_extension(b"BM...."), Some("bmp"));
        assert_eq!(
            sniff_image_extension(b"  <?xml version=\"1.0\"?><svg xmlns=\"...\"></svg>"),
            Some("svg")
        );
        assert_eq!(sniff_image_extension(b"<html>404 Not Found</html>"), None);
    }

    #[test]
    fn cached_url_artwork_decodes_from_sniffed_extension() {
        let dir = tempfile::tempdir().unwrap();
        let url = "https://api.example.com/album-cover";
        let artwork_dir = dir.path().join("artwork");
        fs::create_dir_all(&artwork_dir).unwrap();
        let png = crate::platform::png_util::encode_png(2, 2, &[255; 16]).unwrap();
        let cache_path = artwork_dir.join(format!("{}.png", url_cache_digest(url)));
        fs::write(&cache_path, &png).unwrap();
        let request = PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "cover".into(),
            source: IconSource::Url(url.into()),
            max_width: 64,
            max_height: 64,
            permissions: permissions(),
            cache_dir: dir.path().to_path_buf(),
            plugin_dir: dir.path().join("plugin"),
            fs_vars: HashMap::new(),
            preferences: Vec::new(),
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        };
        let decoded = load_artwork(&request).expect("cached png should decode");
        assert!(decoded.0 > 0 && decoded.1 > 0);
    }

    #[test]
    fn artwork_disk_cache_prunes_oldest_files_to_cap() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..3 {
            fs::write(
                dir.path().join(format!("{index}.bin")),
                vec![index as u8; 400],
            )
            .unwrap();
        }
        prune_artwork_cache(dir.path(), 900).unwrap();
        let total: u64 = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.metadata().ok())
            .map(|metadata| metadata.len())
            .sum();
        assert!(total <= 900, "total {total}");
        assert!(total >= 400, "kept at least one cached file");
        assert!(prune_artwork_cache(&dir.path().join("missing"), 100).is_ok());
    }

    #[test]
    fn load_plugin_icon_decodes_svg_and_png_and_rejects_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("plugin");
        let outside_dir = dir.path().join("outside");
        fs::create_dir_all(plugin_dir.join("assets")).unwrap();
        fs::create_dir_all(&outside_dir).unwrap();

        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="#fff"/></svg>"##;
        fs::write(plugin_dir.join("assets").join("logo.svg"), svg).unwrap();
        let png = crate::platform::png_util::encode_png(
            2,
            2,
            &[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
            ],
        )
        .unwrap();
        fs::write(plugin_dir.join("assets").join("cmd.png"), &png).unwrap();
        let outside_svg = outside_dir.join("escape.svg");
        fs::write(&outside_svg, svg).unwrap();

        let decoded_svg = load_plugin_icon(&plugin_dir, "assets/logo.svg", 64).expect("svg icon");
        assert!(decoded_svg.0 > 0 && decoded_svg.1 > 0);
        let decoded_png = load_plugin_icon(&plugin_dir, "assets/cmd.png", 64).expect("png icon");
        assert!(decoded_png.0 > 0 && decoded_png.1 > 0);

        assert!(load_plugin_icon(&plugin_dir, "../outside/escape.svg", 64).is_none());
        assert!(load_plugin_icon(&plugin_dir, &outside_svg.display().to_string(), 64).is_none());
        assert!(load_plugin_icon(&plugin_dir, "assets/missing.svg", 64).is_none());
    }

    #[test]
    fn normalize_monochrome_light_icon_detects_light_logos_and_preserves_color() {
        let mut mono = vec![0, 0, 0, 0, 236, 234, 229, 255, 250, 248, 245, 200];
        assert!(normalize_monochrome_light_icon(&mut mono));
        assert_eq!(&mono[4..8], &[255, 255, 255, 255]);
        assert_eq!(&mono[8..12], &[255, 255, 255, 200]);

        let mut colored = vec![29, 185, 84, 255, 236, 234, 229, 255];
        assert!(!normalize_monochrome_light_icon(&mut colored));
        assert_eq!(&colored[0..4], &[29, 185, 84, 255]);

        let mut empty = vec![0, 0, 0, 0];
        assert!(!normalize_monochrome_light_icon(&mut empty));
    }

    fn vault_path_preference() -> runecall_plugin_proto::manifest::PreferenceSpec {
        runecall_plugin_proto::manifest::PreferenceSpec {
            key: "vault_path".into(),
            title: "Vault".into(),
            description: None,
            kind: runecall_plugin_proto::manifest::PreferenceKind::Directory,
            required: false,
            secret: false,
            default: None,
            options: Vec::new(),
        }
    }

    /// Record an explicit user-selection grant bound to the current preference schema.
    fn grant_vault(store: &crate::plugins::store::PluginStore, value: &str) {
        store
            .dir_grant_set(
                "art-plugin",
                "vault_path",
                value,
                &crate::plugins::directory_preference_schema_hash(&vault_path_preference()),
            )
            .unwrap();
    }

    fn pref_root_request(dir: &tempfile::TempDir, plugin_dir: &Path) -> PluginArtworkRequest {
        PluginArtworkRequest {
            generation: 1,
            lifecycle: ArtworkLifecycle::Plugin,
            plugin_id: "art-plugin".into(),
            key: "pref".into(),
            source: IconSource::File("$PREF_VAULT_PATH/cover.png".into()),
            max_width: 64,
            max_height: 64,
            permissions: PermissionsSpec {
                fs_read: vec!["$PREF_VAULT_PATH".into()],
                ..PermissionsSpec::default()
            },
            cache_dir: dir.path().join("cache"),
            plugin_dir: plugin_dir.to_path_buf(),
            // Deliberately stale snapshot: execution must re-resolve from the store.
            fs_vars: HashMap::new(),
            preferences: vec![vault_path_preference()],
            plugin_paths: test_plugin_paths(dir.path()),
            priority: false,
        }
    }

    #[test]
    fn pref_root_artwork_reresolves_at_execution_after_vault_change() {
        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("plugin");
        let vault_a = dir.path().join("vault-a");
        let vault_b = dir.path().join("vault-b");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::create_dir_all(&vault_a).unwrap();
        fs::create_dir_all(&vault_b).unwrap();
        let red =
            crate::platform::png_util::encode_png(2, 1, &[255, 0, 0, 255, 255, 0, 0, 255]).unwrap();
        let green =
            crate::platform::png_util::encode_png(2, 1, &[0, 255, 0, 255, 0, 255, 0, 255]).unwrap();
        fs::write(vault_a.join("cover.png"), &red).unwrap();
        fs::write(vault_b.join("cover.png"), &green).unwrap();

        let store = crate::plugins::store::PluginStore::new(test_plugin_paths(dir.path()));
        let a_text = vault_a.display().to_string();
        let b_text = vault_b.display().to_string();
        store
            .prefs_set(
                "art-plugin",
                "vault_path",
                serde_json::json!(a_text.clone()),
            )
            .unwrap();
        grant_vault(&store, &a_text);

        let mut request = pref_root_request(&dir, &plugin_dir);
        let first = load_artwork(&request).expect("vault A artwork should load");
        // Reloading with the same selection is deterministic.
        assert_eq!(load_artwork(&request), Some(first.clone()));

        // The user selects vault B; the request still carries the stale A snapshot.
        store
            .prefs_set(
                "art-plugin",
                "vault_path",
                serde_json::json!(b_text.clone()),
            )
            .unwrap();
        grant_vault(&store, &b_text);
        request.fs_vars.insert(
            "PREF_VAULT_PATH".to_owned(),
            fs::canonicalize(&vault_a).unwrap(),
        );
        let second = load_artwork(&request).expect("vault B artwork should load");
        assert_ne!(
            second, first,
            "execution-time re-resolution must use vault B, not the stale snapshot"
        );

        // Revoking the grant fails closed at execution time even with a stored value.
        store.dir_grant_delete("art-plugin", "vault_path").unwrap();
        assert!(
            load_artwork(&request).is_none(),
            "revoked grant must block artwork loads"
        );
    }

    #[test]
    fn pref_root_artwork_failure_recovers_after_vault_change() {
        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("plugin");
        let vault_a = dir.path().join("vault-a");
        let vault_b = dir.path().join("vault-b");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::create_dir_all(&vault_a).unwrap();
        fs::create_dir_all(&vault_b).unwrap();
        // Vault A has no cover.png (load fails); vault B does.
        let png = crate::platform::png_util::encode_png(1, 1, &[9, 9, 9, 255]).unwrap();
        fs::write(vault_b.join("cover.png"), &png).unwrap();

        let store = crate::plugins::store::PluginStore::new(test_plugin_paths(dir.path()));
        let a_text = vault_a.display().to_string();
        let b_text = vault_b.display().to_string();
        store
            .prefs_set(
                "art-plugin",
                "vault_path",
                serde_json::json!(a_text.clone()),
            )
            .unwrap();
        grant_vault(&store, &a_text);

        let request = pref_root_request(&dir, &plugin_dir);
        assert!(
            load_artwork(&request).is_none(),
            "missing file in vault A must fail"
        );

        // Switching the selection to vault B recovers without any cache invalidation
        // at this layer: execution re-resolves from the store every time.
        store
            .prefs_set(
                "art-plugin",
                "vault_path",
                serde_json::json!(b_text.clone()),
            )
            .unwrap();
        grant_vault(&store, &b_text);
        assert!(
            load_artwork(&request).is_some(),
            "vault B artwork must load after the preference change"
        );
    }

    #[test]
    fn prune_throttle_is_per_directory_and_byte_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let dir_a = dir.path().join("plugin-a");
        let dir_b = dir.path().join("plugin-b");

        assert!(should_prune_artwork_dir(&dir_a, 1024));
        assert!(should_prune_artwork_dir(&dir_b, 1024));

        // Interleaving writes to B must never starve A's 16-write prune window.
        let mut pruned_a = false;
        for _ in 0..15 {
            let _ = should_prune_artwork_dir(&dir_b, 1024);
            assert!(!should_prune_artwork_dir(&dir_a, 1024));
        }
        if should_prune_artwork_dir(&dir_a, 1024) {
            pruned_a = true;
        }
        assert!(pruned_a, "dir_a must prune on its 16th write after initial");

        // Reaching the byte threshold triggers an early prune even below 16 writes.
        assert!(should_prune_artwork_dir(&dir_a, 4 * 1024 * 1024));
    }
}
