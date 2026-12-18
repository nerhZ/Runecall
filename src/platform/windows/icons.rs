//! Windows shell icon extraction and PNG cache helpers.
//!
//! Icons are resolved with `SHGetFileInfoW` (directly for files/shortcuts and through a PIDL for
//! `shell:AppsFolder\<AUMID>` packaged apps), converted from the color+mask bitmaps to RGBA,
//! and cached as small PNGs under `%LOCALAPPDATA%\rune-command\icon-cache\`.

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::fs;
use std::io::Cursor;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
    DeleteObject, GetDIBits, GetObjectW, RGBQUAD,
};
use windows_sys::Win32::System::Com::{
    COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree,
};
use windows_sys::Win32::UI::Shell::Common::ITEMIDLIST;
use windows_sys::Win32::UI::Shell::{
    SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGFI_PIDL, SHGetFileInfoW, SHParseDisplayName,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, ICONINFO};

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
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

struct ShellIcon(*mut core::ffi::c_void);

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

/// Extract a 32-bit RGBA icon from a filesystem path or `shell:AppsFolder\<AUMID>` parsing name.
pub fn extract_icon(source: &str, shell_parse: bool) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: every pointer passed to Win32 is a live local or an owned shell handle; all
    // GDI objects and shell allocations are released before returning.
    unsafe {
        let wide_source = wide(source);
        let mut info: SHFILEINFOW = std::mem::zeroed();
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
            CoTaskMemFree(pidl as *const core::ffi::c_void);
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
        let icon = ShellIcon(info.hIcon as *mut core::ffi::c_void);
        icon_to_rgba(icon.0)
    }
}

fn mask_to_rgba(hbm_mask: *mut core::ffi::c_void, width: i32, height: i32) -> Option<Vec<u8>> {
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
            hbm_mask as *mut core::ffi::c_void,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut core::ffi::c_void,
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

fn icon_to_rgba(hicon: *mut core::ffi::c_void) -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: `hicon` is a valid icon handle for the duration of the conversion.
    unsafe {
        let mut icon_info: ICONINFO = std::mem::zeroed();
        if GetIconInfo(hicon, &mut icon_info) == 0 {
            return Err("GetIconInfo failed".to_owned());
        }
        let color = icon_info.hbmColor;
        let mask = icon_info.hbmMask;
        let cleanup = |color: *mut core::ffi::c_void, mask: *mut core::ffi::c_void| {
            if !color.is_null() {
                DeleteObject(color);
            }
            if !mask.is_null() {
                DeleteObject(mask);
            }
        };
        if color.is_null() {
            cleanup(color, mask);
            return Err("icon has no color bitmap".to_owned());
        }
        let mut bitmap: BITMAP = std::mem::zeroed();
        if GetObjectW(
            color,
            std::mem::size_of::<BITMAP>() as i32,
            &mut bitmap as *mut BITMAP as *mut core::ffi::c_void,
        ) == 0
        {
            cleanup(color, mask);
            return Err("GetObjectW failed for icon bitmap".to_owned());
        }
        let width = bitmap.bmWidth;
        let height = bitmap.bmHeight.abs();
        if width <= 0 || height <= 0 || width > 512 || height > 512 {
            cleanup(color, mask);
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
            cleanup(color, mask);
            return Err("CreateCompatibleDC failed".to_owned());
        }
        let rows = GetDIBits(
            dc,
            color,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut core::ffi::c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        DeleteDC(dc);
        if rows == 0 {
            cleanup(color, mask);
            return Err("GetDIBits failed for icon".to_owned());
        }
        // BGRA -> RGBA.
        let mut has_alpha = false;
        for pixel in buffer.chunks_exact_mut(4) {
            pixel.swap(0, 2);
            if pixel[3] != 0 {
                has_alpha = true;
            }
        }
        if !has_alpha {
            // Icons without an alpha channel carry transparency in the AND mask; 1 = transparent.
            let mask_bits = mask_to_rgba(mask, width, height);
            for (i, pixel) in buffer.chunks_exact_mut(4).enumerate() {
                let transparent = mask_bits
                    .as_ref()
                    .map(|m| m[i * 4] != 0 || m[i * 4 + 1] != 0 || m[i * 4 + 2] != 0)
                    .unwrap_or(false);
                pixel[3] = if transparent { 0 } else { 255 };
            }
        }
        cleanup(color, mask);
        let _ = RGBQUAD {
            rgbBlue: 0,
            rgbGreen: 0,
            rgbRed: 0,
            rgbReserved: 0,
        };
        Ok((width as u32, height as u32, buffer))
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

/// Stable cache file name for an icon source.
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
    let path = cache_path(cache_dir, source);
    if let Ok(bytes) = fs::read(&path)
        && decode_png(&bytes).is_ok()
    {
        return Ok(bytes);
    }
    let (width, height, rgba) = extract_icon(source, shell_parse)?;
    let png = encode_png(width, height, &rgba)?;
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    if fs::write(&tmp, &png).is_ok() {
        if fs::rename(&tmp, &path).is_err() {
            let _ = fs::remove_file(&tmp);
        }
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
        assert!(extract_icon(r"C:\definitely\missing\rune-command-icon-test.exe", false).is_err());
        assert!(extract_icon("shell:AppsFolder\\Definitely.Missing.App_123!App", true).is_err());
    }

    #[test]
    fn explorer_icon_extracts_to_rgba_png() {
        init_com();
        // explorer.exe always exists on Windows; this exercises the real shell + GDI path.
        let png = cached_icon_png(
            &std::env::temp_dir().join("rune-command-icon-test"),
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
}
