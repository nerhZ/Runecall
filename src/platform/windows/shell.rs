//! Launching apps, URLs, folders, and scripts on Windows.
//!
//! Shell targets go through `ShellExecuteW` so `.lnk` shortcuts, URL protocols and file
//! associations behave exactly like Explorer. Configured scripts and apps with arguments use a
//! detached `CreateProcess` (via `std::process::Command`) with no shell-string interpolation.

#![allow(unsafe_code)]

use std::ffi::{OsStr, OsString, c_void};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use windows_sys::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, KEY_READ, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, GetExitCodeProcess, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
    TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    FO_DELETE, FO_MOVE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI,
    FOF_SILENT, ILCreateFromPathW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, SHFILEOPSTRUCTW,
    SHFileOperationW, SHOpenFolderAndSelectItems, ShellExecuteExW, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};

use crate::model::LaunchTarget;

/// Resolve a Windows system binary under `%SystemRoot%` so unqualified names never search the CWD.
pub fn system_binary(relative: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    root.join(relative)
}

/// Prevents a console window from flashing for detached console programs/scripts.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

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

pub fn open_url(url: &str) -> Result<(), String> {
    // A URL is passed as a single wide string; no shell command line is constructed.
    shell_open(OsStr::new(url)).map_err(|err| format!("{url}: {err}"))
}

/// Open a file or document through the shell association.
pub fn open_path(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    shell_open(clean.as_os_str()).map_err(|err| format!("{}: {err}", clean.display()))
}

pub(crate) fn shell_execute_verb(
    verb: &str,
    file: &OsStr,
    params: Option<&str>,
    dir: Option<&Path>,
) -> Result<(), String> {
    let verb_w = wide(OsStr::new(verb));
    let file_w = wide(file);
    let params_w = params.map(|p| wide(OsStr::new(p)));
    let dir_w = dir.map(|d| wide(d.as_os_str()));
    // SAFETY: all pointers are NUL-terminated UTF-16 buffers that outlive the call, or null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb_w.as_ptr(),
            file_w.as_ptr(),
            params_w.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            dir_w.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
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

fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| c.is_whitespace() || c == '"') {
        return arg.to_owned();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

fn join_args<S: AsRef<OsStr>>(args: &[S]) -> String {
    args.iter()
        .map(|a| quote_arg(&a.as_ref().to_string_lossy()))
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ElevatedShellKind {
    Cmd,
    PowerShell,
}

/// Classify batch/cmd and PowerShell launchers whose elevated argument string needs
/// shell-aware validation and quoting.
fn elevated_shell_kind(program: &OsStr) -> Option<ElevatedShellKind> {
    let name = Path::new(program).file_name()?.to_str()?;
    let name = name.trim_end_matches(['.', ' ']).to_ascii_lowercase();
    let extension = Path::new(&name)
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default();
    if matches!(name.as_str(), "cmd" | "cmd.exe") || matches!(extension, "bat" | "cmd") {
        return Some(ElevatedShellKind::Cmd);
    }
    if matches!(
        name.as_str(),
        "powershell" | "powershell.exe" | "pwsh" | "pwsh.exe"
    ) || extension == "ps1"
    {
        return Some(ElevatedShellKind::PowerShell);
    }
    None
}

/// Reject characters that cmd.exe interprets even inside ordinary argument positions, and quote
/// remaining arguments with cmd-compatible double quotes (cmd does not use MSVC backslash
/// escaping for quotes).
fn validate_shell_args(args: &[String]) -> Result<(), String> {
    for arg in args {
        if arg.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '"' | '!' | '&' | '|' | '<' | '>' | '^' | '%' | '(' | ')'
                )
        }) {
            return Err(
                "refusing to run elevated shell script with shell metacharacters in args"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

/// Reject PowerShell expression and escaping metacharacters in elevated script arguments.
fn validate_powershell_args(args: &[String]) -> Result<(), String> {
    for arg in args {
        if arg.chars().any(|ch| {
            ch.is_control()
                || matches!(
                    ch,
                    '"' | '\''
                        | '`'
                        | '$'
                        | ';'
                        | '&'
                        | '|'
                        | '<'
                        | '>'
                        | '!'
                        | '^'
                        | '%'
                        | '('
                        | ')'
                        | '{'
                        | '}'
                        | '@'
                        | '#'
                )
        }) {
            return Err(
                "refusing to run elevated PowerShell script with shell metacharacters in args"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

fn elevated_args(program: &OsStr, args: &[String]) -> Result<Option<String>, String> {
    if args.is_empty() {
        return Ok(None);
    }
    match elevated_shell_kind(program) {
        Some(ElevatedShellKind::Cmd) => {
            validate_shell_args(args)?;
            Ok(Some(join_shell_args(args)))
        }
        Some(ElevatedShellKind::PowerShell) => {
            validate_powershell_args(args)?;
            Ok(Some(join_args(args)))
        }
        None => Ok(Some(join_args(args))),
    }
}

fn quote_cmd_arg(arg: &str) -> String {
    if arg.is_empty() {
        return "\"\"".to_owned();
    }
    if arg
        .chars()
        .any(|ch| ch.is_whitespace() || matches!(ch, ',' | ';' | '='))
    {
        format!("\"{arg}\"")
    } else {
        arg.to_owned()
    }
}

fn join_shell_args(args: &[String]) -> String {
    args.iter()
        .map(|arg| quote_cmd_arg(arg))
        .collect::<Vec<_>>()
        .join(" ")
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

/// Owned Job Object that binds a captured script and all descendants to one lifetime.
pub struct ScriptJob(HANDLE);

// SAFETY: a Windows Job Object HANDLE is a kernel object that may be used from multiple threads
// for termination and handle ownership; access to the wrapper itself is serialised by callers.
unsafe impl Send for ScriptJob {}
// SAFETY: same as Send; TerminateJobObject and CloseHandle are thread-safe kernel calls.
unsafe impl Sync for ScriptJob {}

impl ScriptJob {
    pub fn create() -> Result<Self, String> {
        // SAFETY: null security attributes/name create an anonymous job object owned by us.
        let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if handle.is_null() {
            return Err(format!(
                "could not create script job: {}",
                std::io::Error::last_os_error()
            ));
        }
        let job = Self(handle);
        // SAFETY: `job.0` is a live job handle; the info struct is initialised and sized correctly.
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: pointer and length match JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
        let ok = unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast::<c_void>(),
                std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        };
        if ok == 0 {
            return Err(format!(
                "could not configure script job: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(job)
    }

    pub fn assign(&self, child: &Child) -> Result<(), String> {
        // SAFETY: both handles are valid for the duration of the call; `child` owns its handle.
        let ok = unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) };
        if ok == 0 {
            return Err(format!(
                "could not bind script to job: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(())
    }

    pub fn terminate(&self) {
        // SAFETY: `self.0` is a live job handle; terminating an already-empty job is harmless.
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
        }
    }
}

impl Drop for ScriptJob {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: handle came from CreateJobObjectW and is closed exactly once.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

pub struct CapturedScript {
    pub child: Child,
    pub job: ScriptJob,
}

/// Resume the initially suspended primary thread of a newly created child process.
fn resume_suspended_child(child: &Child) -> Result<(), String> {
    let pid = child.id();
    // SAFETY: snapshot/thread handles are validated and closed on every path; THREADENTRY32 is
    // zero-initialised and its size is set as required by the Toolhelp API.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(format!(
                "could not enumerate script thread: {}",
                std::io::Error::last_os_error()
            ));
        }
        let mut entry: THREADENTRY32 = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<THREADENTRY32>() as u32;
        let mut resumed_any = false;
        let mut matched_pid = false;
        let mut last_error: Option<String> = None;
        if Thread32First(snapshot, &mut entry) != 0 {
            loop {
                if entry.th32OwnerProcessID == pid {
                    matched_pid = true;
                    let thread = OpenThread(THREAD_SUSPEND_RESUME, 0, entry.th32ThreadID);
                    if thread.is_null() {
                        last_error.get_or_insert_with(|| {
                            format!(
                                "could not open script thread: {}",
                                std::io::Error::last_os_error()
                            )
                        });
                    } else {
                        let previous = ResumeThread(thread);
                        let _ = CloseHandle(thread);
                        if previous == u32::MAX {
                            last_error = Some(format!(
                                "could not resume script: {}",
                                std::io::Error::last_os_error()
                            ));
                        } else if previous > 0 {
                            // Injected helper threads can appear before the suspended primary
                            // thread; keep scanning until a genuinely suspended thread resumes.
                            resumed_any = true;
                        }
                    }
                }
                if Thread32Next(snapshot, &mut entry) == 0 {
                    break;
                }
            }
        }
        let _ = CloseHandle(snapshot);
        if resumed_any {
            return Ok(());
        }
        if let Some(err) = last_error {
            return Err(err);
        }
        if !matched_pid {
            return Err("could not locate script thread".to_owned());
        }
        Err("could not resume script: no suspended thread was found".to_owned())
    }
}

/// Start a configured script with piped stdout/stderr for the HUD/detail output modes. The
/// process is created suspended and assigned to a kill-on-close Job Object before its first
/// instruction runs, so cancellation also terminates descendants that would otherwise inherit
/// the stdout/stderr pipes forever.
pub fn spawn_script_captured(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
) -> Result<CapturedScript, String> {
    if program.contains(['/', '\\']) && !Path::new(program).exists() {
        return Err(format!("could not start {program}: file not found"));
    }
    let job = ScriptJob::create()?;
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", Path::new(program).display()))?;
    if let Err(err) = job.assign(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }
    if let Err(err) = resume_suspended_child(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }
    Ok(CapturedScript { child, job })
}

/// Start a plugin executable with piped stdin/stdout/stderr inside a kill-on-close Job Object.
pub fn spawn_plugin_process(program: &Path, cwd: &Path) -> Result<CapturedScript, String> {
    let job = ScriptJob::create()?;
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .current_dir(cwd);
    let mut child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", program.display()))?;
    if let Err(err) = job.assign(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }
    if let Err(err) = resume_suspended_child(&child) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err);
    }
    Ok(CapturedScript { child, job })
}

/// Execute a configured launch target.
pub fn launch_target(target: &LaunchTarget) -> Result<(), String> {
    match target {
        LaunchTarget::Shortcut(path) => open_path(path),
        LaunchTarget::PackagedApp { app_id, .. } => {
            open_url(&format!("shell:AppsFolder\\{app_id}"))
        }
        LaunchTarget::Url(url) => open_url(url),
        LaunchTarget::App { path, args } if args.is_empty() => open_path(path),
        LaunchTarget::App { path, args } => spawn_detached(path.as_os_str(), args, None),
        LaunchTarget::Script {
            program, args, cwd, ..
        } => {
            if program.contains(['/', '\\']) && !Path::new(program).exists() {
                return Err(format!("could not start {program}: file not found"));
            }
            spawn_detached(OsStr::new(program), args, cwd.as_deref())
        }
        LaunchTarget::Workflow(_) => {
            Err("Workflows run through Runecall, not the shell".to_owned())
        }
    }
}

/// Launch a target elevated through the UAC prompt (`ShellExecuteW("runas", ...)`).
/// The user cancelling the prompt is reported as a normal, non-fatal error.
pub fn launch_admin(target: &LaunchTarget) -> Result<(), String> {
    match target {
        LaunchTarget::Shortcut(path) => shell_execute_verb("runas", path.as_os_str(), None, None),
        LaunchTarget::App { path, args } => {
            let params = elevated_args(path.as_os_str(), args)?;
            shell_execute_verb("runas", path.as_os_str(), params.as_deref(), None)
        }
        LaunchTarget::PackagedApp { app_id, .. } => shell_execute_verb(
            "runas",
            OsStr::new(&format!("shell:AppsFolder\\{app_id}")),
            None,
            None,
        ),
        LaunchTarget::Script {
            program, args, cwd, ..
        } => {
            let params = elevated_args(OsStr::new(program), args)?;
            shell_execute_verb(
                "runas",
                OsStr::new(program),
                params.as_deref(),
                cwd.as_deref(),
            )
        }
        LaunchTarget::Workflow(_) => {
            Err("Workflows cannot be launched as administrator".to_owned())
        }
        LaunchTarget::Url(_) => Err("URLs cannot be opened as administrator".to_owned()),
    }
}

/// Launch a helper elevated through UAC and wait for it to exit. Returns an error when the user
/// cancels the prompt, the helper fails, or `cancel` is tripped while waiting.
pub fn run_elevated_helper(
    program: &Path,
    args: &[OsString],
    cancel: &std::sync::atomic::AtomicBool,
    cancel_path: &Path,
) -> Result<(), String> {
    use std::sync::atomic::Ordering;

    let verb_w = wide(OsStr::new("runas"));
    let file_w = wide(program.as_os_str());
    let params = join_args(args);
    let params_w = wide(OsStr::new(&params));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        hwnd: std::ptr::null_mut(),
        lpVerb: verb_w.as_ptr(),
        lpFile: file_w.as_ptr(),
        lpParameters: params_w.as_ptr(),
        lpDirectory: std::ptr::null(),
        nShow: SW_HIDE,
        ..SHELLEXECUTEINFOW::default()
    };
    // SAFETY: `info` is a fully initialised SHELLEXECUTEINFOW whose pointers reference wide
    // buffers that live until ShellExecuteExW returns. UAC cancellation is reported by the API.
    let launched = unsafe { ShellExecuteExW(&mut info) };
    if launched == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(1223) {
            return Err("Administrator approval was cancelled".to_owned());
        }
        return Err(format!(
            "Could not start the elevated scan helper: {} (error {})",
            err,
            err.raw_os_error().unwrap_or(0)
        ));
    }
    let handle = info.hProcess;
    if handle.is_null() {
        return Err("Elevated scan helper did not expose a process handle".to_owned());
    }
    let finish = |handle: HANDLE| -> Result<(), String> {
        let mut code: u32 = 0;
        // SAFETY: `handle` is valid and `code` is a writable u32 output.
        unsafe {
            GetExitCodeProcess(handle, &mut code);
            CloseHandle(handle);
        }
        if code == 0 {
            Ok(())
        } else {
            Err(format!("Privileged scan helper failed (exit code {code})"))
        }
    };
    loop {
        if cancel.load(Ordering::Acquire) {
            // Ask the child to stop cooperatively. The elevated process cannot be terminated from
            // this unelevated token, so signal its cancel file and wait briefly for it to exit.
            let _ = std::fs::write(cancel_path, b"cancel");
            // SAFETY: `handle` is a valid process handle owned by this function.
            let wait = unsafe { WaitForSingleObject(handle, 3000) };
            if wait == WAIT_OBJECT_0 {
                let _ = finish(handle);
            } else {
                // SAFETY: closing our handle does not terminate the elevated process, which will
                // observe the cancel file and exit on its own.
                unsafe {
                    TerminateProcess(handle, 1);
                    CloseHandle(handle);
                }
            }
            return Err("Privileged scan cancelled".to_owned());
        }
        // SAFETY: `handle` is a valid process handle owned by this function.
        let wait = unsafe { WaitForSingleObject(handle, 100) };
        match wait {
            WAIT_OBJECT_0 => return finish(handle),
            WAIT_TIMEOUT => {}
            WAIT_FAILED => {
                let err = std::io::Error::last_os_error();
                // SAFETY: `handle` is a valid process handle owned by this function.
                unsafe {
                    CloseHandle(handle);
                }
                return Err(format!("Could not wait for privileged scan helper: {err}"));
            }
            other => {
                // SAFETY: `handle` is a valid process handle owned by this function.
                unsafe {
                    CloseHandle(handle);
                }
                return Err(format!(
                    "Unexpected wait result while waiting for privileged scan helper ({other})"
                ));
            }
        }
    }
}

/// Read a `REG_SZ` / `REG_EXPAND_SZ` value from the Windows registry.
fn read_reg_string(root: HKEY, subkey: &str, value_name: Option<&str>) -> Option<String> {
    let subkey_w = wide(OsStr::new(subkey));
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `subkey_w` is NUL-terminated UTF-16 and `key` receives the opened handle.
    let status = unsafe { RegOpenKeyExW(root, subkey_w.as_ptr(), 0, KEY_READ, &mut key) };
    if status != 0 {
        return None;
    }
    let name_w = value_name.map(|n| wide(OsStr::new(n)));
    let name_ptr = name_w.as_ref().map_or(std::ptr::null(), |v| v.as_ptr());
    let mut kind: u32 = 0;
    let mut bytes: u32 = 0;
    // SAFETY: queries value type and required byte size with a null data buffer.
    let q = unsafe {
        RegQueryValueExW(
            key,
            name_ptr,
            std::ptr::null_mut(),
            &mut kind,
            std::ptr::null_mut(),
            &mut bytes,
        )
    };
    if q != 0 || bytes == 0 || (kind != REG_SZ && kind != REG_EXPAND_SZ) {
        // SAFETY: matches successful RegOpenKeyExW.
        unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buf = vec![0u16; (bytes as usize).div_ceil(2)];
    let mut out_bytes = (buf.len() * 2) as u32;
    // SAFETY: `buf` is allocated to hold `out_bytes` bytes of UTF-16 data.
    let q = unsafe {
        RegQueryValueExW(
            key,
            name_ptr,
            std::ptr::null_mut(),
            &mut kind,
            buf.as_mut_ptr().cast::<u8>(),
            &mut out_bytes,
        )
    };
    // SAFETY: matches successful RegOpenKeyExW.
    unsafe { RegCloseKey(key) };
    if q != 0 {
        return None;
    }
    let len = (out_bytes as usize / 2).min(buf.len());
    let slice = &buf[..len];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let raw = String::from_utf16_lossy(&slice[..end]);
    (!raw.is_empty()).then_some(raw)
}

/// Extract the executable path from a registry `shell\open\command` string.
fn parse_command_exe(command: &str) -> Option<PathBuf> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return None;
    }
    let exe = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split_once('"')?.0
    } else {
        trimmed.split_whitespace().next()?
    };
    let path = PathBuf::from(exe);
    (!exe.is_empty()).then_some(path)
}

fn default_browser_exe() -> Option<PathBuf> {
    let prog_id = read_reg_string(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice",
        Some("ProgId"),
    )?;
    let cmd = read_reg_string(
        HKEY_CLASSES_ROOT,
        &format!(r"{prog_id}\shell\open\command"),
        None,
    )?;
    parse_command_exe(&cmd)
}

fn is_gecko_browser(exe_name: &str) -> bool {
    matches!(
        exe_name,
        "zen.exe"
            | "firefox.exe"
            | "librewolf.exe"
            | "floorp.exe"
            | "waterfox.exe"
            | "palemoon.exe"
            | "mullvadbrowser.exe"
            | "tor.exe"
    )
}

fn chromium_prefs_relpath(exe_name: &str) -> Option<&'static str> {
    match exe_name {
        "chrome.exe" => Some(r"Google\Chrome\User Data\Default\Preferences"),
        "msedge.exe" => Some(r"Microsoft\Edge\User Data\Default\Preferences"),
        "brave.exe" => Some(r"BraveSoftware\Brave-Browser\User Data\Default\Preferences"),
        "vivaldi.exe" => Some(r"Vivaldi\User Data\Default\Preferences"),
        "chromium.exe" => Some(r"Chromium\User Data\Default\Preferences"),
        _ => None,
    }
}

fn read_chromium_search_url(exe_name: &str, query: &str) -> Option<String> {
    let rel = chromium_prefs_relpath(exe_name)?;
    let local_app_data = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    let raw = std::fs::read_to_string(local_app_data.join(rel)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let template = json
        .pointer("/default_search_provider_data/template_url_data/url")
        .and_then(|v| v.as_str())?;
    if !template.starts_with("http://") && !template.starts_with("https://") {
        return None;
    }
    if !template.contains("{searchTerms}") {
        return None;
    }
    let encoded = crate::search::url::encode_component(query);
    Some(template.replace("{searchTerms}", &encoded))
}

fn gecko_app_subdir(exe_name: &str) -> Option<&'static str> {
    match exe_name {
        "zen.exe" => Some("zen"),
        "firefox.exe" => Some(r"Mozilla\Firefox"),
        "librewolf.exe" => Some("librewolf"),
        "floorp.exe" => Some("Floorp"),
        "waterfox.exe" => Some("Waterfox"),
        "palemoon.exe" => Some(r"Moonchild Productions\Pale Moon"),
        "mullvadbrowser.exe" => Some(r"Mullvad\MullvadBrowser"),
        _ => None,
    }
}

fn parse_profiles_ini_default(ini: &str, base_dir: &Path) -> Option<PathBuf> {
    // Prefer `[Install...]` `Default=<rel>` (active profile on modern Firefox/Zen).
    let mut section = "";
    let mut install_default: Option<&str> = None;
    let mut profile_default: Option<&str> = None;
    let mut current_path: Option<&str> = None;
    let mut current_is_default = false;
    let mut current_is_relative = true;
    let mut profile_relative = true;

    for raw_line in ini.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with([';', '#']) {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            if section.starts_with("Profile") && current_is_default && current_path.is_some() {
                profile_default = current_path;
                profile_relative = current_is_relative;
            }
            section = name;
            current_path = None;
            current_is_default = false;
            current_is_relative = true;
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim());
        if section.starts_with("Install") && k.eq_ignore_ascii_case("Default") && !v.is_empty() {
            install_default = Some(v);
        } else if section.starts_with("Profile") {
            if k.eq_ignore_ascii_case("Path") && !v.is_empty() {
                current_path = Some(v);
            } else if k.eq_ignore_ascii_case("Default") && v == "1" {
                current_is_default = true;
            } else if k.eq_ignore_ascii_case("IsRelative") && v == "0" {
                current_is_relative = false;
            }
        }
    }
    if section.starts_with("Profile") && current_is_default && current_path.is_some() {
        profile_default = current_path;
        profile_relative = current_is_relative;
    }

    if let Some(rel) = install_default {
        return Some(base_dir.join(rel.replace('/', "\\")));
    }
    let prof = profile_default?;
    if profile_relative {
        Some(base_dir.join(prof.replace('/', "\\")))
    } else {
        Some(PathBuf::from(prof))
    }
}

/// Decompress Mozilla's `mozLz40\0` container (8-byte magic + 4-byte LE length + raw LZ4 block).
fn decode_mozlz4(data: &[u8]) -> Option<Vec<u8>> {
    const MAGIC: &[u8; 8] = b"mozLz40\0";
    const MAX_UNCOMPRESSED: usize = 4 * 1024 * 1024;
    if data.len() < 12 || &data[..8] != MAGIC {
        return None;
    }
    let expected = u32::from_le_bytes(data[8..12].try_into().ok()?) as usize;
    if expected > MAX_UNCOMPRESSED {
        return None;
    }
    let src = &data[12..];
    let mut out = Vec::with_capacity(expected);
    let mut i = 0;
    while i < src.len() {
        let token = src[i];
        i += 1;
        let mut lit_len = (token >> 4) as usize;
        if lit_len == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                lit_len = lit_len.checked_add(b as usize)?;
                if b != 255 {
                    break;
                }
            }
        }
        let lit_end = i.checked_add(lit_len)?;
        let lit = src.get(i..lit_end)?;
        if out.len().checked_add(lit.len())? > MAX_UNCOMPRESSED {
            return None;
        }
        out.extend_from_slice(lit);
        i = lit_end;
        if i >= src.len() {
            break;
        }
        let off_lo = *src.get(i)? as usize;
        let off_hi = *src.get(i + 1)? as usize;
        i += 2;
        let offset = off_lo | (off_hi << 8);
        if offset == 0 || offset > out.len() {
            return None;
        }
        let mut match_len = (token & 0x0f) as usize + 4;
        if (token & 0x0f) == 15 {
            loop {
                let b = *src.get(i)?;
                i += 1;
                match_len = match_len.checked_add(b as usize)?;
                if b != 255 {
                    break;
                }
            }
        }
        if out.len().checked_add(match_len)? > MAX_UNCOMPRESSED {
            return None;
        }
        for _ in 0..match_len {
            let byte = out[out.len() - offset];
            out.push(byte);
        }
    }
    Some(out)
}

fn gecko_engine_url_template(json: &serde_json::Value) -> Option<String> {
    let meta = json.get("metaData")?;
    let str_field = |k| {
        meta.get(k)
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
    };
    let engine_id = str_field("defaultEngineId").or_else(|| str_field("appDefaultEngineId"))?;
    let id_lower = engine_id.to_ascii_lowercase();

    // Prefer an explicit URL template stored on the engine entry (custom/OpenSearch engines).
    if let Some(engines) = json.get("engines").and_then(|v| v.as_array())
        && let Some(entry) = engines
            .iter()
            .find(|e| e.get("id").and_then(|v| v.as_str()) == Some(engine_id))
        && let Some(urls) = entry.get("_urls").and_then(|v| v.as_array())
    {
        for u in urls {
            let ty = u.get("type").and_then(|v| v.as_str()).unwrap_or("");
            if !ty.is_empty() && ty != "text/html" {
                continue;
            }
            if let Some(tpl) = u.get("template").and_then(|v| v.as_str())
                && (tpl.starts_with("https://") || tpl.starts_with("http://"))
            {
                if tpl.contains("{searchTerms}") {
                    return Some(tpl.to_owned());
                }
                if let Some(params) = u.get("params").and_then(|v| v.as_array()) {
                    let mut pairs = Vec::new();
                    let mut has_search_terms = false;
                    for p in params {
                        let Some(name) = p.get("name").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        let Some(val) = p.get("value").and_then(|v| v.as_str()) else {
                            continue;
                        };
                        if name.is_empty() {
                            continue;
                        }
                        let encoded_name = crate::search::url::encode_component(name);
                        let encoded_val = if val == "{searchTerms}" {
                            has_search_terms = true;
                            "{searchTerms}".to_owned()
                        } else if val.contains("{searchTerms}") {
                            has_search_terms = true;
                            val.split("{searchTerms}")
                                .map(crate::search::url::encode_component)
                                .collect::<Vec<_>>()
                                .join("{searchTerms}")
                        } else {
                            crate::search::url::encode_component(val)
                        };
                        pairs.push(format!("{encoded_name}={encoded_val}"));
                    }
                    if has_search_terms {
                        let sep = if tpl.contains('?') { '&' } else { '?' };
                        return Some(format!("{tpl}{sep}{}", pairs.join("&")));
                    }
                }
            }
        }
    }

    let built_in = if id_lower.starts_with("google") {
        "https://www.google.com/search?q={searchTerms}"
    } else if id_lower.starts_with("ddg") || id_lower.starts_with("duckduckgo") {
        "https://duckduckgo.com/?q={searchTerms}"
    } else if id_lower.starts_with("bing") {
        "https://www.bing.com/search?q={searchTerms}"
    } else if id_lower.starts_with("brave") {
        "https://search.brave.com/search?q={searchTerms}"
    } else if id_lower.starts_with("perplexity") {
        "https://www.perplexity.ai/search?q={searchTerms}"
    } else if id_lower.starts_with("kagi") {
        "https://kagi.com/search?q={searchTerms}"
    } else if id_lower.starts_with("ecosia") {
        "https://www.ecosia.org/search?q={searchTerms}"
    } else if id_lower.starts_with("qwant") {
        "https://www.qwant.com/?q={searchTerms}"
    } else if id_lower.starts_with("startpage") {
        "https://www.startpage.com/do/search?q={searchTerms}"
    } else if id_lower.starts_with("wikipedia") {
        "https://en.wikipedia.org/wiki/Special:Search?search={searchTerms}"
    } else if id_lower.starts_with("yahoo") {
        "https://search.yahoo.com/search?p={searchTerms}"
    } else {
        return None;
    };
    Some(built_in.to_owned())
}

fn read_gecko_search_url(exe_name: &str, query: &str) -> Option<String> {
    let subdir = gecko_app_subdir(exe_name)?;
    let app_data = PathBuf::from(std::env::var_os("APPDATA")?);
    let base_dir = app_data.join(subdir);
    let ini = std::fs::read_to_string(base_dir.join("profiles.ini")).ok()?;
    let profile_dir = parse_profiles_ini_default(&ini, &base_dir)?;
    let compressed = std::fs::read(profile_dir.join("search.json.mozlz4")).ok()?;
    let decompressed = decode_mozlz4(&compressed)?;
    let json: serde_json::Value = serde_json::from_slice(&decompressed).ok()?;
    let template = gecko_engine_url_template(&json)?;
    let encoded = crate::search::url::encode_component(query);
    Some(template.replace("{searchTerms}", &encoded))
}

fn window_matches_browser_exe(w: &crate::model::WindowEntry, exe_name: &str) -> bool {
    let exe_lower = exe_name.to_ascii_lowercase();
    if let Some(key) = &w.icon_key {
        let k = key.to_ascii_lowercase();
        return k.ends_with(&format!("\\{exe_lower}")) || k.ends_with(&format!("/{exe_lower}"));
    }
    let stem = exe_lower.strip_suffix(".exe").unwrap_or(&exe_lower);
    w.app.eq_ignore_ascii_case(stem)
}

fn is_browser_window_open(exe_name: &str) -> bool {
    super::windows::list_windows(std::process::id())
        .into_iter()
        .any(|w| window_matches_browser_exe(&w, exe_name))
}

/// Search the web using the default browser's own search engine without forcing a new window.
///
/// - Gecko/Firefox-family browsers (Zen, Firefox, LibreWolf, Floorp, Waterfox, etc.):
///   - Reads the active profile's `search.json.mozlz4` so the query opens as a **new tab** in the
///     existing browser window via `ShellExecuteW` using the user's configured default engine.
///   - Falls back to `--search <query>` **only** when the browser is not already open, because
///     Gecko hardcodes `--search` to force a new window even when an instance is running.
/// - Chromium-family browsers read their `Default\Preferences` search URL template when exposed.
/// - Otherwise opens a standard search URL in the default browser via `ShellExecuteW`.
pub fn search_web(query: &str) -> Result<(), String> {
    if let Some(exe) = default_browser_exe()
        && exe.is_file()
        && let Some(name) = exe
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
    {
        if is_gecko_browser(&name) {
            if let Some(url) = read_gecko_search_url(&name, query) {
                return open_url(&url);
            }
            if !is_browser_window_open(&name) {
                let args = vec!["--search".to_owned(), query.to_owned()];
                return spawn_detached(exe.as_os_str(), &args, None);
            }
        } else if let Some(url) = read_chromium_search_url(&name, query) {
            return open_url(&url);
        }
    }
    let url = format!(
        "https://duckduckgo.com/?q={}",
        crate::search::url::encode_component(query)
    );
    open_url(&url)
}

/// Show a file in File Explorer, selecting it when possible via `SHOpenFolderAndSelectItems`
/// (avoiding `explorer.exe /select,` comma-splitting and argument injection).
pub fn reveal_path(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    if clean.is_dir() {
        return open_path(&clean);
    }
    if !clean.exists() {
        return Err(format!("{} no longer exists", clean.display()));
    }
    let _com = super::shortcut::ComGuard::init_sta();
    let wide_path = wide(clean.as_os_str());
    // SAFETY: `wide_path` is NUL-terminated UTF-16; the returned PIDL is freed with CoTaskMemFree.
    let hr = unsafe {
        let pidl = ILCreateFromPathW(wide_path.as_ptr());
        if pidl.is_null() {
            return Err(format!("could not locate {}", clean.display()));
        }
        let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
        CoTaskMemFree(pidl as *const core::ffi::c_void);
        hr
    };
    if hr >= 0 {
        Ok(())
    } else if let Some(parent) = clean.parent() {
        open_path(parent)
    } else {
        Err(format!("could not reveal {} (0x{hr:08x})", clean.display()))
    }
}

/// Open a console rooted at `dir` in a new window.
pub fn open_terminal(dir: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(dir);
    if !clean.is_dir() {
        return Err(format!("{} is not a folder", clean.display()));
    }
    let child = Command::new(system_binary(r"System32\cmd.exe"))
        .arg("/K")
        .arg("title Runecall Terminal")
        .current_dir(&clean)
        .creation_flags(CREATE_NEW_CONSOLE)
        .spawn()
        .map_err(|err| format!("could not open terminal: {err}"))?;
    drop(child);
    Ok(())
}

/// Open `commands.toml` in the registered editor, falling back to Notepad when there is no file
/// association.
pub fn open_in_editor(path: &Path) -> Result<(), String> {
    match open_path(path) {
        Ok(()) => Ok(()),
        Err(shell_err) => {
            let clean = super::shortcut::strip_extended_prefix(path);
            let child = Command::new(system_binary(r"System32\notepad.exe"))
                .arg(&clean)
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

/// Rename a file or folder on disk. Refuses to overwrite an existing different path.
pub fn rename_path(from: &Path, to: &Path) -> Result<(), String> {
    let from = super::shortcut::strip_extended_prefix(from);
    let to = super::shortcut::strip_extended_prefix(to);
    if !from.exists() {
        return Err(format!("{} no longer exists", from.display()));
    }
    let case_only = from.parent() == to.parent()
        && from
            .file_name()
            .and_then(|name| name.to_str())
            .zip(to.file_name().and_then(|name| name.to_str()))
            .is_some_and(|(old, new)| old != new && old.eq_ignore_ascii_case(new));
    if to.exists() && !case_only {
        return Err(format!("{} already exists", to.display()));
    }
    std::fs::rename(&from, &to).map_err(|err| format!("could not rename {}: {err}", from.display()))
}

/// Create a new directory at `path` (fails if it already exists).
pub fn create_folder(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    std::fs::create_dir(&clean)
        .map_err(|err| format!("could not create folder {}: {err}", clean.display()))
}

/// Create a new empty file at `path` (fails if it already exists).
pub fn create_file(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&clean)
        .map(|_| ())
        .map_err(|err| format!("could not create file {}: {err}", clean.display()))
}

fn copy_file_new(from: &Path, to: &Path) -> Result<(), String> {
    let mut source = std::fs::File::open(from)
        .map_err(|err| format!("could not read {}: {err}", from.display()))?;
    let mut destination = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|err| format!("could not create {}: {err}", to.display()))?;
    std::io::copy(&mut source, &mut destination)
        .map(|_| ())
        .map_err(|err| {
            format!(
                "could not copy {} to {}: {err}",
                from.display(),
                to.display()
            )
        })
}

/// Copy the contents of an already-created destination directory.
fn copy_dir_contents(from: &Path, to: &Path) -> Result<(), String> {
    let read = std::fs::read_dir(from)
        .map_err(|err| format!("could not read {}: {err}", from.display()))?;
    for entry in read {
        let entry = entry.map_err(|err| format!("could not read {}: {err}", from.display()))?;
        let src = entry.path();
        let dst = to.join(entry.file_name());
        let file_type = entry
            .file_type()
            .map_err(|err| format!("could not inspect {}: {err}", src.display()))?;
        if file_type.is_dir() {
            std::fs::create_dir(&dst)
                .map_err(|err| format!("could not create {}: {err}", dst.display()))?;
            copy_dir_contents(&src, &dst)?;
        } else if file_type.is_file() {
            copy_file_new(&src, &dst)?;
        }
    }
    Ok(())
}

/// Copy a file or folder to a new path without overwriting existing items.
pub fn copy_path(from: &Path, to: &Path) -> Result<(), String> {
    let from = super::shortcut::strip_extended_prefix(from);
    let to = super::shortcut::strip_extended_prefix(to);
    if !from.exists() {
        return Err(format!("{} no longer exists", from.display()));
    }
    if to.exists() {
        return Err(format!("{} already exists", to.display()));
    }
    if from.is_dir() {
        if crate::path_browse::path_contains(&from, &to) {
            return Err(format!(
                "cannot copy {} into itself or a descendant",
                from.display()
            ));
        }
        // Only remove the destination if this call actually created it.
        match std::fs::create_dir(&to) {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                return Err(format!("{} already exists", to.display()));
            }
            Err(err) => return Err(format!("could not create {}: {err}", to.display())),
        }
        match copy_dir_contents(&from, &to) {
            Ok(()) => Ok(()),
            Err(err) => {
                let _ = std::fs::remove_dir_all(&to);
                Err(err)
            }
        }
    } else if from.is_file() {
        copy_file_new(&from, &to)
    } else {
        Err(format!("cannot copy {}", from.display()))
    }
}

/// Move a file or folder to a new path. Uses rename on the same volume and falls back to the
/// shell move handler for cross-volume moves. Never overwrites an existing destination.
pub fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    let from = super::shortcut::strip_extended_prefix(from);
    let to = super::shortcut::strip_extended_prefix(to);
    if !from.exists() {
        return Err(format!("{} no longer exists", from.display()));
    }
    let to_abs = std::path::absolute(&to)
        .map_err(|err| format!("could not resolve {}: {err}", to.display()))?;
    if to_abs.exists() {
        return Err(format!("{} already exists", to_abs.display()));
    }
    if from.is_dir() && crate::path_browse::path_contains(&from, &to_abs) {
        return Err(format!(
            "cannot move {} into itself or a descendant",
            from.display()
        ));
    }
    let Some(dest_dir) = to_abs.parent() else {
        return Err(format!("{} has no destination folder", to.display()));
    };
    if !dest_dir.is_dir() {
        return Err(format!("{} is not a folder", dest_dir.display()));
    }
    let from_abs = std::path::absolute(&from)
        .map_err(|err| format!("could not resolve {}: {err}", from.display()))?;
    let rename_err = match std::fs::rename(&from_abs, &to_abs) {
        Ok(()) => return Ok(()),
        Err(err) => err,
    };

    // Cross-volume fallback: SHFileOperation handles both files and folders.
    let _com = super::shortcut::ComGuard::init_sta();
    let mut from_w: Vec<u16> = from_abs.as_os_str().encode_wide().collect();
    from_w.push(0);
    from_w.push(0);
    let mut to_w: Vec<u16> = to_abs.as_os_str().encode_wide().collect();
    to_w.push(0);
    to_w.push(0);
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_MOVE,
        pFrom: from_w.as_ptr(),
        pTo: to_w.as_ptr(),
        fFlags: (FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_NOCONFIRMMKDIR) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `op` points to double-NUL-terminated UTF-16 path buffers that outlive the call;
    // optional pointers are null and flags request a silent move.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted == 0 && to_abs.exists() {
        Ok(())
    } else {
        Err(format!("could not move {}: {rename_err}", from.display()))
    }
}

/// Move a file or folder to the Windows Recycle Bin (recoverable via Explorer/Undo).
pub fn recycle_path(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    let absolute = std::path::absolute(&clean)
        .map_err(|err| format!("could not resolve {}: {err}", clean.display()))?;
    if !absolute.exists() {
        return Err(format!("{} no longer exists", absolute.display()));
    }
    let _com = super::shortcut::ComGuard::init_sta();
    let mut from: Vec<u16> = absolute.as_os_str().encode_wide().collect();
    from.push(0);
    from.push(0); // SHFileOperation requires a double-NUL-terminated path list.
    let mut op = SHFILEOPSTRUCTW {
        hwnd: std::ptr::null_mut(),
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        pTo: std::ptr::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16,
        fAnyOperationsAborted: 0,
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: std::ptr::null(),
    };
    // SAFETY: `op` points to a valid double-NUL-terminated UTF-16 path buffer that outlives the
    // call; optional pointers are null and flags request a silent recyclable delete.
    let code = unsafe { SHFileOperationW(&mut op) };
    if code == 0 && op.fAnyOperationsAborted == 0 {
        Ok(())
    } else {
        Err(format!(
            "Windows could not move {} to the Recycle Bin (code 0x{code:x})",
            absolute.display()
        ))
    }
}

/// Show a folder in File Explorer without recreating deleted directories.
pub fn open_folder(path: &Path) -> Result<(), String> {
    let clean = super::shortcut::strip_extended_prefix(path);
    if !clean.is_dir() {
        return Err(format!("{} no longer exists", clean.display()));
    }
    open_path(&clean)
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
    fn create_and_copy_paths_work_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        create_folder(&folder).unwrap();
        assert!(create_folder(&folder).is_err());

        let file = folder.join("note.txt");
        create_file(&file).unwrap();
        assert!(create_file(&file).is_err());
        std::fs::write(&file, "hello").unwrap();

        let file_copy = dir.path().join("note-copy.txt");
        copy_path(&file, &file_copy).unwrap();
        assert_eq!(std::fs::read_to_string(&file_copy).unwrap(), "hello");
        assert!(copy_path(&file, &file_copy).is_err());

        let folder_copy = dir.path().join("folder-copy");
        copy_path(&folder, &folder_copy).unwrap();
        assert_eq!(
            std::fs::read_to_string(folder_copy.join("note.txt")).unwrap(),
            "hello"
        );
        assert!(copy_path(&file, &dir.path().join("missing-parent/file.txt")).is_err());
    }

    #[test]
    fn missing_app_returns_shell_error_without_panicking() {
        let missing = PathBuf::from(r"C:\runecall-does-not-exist\missing-app-xyz.exe");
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
            output: crate::model::ScriptOutputMode::Silent,
            pattern: None,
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
            program: "runecall-no-such-program-xyz".into(),
            args: vec![],
            cwd: None,
            output: crate::model::ScriptOutputMode::Silent,
            pattern: None,
        })
        .unwrap_err();
        assert!(err.contains("could not start"), "err: {err}");
        let err = launch_target(&LaunchTarget::Script {
            program: r"C:\runecall-missing\script.ps1".into(),
            args: vec![],
            cwd: None,
            output: crate::model::ScriptOutputMode::Silent,
            pattern: None,
        })
        .unwrap_err();
        assert!(err.contains("file not found"), "err: {err}");
    }

    #[test]
    fn captured_script_spawn_pipes_output() {
        use std::io::Read;
        let mut captured =
            spawn_script_captured("cmd.exe", &["/C".into(), "echo captured".into()], None)
                .expect("cmd.exe should start");
        let mut stdout = String::new();
        captured
            .child
            .stdout
            .take()
            .expect("piped stdout")
            .read_to_string(&mut stdout)
            .unwrap();
        let status = captured.child.wait().unwrap();
        assert!(status.success());
        assert_eq!(stdout.trim(), "captured");
        let err = match spawn_script_captured("runecall-no-such-program-xyz", &[], None) {
            Ok(_) => panic!("missing program should fail"),
            Err(err) => err,
        };
        assert!(err.contains("could not start"), "err: {err}");
    }

    #[test]
    fn rename_path_renames_and_refuses_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.txt");
        let second = dir.path().join("second.txt");
        let renamed = dir.path().join("renamed.txt");
        std::fs::write(&first, "a").unwrap();
        std::fs::write(&second, "b").unwrap();
        rename_path(&first, &renamed).unwrap();
        assert!(!first.exists());
        assert_eq!(std::fs::read_to_string(&renamed).unwrap(), "a");
        let err = rename_path(&renamed, &second).unwrap_err();
        assert!(err.contains("already exists"), "err: {err}");
        assert_eq!(
            std::fs::read_to_string(&renamed).unwrap(),
            "a",
            "destination collision leaves source intact"
        );
        let err = rename_path(&dir.path().join("missing"), &dir.path().join("x")).unwrap_err();
        assert!(err.contains("no longer exists"), "err: {err}");

        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("child.txt"), "c").unwrap();
        let renamed_folder = dir.path().join("renamed-folder");
        rename_path(&folder, &renamed_folder).unwrap();
        assert!(!folder.exists());
        assert_eq!(
            std::fs::read_to_string(renamed_folder.join("child.txt")).unwrap(),
            "c"
        );
    }

    #[test]
    fn move_path_moves_files_and_folders_and_refuses_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let destination = dir.path().join("destination");
        std::fs::create_dir(&destination).unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "hello").unwrap();
        let moved_file = destination.join("note.txt");
        move_path(&file, &moved_file).unwrap();
        assert!(!file.exists());
        assert_eq!(std::fs::read_to_string(&moved_file).unwrap(), "hello");

        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("inside.txt"), "x").unwrap();
        let moved_folder = destination.join("folder");
        move_path(&folder, &moved_folder).unwrap();
        assert!(!folder.exists());
        assert!(moved_folder.join("inside.txt").is_file());

        let collision = destination.join("other.txt");
        std::fs::write(&collision, "existing").unwrap();
        let err = move_path(&moved_file, &collision).unwrap_err();
        assert!(err.contains("already exists"), "err: {err}");
        assert!(moved_file.is_file(), "source survives a collision");

        let err = move_path(&dir.path().join("missing"), &destination.join("x")).unwrap_err();
        assert!(err.contains("no longer exists"), "err: {err}");
    }

    #[test]
    fn recycle_path_rejects_missing_paths() {
        let dir = tempfile::tempdir().unwrap();
        let err = recycle_path(&dir.path().join("missing")).unwrap_err();
        assert!(err.contains("no longer exists"), "err: {err}");
    }

    #[test]
    fn parse_command_exe_handles_quoted_and_unquoted_paths() {
        assert_eq!(
            parse_command_exe(r#""C:\Program Files\Zen Browser\zen.exe" -osint -url "%1""#),
            Some(PathBuf::from(r"C:\Program Files\Zen Browser\zen.exe"))
        );
        assert_eq!(
            parse_command_exe(r"C:\firefox\firefox.exe -url %1"),
            Some(PathBuf::from(r"C:\firefox\firefox.exe"))
        );
        assert_eq!(parse_command_exe(""), None);
    }

    #[test]
    fn gecko_profiles_ini_and_engine_templates_parse_cleanly() {
        let base = Path::new(r"C:\Users\u\AppData\Roaming\zen");
        let ini = "\
[InstallF0DC299D809B9700]
Default=Profiles/active.Default
Locked=1

[Profile0]
Name=Other
IsRelative=1
Path=Profiles/other
Default=1
";
        assert_eq!(
            parse_profiles_ini_default(ini, base),
            Some(base.join(r"Profiles\active.Default"))
        );

        let json: serde_json::Value = serde_json::json!({
            "metaData": { "appDefaultEngineId": "google" }
        });
        assert_eq!(
            gecko_engine_url_template(&json).as_deref(),
            Some("https://www.google.com/search?q={searchTerms}")
        );

        let custom: serde_json::Value = serde_json::json!({
            "metaData": { "defaultEngineId": "my-engine", "appDefaultEngineId": "ddg" },
            "engines": [{
                "id": "my-engine",
                "_urls": [{ "type": "text/html", "template": "https://example.com/s?q={searchTerms}" }]
            }]
        });
        assert_eq!(
            gecko_engine_url_template(&custom).as_deref(),
            Some("https://example.com/s?q={searchTerms}")
        );

        // `null` or empty `defaultEngineId` falls back cleanly to `appDefaultEngineId`.
        for val in [serde_json::Value::Null, serde_json::json!("")] {
            let fallback = serde_json::json!({
                "metaData": { "defaultEngineId": val, "appDefaultEngineId": "google" }
            });
            assert_eq!(
                gecko_engine_url_template(&fallback).as_deref(),
                Some("https://www.google.com/search?q={searchTerms}")
            );
        }

        // OpenSearch `_urls[].params` appends query parameters when template has no placeholder.
        let params_engine: serde_json::Value = serde_json::json!({
            "metaData": { "defaultEngineId": "os-engine" },
            "engines": [{
                "id": "os-engine",
                "_urls": [{
                    "type": "text/html",
                    "template": "https://example.com/search",
                    "params": [
                        { "name": "q", "value": "{searchTerms}" },
                        { "name": "src", "value": "zen bar" }
                    ]
                }]
            }]
        });
        assert_eq!(
            gecko_engine_url_template(&params_engine).as_deref(),
            Some("https://example.com/search?q={searchTerms}&src=zen%20bar")
        );
    }

    #[test]
    fn browser_window_matching_avoids_substring_false_positives() {
        let mk = |app: &str, icon_key: Option<&str>| crate::model::WindowEntry {
            hwnd: 1,
            title: "Title".into(),
            app: app.into(),
            pid: 10,
            minimized: false,
            icon_key: icon_key.map(str::to_owned),
        };
        assert!(!window_matches_browser_exe(
            &mk("Calculator", Some(r"exe:c:\windows\system32\calc.exe")),
            "tor.exe"
        ));
        assert!(!window_matches_browser_exe(
            &mk("Ryzen Master", Some(r"exe:c:\program files\amd\ryzen.exe")),
            "zen.exe"
        ));
        assert!(!window_matches_browser_exe(
            &mk("Calculator", None),
            "tor.exe"
        ));
        assert!(window_matches_browser_exe(
            &mk("Zen", Some(r"exe:c:\program files\zen browser\zen.exe")),
            "zen.exe"
        ));
        assert!(window_matches_browser_exe(&mk("Zen", None), "zen.exe"));
    }

    #[test]
    fn decode_mozlz4_handles_literals_matches_and_bad_headers() {
        // Uncompressed "abcabcabcabc" using 3-byte literal + 9-byte overlapping back-reference.
        let mut blob = Vec::new();
        blob.extend_from_slice(b"mozLz40\0");
        blob.extend_from_slice(&12u32.to_le_bytes());
        blob.push((3 << 4) | 5); // 3 literals, match_len = 5 + 4 = 9
        blob.extend_from_slice(b"abc");
        blob.extend_from_slice(&3u16.to_le_bytes()); // offset 3
        assert_eq!(
            decode_mozlz4(&blob).as_deref(),
            Some(b"abcabcabcabc".as_slice())
        );
        assert!(decode_mozlz4(b"notmozlz4").is_none());
    }

    #[test]
    fn copy_path_never_deletes_existing_targets_and_rejects_self_descendants() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("a.txt"), "a").unwrap();
        let nested = source.join("nested");
        let err = copy_path(&source, &nested).unwrap_err();
        assert!(err.contains("itself or a descendant"), "err: {err}");
        assert!(!nested.exists());

        let existing = dir.path().join("existing");
        std::fs::create_dir(&existing).unwrap();
        std::fs::write(existing.join("keep.txt"), "keep").unwrap();
        let err = copy_path(&source, &existing).unwrap_err();
        assert!(err.contains("already exists"), "err: {err}");
        assert_eq!(
            std::fs::read_to_string(existing.join("keep.txt")).unwrap(),
            "keep",
            "existing target must never be deleted on collision"
        );
    }

    #[test]
    fn admin_shell_validation_rejects_cmd_metacharacters_and_normalises_extensions() {
        assert_eq!(
            elevated_shell_kind(OsStr::new("script.bat")),
            Some(ElevatedShellKind::Cmd)
        );
        assert_eq!(
            elevated_shell_kind(OsStr::new(r"C:\tools\script.cmd. ")),
            Some(ElevatedShellKind::Cmd)
        );
        assert_eq!(
            elevated_shell_kind(OsStr::new("cmd.exe")),
            Some(ElevatedShellKind::Cmd)
        );
        assert_eq!(
            elevated_shell_kind(OsStr::new("powershell.exe")),
            Some(ElevatedShellKind::PowerShell)
        );
        assert_eq!(
            elevated_shell_kind(OsStr::new("pwsh")),
            Some(ElevatedShellKind::PowerShell)
        );
        assert_eq!(
            elevated_shell_kind(OsStr::new(r"C:\tools\script.ps1")),
            Some(ElevatedShellKind::PowerShell)
        );
        assert_eq!(elevated_shell_kind(OsStr::new("tool.exe")), None);
        assert!(validate_shell_args(&["plain".into(), "spaced arg".into()]).is_ok());
        for bad in [
            "a&calc",
            "a|calc",
            "!PATH!",
            "a\"b",
            "a(b)",
            "line\nbreak",
            "%PATH%",
        ] {
            assert!(
                validate_shell_args(&[bad.to_owned()]).is_err(),
                "arg {bad:?} should be rejected"
            );
        }
        assert!(validate_powershell_args(&["plain".into(), "spaced arg".into()]).is_ok());
        for bad in [
            "a;b",
            "a$b",
            "a`b",
            "a'b",
            "a{b}",
            "a&b",
            "a|b",
            "a@b",
            "a#b",
            "line\nbreak",
        ] {
            assert!(
                validate_powershell_args(&[bad.to_owned()]).is_err(),
                "PowerShell arg {bad:?} should be rejected"
            );
        }
        assert_eq!(
            join_args(&[String::from(r"C:\Program Files\"), String::from("next"),]),
            r#""C:\Program Files\\" next"#
        );
        assert_eq!(quote_cmd_arg("spaced arg"), "\"spaced arg\"");
        assert_eq!(quote_cmd_arg("plain"), "plain");
    }

    #[test]
    fn script_job_terminates_running_process() {
        let mut captured = spawn_script_captured(
            "cmd.exe",
            &["/C".into(), "ping -n 30 127.0.0.1".into()],
            None,
        )
        .expect("cmd.exe should start");
        captured.job.terminate();
        let status = captured.child.wait().expect("wait after job terminate");
        assert!(!status.success());
    }
}
