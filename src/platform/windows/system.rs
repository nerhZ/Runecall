//! Windows system actions (power, Recycle Bin, dark mode, mute, DNS, settings, local IP).

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::net::UdpSocket;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use windows::Win32::Foundation::{VARIANT_FALSE, VARIANT_TRUE};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::TaskScheduler::{
    IExecAction, ILogonTrigger, ITaskFolder, ITaskService, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE,
    TASK_INSTANCES_IGNORE_NEW, TASK_LOGON_INTERACTIVE_TOKEN, TASK_RUNLEVEL_LUA, TASK_TRIGGER_LOGON,
    TaskScheduler,
};
use windows::Win32::System::Variant::VARIANT;
use windows::core::{BSTR, Interface};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetSuspendState,
    SetThreadExecutionState,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ, RegCloseKey, RegDeleteValueW,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::Shutdown::{EWX_LOGOFF, ExitWindowsEx, LockWorkStation};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_VOLUME_MUTE,
};
use windows_sys::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
};

use crate::model::SystemAction;
use crate::platform::windows::shell::{shell_open, system_binary};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn wide(value: &str) -> Vec<u16> {
    OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Run a Windows system action and return a short HUD confirmation message on success.
pub fn run(action: SystemAction) -> Result<String, String> {
    match action {
        SystemAction::LockScreen => {
            // SAFETY: takes no pointers or handles.
            let ok = unsafe { LockWorkStation() };
            if ok != 0 {
                Ok("Locked screen".to_owned())
            } else {
                Err("Could not lock screen".to_owned())
            }
        }
        SystemAction::Sleep => {
            // SAFETY: `SetSuspendState(false, false, false)` requests standard sleep (not hibernate).
            let ok = unsafe { SetSuspendState(false, false, false) };
            if ok {
                Ok("Sleeping…".to_owned())
            } else {
                Err("Could not enter sleep".to_owned())
            }
        }
        SystemAction::Hibernate => {
            // SAFETY: `SetSuspendState(true, false, false)` requests hibernate.
            let ok = unsafe { SetSuspendState(true, false, false) };
            if ok {
                Ok("Hibernating.".to_owned())
            } else {
                Err("Could not hibernate".to_owned())
            }
        }
        SystemAction::SignOut => {
            // SAFETY: takes no pointers; EWX_LOGOFF signs the current user out.
            let ok = unsafe { ExitWindowsEx(EWX_LOGOFF, 0) };
            if ok != 0 {
                Ok("Signing out.".to_owned())
            } else {
                Err("Could not sign out".to_owned())
            }
        }
        SystemAction::ToggleKeepAwake => {
            Err("Keep Awake must run through RealHost::run_system_action".to_owned())
        }
        SystemAction::Restart => {
            spawn_hidden(&system_binary(r"System32\shutdown.exe"), &["/r", "/t", "0"])?;
            Ok("Restarting…".to_owned())
        }
        SystemAction::ShutDown => {
            spawn_hidden(&system_binary(r"System32\shutdown.exe"), &["/s", "/t", "0"])?;
            Ok("Shutting down…".to_owned())
        }
        SystemAction::EmptyRecycleBin => {
            // SAFETY: null owner and null root path empty all drives without prompting (caller
            // already showed Runecall's confirmation dialogue).
            let hr = unsafe {
                SHEmptyRecycleBinW(
                    std::ptr::null_mut(),
                    std::ptr::null(),
                    SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                )
            };
            // S_OK (0) or E_UNEXPECTED (0x8000FFFF, returned by Windows when the bin is already empty).
            if hr == 0 || hr == 0x8000_FFFF_u32 as i32 {
                Ok("Recycle Bin emptied".to_owned())
            } else {
                Err(format!("Could not empty Recycle Bin (0x{hr:08x})"))
            }
        }
        SystemAction::ToggleDarkMode => toggle_dark_mode(),
        SystemAction::ToggleMute => {
            toggle_mute()?;
            Ok("Toggled mute".to_owned())
        }
        SystemAction::FlushDns => {
            let output = Command::new(system_binary(r"System32\ipconfig.exe"))
                .arg("/flushdns")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status()
                .map_err(|err| format!("Could not run ipconfig: {err}"))?;
            if output.success() {
                Ok("DNS cache flushed".to_owned())
            } else {
                Err(format!("ipconfig exited with {output}"))
            }
        }
        SystemAction::CopyLocalIp => local_ipv4(),
        SystemAction::DisplaySettings => {
            shell_open(OsStr::new("ms-settings:display"))?;
            Ok("Opened Display Settings".to_owned())
        }
        SystemAction::SoundSettings => {
            shell_open(OsStr::new("ms-settings:sound"))?;
            Ok("Opened Sound Settings".to_owned())
        }
        SystemAction::NetworkSettings => {
            shell_open(OsStr::new("ms-settings:network-status"))?;
            Ok("Opened Network Settings".to_owned())
        }
        SystemAction::BluetoothSettings => {
            shell_open(OsStr::new("ms-settings:bluetooth"))?;
            Ok("Opened Bluetooth Settings".to_owned())
        }
        SystemAction::WindowsUpdate => {
            shell_open(OsStr::new("ms-settings:windowsupdate"))?;
            Ok("Opened Windows Update".to_owned())
        }
        SystemAction::SnapLeft
        | SystemAction::SnapRight
        | SystemAction::SnapTop
        | SystemAction::SnapBottom
        | SystemAction::SnapTopLeft
        | SystemAction::SnapTopRight
        | SystemAction::SnapBottomLeft
        | SystemAction::SnapBottomRight
        | SystemAction::SnapLeftThird
        | SystemAction::SnapCenterThird
        | SystemAction::SnapRightThird
        | SystemAction::MaximizeWindow
        | SystemAction::CenterWindow
        | SystemAction::ToggleAlwaysOnTop
        | SystemAction::NextDisplay
        | SystemAction::PreviousDisplay => {
            Err("Window snap actions must run through RealHost::snap_window".to_owned())
        }
    }
}

/// Plays the standard Windows notification beep (non-blocking).
pub fn notification_beep() {
    // SAFETY: takes an integer sound constant and no pointers.
    unsafe {
        MessageBeep(0x0000_0040);
    }
}

/// Keeps the system awake from a dedicated worker thread. Dropping the guard releases the
/// execution-state request and lets the thread exit.
pub struct KeepAwakeGuard {
    stop: mpsc::Sender<()>,
}

impl Drop for KeepAwakeGuard {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

pub fn start_keep_awake() -> Result<KeepAwakeGuard, String> {
    let (stop_tx, stop_rx) = mpsc::channel::<()>();
    let (ready_tx, ready_rx) = mpsc::channel::<Result<(), String>>();
    std::thread::Builder::new()
        .name("runecall-keep-awake".to_owned())
        .spawn(move || {
            // SAFETY: takes an execution-state flag and no pointers. The state is scoped to
            // this worker thread, which stays alive until the guard is dropped.
            let flags = ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
            let previous = unsafe { SetThreadExecutionState(flags) };
            if previous == 0 {
                let _ = ready_tx.send(Err("Could not enable Keep Awake".to_owned()));
                return;
            }
            let _ = ready_tx.send(Ok(()));
            loop {
                match stop_rx.recv_timeout(Duration::from_secs(30)) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        // SAFETY: re-asserts the same request on the owning thread.
                        unsafe {
                            SetThreadExecutionState(flags);
                        }
                    }
                }
            }
            // SAFETY: clears the continuous execution-state request for this thread.
            unsafe {
                SetThreadExecutionState(ES_CONTINUOUS);
            }
        })
        .map_err(|err| format!("Could not start Keep Awake worker: {err}"))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(KeepAwakeGuard { stop: stop_tx }),
        Ok(Err(err)) => Err(err),
        Err(_) => Err("Keep Awake worker stopped unexpectedly".to_owned()),
    }
}

fn spawn_hidden(program: &std::path::Path, args: &[&str]) -> Result<(), String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Could not run {}: {err}", program.display()))
}

fn toggle_mute() -> Result<(), String> {
    let make = |flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VK_VOLUME_MUTE,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(0), make(KEYEVENTF_KEYUP)];
    // SAFETY: valid contiguous slice of INPUT structs matching the passed element count.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent == inputs.len() as u32 {
        Ok(())
    } else {
        Err("Could not send mute key".to_owned())
    }
}

fn toggle_dark_mode() -> Result<String, String> {
    let subkey = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let apps_name = wide("AppsUseLightTheme");
    let sys_name = wide("SystemUsesLightTheme");

    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ | KEY_WRITE,
            &mut key,
        )
    };
    if status != 0 {
        return Err(format!(
            "Could not open theme registry key (error {status})"
        ));
    }

    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            // SAFETY: `self.0` was successfully opened by `RegOpenKeyExW`.
            unsafe {
                RegCloseKey(self.0);
            }
        }
    }
    let _guard = KeyGuard(key);

    let mut current: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let mut kind: u32 = 0;
    // SAFETY: `apps_name` is NUL-terminated UTF-16; `current` holds `size` bytes.
    let query_status = unsafe {
        RegQueryValueExW(
            key,
            apps_name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            (&mut current as *mut u32).cast::<u8>(),
            &mut size,
        )
    };
    let next_light: u32 = if query_status == 0 && current == 0 {
        1
    } else {
        0
    };
    let bytes = next_light.to_ne_bytes();
    for name in [&apps_name, &sys_name] {
        // SAFETY: `name` is NUL-terminated UTF-16 and `bytes` holds a 4-byte REG_DWORD.
        let set_status = unsafe {
            RegSetValueExW(
                key,
                name.as_ptr(),
                0,
                REG_DWORD,
                bytes.as_ptr(),
                bytes.len() as u32,
            )
        };
        if set_status != 0 {
            return Err(format!(
                "Could not update theme setting (error {set_status})"
            ));
        }
    }

    let param = wide("ImmersiveColorSet");
    let mut result = 0usize;
    // SAFETY: broadcasts WM_SETTINGCHANGE with a valid NUL-terminated UTF-16 string and timeout.
    unsafe {
        SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1_000,
            &mut result,
        );
    }

    Ok(if next_light == 1 {
        "Switched to Light Mode".to_owned()
    } else {
        "Switched to Dark Mode".to_owned()
    })
}

fn local_ipv4() -> Result<String, String> {
    // Connecting a UDP socket picks the default outbound interface without sending any traffic.
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|err| format!("Network error: {err}"))?;
    socket
        .connect("8.8.8.8:80")
        .map_err(|err| format!("Could not determine local IP: {err}"))?;
    let addr = socket
        .local_addr()
        .map_err(|err| format!("Could not read local address: {err}"))?;
    Ok(addr.ip().to_string())
}

/// Read a bounded snapshot of battery, local drives, memory, uptime, and local IP.
pub fn read_system_status() -> crate::system_status::SystemStatusInfo {
    use crate::system_status::{BatteryInfo, BatteryState, DiskInfo, Field, SystemStatusInfo};
    use windows_sys::Win32::Storage::FileSystem::{
        GetDiskFreeSpaceExW, GetDriveTypeW, GetVolumeInformationW,
    };
    use windows_sys::Win32::System::Power::GetSystemPowerStatus;
    use windows_sys::Win32::System::SystemInformation::{
        GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
    };

    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;

    let battery = {
        // SAFETY: SYSTEM_POWER_STATUS is a plain output struct owned by this function.
        let mut status: windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS =
            unsafe { std::mem::zeroed() };
        // SAFETY: passes a valid pointer to a stack-local output struct.
        if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
            Field::Unavailable("Windows could not read battery status".to_owned())
        } else if status.BatteryFlag == 128 || status.BatteryFlag == 255 {
            Field::Ready(None)
        } else {
            let percent = (status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
            let charging = status.BatteryFlag & 8 != 0;
            let ac_online = status.ACLineStatus == 1;
            let state = if charging {
                BatteryState::Charging
            } else if ac_online {
                if percent == Some(100) {
                    BatteryState::Full
                } else {
                    BatteryState::NotCharging
                }
            } else if status.ACLineStatus == 0 {
                BatteryState::Discharging
            } else {
                BatteryState::Unknown
            };
            let minutes_remaining = (status.BatteryLifeTime != u32::MAX
                && status.BatteryLifeTime > 0)
                .then_some((status.BatteryLifeTime / 60).max(1));
            Field::Ready(Some(BatteryInfo {
                percent,
                state,
                minutes_remaining,
            }))
        }
    };

    let disks = {
        let mut disks = Vec::new();
        for letter in b'A'..=b'Z' {
            let mount = format!("{}:", letter as char);
            let root = wide(&format!("{mount}\\"));
            // SAFETY: `root` is a NUL-terminated UTF-16 string.
            let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
            if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
                continue;
            }
            let mut free_available = 0u64;
            let mut total = 0u64;
            let mut total_free = 0u64;
            // SAFETY: all pointers are valid stack locals and the root path is NUL-terminated.
            if unsafe {
                GetDiskFreeSpaceExW(
                    root.as_ptr(),
                    &mut free_available,
                    &mut total,
                    &mut total_free,
                )
            } == 0
                || total == 0
            {
                continue;
            }
            let mut label_buf = [0u16; 128];
            // SAFETY: buffer and length are valid; optional output pointers are null.
            let label_len = unsafe {
                GetVolumeInformationW(
                    root.as_ptr(),
                    label_buf.as_mut_ptr(),
                    label_buf.len() as u32,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    0,
                )
            };
            let name = if label_len == 0 {
                if kind == DRIVE_REMOVABLE {
                    "Removable Disk".to_owned()
                } else {
                    "Local Disk".to_owned()
                }
            } else {
                let len = label_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(label_buf.len());
                String::from_utf16_lossy(&label_buf[..len])
                    .trim()
                    .to_owned()
            };
            disks.push(DiskInfo {
                name,
                mount,
                total_bytes: total,
                free_bytes: free_available,
            });
            if disks.len() >= 16 {
                break;
            }
        }
        if disks.is_empty() {
            Field::Unavailable("No readable local drives were found".to_owned())
        } else {
            Field::Ready(disks)
        }
    };

    let memory = {
        // SAFETY: MEMORYSTATUSEX is a plain output struct with dwLength set to its size.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: passes a valid pointer to a stack-local struct with dwLength initialised.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            Field::Unavailable("Windows could not read memory status".to_owned())
        } else {
            Field::Ready(crate::system_status::MemoryInfo {
                total_bytes: status.ullTotalPhys,
                available_bytes: status.ullAvailPhys,
            })
        }
    };

    // SAFETY: GetTickCount64 takes no arguments and returns milliseconds since boot.
    let uptime_secs = Field::Ready(unsafe { GetTickCount64() } / 1000);
    let local_ip = match local_ipv4() {
        Ok(ip) => Field::Ready(ip),
        Err(err) => Field::Unavailable(err),
    };
    SystemStatusInfo {
        battery,
        disks,
        memory,
        uptime_secs,
        local_ip,
    }
}

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_RUN_SUBKEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const RUN_VALUE_NAME: &str = "Runecall";
const STARTUP_TASK_NAME: &str = "Runecall";
const STARTUP_TASK_PATH: &str = r"\Runecall";
const TASK_NOT_FOUND: u32 = 0x8007_0002;
const PATH_NOT_FOUND: u32 = 0x8007_0003;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StartupTaskStatus {
    Absent,
    Enabled,
    Disabled,
}

enum TaskServiceError {
    Unavailable(String),
    Operation(String),
}

impl TaskServiceError {
    fn into_string(self) -> String {
        match self {
            Self::Unavailable(message) | Self::Operation(message) => message,
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Unavailable(message) | Self::Operation(message) => message,
        }
    }

    fn is_unavailable(&self) -> bool {
        matches!(self, Self::Unavailable(_))
    }
}

fn is_task_missing(err: &windows::core::Error) -> bool {
    matches!(err.code().0 as u32, TASK_NOT_FOUND | PATH_NOT_FOUND)
}

fn with_task_service<T>(
    f: impl FnOnce(&ITaskService, &ITaskFolder) -> Result<T, String>,
) -> Result<T, TaskServiceError> {
    let _com = crate::platform::windows::shortcut::ComGuard::init_sta();
    // SAFETY: COM is initialised on this thread by ComGuard; TaskScheduler is the registered
    // in-process/local Task Scheduler class and the returned service is an owned wrapper.
    let service: ITaskService = unsafe { CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL) }
        .map_err(|err| {
            TaskServiceError::Unavailable(format!("Could not open Task Scheduler: {err}"))
        })?;
    let empty = VARIANT::default();
    // SAFETY: `empty` variants connect to the local machine using the current user's context.
    unsafe { service.Connect(&empty, &empty, &empty, &empty) }.map_err(|err| {
        TaskServiceError::Unavailable(format!("Could not connect to Task Scheduler: {err}"))
    })?;
    // SAFETY: root task folder path is a constant BSTR and the returned folder is owned.
    let folder = unsafe { service.GetFolder(&BSTR::from("\\")) }.map_err(|err| {
        TaskServiceError::Operation(format!(
            "Could not open the Task Scheduler root folder: {err}"
        ))
    })?;
    f(&service, &folder).map_err(TaskServiceError::Operation)
}

fn current_user_sam_name() -> Result<String, String> {
    use windows_sys::Win32::Security::Authentication::Identity::{
        GetUserNameExW, NameSamCompatible,
    };
    let mut size: u32 = 0;
    // SAFETY: a null buffer query asks Windows for the required UTF-16 size.
    unsafe {
        GetUserNameExW(NameSamCompatible, std::ptr::null_mut(), &mut size);
    }
    if size == 0 {
        return Err(format!(
            "Could not resolve the current Windows user (error {})",
            std::io::Error::last_os_error()
        ));
    }
    let mut buf = vec![0u16; size as usize];
    // SAFETY: `buf` holds `size` UTF-16 units and the API writes at most `size` units.
    let ok = unsafe { GetUserNameExW(NameSamCompatible, buf.as_mut_ptr(), &mut size) };
    if !ok {
        return Err(format!(
            "Could not resolve the current Windows user (error {})",
            std::io::Error::last_os_error()
        ));
    }
    let len = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
    Ok(String::from_utf16_lossy(&buf[..len]))
}

fn startup_task_status_from_enabled(enabled: bool) -> StartupTaskStatus {
    if enabled {
        StartupTaskStatus::Enabled
    } else {
        StartupTaskStatus::Disabled
    }
}

fn startup_task_status() -> Result<StartupTaskStatus, TaskServiceError> {
    with_task_service(|_, folder| {
        // SAFETY: `folder` is live and the task name is a valid BSTR.
        match unsafe { folder.GetTask(&BSTR::from(STARTUP_TASK_NAME)) } {
            Ok(task) => {
                // SAFETY: `task` is a live registered task; Enabled reads its boolean flag.
                let enabled = unsafe { task.Enabled() }
                    .map_err(|err| format!("Could not read the startup task state: {err}"))?;
                Ok(startup_task_status_from_enabled(enabled.0 != 0))
            }
            Err(err) if is_task_missing(&err) => Ok(StartupTaskStatus::Absent),
            Err(err) => Err(format!("Could not query the startup task: {err}")),
        }
    })
}

fn register_startup_task(exe: &std::path::Path) -> Result<(), String> {
    let user = current_user_sam_name()?;
    let exe_text = exe.to_string_lossy().into_owned();
    let working_dir = exe
        .parent()
        .map(|parent| parent.to_string_lossy().into_owned());
    with_task_service(|service, folder| {
        // SAFETY: `service` is connected and `NewTask(0)` returns an owned definition.
        let definition = unsafe { service.NewTask(0) }
            .map_err(|err| format!("Task Scheduler could not create a task: {err}"))?;
        // SAFETY: the definition is live; principal/settings/trigger/action interfaces are
        // owned COM wrappers and every BSTR lives for the duration of its call.
        let principal = unsafe { definition.Principal() }
            .map_err(|err| format!("Could not configure the task principal: {err}"))?;
        // SAFETY: principal is live.
        unsafe {
            principal
                .SetUserId(&BSTR::from(user.as_str()))
                .map_err(|err| format!("Could not set the task user: {err}"))?;
            principal
                .SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)
                .map_err(|err| format!("Could not set the task logon type: {err}"))?;
            principal
                .SetRunLevel(TASK_RUNLEVEL_LUA)
                .map_err(|err| format!("Could not set the task run level: {err}"))?;
        }
        let settings = unsafe { definition.Settings() }
            .map_err(|err| format!("Could not configure task settings: {err}"))?;
        // SAFETY: settings is live; all flags are valid Task Scheduler constants.
        unsafe {
            settings
                .SetEnabled(VARIANT_TRUE)
                .map_err(|err| format!("Could not enable the startup task: {err}"))?;
            settings
                .SetDisallowStartIfOnBatteries(VARIANT_FALSE)
                .map_err(|err| format!("Could not configure battery settings: {err}"))?;
            settings
                .SetStopIfGoingOnBatteries(VARIANT_FALSE)
                .map_err(|err| format!("Could not configure battery settings: {err}"))?;
            settings
                .SetStartWhenAvailable(VARIANT_FALSE)
                .map_err(|err| format!("Could not configure task start settings: {err}"))?;
            settings
                .SetRunOnlyIfNetworkAvailable(VARIANT_FALSE)
                .map_err(|err| format!("Could not configure network settings: {err}"))?;
            settings
                .SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)
                .map_err(|err| format!("Could not configure task instance policy: {err}"))?;
            settings
                .SetExecutionTimeLimit(&BSTR::from("PT0S"))
                .map_err(|err| format!("Could not configure task time limit: {err}"))?;
        }
        let triggers = unsafe { definition.Triggers() }
            .map_err(|err| format!("Could not access task triggers: {err}"))?;
        let trigger = unsafe { triggers.Create(TASK_TRIGGER_LOGON) }
            .map_err(|err| format!("Could not create the logon trigger: {err}"))?;
        // SAFETY: the trigger is live; VARIANT_TRUE enables it explicitly.
        unsafe { trigger.SetEnabled(VARIANT_TRUE) }
            .map_err(|err| format!("Could not enable the logon trigger: {err}"))?;
        let logon: ILogonTrigger = trigger
            .cast()
            .map_err(|err| format!("Could not configure the logon trigger: {err}"))?;
        // SAFETY: logon trigger is live and both values are valid BSTRs.
        unsafe {
            logon.SetUserId(&BSTR::from(user.as_str())).map_err(|err| {
                format!("Could not bind the logon trigger to the current user: {err}")
            })?;
            logon
                .SetDelay(&BSTR::from("PT0S"))
                .map_err(|err| format!("Could not clear the logon trigger delay: {err}"))?;
        }
        let actions = unsafe { definition.Actions() }
            .map_err(|err| format!("Could not access task actions: {err}"))?;
        let action = unsafe { actions.Create(TASK_ACTION_EXEC) }
            .map_err(|err| format!("Could not create the startup action: {err}"))?;
        let exec: IExecAction = action
            .cast()
            .map_err(|err| format!("Could not configure the startup action: {err}"))?;
        // SAFETY: exec action is live and the executable/directory strings are valid BSTRs.
        unsafe {
            exec.SetPath(&BSTR::from(exe_text.as_str()))
                .map_err(|err| format!("Could not set the startup executable: {err}"))?;
            if let Some(dir) = working_dir.as_deref() {
                exec.SetWorkingDirectory(&BSTR::from(dir))
                    .map_err(|err| format!("Could not set the startup working directory: {err}"))?;
            }
        }
        let empty = VARIANT::default();
        // SAFETY: the definition contains a logon trigger and executable action; the empty
        // user/password/SDDL variants select the current user's interactive token.
        unsafe {
            folder
                .RegisterTaskDefinition(
                    &BSTR::from(STARTUP_TASK_PATH),
                    &definition,
                    TASK_CREATE_OR_UPDATE.0,
                    &empty,
                    &empty,
                    TASK_LOGON_INTERACTIVE_TOKEN,
                    &empty,
                )
                .map_err(|err| format!("Could not register the startup task: {err}"))?;
        }
        Ok(())
    })
    .map_err(TaskServiceError::into_string)
}

fn delete_startup_task() -> Result<bool, TaskServiceError> {
    with_task_service(|_, folder| {
        // SAFETY: `folder` is live and the task name is a valid BSTR.
        match unsafe { folder.DeleteTask(&BSTR::from(STARTUP_TASK_NAME), 0) } {
            Ok(()) => Ok(true),
            Err(err) if is_task_missing(&err) => Ok(false),
            Err(err) => Err(format!("Could not remove the startup task: {err}")),
        }
    })
}

fn run_key_exists() -> bool {
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE_NAME);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 {
        return false;
    }
    let mut size: u32 = 0;
    let mut kind: u32 = 0;
    // SAFETY: queries existence/size only with a null buffer.
    let q = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    q == 0 && size > 0
}

fn startup_approved_disabled(bytes: &[u8]) -> bool {
    bytes.first().is_some_and(|byte| byte % 2 == 1)
}

fn run_key_disabled_by_windows() -> bool {
    let subkey = wide(STARTUP_APPROVED_RUN_SUBKEY);
    let name = wide(RUN_VALUE_NAME);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 {
        return false;
    }
    let mut size: u32 = 0;
    let mut kind: u32 = 0;
    // SAFETY: queries existence/size only with a null buffer.
    let q = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    let result = if q == 0 && size > 0 && size <= 1024 {
        let mut bytes = vec![0u8; size as usize];
        let mut out_size = size;
        // SAFETY: `bytes` is allocated to hold `out_size` bytes of binary data.
        let q2 = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                bytes.as_mut_ptr(),
                &mut out_size,
            )
        };
        q2 == 0 && startup_approved_disabled(&bytes[..(out_size as usize).min(bytes.len())])
    } else {
        false
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    result
}

fn run_key_command() -> Option<String> {
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE_NAME);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 {
        return None;
    }
    let mut size: u32 = 0;
    let mut kind: u32 = 0;
    // SAFETY: queries existence/size only with a null buffer.
    let q = unsafe {
        RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut size,
        )
    };
    let result = if q == 0 && size > 0 && size <= 64 * 1024 {
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let mut out_size = (buf.len() * 2) as u32;
        // SAFETY: `buf` is allocated to hold `out_size` bytes of UTF-16 data.
        let q2 = unsafe {
            RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null_mut(),
                &mut kind,
                buf.as_mut_ptr().cast::<u8>(),
                &mut out_size,
            )
        };
        if q2 == 0 {
            let len = ((out_size as usize) / 2).min(buf.len());
            let end = buf[..len].iter().position(|&unit| unit == 0).unwrap_or(len);
            Some(String::from_utf16_lossy(&buf[..end]))
        } else {
            None
        }
    } else {
        None
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    result
}

fn run_key_exe_path() -> Option<std::path::PathBuf> {
    let raw = run_key_command()?;
    let trimmed = raw.trim();
    let unquoted = match trimmed.strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default(),
        None => trimmed,
    };
    (!unquoted.is_empty()).then(|| std::path::PathBuf::from(unquoted))
}

fn remove_reg_value(subkey: &str, value_name: &str) -> Result<(), String> {
    let subkey_w = wide(subkey);
    let name_w = wide(value_name);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey_w.as_ptr(), 0, KEY_WRITE, &mut key) };
    if status == 2 {
        return Ok(());
    }
    if status != 0 {
        return Err(format!("Could not open {subkey} (error {status})"));
    }
    // SAFETY: `key` is live and `name_w` is NUL-terminated UTF-16.
    let s = unsafe { RegDeleteValueW(key, name_w.as_ptr()) };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    // ERROR_FILE_NOT_FOUND (2) means the value is already absent.
    if s == 0 || s == 2 {
        Ok(())
    } else {
        Err(format!(
            "Could not remove startup entry {value_name} (error {s})"
        ))
    }
}

fn remove_run_entries() -> Result<(), String> {
    let mut errors = Vec::new();
    if let Err(err) = remove_reg_value(RUN_SUBKEY, RUN_VALUE_NAME) {
        errors.push(err);
    }
    if let Err(err) = remove_reg_value(STARTUP_APPROVED_RUN_SUBKEY, RUN_VALUE_NAME) {
        errors.push(err);
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn write_run_key(exe: &std::path::Path) -> Result<(), String> {
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE_NAME);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut key) };
    if status != 0 {
        return Err(format!("Could not open Run registry key (error {status})"));
    }
    let quoted = format!("\"{}\"", exe.display());
    let data = wide(&quoted);
    let byte_len = (data.len() * std::mem::size_of::<u16>()) as u32;
    // SAFETY: `data` is NUL-terminated UTF-16 and `byte_len` matches its byte length.
    let s = unsafe {
        RegSetValueExW(
            key,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr().cast::<u8>(),
            byte_len,
        )
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    if s == 0 {
        Ok(())
    } else {
        Err(format!("Could not save startup entry (error {s})"))
    }
}

/// Check whether Runecall is registered to launch automatically at Windows sign-in.
///
/// Migrates a legacy `HKCU\...\Run` value to a per-user Task Scheduler logon task when
/// possible so startup happens earlier than Explorer's startup queue.
pub fn startup_enabled() -> Result<bool, String> {
    match startup_task_status() {
        Ok(StartupTaskStatus::Enabled) => {
            if run_key_exists()
                && let Err(err) = remove_run_entries()
            {
                eprintln!("runecall: could not remove legacy startup Run entry: {err}");
            }
            Ok(true)
        }
        Ok(StartupTaskStatus::Absent | StartupTaskStatus::Disabled) => startup_enabled_from_run(),
        Err(err) => {
            startup_enabled_after_task_error(run_key_exists(), run_key_disabled_by_windows(), err)
        }
    }
}

fn startup_enabled_after_task_error(
    run_exists: bool,
    run_disabled: bool,
    err: TaskServiceError,
) -> Result<bool, String> {
    if run_exists && !run_disabled {
        Ok(true)
    } else {
        Err(err.into_string())
    }
}

fn startup_enabled_from_run() -> Result<bool, String> {
    if !run_key_exists() || run_key_disabled_by_windows() {
        return Ok(false);
    }
    let Some(run_exe) = run_key_exe_path() else {
        return Ok(true);
    };
    match register_startup_task(&run_exe) {
        Ok(()) => {
            if let Err(err) = remove_run_entries() {
                eprintln!("runecall: could not remove legacy startup Run entry: {err}");
            }
            Ok(true)
        }
        Err(err) => {
            eprintln!(
                "runecall: keeping legacy startup Run entry because Task Scheduler registration failed: {err}"
            );
            Ok(true)
        }
    }
}

/// Enable or disable auto-start at Windows sign-in.
///
/// Prefers a per-user Task Scheduler logon task and falls back to `HKCU\...\Run` when task
/// creation is unavailable. Enabling removes the other mechanism so only one registration exists.
pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        let exe = std::env::current_exe()
            .map_err(|err| format!("Could not resolve executable path: {err}"))?;
        match register_startup_task(&exe) {
            Ok(()) => {
                if let Err(err) = remove_run_entries() {
                    let _ = delete_startup_task();
                    return Err(err);
                }
                Ok(())
            }
            Err(task_err) => match startup_task_status() {
                Ok(StartupTaskStatus::Absent) => {
                    remove_reg_value(STARTUP_APPROVED_RUN_SUBKEY, RUN_VALUE_NAME)?;
                    write_run_key(&exe).map_err(|run_err| {
                        format!(
                            "Could not create startup task ({task_err}) and Run entry fallback failed ({run_err})"
                        )
                    })
                }
                Ok(StartupTaskStatus::Enabled | StartupTaskStatus::Disabled) => {
                    if let Err(delete_err) = delete_startup_task() {
                        return Err(format!(
                            "Could not create startup task ({task_err}) and could not remove the old task ({})",
                            delete_err.message()
                        ));
                    }
                    remove_reg_value(STARTUP_APPROVED_RUN_SUBKEY, RUN_VALUE_NAME)?;
                    write_run_key(&exe).map_err(|run_err| {
                        format!(
                            "Could not create startup task ({task_err}) and Run entry fallback failed ({run_err})"
                        )
                    })
                }
                Err(query_err) => Err(format!(
                    "Could not create startup task ({task_err}) and could not verify whether an old task exists ({})",
                    query_err.message()
                )),
            },
        }
    } else {
        let had_run = run_key_exists();
        let task_result = delete_startup_task();
        let run_result = remove_run_entries();
        if run_fallback_removed_without_task_service(had_run, &task_result, &run_result) {
            return Ok(());
        }
        let mut errors = Vec::new();
        if let Err(err) = task_result {
            errors.push(err.into_string());
        }
        if let Err(err) = run_result {
            errors.push(err);
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.join("; "))
        }
    }
}

fn run_fallback_removed_without_task_service(
    had_run: bool,
    task: &Result<bool, TaskServiceError>,
    run: &Result<(), String>,
) -> bool {
    had_run && run.is_ok() && matches!(task, Err(err) if err.is_unavailable())
}

/// Read the active Windows user locale metadata (BCP-47 tag, decimal/group separators, ISO 4217
/// currency code, and ISO country code).
pub fn user_locale() -> (String, String, String, String, String) {
    use windows_sys::Win32::Globalization::{
        GetLocaleInfoEx, GetUserDefaultLocaleName, LOCALE_SDECIMAL, LOCALE_SINTLSYMBOL,
        LOCALE_SISO3166CTRYNAME, LOCALE_STHOUSAND,
    };

    fn read_locale_info(locale_w: &[u16], lctype: u32) -> String {
        let mut buf = [0u16; 64];
        // SAFETY: `locale_w` is NUL-terminated UTF-16 and `buf` has length `buf.len()`.
        let len = unsafe {
            GetLocaleInfoEx(
                locale_w.as_ptr(),
                lctype,
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        if len <= 1 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..(len as usize - 1)])
            .trim()
            .to_owned()
    }

    let mut name_buf = [0u16; 85];
    // SAFETY: `name_buf` is a writable buffer of length 85 (LOCALE_NAME_MAX_LENGTH).
    let len = unsafe { GetUserDefaultLocaleName(name_buf.as_mut_ptr(), name_buf.len() as i32) };
    let tag = if len > 1 {
        String::from_utf16_lossy(&name_buf[..(len as usize - 1)])
    } else {
        "en-US".to_owned()
    };
    let locale_w = wide(&tag);
    let decimal = read_locale_info(&locale_w, LOCALE_SDECIMAL);
    let group = read_locale_info(&locale_w, LOCALE_STHOUSAND);
    let currency = read_locale_info(&locale_w, LOCALE_SINTLSYMBOL);
    let country = read_locale_info(&locale_w, LOCALE_SISO3166CTRYNAME);
    (tag, decimal, group, currency, country)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_approved_disabled_reads_first_byte_parity() {
        assert!(startup_approved_disabled(&[
            3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        assert!(startup_approved_disabled(&[1]));
        assert!(!startup_approved_disabled(&[
            2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        assert!(!startup_approved_disabled(&[
            6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0
        ]));
        assert!(!startup_approved_disabled(&[]));
    }

    #[test]
    fn startup_task_status_reads_enabled_flag() {
        assert_eq!(
            startup_task_status_from_enabled(true),
            StartupTaskStatus::Enabled
        );
        assert_eq!(
            startup_task_status_from_enabled(false),
            StartupTaskStatus::Disabled
        );
    }

    #[test]
    fn task_query_error_preserves_active_run_fallback() {
        assert_eq!(
            startup_enabled_after_task_error(
                true,
                false,
                TaskServiceError::Unavailable("unavailable".into())
            ),
            Ok(true)
        );
        assert_eq!(
            startup_enabled_after_task_error(
                true,
                false,
                TaskServiceError::Operation("access denied".into())
            ),
            Ok(true)
        );
        assert!(
            startup_enabled_after_task_error(
                false,
                false,
                TaskServiceError::Unavailable("unavailable".into())
            )
            .is_err()
        );
        assert!(
            startup_enabled_after_task_error(
                true,
                true,
                TaskServiceError::Unavailable("unavailable".into())
            )
            .is_err()
        );
    }

    #[test]
    fn unavailable_task_service_is_ignored_only_for_removed_run_fallback() {
        let unavailable: Result<bool, TaskServiceError> =
            Err(TaskServiceError::Unavailable("unavailable".into()));
        let failed: Result<bool, TaskServiceError> =
            Err(TaskServiceError::Operation("access denied".into()));
        assert!(run_fallback_removed_without_task_service(
            true,
            &unavailable,
            &Ok(())
        ));
        assert!(!run_fallback_removed_without_task_service(
            false,
            &unavailable,
            &Ok(())
        ));
        assert!(!run_fallback_removed_without_task_service(
            true,
            &failed,
            &Ok(())
        ));
        assert!(!run_fallback_removed_without_task_service(
            true,
            &unavailable,
            &Err("registry failure".into())
        ));
        assert!(!run_fallback_removed_without_task_service(
            true,
            &Ok(false),
            &Ok(())
        ));
    }
}
