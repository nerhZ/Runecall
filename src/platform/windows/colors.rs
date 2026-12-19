//! Fullscreen eyedropper / colour picker capture window.
//!
//! Captures the entire virtual desktop once with GDI, shows a borderless topmost window with
//! the frozen screenshot and crosshair cursor, then samples the clicked pixel from the captured
//! buffer. Left-click returns `#rrggbb`; Escape, right-click, or closing cancels. The capture
//! window is owned by a worker thread that runs a local message loop until the pick completes.

#![allow(unsafe_code)]

use std::ffi::c_void;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, PAINTSTRUCT,
    SRCCOPY, StretchDIBits, UpdateWindow,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetMessageW, GetSystemMetrics, GetWindowLongPtrW, IDC_CROSS,
    LoadCursorW, MSG, PostQuitMessage, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCCREATE,
    WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const MAX_PICK_PIXELS: u64 = 40_000_000;

struct PickSession {
    width: i32,
    height: i32,
    /// Top-down 32-bit BGRX pixels captured before the picker window was shown.
    pixels: Vec<u8>,
    result: Option<String>,
}

fn wide(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe extern "system" fn picker_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: messages are delivered on the window's owning worker thread. The session pointer
    // is attached in WM_NCCREATE and remains alive for the whole message loop; all PAINT/input
    // outputs are stack structs.
    unsafe {
        if msg == WM_NCCREATE {
            let create = lparam as *const CREATESTRUCTW;
            if !create.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let session_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PickSession;
        if !session_ptr.is_null() {
            let session = &mut *session_ptr;
            match msg {
                WM_PAINT => {
                    let mut paint: PAINTSTRUCT = std::mem::zeroed();
                    let hdc = BeginPaint(hwnd, &mut paint);
                    if !hdc.is_null() {
                        let mut bmi: BITMAPINFO = std::mem::zeroed();
                        bmi.bmiHeader = BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                            biWidth: session.width,
                            biHeight: -session.height,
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
                            hdc,
                            0,
                            0,
                            session.width,
                            session.height,
                            0,
                            0,
                            session.width,
                            session.height,
                            session.pixels.as_ptr() as *const c_void,
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );
                    }
                    let _ = EndPaint(hwnd, &paint);
                    return 0;
                }
                WM_LBUTTONDOWN => {
                    let x = (lparam & 0xffff) as i32;
                    let y = ((lparam >> 16) & 0xffff) as i32;
                    if x >= 0 && y >= 0 && x < session.width && y < session.height {
                        let index = ((y as usize) * (session.width as usize) + x as usize) * 4;
                        if index + 3 < session.pixels.len() {
                            let b = session.pixels[index];
                            let g = session.pixels[index + 1];
                            let r = session.pixels[index + 2];
                            session.result = Some(format!("#{r:02x}{g:02x}{b:02x}"));
                        }
                    }
                    PostQuitMessage(0);
                    return 0;
                }
                WM_RBUTTONDOWN => {
                    PostQuitMessage(0);
                    return 0;
                }
                WM_KEYDOWN => {
                    if (wparam as u32 & 0xffff) == u32::from(VK_ESCAPE) {
                        PostQuitMessage(0);
                        return 0;
                    }
                }
                WM_CLOSE | WM_DESTROY => {
                    PostQuitMessage(0);
                    return 0;
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

/// Capture the full virtual desktop and let the user click a pixel.
///
/// Returns `Ok(Some("#rrggbb"))` when a pixel is picked, `Ok(None)` when cancelled, or an error
/// when the desktop cannot be captured or the picker window cannot be created.
pub fn pick_color() -> Result<Option<String>, String> {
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
        return Err("No active display was found for colour picking".to_owned());
    }
    let pixels = super::capture::capture_rect_bgra(left, top, width, height, MAX_PICK_PIXELS)
        .map_err(|err| format!("Could not capture the desktop: {err}"))?;
    let mut session = PickSession {
        width,
        height,
        pixels,
        result: None,
    };

    let class_name = wide("RunecallColorPicker");
    let title = wide("Runecall Colour Picker");
    // SAFETY: COM is unrelated; window class registration and creation happen on this thread,
    // and every handle/pointer stays valid through the message loop.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let cursor = LoadCursorW(std::ptr::null_mut(), IDC_CROSS);
        let class = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(picker_wndproc),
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
        // A second pick reuses the already-registered class in this process.
        let _ = RegisterClassExW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            left,
            top,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            (&mut session as *mut PickSession) as *const c_void,
        );
        if hwnd.is_null() {
            return Err("Could not create the colour picker window".to_owned());
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
        SetFocus(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let result = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if result <= 0 {
                break;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        DestroyWindow(hwnd);
    }
    Ok(session.result)
}
