//! Windows system actions (power, Recycle Bin, dark mode, mute, DNS, settings, local IP).

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::net::UdpSocket;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::Power::{
    ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetSuspendState,
    SetThreadExecutionState,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, RegCloseKey, RegOpenKeyExW,
    RegQueryValueExW, RegSetValueExW,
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
const RUN_VALUE_NAME: &str = "Runecall";

/// Check whether Runecall is registered to launch automatically at Windows sign-in.
pub fn startup_enabled() -> bool {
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

/// Enable or disable auto-start at Windows sign-in using `HKCU\...\Run`.
pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{REG_SZ, RegDeleteValueW};
    // Resolve the executable before opening the registry key so an error cannot leak the HKEY.
    let exe = if enabled {
        Some(
            std::env::current_exe()
                .map_err(|err| format!("Could not resolve executable path: {err}"))?,
        )
    } else {
        None
    };
    let subkey = wide(RUN_SUBKEY);
    let name = wide(RUN_VALUE_NAME);
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut key) };
    if status != 0 {
        return Err(format!("Could not open Run registry key (error {status})"));
    }
    let res = if enabled {
        let exe = exe.expect("executable path resolved when enabling startup");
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
        if s == 0 {
            Ok(())
        } else {
            Err(format!("Could not save startup entry (error {s})"))
        }
    } else {
        // SAFETY: `name` is NUL-terminated UTF-16.
        let s = unsafe { RegDeleteValueW(key, name.as_ptr()) };
        // ERROR_FILE_NOT_FOUND (2) means already disabled.
        if s == 0 || s == 2 {
            Ok(())
        } else {
            Err(format!("Could not remove startup entry (error {s})"))
        }
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe {
        RegCloseKey(key);
    }
    res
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
