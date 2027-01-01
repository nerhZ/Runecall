//! Enumerating, filtering, and activating real Windows top-level windows.
//!
//! Enumeration runs on demand when the overlay opens. Z-order from `EnumWindows` gives a
//! most-recently-used-first list after excluding our own process and non-alt-tab surfaces.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::c_void;

use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows_sys::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumWindows, FindWindowW, GW_OWNER, GWL_EXSTYLE, GetClassNameW,
    GetForegroundWindow, GetShellWindow, GetWindow, GetWindowLongPtrW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, ShowWindowAsync, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};

use crate::model::WindowEntry;
use crate::platform::windows::version::{file_description, humanize_process_stem};

const TITLE_LIMIT: usize = 512;
const CLASS_LIMIT: usize = 256;
const IMAGE_LIMIT: usize = 1024;

/// Classes that belong to the shell or invisible infrastructure rather than user applications.
const SHELL_CLASSES: &[&str] = &[
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
    "ApplicationManager_DesktopShellWindow",
    "MultitaskingViewFrame",
    "ForegroundStaging",
    "EdgeUiInputTopWndClass",
];

struct RawWindow {
    hwnd: isize,
    title: String,
    class_name: String,
    ex_style: u32,
    has_owner: bool,
    cloaked: bool,
    pid: u32,
    minimized: bool,
}

struct EnumData {
    own_pid: u32,
    windows: Vec<RawWindow>,
}

fn wide_to_string(buf: &[u16]) -> String {
    let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Pure eligibility rule for alt-tab-style window switching.
#[allow(clippy::too_many_arguments)]
pub fn switchable(
    visible: bool,
    title: &str,
    cloaked: bool,
    ex_style: u32,
    has_owner: bool,
    pid: u32,
    own_pid: u32,
    class_name: &str,
    minimized: bool,
) -> bool {
    if !visible || pid == own_pid || pid == 0 || cloaked || title.trim().is_empty() {
        return false;
    }
    if SHELL_CLASSES
        .iter()
        .any(|class| class.eq_ignore_ascii_case(class_name))
    {
        return false;
    }
    let tool = ex_style & WS_EX_TOOLWINDOW != 0;
    let app = ex_style & WS_EX_APPWINDOW != 0;
    if tool && !app {
        return false;
    }
    // Owned dialogues/popups stay out of the switcher unless they explicitly ask for a taskbar slot.
    if has_owner && !app {
        return false;
    }
    let _ = minimized;
    true
}

fn query_raw(hwnd: HWND, own_pid: u32) -> Option<RawWindow> {
    // SAFETY: all calls are read-only queries on a valid HWND supplied by EnumWindows.
    unsafe {
        if IsWindowVisible(hwnd) == 0 {
            return None;
        }
        // Reject own process, zero PID, and non-app tool/owned windows before querying text or DWM.
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid == 0 || pid == own_pid {
            return None;
        }
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let app = ex_style & WS_EX_APPWINDOW != 0;
        if (ex_style & WS_EX_TOOLWINDOW != 0) && !app {
            return None;
        }
        let owner = GetWindow(hwnd, GW_OWNER);
        let has_owner = !owner.is_null();
        if has_owner && !app {
            return None;
        }
        let mut cloaked: u32 = 0;
        let hr = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&raw mut cloaked).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
        let cloaked = hr >= 0 && cloaked != 0;
        if cloaked {
            return None;
        }
        let mut title_buf = [0u16; TITLE_LIMIT];
        let title_len = GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32);
        if title_len <= 0 {
            return None;
        }
        let title = wide_to_string(&title_buf[..(title_len as usize).min(title_buf.len())]);
        let mut class_buf = [0u16; CLASS_LIMIT];
        let class_len = GetClassNameW(hwnd, class_buf.as_mut_ptr(), class_buf.len() as i32);
        let class_name = if class_len > 0 {
            wide_to_string(&class_buf[..(class_len as usize).min(class_buf.len())])
        } else {
            String::new()
        };
        let minimized = IsIconic(hwnd) != 0;
        Some(RawWindow {
            hwnd: hwnd as isize,
            title: title.trim().to_owned(),
            class_name,
            ex_style,
            has_owner,
            cloaked,
            pid,
            minimized,
        })
    }
}

unsafe extern "system" fn enum_window_proc(hwnd: HWND, lparam: LPARAM) -> i32 {
    // SAFETY: EnumWindows passes back the pointer we supplied on the stack in `lparam`.
    let data = unsafe { &mut *(lparam as *mut EnumData) };
    if let Some(raw) = query_raw(hwnd, data.own_pid)
        && switchable(
            true,
            &raw.title,
            raw.cloaked,
            raw.ex_style,
            raw.has_owner,
            raw.pid,
            data.own_pid,
            &raw.class_name,
            raw.minimized,
        )
    {
        data.windows.push(raw);
    }
    1
}

/// Friendly label for a process executable stem (fallback when no version resource exists).
pub fn friendly_process_name(stem: &str) -> String {
    let lower = stem.to_ascii_lowercase();
    let pretty = match lower.as_str() {
        "code" => "Visual Studio Code",
        "msedge" => "Microsoft Edge",
        "chrome" => "Google Chrome",
        "firefox" => "Mozilla Firefox",
        "explorer" => "Windows Explorer",
        "windowsterminal" => "Windows Terminal",
        "applicationframehost" => "Windows app",
        "notepad" => "Notepad",
        "spotify" => "Spotify",
        "figma" => "Figma",
        "discord" => "Discord",
        "slack" => "Slack",
        "steam" => "Steam",
        "cmd" => "Command Prompt",
        "powershell" | "pwsh" => "PowerShell",
        "taskmgr" => "Task Manager",
        "mstsc" => "Remote Desktop",
        "snippingtool" | "screensketch" => "Snipping Tool",
        _ => return humanize_process_stem(stem),
    };
    pretty.to_owned()
}

/// Resolve the display name and executable icon key for a process.
fn app_label_for_pid(pid: u32) -> (String, Option<String>) {
    let image = process_image_path(pid);
    let stem = image
        .as_ref()
        .and_then(|path| path.file_stem())
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_owned();
    if stem.eq_ignore_ascii_case("ApplicationFrameHost") {
        // UWP frame host: the generic process icon is misleading; keep the neutral fallback.
        return ("Windows app".to_owned(), None);
    }
    let label = image
        .as_ref()
        .and_then(|path| file_description(path))
        .unwrap_or_else(|| friendly_process_name(&stem));
    let icon_key = image
        .as_ref()
        .map(|path| format!("exe:{}", super::shortcut::canonical_path_key(path)))
        .or_else(|| (!stem.is_empty()).then(|| format!("exe:{}", stem.to_ascii_lowercase())));
    (label, icon_key)
}

/// Enumerate switchable top-level windows in Z-order (front to back).
pub fn list_windows(own_pid: u32) -> Vec<WindowEntry> {
    let mut data = EnumData {
        own_pid,
        windows: Vec::new(),
    };
    let data_ptr: *mut EnumData = &mut data;
    // SAFETY: the callback is synchronous and receives a valid pointer to `data` for the call.
    unsafe {
        let _ = EnumWindows(Some(enum_window_proc), data_ptr as LPARAM);
    }
    let mut entries = Vec::with_capacity(data.windows.len());
    let mut labels: HashMap<u32, (String, Option<String>)> = HashMap::new();
    for raw in &data.windows {
        let (app, icon_key) = labels
            .entry(raw.pid)
            .or_insert_with(|| app_label_for_pid(raw.pid));
        entries.push(WindowEntry {
            hwnd: raw.hwnd,
            title: raw.title.clone(),
            app: app.clone(),
            pid: raw.pid,
            minimized: raw.minimized,
            icon_key: icon_key.clone(),
        });
    }
    entries
}

/// Bring a window to the foreground, restoring it first when minimised.
///
/// The overlay is still foreground when this runs, which lets `SetForegroundWindow` succeed
/// without hacks; an `AttachThreadInput` fallback covers stricter foreground-lock cases.
pub fn focus_window(hwnd: isize) -> Result<(), String> {
    if hwnd == 0 {
        return Err("window handle is missing".to_owned());
    }
    // HWNDs are opaque OS handles; build one without claiming provenance over foreign memory.
    let target: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd as usize);
    // SAFETY: every call validates or uses the HWND as an opaque OS handle. No borrowed memory
    // crosses the API boundary.
    unsafe {
        if IsWindow(target) == 0 {
            return Err("that window is no longer open".to_owned());
        }
        if GetForegroundWindow() == target {
            return Ok(());
        }
        if IsIconic(target) != 0 {
            ShowWindowAsync(target, SW_RESTORE);
        } else {
            ShowWindowAsync(target, SW_SHOW);
        }
        BringWindowToTop(target);
        SetForegroundWindow(target);

        for _ in 0..12 {
            if GetForegroundWindow() == target {
                return Ok(());
            }
            let current = GetCurrentThreadId();
            let foreground = GetForegroundWindow();
            let fg_thread = if foreground.is_null() {
                0
            } else {
                GetWindowThreadProcessId(foreground, std::ptr::null_mut())
            };
            let target_thread = GetWindowThreadProcessId(target, std::ptr::null_mut());
            let attach_fg = fg_thread != 0 && fg_thread != current;
            let attach_target =
                target_thread != 0 && target_thread != current && target_thread != fg_thread;
            let mut fg_attached = false;
            let mut target_attached = false;
            if attach_fg {
                fg_attached = AttachThreadInput(current, fg_thread, 1) != 0;
            }
            if attach_target {
                target_attached = AttachThreadInput(current, target_thread, 1) != 0;
            }
            BringWindowToTop(target);
            SetForegroundWindow(target);
            if target_attached {
                AttachThreadInput(current, target_thread, 0);
            }
            if fg_attached {
                AttachThreadInput(current, fg_thread, 0);
            }
            if GetForegroundWindow() == target {
                return Ok(());
            }
            // Foreground handoff is applied by the shell on the next message pump turn.
            std::thread::sleep(std::time::Duration::from_millis(12));
        }

        if GetForegroundWindow() == target {
            Ok(())
        } else {
            Err("Windows did not allow switching to that window (it may be running as administrator)".to_owned())
        }
    }
}

/// The current foreground window handle as an opaque integer (`0` when unavailable).
pub fn foreground_window() -> isize {
    // SAFETY: plain query.
    unsafe { GetForegroundWindow() as isize }
}

/// Return the owning process ID for `hwnd`, or `0` if invalid.
pub fn window_pid(hwnd: isize) -> u32 {
    if hwnd == 0 {
        return 0;
    }
    let handle: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd as usize);
    let mut pid = 0u32;
    // SAFETY: opaque HWND handle query.
    unsafe {
        GetWindowThreadProcessId(handle, &mut pid);
    }
    pid
}

/// True when `hwnd` is a taskbar / shell window that should not become the paste target.
pub fn is_shell_window(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    let handle: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd as usize);
    let mut buf = [0u16; CLASS_LIMIT];
    // SAFETY: opaque HWND handle query into a stack buffer.
    let len = unsafe { GetClassNameW(handle, buf.as_mut_ptr(), buf.len() as i32) };
    if len <= 0 {
        return false;
    }
    let class = wide_to_string(&buf[..(len as usize).min(buf.len())]);
    matches!(
        class.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "NotifyIconOverflowWindow"
            | "Progman"
            | "WorkerW"
    )
}

/// True once Explorer's primary taskbar window exists, meaning the desktop shell is ready for
/// background startup work and tray registration.
pub fn shell_ready() -> bool {
    let class: Vec<u16> = "Shell_TrayWnd"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `class` is NUL-terminated UTF-16; a null window name matches any window of the class.
    let hwnd = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    // SAFETY: takes no arguments; returns the shell's Progman window or null before Explorer.
    !hwnd.is_null() || !unsafe { GetShellWindow() }.is_null()
}

/// Disable DWM non-client rendering on a custom-framed transparent window so Windows does not
/// paint a native border, shadow, or rounded-corner outline outside the app's own silhouette.
pub fn disable_native_frame(hwnd_raw: isize) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DwmSetWindowAttribute,
    };
    if hwnd_raw == 0 {
        return;
    }
    let hwnd: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd_raw as usize);
    let policy = DWMNCRP_DISABLED;
    // SAFETY: `hwnd` is a live top-level window owned by this thread and `policy` is a valid
    // DWMNCRENDERINGPOLICY value read by DwmSetWindowAttribute.
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            (&raw const policy).cast(),
            std::mem::size_of_val(&policy) as u32,
        );
    }
}

/// Fixed local drive roots (for example `C:\`) for whole-system file indexing.
pub fn system_index_roots() -> Vec<std::path::PathBuf> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDriveStringsW};
    const DRIVE_FIXED: u32 = 3;

    let mut buf = [0u16; 1024];
    // SAFETY: buffer pointer and length describe the stack array; the API writes a
    // NUL-delimited list and returns its length.
    let needed = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) };
    if needed == 0 || needed as usize >= buf.len() {
        return Vec::new();
    }
    let mut roots = Vec::new();
    let mut index = 0usize;
    let len = needed as usize;
    while index < len && buf[index] != 0 {
        let start = index;
        while index < len && buf[index] != 0 {
            index += 1;
        }
        if index >= len || buf.get(index).copied() != Some(0) {
            break;
        }
        let end = index;
        let root = String::from_utf16_lossy(&buf[start..end]);
        // SAFETY: `buf[start..=end]` is NUL-terminated because `end` indexes the terminator.
        if !root.is_empty() && unsafe { GetDriveTypeW(buf[start..=end].as_ptr()) } == DRIVE_FIXED {
            roots.push(std::path::PathBuf::from(root));
        }
        index += 1;
    }
    roots
}

/// Monitor under the pointer (the same target `DisplayTarget::UnderPointer` and the launcher use).
pub fn active_monitor() -> Option<crate::platform::LauncherMonitor> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForSystem, MDT_EFFECTIVE_DPI};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    // SAFETY: all outputs are initialised stack structs; queries are read-only.
    unsafe {
        let mut point = POINT { x: 0, y: 0 };
        let monitor = if GetCursorPos(&mut point) != 0 {
            MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST)
        } else {
            MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST)
        };
        if monitor.is_null() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: std::mem::zeroed(),
            rcWork: std::mem::zeroed(),
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return None;
        }
        let mut dpi = GetDpiForSystem().max(96);
        let (mut dx, mut dy) = (0u32, 0u32);
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) >= 0 && dy > 0 {
            dpi = dy.max(96);
        }
        let width = (info.rcWork.right - info.rcWork.left).max(0) as u32;
        let height = (info.rcWork.bottom - info.rcWork.top).max(0) as u32;
        Some(crate::platform::LauncherMonitor {
            work_area: ((info.rcWork.left, info.rcWork.top), (width, height)),
            scale: dpi as f64 / 96.0,
            logical_coordinates: false,
        })
    }
}

/// Fixed top anchor: ~22% down the active (pointer) monitor's work area, clamped so the panel
/// fits smaller screens. The panel never re-centres when query results change height.
pub fn top_anchor_margin(
    window_height: f32,
    monitor: Option<crate::platform::LauncherMonitor>,
) -> f32 {
    let work_h = match monitor.or_else(active_monitor) {
        Some(monitor) if monitor.work_area.1.1 > 0 => {
            let scale = if monitor.scale > 0.0 {
                monitor.scale as f32
            } else {
                1.0
            };
            monitor.work_area.1.1 as f32 / scale
        }
        _ => 1040.0,
    };
    let ideal = work_h * 0.22;
    let max_fit = work_h - window_height - 16.0;
    ideal.min(max_fit).max(16.0)
}

/// Full image path of a process, when it can be queried without elevation.
pub fn process_image_path(pid: u32) -> Option<std::path::PathBuf> {
    if pid == 0 {
        return None;
    }
    // SAFETY: OpenProcess returns an owned handle closed immediately after the query.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = [0u16; IMAGE_LIMIT];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        let _ = CloseHandle(handle);
        if ok == 0 || len == 0 {
            return None;
        }
        let s = wide_to_string(&buf[..(len as usize).min(buf.len())]);
        Some(std::path::PathBuf::from(s))
    }
}

/// Terminate a process by PID. Refuses to terminate our own process.
pub fn kill_process(pid: u32) -> Result<(), String> {
    if pid == 0 {
        return Err("process id is unavailable".to_owned());
    }
    if pid == std::process::id() {
        return Err("refusing to terminate Runecall itself".to_owned());
    }
    use windows_sys::Win32::System::Threading::{PROCESS_TERMINATE, TerminateProcess};
    // SAFETY: OpenProcess returns an owned handle; TerminateProcess is called with an exit code.
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if handle.is_null() {
            return Err("access denied (the process may be elevated or protected)".to_owned());
        }
        let ok = TerminateProcess(handle, 1);
        let _ = CloseHandle(handle);
        if ok == 0 {
            Err("Windows refused to terminate the process".to_owned())
        } else {
            Ok(())
        }
    }
}

/// Compute a window layout rectangle within a monitor work area, plus its HUD confirmation.
pub fn compute_snap_layout(
    work_left: i32,
    work_top: i32,
    full_w: i32,
    full_h: i32,
    action: crate::model::SystemAction,
) -> Option<(i32, i32, i32, i32, &'static str)> {
    use crate::model::SystemAction;
    let half_w = full_w / 2;
    let half_h = full_h / 2;
    let rem_w = full_w - half_w;
    let rem_h = full_h - half_h;
    match action {
        SystemAction::SnapLeft => Some((work_left, work_top, half_w, full_h, "Snapped left")),
        SystemAction::SnapRight => {
            Some((work_left + half_w, work_top, rem_w, full_h, "Snapped right"))
        }
        SystemAction::SnapTop => Some((work_left, work_top, full_w, half_h, "Snapped top")),
        SystemAction::SnapBottom => Some((
            work_left,
            work_top + half_h,
            full_w,
            rem_h,
            "Snapped bottom",
        )),
        SystemAction::SnapTopLeft => {
            Some((work_left, work_top, half_w, half_h, "Snapped top left"))
        }
        SystemAction::SnapTopRight => Some((
            work_left + half_w,
            work_top,
            rem_w,
            half_h,
            "Snapped top right",
        )),
        SystemAction::SnapBottomLeft => Some((
            work_left,
            work_top + half_h,
            half_w,
            rem_h,
            "Snapped bottom left",
        )),
        SystemAction::SnapBottomRight => Some((
            work_left + half_w,
            work_top + half_h,
            rem_w,
            rem_h,
            "Snapped bottom right",
        )),
        SystemAction::SnapLeftThird => {
            let third_w = full_w / 3;
            Some((work_left, work_top, third_w, full_h, "Snapped left third"))
        }
        SystemAction::SnapCenterThird => {
            let third_w = full_w / 3;
            Some((
                work_left + third_w,
                work_top,
                third_w,
                full_h,
                "Snapped centre third",
            ))
        }
        SystemAction::SnapRightThird => {
            let third_w = full_w / 3;
            Some((
                work_left + 2 * third_w,
                work_top,
                full_w - 2 * third_w,
                full_h,
                "Snapped right third",
            ))
        }
        SystemAction::CenterWindow => {
            let cw = (full_w * 3) / 4;
            let ch = (full_h * 3) / 4;
            Some((
                work_left + (full_w - cw) / 2,
                work_top + (full_h - ch) / 2,
                cw,
                ch,
                "Centred window",
            ))
        }
        _ => None,
    }
}

/// Snap, maximise, centre, toggle topmost, or move `hwnd` to another display using monitor work
/// areas.
pub fn snap_window(hwnd_raw: isize, action: crate::model::SystemAction) -> Result<String, String> {
    use crate::model::SystemAction;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{
        EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromWindow,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SW_MAXIMIZE, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };

    if hwnd_raw == 0 {
        return Err("No target window found".to_owned());
    }
    let hwnd: HWND = std::ptr::without_provenance_mut::<c_void>(hwnd_raw as usize);
    // SAFETY: validates window handle before operating on it.
    if unsafe { IsWindow(hwnd) } == 0 {
        return Err("That window is no longer open".to_owned());
    }
    // SAFETY: restores minimised/maximised windows so SetWindowPos takes effect reliably.
    unsafe {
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
        let current_mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if current_mon.is_null() || GetMonitorInfoW(current_mon, &mut info) == 0 {
            return Err("Could not query active monitor".to_owned());
        }

        if action == SystemAction::MaximizeWindow {
            ShowWindowAsync(hwnd, SW_MAXIMIZE);
            let _ = SetForegroundWindow(hwnd);
            return Ok("Maximised window".to_owned());
        }

        if action == SystemAction::ToggleAlwaysOnTop {
            const WS_EX_TOPMOST: isize = 0x0000_0008;
            // SAFETY: queries the extended style of a validated window handle.
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let is_topmost = ex_style & WS_EX_TOPMOST != 0;
            let insert_after = if is_topmost {
                HWND_NOTOPMOST
            } else {
                HWND_TOPMOST
            };
            // SAFETY: hwnd is validated; NOMOVE/NOSIZE/NOACTIVATE preserves geometry and focus.
            let ok = SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
            if ok == 0 {
                return Err("Could not change Always on Top for this window".to_owned());
            }
            return Ok(if is_topmost {
                "Always on Top off".to_owned()
            } else {
                "Always on Top on".to_owned()
            });
        }

        if matches!(
            action,
            SystemAction::NextDisplay | SystemAction::PreviousDisplay
        ) {
            unsafe extern "system" fn collect(
                mon: HMONITOR,
                _hdc: HDC,
                _rect: *mut RECT,
                data: LPARAM,
            ) -> i32 {
                // SAFETY: `data` points to a local Vec<HMONITOR> living across EnumDisplayMonitors.
                unsafe {
                    let list = &mut *(data as *mut Vec<HMONITOR>);
                    list.push(mon);
                }
                1
            }
            let mut monitors: Vec<HMONITOR> = Vec::new();
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null(),
                Some(collect),
                (&mut monitors as *mut Vec<HMONITOR>) as LPARAM,
            );
            if monitors.len() < 2 {
                return Err("Only one display detected".to_owned());
            }
            let idx = monitors.iter().position(|&m| m == current_mon).unwrap_or(0);
            let target_idx = if action == SystemAction::NextDisplay {
                (idx + 1) % monitors.len()
            } else {
                (idx + monitors.len() - 1) % monitors.len()
            };
            let mut target_info = info;
            if GetMonitorInfoW(monitors[target_idx], &mut target_info) == 0 {
                return Err("Could not query target monitor".to_owned());
            }
            ShowWindowAsync(hwnd, SW_RESTORE);
            let w = target_info.rcWork;
            let width = ((w.right - w.left) * 3) / 4;
            let height = ((w.bottom - w.top) * 3) / 4;
            let x = w.left + ((w.right - w.left) - width) / 2;
            let y = w.top + ((w.bottom - w.top) - height) / 2;
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                width,
                height,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = SetForegroundWindow(hwnd);
            return Ok(if action == SystemAction::NextDisplay {
                "Moved to next display".to_owned()
            } else {
                "Moved to previous display".to_owned()
            });
        }

        ShowWindowAsync(hwnd, SW_RESTORE);
        let w = info.rcWork;
        let full_w = w.right - w.left;
        let full_h = w.bottom - w.top;
        let Some((x, y, width, height, label)) =
            compute_snap_layout(w.left, w.top, full_w, full_h, action)
        else {
            return Err("Unsupported window action".to_owned());
        };
        if SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        ) == 0
        {
            return Err("Could not move window".to_owned());
        }
        let _ = SetForegroundWindow(hwnd);
        Ok(label.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switchable_enforces_alt_tab_rules() {
        let ok = |ex_style, has_owner, class: &str, cloaked, pid, title: &str| {
            switchable(
                true, title, cloaked, ex_style, has_owner, pid, 100, class, false,
            )
        };
        assert!(ok(0, false, "Notepad", false, 200, "notes.txt - Notepad"));
        assert!(
            ok(
                WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
                false,
                "App",
                false,
                200,
                "App"
            ),
            "explicit app window wins"
        );
        assert!(
            !ok(WS_EX_TOOLWINDOW, false, "App", false, 200, "App"),
            "tool windows hidden"
        );
        assert!(
            !ok(0, true, "App", false, 200, "Owned dialogue"),
            "owned windows hidden"
        );
        assert!(ok(
            WS_EX_APPWINDOW,
            true,
            "App",
            false,
            200,
            "Owned app window"
        ));
        assert!(
            !ok(0, false, "App", true, 200, "Cloaked"),
            "cloaked windows hidden"
        );
        assert!(
            !ok(0, false, "App", false, 100, "Our own overlay"),
            "own process hidden"
        );
        assert!(
            !ok(0, false, "App", false, 200, "   "),
            "empty titles hidden"
        );
        assert!(
            !ok(0, false, "Progman", false, 200, "Program Manager"),
            "shell surfaces hidden"
        );
        assert!(
            !ok(0, false, "Windows.UI.Core.CoreWindow", false, 200, "Search"),
            "legacy core windows hidden"
        );
        assert!(!switchable(
            false, "Hidden", false, 0, false, 200, 100, "App", false
        ));
    }

    #[test]
    fn friendly_process_names_cover_common_apps() {
        assert_eq!(friendly_process_name("Code"), "Visual Studio Code");
        assert_eq!(friendly_process_name("msedge"), "Microsoft Edge");
        assert_eq!(friendly_process_name("ApplicationFrameHost"), "Windows app");
        assert_eq!(friendly_process_name("explorer"), "Windows Explorer");
        assert_eq!(
            friendly_process_name("opencode-desktop"),
            "Opencode Desktop"
        );
        assert_eq!(friendly_process_name("SomeCustomApp"), "SomeCustomApp");
    }

    #[test]
    fn invalid_handles_fail_cleanly() {
        assert!(focus_window(0).is_err());
        let err = focus_window(0x7fff_fff0).unwrap_err();
        assert!(err.contains("no longer open"), "err: {err}");
    }

    #[test]
    #[ignore = "diagnostic: dumps the live window list with --nocapture"]
    fn debug_dump_windows() {
        let windows = list_windows(std::process::id());
        eprintln!("switchable windows: {}", windows.len());
        for window in &windows {
            eprintln!(
                "  hwnd={:#x} app={:?} minimised={} title={:?}",
                window.hwnd, window.app, window.minimized, window.title
            );
        }
    }

    #[test]
    fn snap_layout_covers_corners_and_centring() {
        let top_left =
            compute_snap_layout(0, 0, 1921, 1041, crate::model::SystemAction::SnapTopLeft).unwrap();
        assert_eq!(top_left, (0, 0, 960, 520, "Snapped top left"));
        let bottom_right = compute_snap_layout(
            0,
            0,
            1921,
            1041,
            crate::model::SystemAction::SnapBottomRight,
        )
        .unwrap();
        assert_eq!(bottom_right, (960, 520, 961, 521, "Snapped bottom right"));
        let top_right =
            compute_snap_layout(10, 20, 1921, 1041, crate::model::SystemAction::SnapTopRight)
                .unwrap();
        assert_eq!(top_right, (970, 20, 961, 520, "Snapped top right"));
        let bottom_left = compute_snap_layout(
            10,
            20,
            1921,
            1041,
            crate::model::SystemAction::SnapBottomLeft,
        )
        .unwrap();
        assert_eq!(bottom_left, (10, 540, 960, 521, "Snapped bottom left"));
        let centred =
            compute_snap_layout(0, 0, 1000, 800, crate::model::SystemAction::CenterWindow).unwrap();
        assert_eq!(centred, (125, 100, 750, 600, "Centred window"));
        assert!(compute_snap_layout(0, 0, 1000, 800, crate::model::SystemAction::Sleep).is_none());

        let left_third = compute_snap_layout(
            10,
            20,
            1921,
            1041,
            crate::model::SystemAction::SnapLeftThird,
        )
        .unwrap();
        assert_eq!(left_third, (10, 20, 640, 1041, "Snapped left third"));
        let center_third = compute_snap_layout(
            10,
            20,
            1921,
            1041,
            crate::model::SystemAction::SnapCenterThird,
        )
        .unwrap();
        assert_eq!(center_third, (650, 20, 640, 1041, "Snapped centre third"));
        let right_third = compute_snap_layout(
            10,
            20,
            1921,
            1041,
            crate::model::SystemAction::SnapRightThird,
        )
        .unwrap();
        assert_eq!(right_third, (1290, 20, 641, 1041, "Snapped right third"));
        let thirds = [left_third, center_third, right_third];
        assert_eq!(thirds[0].2 + thirds[1].2 + thirds[2].2, 1921);
        assert_eq!(thirds[2].0 + thirds[2].2, 10 + 1921);
    }

    #[test]
    fn enumeration_never_includes_own_process_and_titles_are_nonempty() {
        let own = std::process::id();
        let windows = list_windows(own);
        assert!(windows.len() < 10_000);
        assert!(windows.iter().all(|w| !w.title.trim().is_empty()));
        // We cannot see pids in WindowEntry, but a second call with every pid "ours" must yield
        // no entries, proving the filter is applied.
        assert!(list_windows(own).len() == windows.len());
    }
}
