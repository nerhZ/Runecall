//! Launching apps, URLs, folders, and scripts on Windows.
//!
//! Shell targets go through `ShellExecuteW` so `.lnk` shortcuts, URL protocols and file
//! associations behave exactly like Explorer. Configured scripts and apps with arguments use a
//! detached `CreateProcess` (via `std::process::Command`) with no shell-string interpolation.

#![allow(unsafe_code)]

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use crate::model::LaunchTarget;

/// Prevents a console window from flashing for detached console programs/scripts.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn wide(value: &OsStr) -> Vec<u16> {
    value.encode_wide().chain(std::iter::once(0)).collect()
}

fn shell_error_name(code: isize) -> &'static str {
    match code {
        0 => "out of memory or resources",
        2 => "file not found",
        3 => "path not found",
        5 => "access denied",
        26 => "sharing violation",
        27 => "incomplete association",
        31 => "no application is associated with this file",
        _ => "shell error",
    }
}

/// Open a path or URL with its registered Windows shell handler.
pub fn shell_open(value: &OsStr) -> Result<(), String> {
    let verb = wide(OsStr::new("open"));
    let target = wide(value);
    // SAFETY: null owner/parent handles are allowed for ShellExecuteW; both strings are
    // NUL-terminated UTF-16 buffers that outlive the call.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result as isize;
    if code > 32 {
        Ok(())
    } else {
        Err(format!("{} (error {code})", shell_error_name(code)))
    }
}

fn open_path(path: &Path) -> Result<(), String> {
    shell_open(path.as_os_str()).map_err(|err| format!("{}: {err}", path.display()))
}

fn open_url(url: &str) -> Result<(), String> {
    // A URL is passed as a single wide string; no shell command line is constructed.
    shell_open(OsStr::new(url)).map_err(|err| format!("{url}: {err}"))
}

fn spawn_detached(program: &OsStr, args: &[String], cwd: Option<&Path>) -> Result<(), String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", Path::new(program).display()))?;
    // Detach: the child keeps running after the handle is dropped.
    drop(child);
    Ok(())
}

/// Execute a configured launch target.
pub fn launch_target(target: &LaunchTarget) -> Result<(), String> {
    match target {
        LaunchTarget::Shortcut(path) => open_path(path),
        LaunchTarget::Url(url) => open_url(url),
        LaunchTarget::App { path, args } if args.is_empty() => open_path(path),
        LaunchTarget::App { path, args } => spawn_detached(path.as_os_str(), args, None),
        LaunchTarget::Script { program, args, cwd } => {
            if program.contains(['/', '\\']) && !Path::new(program).exists() {
                return Err(format!("could not start {program}: file not found"));
            }
            spawn_detached(OsStr::new(program), args, cwd.as_deref())
        }
    }
}

/// Open `commands.toml` in the registered editor, falling back to Notepad when there is no file
/// association.
pub fn open_in_editor(path: &Path) -> Result<(), String> {
    match open_path(path) {
        Ok(()) => Ok(()),
        Err(shell_err) => {
            let child = Command::new("notepad.exe")
                .arg(path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map_err(|err| format!("{shell_err}; Notepad fallback failed: {err}"))?;
            drop(child);
            Ok(())
        }
    }
}

/// Show a folder in File Explorer, creating it first when needed.
pub fn open_folder(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path)
        .map_err(|err| format!("could not create {}: {err}", path.display()))?;
    open_path(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn wide_strings_are_nul_terminated() {
        let value = wide(OsStr::new("rune"));
        assert_eq!(
            value,
            vec![b'r' as u16, b'u' as u16, b'n' as u16, b'e' as u16, 0]
        );
    }

    #[test]
    fn missing_app_returns_shell_error_without_panicking() {
        let missing = PathBuf::from(r"C:\rune-command-does-not-exist\missing-app-xyz.exe");
        let err = launch_target(&LaunchTarget::App {
            path: missing.clone(),
            args: vec![],
        })
        .unwrap_err();
        assert!(err.contains("missing-app-xyz.exe"), "err: {err}");
    }

    #[test]
    fn script_launch_spawns_detached_and_writes_marker() {
        let dir = tempfile::tempdir().unwrap();
        let target = LaunchTarget::Script {
            program: "cmd.exe".into(),
            args: vec!["/C".into(), "echo ok>marker.txt".into()],
            cwd: Some(dir.path().to_path_buf()),
        };
        launch_target(&target).expect("cmd.exe should start");
        let marker = dir.path().join("marker.txt");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !marker.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(
            std::fs::read_to_string(&marker)
                .expect("marker written")
                .trim(),
            "ok"
        );
    }

    #[test]
    fn missing_script_program_is_reported() {
        let err = launch_target(&LaunchTarget::Script {
            program: "rune-command-no-such-program-xyz".into(),
            args: vec![],
            cwd: None,
        })
        .unwrap_err();
        assert!(err.contains("could not start"), "err: {err}");
        let err = launch_target(&LaunchTarget::Script {
            program: r"C:\rune-command-missing\script.ps1".into(),
            args: vec![],
            cwd: None,
        })
        .unwrap_err();
        assert!(err.contains("file not found"), "err: {err}");
    }
}
