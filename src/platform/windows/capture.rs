//! GDI capture helpers for pointer-monitor OCR and full-desktop eyedropper capture.
//!
//! Every GDI object is wrapped in a RAII guard so early returns release DCs and bitmaps
//! cleanly. Capture buffers are 32-bit top-down BGRX pixels; callers that need RGBA convert
//! explicitly.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, GetMonitorInfoW,
    HBITMAP, HDC, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, ReleaseDC, SRCCOPY,
    SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

const MAX_CAPTURE_DIMENSION: i32 = 16_384;
const MAX_CAPTURE_PIXELS: u64 = 24_000_000;

struct ScreenDc(HDC);

impl ScreenDc {
    fn new() -> Result<Self, String> {
        // SAFETY: a null HWND requests the screen DC; the handle is released by Drop.
        let dc = unsafe { GetDC(std::ptr::null_mut()) };
        if dc.is_null() {
            Err("Could not access the screen for capture".to_owned())
        } else {
            Ok(Self(dc))
        }
    }
}

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: `self.0` came from GetDC(null) and is released exactly once with the same HWND.
        unsafe {
            ReleaseDC(std::ptr::null_mut(), self.0);
        }
    }
}

struct MemDc(HDC);

impl MemDc {
    fn new(screen: HDC) -> Result<Self, String> {
        // SAFETY: `screen` is a live screen DC; the compatible DC is deleted by Drop.
        let dc = unsafe { CreateCompatibleDC(screen) };
        if dc.is_null() {
            Err("Could not create a capture device context".to_owned())
        } else {
            Ok(Self(dc))
        }
    }
}

impl Drop for MemDc {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an owned compatible DC created by CreateCompatibleDC.
        unsafe {
            DeleteDC(self.0);
        }
    }
}

struct CaptureBitmap(HBITMAP);

impl CaptureBitmap {
    fn new(screen: HDC, width: i32, height: i32) -> Result<Self, String> {
        // SAFETY: `screen` is a live DC; width/height were validated by the caller and the
        // bitmap is deleted by Drop after it has been deselected from the memory DC.
        let bitmap = unsafe { CreateCompatibleBitmap(screen, width, height) };
        if bitmap.is_null() {
            Err("Could not allocate a capture bitmap".to_owned())
        } else {
            Ok(Self(bitmap))
        }
    }
}

impl Drop for CaptureBitmap {
    fn drop(&mut self) {
        // SAFETY: `self.0` is an owned bitmap created by CreateCompatibleBitmap.
        unsafe {
            DeleteObject(self.0);
        }
    }
}

/// Capture a screen rectangle as top-down 32-bit BGRX pixels from `(left, top)`.
pub fn capture_rect_bgra(
    left: i32,
    top: i32,
    width: i32,
    height: i32,
    max_pixels: u64,
) -> Result<Vec<u8>, String> {
    if width <= 0 || height <= 0 {
        return Err("The capture area has no pixels".to_owned());
    }
    if width > MAX_CAPTURE_DIMENSION || height > MAX_CAPTURE_DIMENSION {
        return Err(format!("The capture area is too large ({width}x{height})"));
    }
    let pixels = u64::from(width as u32) * u64::from(height as u32);
    if pixels > max_pixels {
        return Err(format!("The capture area is too large ({width}x{height})"));
    }

    // SAFETY: all GDI outputs are initialized before use, handles are RAII-guarded, and the
    // temporary bitmap selection is restored before GetDIBits and before guards drop.
    unsafe {
        let screen = ScreenDc::new()?;
        let dc = MemDc::new(screen.0)?;
        let bitmap = CaptureBitmap::new(screen.0, width, height)?;
        let previous = SelectObject(dc.0, bitmap.0);
        if previous.is_null() {
            return Err("Could not select the capture bitmap".to_owned());
        }
        let copied = BitBlt(
            dc.0,
            0,
            0,
            width,
            height,
            screen.0,
            left,
            top,
            SRCCOPY | CAPTUREBLT,
        );
        // Always restore the previous object so the bitmap is not selected when GetDIBits runs
        // and when the bitmap guard deletes it.
        SelectObject(dc.0, previous);
        if copied == 0 {
            return Err("GDI screen capture failed".to_owned());
        }

        let mut buffer = vec![0u8; pixels as usize * 4];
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
        let rows = GetDIBits(
            dc.0,
            bitmap.0,
            0,
            height as u32,
            buffer.as_mut_ptr() as *mut c_void,
            &mut bmi,
            DIB_RGB_COLORS,
        );
        if rows == 0 {
            return Err("Could not read the captured screen pixels".to_owned());
        }
        Ok(buffer)
    }
}

/// Capture the monitor containing the pointer as opaque RGBA8 pixels in top-down order.
pub fn capture_pointer_monitor() -> Result<(u32, u32, Vec<u8>), String> {
    // SAFETY: all outputs are initialized stack structs; monitor queries are read-only.
    let rect = unsafe {
        let mut point = POINT { x: 0, y: 0 };
        let monitor = if GetCursorPos(&mut point) != 0 {
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)
        };
        if monitor.is_null() {
            return Err("No active display was found for capture".to_owned());
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rcWork: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return Err("Could not query the display under the pointer".to_owned());
        }
        info.rcMonitor
    };
    let width = rect.right - rect.left;
    let height = rect.bottom - rect.top;
    if width <= 0 || height <= 0 {
        return Err("The display under the pointer has no capturable area".to_owned());
    }
    let mut buffer = capture_rect_bgra(rect.left, rect.top, width, height, MAX_CAPTURE_PIXELS)?;
    for pixel in buffer.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    Ok((width as u32, height as u32, buffer))
}
