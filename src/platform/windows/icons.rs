//! Windows shell icon extraction and PNG cache helpers.
//!
//! Icons are resolved from `.lnk` targets with `IShellItemImageFactory::GetImage` (which returns
//! a premultiplied-alpha bitmap), falling back to `SHGetFileInfoW` + GDI with mask-aware alpha.
//! Results are stored as PNGs under `%LOCALAPPDATA%\runecall\icon-cache\`.

#![allow(unsafe_code)]
#![allow(clippy::chunks_exact_to_as_chunks)]

use std::ffi::{OsStr, c_void};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHCreateItemFromIDList, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName, SIIGBF, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};
use windows_sys::core::GUID;

use super::shortcut::resolve_shortcut_target;

const IID_ISHELL_ITEM_IMAGE_FACTORY: GUID = GUID::from_u128(0xbcc18b79_ba16_442f_80c4_8a59c30c463b);
const ICON_CACHE_VERSION: &str = "icon-v2";

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

/// Initialise COM for the calling thread with an RAII guard that calls `CoUninitialize` on drop.
pub fn init_com_guard() -> super::shortcut::ComGuard {
    super::shortcut::ComGuard::init_sta()
}

/// Resolve the icon source string for a running window on Windows (its executable path).
pub fn window_icon_source(window: &crate::model::WindowEntry) -> Option<String> {
    super::windows::process_image_path(window.pid).map(|p| p.to_string_lossy().into_owned())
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

/// Extract an image through the shell's `IShellItemImageFactory` (premultiplied ARGB).
fn extract_via_image_factory(
    source: &str,
    shell_parse: bool,
    cx: i32,
    cy: i32,
    flags: SIIGBF,
    opaque_fallback: bool,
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
            hr = ((*vtbl).get_image)(factory.0, IconSize { cx, cy }, flags, &mut hbitmap);
            if hr != E_PENDING_HRESULT {
                break;
            }
            if attempt < 3 {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
        if hr < 0 || hbitmap.is_null() {
            return Err(format!("shell returned no image (0x{hr:08x})"));
        }
        let result = hbitmap_to_rgba_ex(hbitmap, true, opaque_fallback);
        DeleteObject(hbitmap);
        result
    }
}

fn extract_icon_via_factory(
    source: &str,
    shell_parse: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    extract_via_image_factory(source, shell_parse, 64, 64, SIIGBF_ICONONLY, false)
}

const MAX_THUMBNAIL_SOURCE_BYTES: u64 = 64 * 1024 * 1024;

pub use crate::platform::png_util::{
    cache_path, composite_luma, decode_png, decode_png_luma, decode_png_scaled, encode_png,
    fit_rgba_to_bounds,
};

/// Extract a bounded thumbnail for file previews (decodes PNG pixels directly; other image
/// formats and documents go through the shell thumbnail handler).
pub fn extract_thumbnail(
    path: &Path,
    width: u32,
    height: u32,
) -> Result<(u32, u32, Vec<u8>), String> {
    let max_w = width.clamp(1, 1024);
    let max_h = height.clamp(1, 1024);
    let is_png = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
    if is_png
        && fs::metadata(path).is_ok_and(|metadata| {
            metadata.is_file() && metadata.len() <= MAX_THUMBNAIL_SOURCE_BYTES
        })
        && let Ok(bytes) = fs::read(path)
        && let Ok(decoded) = decode_png_scaled(&bytes, max_w, max_h)
    {
        return Ok(decoded);
    }
    let clean = super::shortcut::strip_extended_prefix(path);
    let source = clean.to_string_lossy();
    let _com = init_com_guard();
    let (w, h, rgba) = extract_via_image_factory(
        &source,
        false,
        max_w as i32,
        max_h as i32,
        SIIGBF_THUMBNAILONLY,
        true,
    )?;
    Ok(fit_rgba_to_bounds(w, h, rgba, max_w, max_h))
}

/// Convert an owned 32-bit HBITMAP to RGBA. Shell image-factory bitmaps are premultiplied;
/// GDI icon colour bitmaps are straight-alpha/PARGB hybrids, handled by the caller flags.
fn hbitmap_to_rgba(
    hbitmap: *mut c_void,
    premultiplied: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    hbitmap_to_rgba_ex(hbitmap, premultiplied, false)
}

fn hbitmap_to_rgba_ex(
    hbitmap: *mut c_void,
    premultiplied: bool,
    opaque_fallback: bool,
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
        let any_alpha = buffer.chunks_exact(4).any(|pixel| pixel[3] != 0);
        if !any_alpha && !opaque_fallback {
            return Err("icon bitmap had no alpha data".to_owned());
        }
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            if !any_alpha {
                // Opaque thumbnail formats (JPEG/BMP/WebP/PDF/video) often arrive as BGRX with a
                // zero alpha byte; preserve RGB and mark the result fully opaque.
                pixel[3] = 255;
                continue;
            }
            let alpha = pixel[3];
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
            return Err("icon has no colour bitmap".to_owned());
        }
        let (width, height, mut rgba) = hbitmap_to_rgba(color, false).or_else(|_| {
            // Some legacy icons have an all-zero alpha channel in the colour bitmap; recover
            // their colour data with the mask supplying shape.
            hbitmap_to_rgba_unchecked(color)
        })?;
        let mask_bits = mask_to_rgba(mask, width as i32, height as i32);
        let has_varying_alpha = rgba
            .chunks_exact(4)
            .any(|pixel| pixel[3] != 0 && pixel[3] != 255);
        if !has_varying_alpha {
            // Alpha is missing or fully opaque; the AND mask (1 = transparent) defines shape.
            if let Some(mask_rgb) = mask_bits {
                for (i, pixel) in rgba.chunks_exact_mut(4).enumerate() {
                    let transparent = mask_rgb[i * 4] != 0
                        || mask_rgb[i * 4 + 1] != 0
                        || mask_rgb[i * 4 + 2] != 0;
                    if transparent {
                        pixel.copy_from_slice(&[0, 0, 0, 0]);
                    } else {
                        pixel[3] = 255;
                    }
                }
            } else {
                for pixel in rgba.chunks_exact_mut(4) {
                    if pixel[3] == 0 {
                        pixel[..3].fill(0);
                    } else {
                        pixel[3] = 255;
                    }
                }
            }
        }
        Ok((width, height, rgba))
    }
}

/// Read 32-bit colour data ignoring alpha (used to recover legacy mask-only icons).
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
            // Leave alpha opaque here; `icon_from_hicon` applies the AND mask when present.
            pixel[3] = 255;
        }
        Ok((width as u32, height as u32, buffer))
    }
}

// ---- Public extraction / cache --------------------------------------------------------------

/// Resolve `.lnk` paths to their target and strip `\\?\` prefixes before calling Shell APIs.
fn effective_icon_source(source: &str, shell_parse: bool) -> (String, bool) {
    if shell_parse {
        return (source.to_owned(), true);
    }
    let path = Path::new(source);
    if let Some(target) = resolve_shortcut_target(path) {
        return (target.to_string_lossy().into_owned(), false);
    }
    let clean = super::shortcut::strip_extended_prefix(path);
    (clean.to_string_lossy().into_owned(), false)
}

/// Extract a 32-bit RGBA icon from a filesystem path or `shell:AppsFolder\<AUMID>` parsing name.
pub fn extract_icon(source: &str, shell_parse: bool) -> Result<(u32, u32, Vec<u8>), String> {
    let _com = init_com_guard();
    // Prefer the shell's alpha-aware image factory; fall back to the GDI path without overlays.
    match extract_icon_via_factory(source, shell_parse) {
        Ok(icon) => Ok(icon),
        Err(factory_err) => extract_via_shell_info(source, shell_parse)
            .map_err(|fallback_err| format!("{factory_err}; fallback: {fallback_err}")),
    }
}

fn icon_cache_location(
    cache_dir: &Path,
    source: &str,
    shell_parse: bool,
) -> (PathBuf, String, bool) {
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
    (
        cache_path(cache_dir, &cache_key),
        effective,
        effective_shell_parse,
    )
}

/// Load an icon from the disk cache or extract it once and persist it. Returns decoded RGBA
/// pixels directly so callers do not decode the cached PNG a second time.
pub fn cached_icon_rgba(
    cache_dir: &Path,
    source: &str,
    shell_parse: bool,
) -> Result<(u32, u32, Vec<u8>), String> {
    let (path, effective, effective_shell_parse) =
        icon_cache_location(cache_dir, source, shell_parse);
    if let Ok(bytes) = fs::read(&path)
        && let Ok(icon) = decode_png(&bytes)
    {
        return Ok(icon);
    }
    let (width, height, rgba) = extract_icon(&effective, effective_shell_parse)?;
    let png = encode_png(width, height, &rgba)?;
    if let Err(err) = crate::config::write_atomic_bytes(&path, &png) {
        let _ = err;
    }
    Ok((width, height, rgba))
}

/// Load an icon from the disk cache or extract it once and persist it. Returns PNG bytes.
#[cfg(test)]
pub fn cached_icon_png(
    cache_dir: &Path,
    source: &str,
    shell_parse: bool,
) -> Result<Vec<u8>, String> {
    let (width, height, rgba) = cached_icon_rgba(cache_dir, source, shell_parse)?;
    encode_png(width, height, &rgba)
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
    fn scaled_png_decode_streams_to_a_bounded_box_averaged_image() {
        let mut pixels = Vec::new();
        for y in 0..4u8 {
            for x in 0..4u8 {
                let color = match (x < 2, y < 2) {
                    (true, true) => [255, 0, 0, 255],
                    (false, true) => [0, 255, 0, 255],
                    (true, false) => [0, 0, 255, 128],
                    (false, false) => [255, 255, 255, 0],
                };
                pixels.extend_from_slice(&color);
            }
        }
        let png = encode_png(4, 4, &pixels).unwrap();
        let (w, h, scaled) = decode_png_scaled(&png, 2, 2).unwrap();
        assert_eq!((w, h), (2, 2));
        assert_eq!(&scaled[0..4], &[255, 0, 0, 255]);
        assert_eq!(&scaled[4..8], &[0, 255, 0, 255]);
        assert_eq!(&scaled[8..12], &[0, 0, 255, 128]);
        assert_eq!(&scaled[12..16], &[255, 255, 255, 0]);

        // Aspect-preserving bounded dimensions use floor scaling.
        let (w, h, scaled) = decode_png_scaled(&png, 3, 1).unwrap();
        assert_eq!((w, h), (1, 1));
        assert_eq!(scaled.len(), 4);
    }

    #[test]
    fn streaming_luma_matches_composite_luma_across_png_colour_types() {
        fn encode(color: png::ColorType, data: &[u8], width: u32, height: u32) -> Vec<u8> {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, width, height);
            encoder.set_color(color);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(data)
                .unwrap();
            out
        }
        let cases = [
            (png::ColorType::Rgb, vec![255, 0, 0, 10, 20, 30]),
            (png::ColorType::Rgba, vec![0, 0, 255, 128, 255, 255, 255, 0]),
            (png::ColorType::Grayscale, vec![40, 200]),
            (png::ColorType::GrayscaleAlpha, vec![80, 255, 180, 64]),
        ];
        for (color, data) in cases {
            let width = 2;
            let height = data.len() as u32 / (color.samples() as u32) / width;
            let png = encode(color, &data, width, height);
            let (w, h, luma) = decode_png_luma(&png).unwrap();
            let (dw, dh, rgba) = decode_png(&png).unwrap();
            assert_eq!((w, h), (dw, dh));
            let expected: Vec<u8> = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .map(|px| composite_luma(px[0], px[1], px[2], px[3]))
                .collect();
            assert_eq!(luma, expected, "colour type {color:?}");
        }
    }

    #[test]
    fn extraction_rejects_missing_sources_without_panicking() {
        let _com = init_com_guard();
        assert!(extract_icon(r"C:\definitely\missing\runecall-icon-test.exe", false).is_err());
        assert!(extract_icon("shell:AppsFolder\\Definitely.Missing.App_123!App", true).is_err());
    }

    #[test]
    fn explorer_icon_extracts_to_rgba_png() {
        let _com = init_com_guard();
        // explorer.exe always exists on Windows; this exercises the shell image factory path.
        let png = cached_icon_png(
            &std::env::temp_dir().join("runecall-icon-test-v2"),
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
        let _com = init_com_guard();
        let source = path.to_string_lossy().into_owned();
        let cache = std::env::temp_dir().join("runecall-icon-probe");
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
        let _com = init_com_guard();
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

    #[test]
    fn thumbnail_bounds_downscale_without_upscaling() {
        let small = vec![1u8, 2, 3, 4];
        let (w, h, _) = fit_rgba_to_bounds(1, 1, small, 480, 360);
        assert_eq!((w, h), (1, 1));
        let pixels = vec![255u8; 4 * 4 * 4];
        let (w, h, out) = fit_rgba_to_bounds(4, 4, pixels, 2, 2);
        assert_eq!((w, h), (2, 2));
        assert_eq!(out.len(), 16);
    }
}
