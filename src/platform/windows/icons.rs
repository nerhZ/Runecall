//! Windows shell icon extraction and PNG cache helpers.
//!
//! Icons are resolved from `.lnk` targets with `IShellItemImageFactory::GetImage` (which returns
//! a premultiplied-alpha bitmap), falling back to `SHGetFileInfoW` + GDI with mask-aware alpha.
//! Results are stored as PNGs under `%LOCALAPPDATA%\runekey\icon-cache\`.

#![allow(unsafe_code)]
#![allow(clippy::chunks_exact_to_as_chunks)]

use std::ffi::{OsStr, c_void};
use std::fs;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW,
};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHCreateItemFromIDList, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName, SIIGBF, SIIGBF_ICONONLY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
use windows_sys::core::GUID;

use super::shortcut::resolve_shortcut_target;

const IID_ISHELL_ITEM_IMAGE_FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
const ICON_CACHE_VERSION: &str = "icon-v2";

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Initialize COM once for the calling icon-worker thread. Safe to call repeatedly.
pub fn init_com() {
    // SAFETY: standard COM apartment initialization for a dedicated worker thread.
    unsafe {
        let _ = CoInitializeEx(
            std::ptr::null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
    }
}

// ---- IShellItemImageFactory (minimal vtable) ------------------------------------------------

#[repr(C)]
struct IUnknownVtbl {
    query_interface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> i32,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[repr(C)]
struct IImageFactoryVtbl {
    base: IUnknownVtbl,
    get_image: unsafe extern "system" fn(*mut c_void, IconSize, SIIGBF, *mut *mut c_void) -> i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct IconSize {
    cx: i32,
    cy: i32,
}

struct ComRef(*mut c_void);

impl Drop for ComRef {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: pointer is an owned COM interface returned by a successful creation/QI.
            unsafe {
                let vtbl = *(self.0 as *const *const IUnknownVtbl);
                ((*vtbl).release)(self.0);
            }
        }
    }
}

fn create_image_factory(source: &str, shell_parse: bool) -> Result<ComRef, String> {
    // SAFETY: all pointers are valid for the calls; the returned interface is owned by ComRef.
    unsafe {
        let wide_source = wide(OsStr::new(source));
        let mut factory: *mut c_void = std::ptr::null_mut();
        let hr = if shell_parse {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let hr = SHParseDisplayName(
                wide_source.as_ptr(),
                std::ptr::null_mut(),
                &mut pidl,
                0,
                std::ptr::null_mut(),
            );
            if hr < 0 || pidl.is_null() {
                return Err(format!("shell could not parse `{source}` (0x{hr:08x})"));
            }
            let hr = SHCreateItemFromIDList(pidl, &IID_ISHELL_ITEM_IMAGE_FACTORY, &mut factory);
            CoTaskMemFree(pidl as *const c_void);
            hr
        } else {
            SHCreateItemFromParsingName(
                wide_source.as_ptr(),
                std::ptr::null_mut(),
                &IID_ISHELL_ITEM_IMAGE_FACTORY,
                &mut factory,
            )
        };
        if hr < 0 || factory.is_null() {
            return Err(format!("no shell image item for `{source}` (0x{hr:08x})"));
        }
        Ok(ComRef(factory))
    }
}

/// Extract an icon through the shell's `IShellItemImageFactory` (premultiplied ARGB).
fn extract_via_image_factory(
    source: &str,
    shell_parse: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    let factory = create_image_factory(source, shell_parse)?;
    // SAFETY: `factory` is a live interface; GetImage returns an owned HBITMAP or an error.
    unsafe {
        let vtbl = *(factory.0 as *const *const IImageFactoryVtbl);
        // The shell can answer E_PENDING while its icon cache warms up; retry briefly.
        const E_PENDING_HRESULT: i32 = 0x8000_000A_u32 as i32;
        let mut hbitmap: *mut c_void = std::ptr::null_mut();
        let mut hr = E_PENDING_HRESULT;
        for attempt in 0..4 {
            hr = ((*vtbl).get_image)(
                factory.0,
                IconSize { cx: 64, cy: 64 },
                SIIGBF_ICONONLY,
                &mut hbitmap,
            );
            if hr != E_PENDING_HRESULT {
                break;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        if hr < 0 || hbitmap.is_null() {
            return Err(format!("shell returned no icon image (0x{hr:08x})"));
        }
        let result = hbitmap_to_rgba(hbitmap, true);
        DeleteObject(hbitmap);
        result
    }
}

/// Convert an owned 32-bit HBITMAP to RGBA. Shell image-factory bitmaps are premultiplied;
/// GDI icon color bitmaps are straight-alpha/PARGB hybrids, handled by the caller flags.
fn hbitmap_to_rgba(
    hbitmap: *mut c_void,
    premultiplied: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: hbitmap is a valid bitmap handle for the duration of the conversion.
    unsafe {
        let mut bitmap: BITMAP = std::mem::zeroed();
        if GetObjectW(
            hbitmap,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bitmap as *mut BITMAP as *mut c_void,
        ) == 0
        {
            return Err("GetObjectW failed for icon bitmap".to_owned());
        }
        let width = bitmap.bmWidth;
        let height = bitmap.bmHeight.abs();
        if width <= 0 || height <= 0 || width > 1024 || height > 1024 {
            return Err("icon has an unsupported size".to_owned());
        }
        let mut buffer = vec![0u8; (width * height * 4) as usize];
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return Err("CreateCompatibleDC failed".to_owned());
        }
        let rows = GetDIBits(
            dc,
            hbitmap,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        if rows == 0 {
            return Err("GetDIBits failed for icon".to_owned());
        }
        // BGRA -> RGBA, optionally un-premultiplying shell image-factory pixels.
        let mut any_alpha = false;
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            let alpha = pixel[3];
            if alpha != 0 {
                any_alpha = true;
            }
            if premultiplied && alpha != 0 && alpha != 255 {
                for channel in &mut pixel[..3] {
                    *channel = ((u16::from(*channel) * 255 + u16::from(alpha) / 2)
                        / u16::from(alpha))
                    .min(255) as u8;
                }
            } else if alpha == 0 {
                pixel[..3].fill(0);
            }
        }
        if !any_alpha {
            return Err("icon bitmap had no alpha data".to_owned());
        }
        Ok((width as u32, height as u32, buffer))
    }
}

// ---- GDI fallback (no link overlay) ---------------------------------------------------------

struct ShellIcon(*mut c_void);

impl Drop for ShellIcon {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle came from SHGetFileInfoW with SHGFI_ICON.
            unsafe {
                DestroyIcon(self.0);
            }
        }
    }
}

fn extract_via_shell_info(source: &str, shell_parse: bool) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: every pointer passed to Win32 is a live local or an owned shell handle; all GDI
    // objects and shell allocations are released before returning.
    unsafe {
        let wide_source = wide(OsStr::new(source));
        let mut info: SHFILEINFOW = std::mem::zeroed();
        // Deliberately no SHGFI_LINKOVERLAY: shortcut arrows are never wanted in the launcher.
        let ok = if shell_parse {
            let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
            let hr = SHParseDisplayName(
                wide_source.as_ptr(),
                std::ptr::null_mut(),
                &mut pidl,
                0,
                std::ptr::null_mut(),
            );
            if hr < 0 || pidl.is_null() {
                return Err(format!("shell could not parse `{source}` (0x{hr:08x})"));
            }
            let result = SHGetFileInfoW(
                pidl as *const u16,
                0,
                &mut info,
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_PIDL | SHGFI_ICON | SHGFI_LARGEICON,
            );
            CoTaskMemFree(pidl as *const c_void);
            result
        } else {
            SHGetFileInfoW(
                wide_source.as_ptr(),
                0,
                &mut info,
                std::mem::size_of::<SHFILEINFOW>() as u32,
                SHGFI_ICON | SHGFI_LARGEICON,
            )
        };
        if ok == 0 || info.hIcon.is_null() {
            return Err(format!("shell returned no icon for `{source}`"));
        }
        let icon = ShellIcon(info.hIcon);
        icon_from_hicon(icon.0)
    }
}

fn mask_to_rgba(hbm_mask: *mut c_void, width: i32, height: i32) -> Option<Vec<u8>> {
    if hbm_mask.is_null() {
        return None;
    }
    let mut buffer = vec![0u8; (width * height * 4) as usize];
    // SAFETY: BITMAPINFO is a plain C struct; zeroing is a valid all-zero bit pattern.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width,
        biHeight: -height,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        biSizeImage: 0,
        biXPelsPerMeter: 0,
        biYPelsPerMeter: 0,
        biClrUsed: 0,
        biClrImportant: 0,
    };
    // SAFETY: compatible DC and buffer are valid for GetDIBits.
    unsafe {
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return None;
        }
        let rows = GetDIBits(
            dc,
            hbm_mask,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        if rows == 0 {
            return None;
        }
    }
    Some(buffer)
}

fn icon_from_hicon(hicon: *mut c_void) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: `hicon` is a valid icon handle for the duration of the conversion.
    unsafe {
        let mut icon_info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut icon_info) == 0 {
            return Err("GetIconInfo failed".to_owned());
        }
        let color = icon_info.hbmColor;
        let mask = icon_info.hbmMask;
        struct BitmapPair(*mut c_void, *mut c_void);
        impl Drop for BitmapPair {
            fn drop(&mut self) {
                // SAFETY: both handles are owned bitmaps released exactly once.
                unsafe {
                    if !self.0.is_null() {
                        DeleteObject(self.0);
                    }
                    if !self.1.is_null() {
                        DeleteObject(self.1);
                    }
                }
            }
        }
        let _guard = BitmapPair(color, mask);
        if color.is_null() {
            return Err("icon has no color bitmap".to_owned());
        }
        let (width, height, mut rgba) = hbitmap_to_rgba(color, false).or_else(|_| {
            // Some legacy icons have an all-zero alpha channel in the color bitmap; recover
            // their color data with the mask supplying shape.
            hbitmap_to_rgba_unchecked(color)
        })?;
        let mask_bits = mask_to_rgba(mask, width as i32, height as i32);
        let has_varying_alpha = rgba
            .chunks_exact(4)
            .any(|pixel| pixel[3] != 0 && pixel[3] != 255);
        if !has_varying_alpha {
            // Alpha is missing or fully opaque; the AND mask (1 = transparent) defines shape.
            for pixel in rgba.chunks_exact_mut(4) {
                if pixel[3] == 0 {
                    pixel[..3].fill(0);
                } else {
                    pixel[3] = 255;
                }
            }
        }
        if let Some(mask_rgb) = mask_bits {
            for (i, pixel) in rgba.chunks_exact_mut(4).enumerate() {
                let transparent =
                    mask_rgb[i * 4] != 0 || mask_rgb[i * 4 + 1] != 0 || mask_rgb[i * 4 + 2] != 0;
                if transparent {
                    pixel.copy_from_slice(&[0, 0, 0, 0]);
                }
            }
        }
        Ok((width, height, rgba))
    }
}

/// Read 32-bit color data ignoring alpha (used to recover legacy mask-only icons).
fn hbitmap_to_rgba_unchecked(hbitmap: *mut c_void) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: hbitmap is an owned bitmap handle; all buffers are sized from BITMAP.
    unsafe {
        let mut bitmap: BITMAP = std::mem::zeroed();
        if GetObjectW(
            hbitmap,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bitmap as *mut BITMAP as *mut c_void,
        ) == 0
        {
            return Err("GetObjectW failed".to_owned());
        }
        let width = bitmap.bmWidth;
        let height = bitmap.bmHeight.abs();
        if width <= 0 || height <= 0 || width > 1024 || height > 1024 {
            return Err("unsupported icon size".to_owned());
        }
        let mut buffer = vec![0u8; (width * height * 4) as usize];
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        if dc.is_null() {
            return Err("CreateCompatibleDC failed".to_owned());
        }
        let rows = GetDIBits(
            dc,
            hbitmap,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        if rows == 0 {
            return Err("GetDIBits failed".to_owned());
        }
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            pixel[3] = if pixel[..3] == [0, 0, 0] { 0 } else { 255 };
        }
        Ok((width as u32, height as u32, buffer))
    }
}

// ---- Public extraction / cache --------------------------------------------------------------

/// Resolve `.lnk` paths to their target before choosing an icon source.
fn effective_icon_source(source: &str, shell_parse: bool) -> (String, bool) {
    if shell_parse {
        return (source.to_owned(), true);
    }
    let path = Path::new(source);
    if let Some(target) = resolve_shortcut_target(path) {
        return (target.to_string_lossy().into_owned(), false);
    }
    (source.to_owned(), false)
}

/// Extract a 32-bit RGBA icon from a filesystem path or `shell:AppsFolder\<AUMID>` parsing name.
pub fn extract_icon(source: &str, shell_parse: bool) -> Result<(u32, u32, Vec<u8>), String> {
    init_com();
    // Prefer the shell's alpha-aware image factory; fall back to the GDI path without overlays.
    match extract_via_image_factory(source, shell_parse) {
        Ok(icon) => Ok(icon),
        Err(factory_err) => extract_via_shell_info(source, shell_parse)
            .map_err(|fallback_err| format!("{factory_err}; fallback: {fallback_err}")),
    }
}

/// Encode RGBA pixels as PNG.
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder
            .write_header()
            .map_err(|err| format!("PNG header: {err}"))?;
        writer
            .write_image_data(rgba)
            .map_err(|err| format!("PNG data: {err}"))?;
    }
    Ok(out)
}

/// Decode an RGBA or RGB PNG into RGBA8 pixels.
pub fn decode_png(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let decoder = png::Decoder::new(Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|err| format!("PNG decode: {err}"))?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|err| format!("PNG frame: {err}"))?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in data.chunks_exact(3) {
                out.extend_from_slice(&[px[0], px[1], px[2], 255]);
            }
            out
        }
        png::ColorType::Grayscale => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for &g in data {
                out.extend_from_slice(&[g, g, g, 255]);
            }
            out
        }
        png::ColorType::GrayscaleAlpha => {
            let mut out = Vec::with_capacity((info.width * info.height * 4) as usize);
            for px in data.chunks_exact(2) {
                out.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            out
        }
        other => return Err(format!("unsupported PNG color type {other:?}")),
    };
    Ok((info.width, info.height, rgba))
}

/// Stable cache file name for an icon source (versioned so old flattened-alpha cache entries
/// are ignored).
pub fn cache_path(cache_dir: &Path, source: &str) -> PathBuf {
    let hash = crate::theme::stable_hash(source);
    cache_dir.join(format!("icon-{hash:016x}.png"))
}

/// Load an icon from the disk cache or extract it once and persist it. Returns PNG bytes.
pub fn cached_icon_png(
    cache_dir: &Path,
    source: &str,
    shell_parse: bool,
) -> Result<Vec<u8>, String> {
    let (effective, effective_shell_parse) = effective_icon_source(source, shell_parse);
    let cache_key = format!(
        "{ICON_CACHE_VERSION}:{}:{}",
        if effective_shell_parse {
            "shell"
        } else {
            "file"
        },
        if effective_shell_parse {
            effective.clone()
        } else {
            effective.to_ascii_lowercase()
        }
    );
    let path = cache_path(cache_dir, &cache_key);
    if let Ok(bytes) = fs::read(&path)
        && decode_png(&bytes).is_ok()
    {
        return Ok(bytes);
    }
    let (width, height, rgba) = extract_icon(&effective, effective_shell_parse)?;
    let png = encode_png(width, height, &rgba)?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if fs::write(&tmp, &png).is_ok() && fs::rename(&tmp, &path).is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_roundtrip_preserves_rgba() {
        let pixels = vec![
            255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 255, 255, 255, 0,
        ];
        let png = encode_png(2, 2, &pixels).unwrap();
        let (w, h, decoded) = decode_png(&png).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(decoded, pixels);
    }

    #[test]
    fn extraction_rejects_missing_sources_without_panicking() {
        init_com();
        assert!(extract_icon(r"C:\definitely\missing\runekey-icon-test.exe", false).is_err());
        assert!(extract_icon("shell:AppsFolder\\Definitely.Missing.App_123!App", true).is_err());
    }

    #[test]
    fn explorer_icon_extracts_to_rgba_png() {
        init_com();
        // explorer.exe always exists on Windows; this exercises the shell image factory path.
        let png = cached_icon_png(
            &std::env::temp_dir().join("runekey-icon-test-v2"),
            r"C:\Windows\explorer.exe",
            false,
        )
        .expect("explorer icon should extract");
        let (w, h, rgba) = decode_png(&png).unwrap();
        assert!(w >= 16 && h >= 16);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert!(
            rgba.chunks_exact(4).any(|p| p[3] > 0),
            "icon has opaque pixels"
        );
    }

    #[test]
    #[ignore = "diagnostic: probes an icon path from RUNE_ICON_PROBE"]
    fn debug_probe_icon_alpha() {
        let Some(path) = std::env::var_os("RUNE_ICON_PROBE") else {
            eprintln!("set RUNE_ICON_PROBE to an .exe/.lnk path");
            return;
        };
        init_com();
        let source = path.to_string_lossy().into_owned();
        let cache = std::env::temp_dir().join("runekey-icon-probe");
        let png = cached_icon_png(&cache, &source, false).expect("probe icon");
        let (w, h, rgba) = decode_png(&png).unwrap();
        let alpha_at = |x: u32, y: u32| rgba[((y * w + x) * 4 + 3) as usize];
        let transparent = rgba.chunks_exact(4).filter(|p| p[3] == 0).count();
        eprintln!(
            "probe {source}: {w}x{h}, corners alpha tl={} tr={} bl={} br={}, transparent_pixels={transparent}, cache_hash={:016x}",
            alpha_at(0, 0),
            alpha_at(w - 1, 0),
            alpha_at(0, h - 1),
            alpha_at(w - 1, h - 1),
            crate::theme::stable_hash(&format!(
                "icon-v2:file:{}",
                crate::platform::windows::shortcut::canonical_path_key(Path::new(&source))
            ))
        );
    }

    #[test]
    fn image_factory_icons_preserve_transparent_corners_when_present() {
        init_com();
        // notepad.exe has a nontransparent square-ish glyph, while shell32.dll icons include
        // round glyphs; check all successfully extracted shell icons for valid RGBA structure
        // and at least one icon with a transparent pixel.
        let candidates = [
            r"C:\Windows\System32\shell32.dll",
            r"C:\Windows\System32\notepad.exe",
            r"C:\Windows\explorer.exe",
        ];
        let mut saw_transparency = false;
        for source in candidates {
            if !Path::new(source).is_file() {
                continue;
            }
            let Ok((w, h, rgba)) = extract_icon(source, false) else {
                continue;
            };
            assert_eq!(rgba.len(), (w * h * 4) as usize);
            if rgba.chunks_exact(4).any(|p| p[3] == 0) {
                saw_transparency = true;
            }
        }
        // Shell image extraction should preserve alpha for at least one standard system icon.
        assert!(
            saw_transparency,
            "expected at least one icon with transparent pixels"
        );
    }
}
