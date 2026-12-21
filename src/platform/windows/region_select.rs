//! Fullscreen Snipping Tool-style region selector for Text from Screen.
//!
//! Captures the entire virtual desktop once with GDI, shows a borderless topmost window with
//! the frozen screenshot and crosshair cursor, dims everything outside the drag rectangle, and
//! returns the selected pixels as opaque RGBA when the mouse is released. Escape, right-click,
//! or closing cancels. The window is owned by a worker thread that runs a local message loop
//! until the selection completes.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_OVER, AlphaBlend, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, BeginPaint,
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CENTER,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint, FF_SWISS,
    FW_SEMIBOLD, FillRect, FrameRect, GetDC, HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, InvalidateRect,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    StretchDIBits, TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_CROSS,
    IsWindow, LoadCursorW, MSG, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetWindowLongPtrW, ShowWindow, TranslateMessage,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCREATE, WM_NCDESTROY, WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::platform::RegionCapture;
use crate::screen_ocr::{ScreenSelection, crop_bgra_to_rgba, normalize_drag, selection_from_drag};

const MAX_SELECTION_PIXELS: u64 = 40_000_000;
const DIM_ALPHA: u8 = 118;
const HINT_TEXT: &str = "Drag to select text  -  Esc to cancel";

fn rgb(r: u8, g: u8, b: u8) -> u32 {
    u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16)
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

struct MemSurface {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl MemSurface {
    fn new(hwnd: HWND, width: i32, height: i32, name: &str, access: &str) -> Result<Self, String> {
        // SAFETY: handles are created from the live window and selected bitmap; Drop restores the
        // original object and releases both GDI handles.
        unsafe {
            let screen = GetDC(hwnd);
            if screen.is_null() {
                return Err(format!("Could not access the screen for {access}"));
            }
            let dc = CreateCompatibleDC(screen);
            if dc.is_null() {
                ReleaseDC(hwnd, screen);
                return Err(format!("Could not create a {name} buffer"));
            }
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            ReleaseDC(hwnd, screen);
            if bitmap.is_null() {
                DeleteDC(dc);
                return Err(format!("Could not allocate a {name} bitmap"));
            }
            let old = SelectObject(dc, bitmap);
            if old.is_null() {
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(format!("Could not prepare the {name} buffer"));
            }
            Ok(Self { dc, bitmap, old })
        }
    }
}

impl Drop for MemSurface {
    fn drop(&mut self) {
        // SAFETY: restores the original object before deleting the bitmap and memory DC.
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

struct DimSource {
    surface: MemSurface,
    brush: HBRUSH,
}

impl DimSource {
    fn new(hwnd: HWND) -> Result<Self, String> {
        let surface = MemSurface::new(hwnd, 1, 1, "selection dim", "region dimming")?;
        // SAFETY: creates a 1x1 black bitmap used as an AlphaBlend overlay source; Drop releases
        // the brush and surface.
        unsafe {
            let brush = CreateSolidBrush(rgb(0, 0, 0));
            if brush.is_null() {
                return Err("Could not create the selection dim brush".to_owned());
            }
            let rect = RECT {
                left: 0,
                top: 0,
                right: 1,
                bottom: 1,
            };
            FillRect(surface.dc, &rect, brush);
            Ok(Self { surface, brush })
        }
    }
}

impl Drop for DimSource {
    fn drop(&mut self) {
        // SAFETY: releases the owned brush; `surface` restores and releases its own GDI objects.
        unsafe {
            DeleteObject(self.brush);
        }
    }
}

struct GdiHandle(*mut c_void);

impl GdiHandle {
    fn raw(&self) -> *mut c_void {
        self.0
    }
}

impl Drop for GdiHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: guards own one GDI handle created on this thread and release it once.
            unsafe {
                DeleteObject(self.0);
            }
        }
    }
}

struct SnipSession {
    width: i32,
    height: i32,
    /// Top-down 32-bit BGRX pixels captured before the selection window was shown.
    pixels: Vec<u8>,
    back_dc: HDC,
    dim_dc: HDC,
    font: HFONT,
    border_brush: HBRUSH,
    shadow_brush: HBRUSH,
    badge_brush: HBRUSH,
    start: Option<(i32, i32)>,
    current: (i32, i32),
    selecting: bool,
    result: Option<ScreenSelection>,
    done: bool,
}

struct PaintParams {
    width: i32,
    height: i32,
    pixels: *const u8,
    back_dc: HDC,
    dim_dc: HDC,
    font: HFONT,
    border_brush: HBRUSH,
    shadow_brush: HBRUSH,
    badge_brush: HBRUSH,
    start: Option<(i32, i32)>,
    current: (i32, i32),
}

fn selection_for(
    width: i32,
    height: i32,
    start: Option<(i32, i32)>,
    current: (i32, i32),
) -> Option<ScreenSelection> {
    start
        .and_then(|start| normalize_drag(start, current, width.max(0) as u32, height.max(0) as u32))
}

fn selection_rect(selection: ScreenSelection) -> RECT {
    let left = selection.left as i32;
    let top = selection.top as i32;
    RECT {
        left,
        top,
        right: left + selection.width as i32,
        bottom: top + selection.height as i32,
    }
}

fn hint_rect(width: i32, height: i32) -> RECT {
    let hint_width = (HINT_TEXT.chars().count() as i32 * 7 + 28).max(220);
    let hint_height = 34;
    let hint_x = ((width - hint_width) / 2).max(4);
    let hint_y = if height > 80 { 44 } else { 8 };
    RECT {
        left: hint_x,
        top: hint_y,
        right: (hint_x + hint_width).min(width),
        bottom: (hint_y + hint_height).min(height),
    }
}

unsafe fn draw_text_box(hdc: HDC, font: HFONT, brush: HBRUSH, text: &str, bounds: RECT) {
    // SAFETY: all handles are live GDI objects owned for the duration of the paint call.
    unsafe {
        FillRect(hdc, &bounds, brush);
        let previous = SelectObject(hdc, font as HGDIOBJ);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, rgb(244, 245, 247));
        let mut text_rect = RECT {
            left: bounds.left + 8,
            top: bounds.top,
            right: bounds.right - 8,
            bottom: bounds.bottom,
        };
        let utf16: Vec<u16> = text.encode_utf16().collect();
        DrawTextW(
            hdc,
            utf16.as_ptr(),
            utf16.len() as i32,
            &mut text_rect,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        SelectObject(hdc, previous);
    }
}

unsafe fn paint_scene(params: &PaintParams) {
    // SAFETY: all GDI handles and the pixel pointer come from live owned resources for this
    // window; calls stay on the window's owning worker thread.
    unsafe {
        let mut bmi: BITMAPINFO = std::mem::zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: params.width,
            biHeight: -params.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: 0,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        StretchDIBits(
            params.back_dc,
            0,
            0,
            params.width,
            params.height,
            0,
            0,
            params.width,
            params.height,
            params.pixels.cast::<c_void>(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: DIM_ALPHA,
            AlphaFormat: 0,
        };
        let dim = |left: i32, top: i32, right: i32, bottom: i32| {
            if right > left && bottom > top {
                AlphaBlend(
                    params.back_dc,
                    left,
                    top,
                    right - left,
                    bottom - top,
                    params.dim_dc,
                    0,
                    0,
                    1,
                    1,
                    blend,
                );
            }
        };

        if let Some(selection) =
            selection_for(params.width, params.height, params.start, params.current)
        {
            let selected = selection_rect(selection);
            dim(0, 0, params.width, selected.top);
            dim(0, selected.bottom, params.width, params.height);
            dim(0, selected.top, selected.left, selected.bottom);
            dim(selected.right, selected.top, params.width, selected.bottom);
            let outer = RECT {
                left: (selected.left - 1).max(0),
                top: (selected.top - 1).max(0),
                right: (selected.right + 1).min(params.width),
                bottom: (selected.bottom + 1).min(params.height),
            };
            FrameRect(params.back_dc, &outer, params.shadow_brush);
            FrameRect(params.back_dc, &selected, params.border_brush);

            let label = format!("{} x {}", selection.width, selection.height);
            let label_width = (label.chars().count() as i32 * 7 + 18).max(54);
            let label_height = 26;
            let label_x = selected
                .left
                .clamp(4, (params.width - label_width - 4).max(4));
            let label_y = if selected.top >= label_height + 8 {
                selected.top - label_height - 6
            } else if selected.bottom + label_height + 6 <= params.height {
                selected.bottom + 6
            } else {
                (selected.top + 6).min((params.height - label_height - 4).max(4))
            };
            draw_text_box(
                params.back_dc,
                params.font,
                params.badge_brush,
                &label,
                RECT {
                    left: label_x,
                    top: label_y,
                    right: label_x + label_width,
                    bottom: label_y + label_height,
                },
            );
        } else {
            dim(0, 0, params.width, params.height);
            draw_text_box(
                params.back_dc,
                params.font,
                params.badge_brush,
                HINT_TEXT,
                hint_rect(params.width, params.height),
            );
        }
    }
}

fn signed_x(lparam: LPARAM) -> i32 {
    (lparam as u16 as i16) as i32
}

fn signed_y(lparam: LPARAM) -> i32 {
    ((lparam >> 16) as u16 as i16) as i32
}

unsafe extern "system" fn selector_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: messages are delivered on the window's owning worker thread. `SnipSession` lives
    // on the caller's stack until the message loop exits. Access it through the raw pointer only
    // in short, non-reentrant scopes so nested dispatch never aliases an outstanding Rust
    // reference.
    unsafe {
        if msg == WM_NCCREATE {
            let create = lparam as *const CREATESTRUCTW;
            if !create.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let session_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut SnipSession;
        if session_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_PAINT => {
                let params = PaintParams {
                    width: (*session_ptr).width,
                    height: (*session_ptr).height,
                    pixels: (*session_ptr).pixels.as_ptr(),
                    back_dc: (*session_ptr).back_dc,
                    dim_dc: (*session_ptr).dim_dc,
                    font: (*session_ptr).font,
                    border_brush: (*session_ptr).border_brush,
                    shadow_brush: (*session_ptr).shadow_brush,
                    badge_brush: (*session_ptr).badge_brush,
                    start: (*session_ptr).start,
                    current: (*session_ptr).current,
                };
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut paint);
                if !hdc.is_null() {
                    paint_scene(&params);
                    BitBlt(
                        hdc,
                        0,
                        0,
                        params.width,
                        params.height,
                        params.back_dc,
                        0,
                        0,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &paint);
                0
            }
            WM_LBUTTONDOWN => {
                let point = (signed_x(lparam), signed_y(lparam));
                (*session_ptr).start = Some(point);
                (*session_ptr).current = point;
                (*session_ptr).selecting = true;
                SetCapture(hwnd);
                0
            }
            WM_MOUSEMOVE => {
                if (*session_ptr).selecting {
                    (*session_ptr).current = (signed_x(lparam), signed_y(lparam));
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_LBUTTONUP => {
                if (*session_ptr).selecting {
                    (*session_ptr).current = (signed_x(lparam), signed_y(lparam));
                    (*session_ptr).selecting = false;
                    ReleaseCapture();
                    let width = (*session_ptr).width.max(0) as u32;
                    let height = (*session_ptr).height.max(0) as u32;
                    if let Some(start) = (*session_ptr).start
                        && let Some(selection) =
                            selection_from_drag(start, (*session_ptr).current, width, height)
                    {
                        (*session_ptr).result = Some(selection);
                        let _ = DestroyWindow(hwnd);
                        return 0;
                    }
                    (*session_ptr).start = None;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_CAPTURECHANGED => {
                if (*session_ptr).selecting {
                    (*session_ptr).selecting = false;
                    (*session_ptr).start = None;
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
                0
            }
            WM_RBUTTONDOWN | WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                0
            }
            WM_KEYDOWN => {
                if (wparam as u32 & 0xffff) == u32::from(VK_ESCAPE) {
                    let _ = DestroyWindow(hwnd);
                    return 0;
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_DESTROY => {
                (*session_ptr).done = true;
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Freeze the virtual desktop, let the user drag a rectangle, and return the cropped RGBA pixels.
///
/// Returns `Ok(None)` when the user presses Escape, right-clicks, or closes the overlay. Tiny
/// drags are ignored so the user can try again without leaving the selector.
pub fn select_screen_region() -> Result<Option<RegionCapture>, String> {
    // SAFETY: virtual-screen metrics are read-only queries.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    if width <= 0 || height <= 0 {
        return Err("No active display was found for Text from Screen".to_owned());
    }
    let pixels = super::capture::capture_rect_bgra(left, top, width, height, MAX_SELECTION_PIXELS)
        .map_err(|err| format!("Could not capture the desktop: {err}"))?;
    let mut session = SnipSession {
        width,
        height,
        pixels,
        back_dc: std::ptr::null_mut(),
        dim_dc: std::ptr::null_mut(),
        font: std::ptr::null_mut(),
        border_brush: std::ptr::null_mut(),
        shadow_brush: std::ptr::null_mut(),
        badge_brush: std::ptr::null_mut(),
        start: None,
        current: (0, 0),
        selecting: false,
        result: None,
        done: false,
    };

    let class_name = wide("RunecallRegionSelector");
    let title = wide("Runecall Text from Screen");
    let session_ptr = std::ptr::addr_of_mut!(session);
    // SAFETY: window class registration and creation happen on this thread, and every handle and
    // pointer stays valid through the message loop below.
    let hwnd = unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let cursor = LoadCursorW(std::ptr::null_mut(), IDC_CROSS);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(selector_wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: std::ptr::null_mut(),
            hCursor: cursor,
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        // A later capture reuses the already-registered class in this process.
        let _ = RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            left,
            top,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            session_ptr.cast_const().cast::<c_void>(),
        );
        if hwnd.is_null() {
            return Err("Could not create the screen selection window".to_owned());
        }
        hwnd
    };

    let back = match MemSurface::new(hwnd, width, height, "selection backing", "region selection") {
        Ok(resource) => resource,
        Err(err) => {
            // SAFETY: hwnd was created above and is destroyed before returning.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            return Err(err);
        }
    };
    let dim = match DimSource::new(hwnd) {
        Ok(resource) => resource,
        Err(err) => {
            // SAFETY: hwnd was created above and is destroyed before returning.
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            drop(back);
            return Err(err);
        }
    };
    let font_face = wide("Segoe UI");
    // SAFETY: creates GDI objects owned by guards on this stack; handles stay live until after the
    // window is destroyed below.
    let (font, border_brush, shadow_brush, badge_brush) = unsafe {
        let font = CreateFontW(
            15,
            0,
            0,
            0,
            FW_SEMIBOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH as u32) | (FF_SWISS as u32),
            font_face.as_ptr(),
        );
        let border_brush = CreateSolidBrush(rgb(235, 123, 62));
        let shadow_brush = CreateSolidBrush(rgb(0, 0, 0));
        let badge_brush = CreateSolidBrush(rgb(18, 20, 23));
        (
            GdiHandle(font),
            GdiHandle(border_brush),
            GdiHandle(shadow_brush),
            GdiHandle(badge_brush),
        )
    };
    if font.raw().is_null()
        || border_brush.raw().is_null()
        || shadow_brush.raw().is_null()
        || badge_brush.raw().is_null()
    {
        // SAFETY: hwnd was created above and is destroyed before returning; guards release any
        // partially-created GDI objects on drop.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        return Err("Could not create screen selection drawing resources".to_owned());
    }
    session.back_dc = back.dc;
    session.dim_dc = dim.surface.dc;
    session.font = font.raw();
    session.border_brush = border_brush.raw();
    session.shadow_brush = shadow_brush.raw();
    session.badge_brush = badge_brush.raw();

    // SAFETY: session fields now reference the live GDI resources above; all calls run on this
    // window's owning thread until the window is destroyed.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        if !super::overlay::activate_overlay_window(hwnd) {
            std::thread::sleep(std::time::Duration::from_millis(15));
            if !super::overlay::activate_overlay_window(hwnd) {
                let _ = DestroyWindow(hwnd);
                return Err("Could not focus the screen selection window".to_owned());
            }
        }

        let mut msg: MSG = std::mem::zeroed();
        loop {
            if (*session_ptr).done {
                break;
            }
            let result = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        // Never return while a live window still points at the stack-backed `session`.
        if IsWindow(hwnd) != 0 {
            let _ = DestroyWindow(hwnd);
        }
    }
    drop(badge_brush);
    drop(shadow_brush);
    drop(border_brush);
    drop(font);
    drop(dim);
    drop(back);

    let Some(selection) = session.result else {
        return Ok(None);
    };
    let (selected_width, selected_height, rgba) =
        crop_bgra_to_rgba(&session.pixels, width as u32, height as u32, selection)?;
    Ok(Some(RegionCapture::Rgba {
        width: selected_width,
        height: selected_height,
        rgba,
    }))
}
