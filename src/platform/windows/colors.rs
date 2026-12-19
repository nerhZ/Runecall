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
use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetActiveWindow, SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW,
    DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, GetWindowThreadProcessId, IDC_CROSS, IsWindow,
    LoadCursorW, MSG, RegisterClassExW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
    SM_YVIRTUALSCREEN, SW_SHOW, SetForegroundWindow, SetWindowLongPtrW, ShowWindow,
    TranslateMessage, WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_NCCREATE, WM_NCDESTROY,
    WM_PAINT, WM_RBUTTONDOWN, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

const MAX_PICK_PIXELS: u64 = 40_000_000;

struct PickSession {
    width: i32,
    height: i32,
    /// Top-down 32-bit BGRX pixels captured before the picker window was shown.
    pixels: Vec<u8>,
    result: Option<String>,
    /// Set by `WM_DESTROY` so the message loop exits without relying on `WM_QUIT`.
    done: bool,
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
    // SAFETY: messages are delivered on the window's owning worker thread. `PickSession` lives on
    // the caller's stack until the message loop exits. Access it through the raw pointer only in
    // short, non-reentrant scopes so nested dispatch (for example from BeginPaint or
    // DestroyWindow) never aliases an outstanding Rust reference.
    unsafe {
        if msg == WM_NCCREATE {
            let create = lparam as *const CREATESTRUCTW;
            if !create.is_null() {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, (*create).lpCreateParams as isize);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let session_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut PickSession;
        if session_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        match msg {
            WM_NCDESTROY => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
            WM_PAINT => {
                // Copy scalar fields and the pixel base pointer before any Win32 call that can
                // synchronously dispatch another message.
                let width = (*session_ptr).width;
                let height = (*session_ptr).height;
                let pixels = (*session_ptr).pixels.as_ptr();
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut paint);
                if !hdc.is_null() {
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
                    StretchDIBits(
                        hdc,
                        0,
                        0,
                        width,
                        height,
                        0,
                        0,
                        width,
                        height,
                        pixels as *const c_void,
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
                let _ = EndPaint(hwnd, &paint);
                0
            }
            WM_LBUTTONDOWN => {
                let x = (lparam & 0xffff) as i32;
                let y = ((lparam >> 16) & 0xffff) as i32;
                let width = (*session_ptr).width;
                let height = (*session_ptr).height;
                let pixel_count = (*session_ptr).pixels.len() / 4;
                let picked = if x >= 0 && y >= 0 && x < width && y < height {
                    let pixel_index = (y as usize) * (width as usize) + x as usize;
                    if pixel_index < pixel_count {
                        let offset = pixel_index * 4;
                        let base = (*session_ptr).pixels.as_ptr();
                        // SAFETY: `offset + 3` is inside the captured buffer checked above.
                        let b = *base.add(offset);
                        let g = *base.add(offset + 1);
                        let r = *base.add(offset + 2);
                        Some(format!("#{r:02x}{g:02x}{b:02x}"))
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(hex) = picked {
                    (*session_ptr).result = Some(hex);
                }
                let _ = DestroyWindow(hwnd);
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

fn activate_picker(hwnd: HWND) -> bool {
    // SAFETY: all calls are read-only thread/window queries or standard activation calls for the
    // live HWND created by the picker worker. AttachThreadInput is detached immediately.
    unsafe {
        let foreground = GetForegroundWindow();
        let foreground_thread = if foreground.is_null() {
            0
        } else {
            GetWindowThreadProcessId(foreground, std::ptr::null_mut())
        };
        let current_thread = GetCurrentThreadId();
        let attached = foreground_thread != 0
            && foreground_thread != current_thread
            && AttachThreadInput(current_thread, foreground_thread, 1) != 0;
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetActiveWindow(hwnd);
        let _ = SetFocus(hwnd);
        if attached {
            let _ = AttachThreadInput(current_thread, foreground_thread, 0);
        }
        GetForegroundWindow() == hwnd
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
        done: false,
    };

    let class_name = wide("RunecallColorPicker");
    let title = wide("Runecall Colour Picker");
    let session_ptr = std::ptr::addr_of_mut!(session);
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
            session_ptr.cast_const().cast::<c_void>(),
        );
        if hwnd.is_null() {
            return Err("Could not create the colour picker window".to_owned());
        }
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        if !activate_picker(hwnd) {
            // Foreground activation can lose a race immediately after showing; retry once.
            std::thread::sleep(std::time::Duration::from_millis(15));
            if !activate_picker(hwnd) {
                let _ = DestroyWindow(hwnd);
                return Err("Could not focus the colour picker window".to_owned());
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
    Ok(session.result)
}
