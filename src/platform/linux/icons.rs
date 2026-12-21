//! Linux XDG icon resolution, PNG caching, and image thumbnail extraction.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub use crate::platform::png_util::{cache_path, decode_png, decode_png_scaled, encode_png};

const ICON_CACHE_VERSION: &str = "linux-icon-v1";
const PREFERRED_SIZES: &[&str] = &[
    "64x64", "48x48", "128x128", "96x96", "256x256", "32x32", "scalable",
];

/// No-op on Linux (mirrors Windows COM guard).
pub fn init_com_guard() {}

fn xdg_icon_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        roots.push(PathBuf::from(xdg).join("icons"));
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        let h = PathBuf::from(home);
        roots.push(h.join(".local/share/icons"));
        roots.push(h.join(".icons"));
        roots.push(h.join(".local/share/flatpak/exports/share/icons"));
    }
    roots.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    if let Some(dirs) = std::env::var_os("XDG_DATA_DIRS").filter(|v| !v.is_empty()) {
        for dir in std::env::split_paths(&dirs) {
            let icons = dir.join("icons");
            if !roots.contains(&icons) {
                roots.push(icons);
            }
        }
    }
    for sys in ["/usr/share/icons", "/usr/local/share/icons"] {
        let p = PathBuf::from(sys);
        if !roots.contains(&p) {
            roots.push(p);
        }
    }
    roots
}

const IMAGE_EXTS: &[&str] = &["png", "svg", "xpm", "ico", "jpg", "jpeg", "webp"];

/// Resolve an icon lookup name for a running Linux window.
/// Never returns raw ELF binary paths such as `/usr/bin/kitty`.
pub fn window_icon_source(window: &crate::model::WindowEntry) -> Option<String> {
    if let Some(key) = window.icon_key.as_deref() {
        let trimmed = key.trim();
        if !trimmed.is_empty() {
            if let Some(icon) = find_desktop_icon_for_class(trimmed) {
                return Some(icon);
            }
            return Some(trimmed.to_owned());
        }
    }
    super::windows::process_image_path(window.pid)
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .filter(|s| !s.is_empty())
}

fn find_desktop_icon_for_class(wm_class: &str) -> Option<String> {
    let target = wm_class.to_ascii_lowercase();
    for root in crate::catalog::desktop_app_roots() {
        let Ok(entries) = fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let stem_match = path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(&target));
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let mut in_entry = false;
            let mut icon: Option<String> = None;
            let mut class_match = stem_match;
            for line in content.lines() {
                let t = line.trim();
                if t.starts_with('[') && t.ends_with(']') {
                    in_entry = t == "[Desktop Entry]";
                    continue;
                }
                if !in_entry {
                    continue;
                }
                if let Some((k, v)) = t.split_once('=') {
                    match k.trim() {
                        "Icon" if !v.trim().is_empty() => icon = Some(v.trim().to_owned()),
                        "StartupWMClass" if v.trim().eq_ignore_ascii_case(&target) => {
                            class_match = true;
                        }
                        _ => {}
                    }
                }
            }
            if class_match && icon.is_some() {
                return icon;
            }
        }
    }
    None
}

fn is_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| IMAGE_EXTS.contains(&ext.to_ascii_lowercase().as_str()))
}

fn find_icon_file(source: &str) -> Option<PathBuf> {
    let trimmed = source.trim();
    if trimmed.is_empty() {
        return None;
    }
    let direct = Path::new(trimmed);
    if direct.is_absolute() && direct.is_file() && is_image_path(direct) {
        return Some(direct.to_path_buf());
    }

    let roots = xdg_icon_roots();
    let themes = ["hicolor", "Adwaita", "breeze", "Papirus", "Papirus-Dark"];
    let categories = [
        "apps",
        "places",
        "mimetypes",
        "devices",
        "actions",
        "categories",
    ];
    let mut svg_fallback: Option<PathBuf> = None;

    for root in &roots {
        // Direct match under root (e.g. Steam icons saved directly in ~/.local/share/icons/).
        for ext in ["png", "svg", "xpm"] {
            let candidate = root.join(format!("{trimmed}.{ext}"));
            if candidate.is_file() {
                if ext == "png" {
                    return Some(candidate);
                }
                if ext == "svg" && svg_fallback.is_none() {
                    svg_fallback = Some(candidate);
                }
            }
        }
        for theme in themes {
            let theme_dir = root.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for size in PREFERRED_SIZES {
                for cat in categories {
                    let base = theme_dir.join(size).join(cat);
                    if !base.is_dir() {
                        continue;
                    }
                    let png = base.join(format!("{trimmed}.png"));
                    if png.is_file() {
                        return Some(png);
                    }
                    let svg = base.join(format!("{trimmed}.svg"));
                    if svg.is_file() && svg_fallback.is_none() {
                        svg_fallback = Some(svg);
                    }
                }
            }
        }
    }

    for pixmaps in ["/usr/share/pixmaps", "/usr/local/share/pixmaps"] {
        let png = Path::new(pixmaps).join(format!("{trimmed}.png"));
        if png.is_file() {
            return Some(png);
        }
        let svg = Path::new(pixmaps).join(format!("{trimmed}.svg"));
        if svg.is_file() && svg_fallback.is_none() {
            svg_fallback = Some(svg);
        }
    }

    svg_fallback
}

fn rasterize_svg(path: &Path, size: u32) -> Result<Vec<u8>, String> {
    if super::command_exists("rsvg-convert") {
        let out = Command::new("rsvg-convert")
            .args(["-w", &size.to_string(), "-h", &size.to_string()])
            .arg(path)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| format!("rsvg-convert failed: {err}"))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
    }
    if super::command_exists("magick") {
        let out = Command::new("magick")
            .args(["-background", "none"])
            .arg(path)
            .args(["-resize", &format!("{size}x{size}"), "png:-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| format!("magick failed: {err}"))?;
        if out.status.success() {
            return Ok(out.stdout);
        }
    }
    Err("SVG icon rasterisation requires `rsvg-convert` or `magick`".to_owned())
}

pub fn extract_icon(source: &str, _shell_parse: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let path = find_icon_file(source).ok_or_else(|| format!("Icon not found: {source}"))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    let png_bytes = if ext == "svg" {
        rasterize_svg(&path, 64)?
    } else if ext == "png" {
        fs::read(&path).map_err(|err| format!("Could not read icon {}: {err}", path.display()))?
    } else if super::command_exists("magick") {
        let out = Command::new("magick")
            .arg(&path)
            .args(["-resize", "64x64>", "png:-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| format!("magick failed: {err}"))?;
        if !out.status.success() {
            return Err(format!("Could not convert icon {}", path.display()));
        }
        out.stdout
    } else {
        return Err(format!("Unsupported icon format: {}", path.display()));
    };
    decode_png_scaled(&png_bytes, 64, 64)
}

/// Load an icon from the disk cache or extract it once and persist it. Returns decoded RGBA
/// pixels directly so callers do not decode the cached PNG a second time.
pub fn cached_icon_rgba(
    cache_dir: &Path,
    source: &str,
    shell_parse: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    let key = format!("{ICON_CACHE_VERSION}:{}", source.trim());
    let path = cache_path(cache_dir, &key);
    if let Ok(bytes) = fs::read(&path)
        && let Ok(icon) = decode_png(&bytes)
    {
        return Ok(icon);
    }
    let (w, h, rgba) = extract_icon(source, shell_parse)?;
    let png = encode_png(w, h, &rgba)?;
    let _ = crate::config::write_atomic_bytes(&path, &png);
    Ok((w, h, rgba))
}

pub fn extract_thumbnail(
    path: &Path,
    width: u32,
    height: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "png" {
        let bytes =
            fs::read(path).map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        return decode_png_scaled(&bytes, width, height);
    }
    if super::command_exists("magick") {
        let geom = format!("{width}x{height}>");
        let out = Command::new("magick")
            .arg(path)
            .args(["-thumbnail", &geom, "png:-"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|err| format!("magick thumbnail failed: {err}"))?;
        if out.status.success() {
            return decode_png_scaled(&out.stdout, width, height);
        }
    }
    Err("No thumbnail extractor available for this image format".to_owned())
}
