//! Linux shell execution, `.desktop` launching, file operations, FreeDesktop Trash,
//! and process-group managed script capture.

use std::fs::{self, OpenOptions};
use std::io;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::model::LaunchTarget;

/// Process-group handle for a captured script so cancelling terminates descendants cleanly.
pub struct ScriptJob {
    pgid: AtomicU32,
}

impl ScriptJob {
    pub fn new(pgid: u32) -> Self {
        Self {
            pgid: AtomicU32::new(pgid),
        }
    }

    pub fn terminate(&self) {
        let pgid = self.pgid.load(Ordering::Acquire);
        if pgid == 0 {
            return;
        }
        let target = format!("-{pgid}");
        let _ = Command::new("kill")
            .args(["-TERM", &target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        std::thread::sleep(std::time::Duration::from_millis(40));
        let _ = Command::new("kill")
            .args(["-KILL", &target])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

pub struct CapturedScript {
    pub child: Child,
    pub job: ScriptJob,
}

/// Start a configured script in its own process group with piped stdout/stderr.
pub fn spawn_script_captured(
    program: &str,
    args: &[String],
    cwd: Option<&Path>,
) -> Result<CapturedScript, String> {
    if program.contains('/') && !Path::new(program).exists() {
        return Err(format!("could not start {program}: file not found"));
    }
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    let child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", Path::new(program).display()))?;
    let pgid = child.id();
    Ok(CapturedScript {
        child,
        job: ScriptJob::new(pgid),
    })
}

/// Start a plugin executable in its own process group with piped stdin/stdout/stderr.
pub fn spawn_plugin_process(program: &Path, cwd: &Path) -> Result<CapturedScript, String> {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .current_dir(cwd)
        .process_group(0);
    let child = command
        .spawn()
        .map_err(|err| format!("could not start {}: {err}", program.display()))?;
    let pgid = child.id();
    Ok(CapturedScript {
        child,
        job: ScriptJob::new(pgid),
    })
}

fn program_available(cmd: &Command) -> bool {
    let program = cmd.get_program();
    let path = Path::new(program);
    if program.to_string_lossy().contains('/') {
        let candidate = if path.is_absolute() {
            path.to_path_buf()
        } else if let Some(dir) = cmd.get_current_dir() {
            dir.join(path)
        } else {
            path.to_path_buf()
        };
        candidate.is_file()
    } else {
        super::find_binary(&program.to_string_lossy()).is_some()
    }
}

fn spawn_detached(mut cmd: Command) -> Result<(), String> {
    if !program_available(&cmd) {
        return Err(format!(
            "Could not find `{}`",
            Path::new(cmd.get_program()).display()
        ));
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    // Double-fork via `setsid -f` when available so PID 1 adopts the child and no zombie lingers.
    if super::command_exists("setsid") {
        let mut wrapper = Command::new("setsid");
        wrapper
            .arg("-f")
            .arg(cmd.get_program())
            .args(cmd.get_args())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(dir) = cmd.get_current_dir() {
            wrapper.current_dir(dir);
        }
        let mut child = wrapper
            .spawn()
            .map_err(|err| format!("Launch failed: {err}"))?;
        let _ = child.wait();
        return Ok(());
    }
    let mut child = cmd.spawn().map_err(|err| format!("Launch failed: {err}"))?;
    let _ = std::thread::Builder::new()
        .name("runecall-reap".to_owned())
        .stack_size(64 * 1024)
        .spawn(move || {
            let _ = child.wait();
        });
    Ok(())
}

/// Split a `.desktop` `Exec=` line into tokens while stripping FreeDesktop field codes (`%u`, `%F`, etc.).
pub fn parse_desktop_exec(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for ch in raw.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            continue;
        }
        if ch.is_whitespace() && !in_single && !in_double {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    tokens
        .into_iter()
        .filter(|tok| {
            !(tok.len() == 2
                && tok.starts_with('%')
                && matches!(
                    tok.as_bytes()[1],
                    b'f' | b'F'
                        | b'u'
                        | b'U'
                        | b'd'
                        | b'D'
                        | b'n'
                        | b'N'
                        | b'i'
                        | b'c'
                        | b'k'
                        | b'v'
                        | b'm'
                ))
        })
        .map(|tok| tok.replace("%%", "%"))
        .collect()
}

struct DesktopLaunchSpec {
    exec: Vec<String>,
    cwd: Option<PathBuf>,
    terminal: bool,
}

fn read_desktop_launch(path: &Path) -> Result<DesktopLaunchSpec, String> {
    let content = fs::read_to_string(path)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    let mut in_entry = false;
    let mut exec_raw: Option<String> = None;
    let mut cwd: Option<PathBuf> = None;
    let mut terminal = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((key, val)) = trimmed.split_once('=') {
            match key.trim() {
                "Exec" => exec_raw = Some(val.trim().to_owned()),
                "Path" if !val.trim().is_empty() => cwd = Some(PathBuf::from(val.trim())),
                "Terminal" => terminal = val.trim().eq_ignore_ascii_case("true"),
                _ => {}
            }
        }
    }

    let raw = exec_raw.ok_or_else(|| format!("{} has no Exec entry", path.display()))?;
    let exec = parse_desktop_exec(&raw);
    if exec.is_empty() {
        return Err(format!("{} has an empty Exec entry", path.display()));
    }
    Ok(DesktopLaunchSpec {
        exec,
        cwd,
        terminal,
    })
}

fn find_terminal_program() -> Option<&'static str> {
    if let Ok(term) = std::env::var("TERMINAL")
        && !term.trim().is_empty()
        && super::command_exists(term.trim())
    {
        return None; // handled separately
    }
    [
        "kitty",
        "alacritty",
        "foot",
        "wezterm",
        "ghostty",
        "konsole",
        "gnome-terminal",
        "xfce4-terminal",
        "xterm",
    ]
    .into_iter()
    .find(|bin| super::command_exists(bin))
}

fn launch_desktop_file(path: &Path) -> Result<(), String> {
    let spec = read_desktop_launch(path)?;
    if spec.terminal {
        let mut cmd = if let Ok(term) = std::env::var("TERMINAL")
            && !term.trim().is_empty()
            && super::command_exists(term.trim())
        {
            let mut c = Command::new(term.trim());
            c.arg("-e");
            c
        } else if let Some(term) = find_terminal_program() {
            let mut c = Command::new(term);
            if term == "gnome-terminal" {
                c.arg("--");
            } else {
                c.arg("-e");
            }
            c
        } else {
            return Err("No terminal emulator found to run this application".to_owned());
        };
        cmd.args(&spec.exec);
        if let Some(cwd) = spec.cwd {
            cmd.current_dir(cwd);
        }
        return spawn_detached(cmd);
    }

    let mut cmd = Command::new(&spec.exec[0]);
    if spec.exec.len() > 1 {
        cmd.args(&spec.exec[1..]);
    }
    if let Some(cwd) = spec.cwd {
        cmd.current_dir(cwd);
    }
    spawn_detached(cmd)
}

pub fn open_url(url: &str) -> Result<(), String> {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(url);
    spawn_detached(cmd)
}

pub fn open_path(path: &Path) -> Result<(), String> {
    let mut cmd = Command::new("xdg-open");
    cmd.arg(path);
    spawn_detached(cmd)
}

pub fn open_folder(path: &Path) -> Result<(), String> {
    open_path(path)
}

pub fn launch_target(target: &LaunchTarget) -> Result<(), String> {
    match target {
        LaunchTarget::Shortcut(path) => {
            if path.extension().and_then(|e| e.to_str()) == Some("desktop") {
                launch_desktop_file(path)
            } else {
                open_path(path)
            }
        }
        LaunchTarget::PackagedApp { app_id, .. } => {
            if let Some(id) = app_id.strip_prefix("flatpak:") {
                let mut cmd = Command::new("flatpak");
                cmd.args(["run", id]);
                spawn_detached(cmd)
            } else if let Some(id) = app_id.strip_prefix("snap:") {
                let mut cmd = Command::new("snap");
                cmd.args(["run", id]);
                spawn_detached(cmd)
            } else {
                Err(format!("Unsupported packaged app ID: {app_id}"))
            }
        }
        LaunchTarget::Url(url) => open_url(url),
        LaunchTarget::App { path, args } => {
            if args.is_empty() && !path.is_file() {
                open_path(path)
            } else {
                let mut cmd = Command::new(path);
                cmd.args(args);
                match spawn_detached(cmd) {
                    Ok(()) => Ok(()),
                    Err(_) if args.is_empty() => open_path(path),
                    Err(err) => Err(err),
                }
            }
        }
        LaunchTarget::Script {
            program, args, cwd, ..
        } => {
            let mut cmd = Command::new(program);
            cmd.args(args);
            if let Some(cwd) = cwd {
                cmd.current_dir(cwd);
            }
            spawn_detached(cmd)
        }
        LaunchTarget::Workflow(_) => {
            Err("Workflows run through Runecall, not the shell".to_owned())
        }
    }
}

pub fn launch_admin(target: &LaunchTarget) -> Result<(), String> {
    if !super::command_exists("pkexec") {
        return Err("Elevated launch requires `pkexec` (polkit)".to_owned());
    }
    match target {
        LaunchTarget::Shortcut(path)
            if path.extension().and_then(|e| e.to_str()) == Some("desktop") =>
        {
            let spec = read_desktop_launch(path)?;
            let mut cmd = Command::new("pkexec");
            cmd.args(&spec.exec);
            spawn_detached(cmd)
        }
        LaunchTarget::App { path, args } => {
            let mut cmd = Command::new("pkexec");
            cmd.arg(path).args(args);
            spawn_detached(cmd)
        }
        LaunchTarget::Script { program, args, .. } => {
            let mut cmd = Command::new("pkexec");
            cmd.arg(program).args(args);
            spawn_detached(cmd)
        }
        _ => Err("This item cannot be launched elevated".to_owned()),
    }
}

/// Launch the elevated file-scan helper through polkit (`pkexec`) and wait for it to finish.
pub fn run_elevated_helper(
    program: &Path,
    args: &[std::ffi::OsString],
    cancel: &AtomicBool,
    cancel_path: &Path,
) -> Result<(), String> {
    if !super::command_exists("pkexec") {
        return Err("Privileged scanning requires `pkexec` (polkit)".to_owned());
    }
    let mut child = Command::new("pkexec")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| format!("Could not start `pkexec`: {err}"))?;
    let mut cancel_deadline: Option<Instant> = None;
    loop {
        if cancel.load(Ordering::Acquire) {
            let deadline = *cancel_deadline.get_or_insert_with(|| {
                // The elevated helper polls this marker; pkexec itself is setuid-root and cannot
                // be killed reliably by the unprivileged parent.
                let _ = fs::write(cancel_path, b"cancel");
                let _ = child.kill();
                Instant::now() + Duration::from_secs(4)
            });
            if Instant::now() >= deadline {
                return Err("Privileged scan cancelled".to_owned());
            }
            match child.try_wait() {
                Ok(Some(_)) => return Err("Privileged scan cancelled".to_owned()),
                Ok(None) => std::thread::sleep(Duration::from_millis(60)),
                Err(_) => return Err("Privileged scan cancelled".to_owned()),
            }
            continue;
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => {
                let code = status.code().unwrap_or(-1);
                return if matches!(code, 126 | 127) {
                    Err("Administrator authentication was cancelled or denied".to_owned())
                } else {
                    Err(format!("Privileged scan helper failed (exit code {code})"))
                };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(80)),
            Err(err) => return Err(format!("Could not wait for privileged scan: {err}")),
        }
    }
}

fn find_desktop_file_by_id(id: &str) -> Option<PathBuf> {
    for root in crate::catalog::desktop_app_roots() {
        let candidate = root.join(id);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn is_gecko_browser(desktop_id: &str) -> bool {
    let lower = desktop_id.to_ascii_lowercase();
    ["firefox", "zen", "librewolf", "floorp", "waterfox"]
        .iter()
        .any(|name| lower.contains(name))
}

/// True only when the desktop `Exec=` starts with a Gecko browser binary, not a wrapper such as
/// `flatpak`, `snap`, `env`, or `sh`.
fn is_direct_gecko_binary(program: &str) -> bool {
    let Some(name) = Path::new(program).file_name() else {
        return false;
    };
    matches!(
        name.to_string_lossy().to_ascii_lowercase().as_str(),
        "firefox" | "firefox-bin" | "zen" | "zen-browser" | "librewolf" | "floorp" | "waterfox"
    )
}

fn percent_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else if byte == b' ' {
            out.push('+');
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

pub fn search_web(query: &str) -> Result<(), String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Err("Empty search query".to_owned());
    }
    let default_browser = super::run_output("xdg-settings", &["get", "default-web-browser"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .or_else(|| {
            super::run_output("xdg-mime", &["query", "default", "x-scheme-handler/https"])
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        });
    if let Some(desktop_id) = default_browser
        && is_gecko_browser(&desktop_id)
        && let Some(path) = find_desktop_file_by_id(&desktop_id)
        && let Ok(spec) = read_desktop_launch(&path)
        && spec
            .exec
            .first()
            .is_some_and(|program| is_direct_gecko_binary(program))
    {
        let mut cmd = Command::new(&spec.exec[0]);
        cmd.args(&spec.exec[1..]);
        cmd.args(["--search", trimmed]);
        return spawn_detached(cmd);
    }
    let url = format!(
        "https://www.google.com/search?q={}",
        percent_encode(trimmed)
    );
    open_url(&url)
}

pub fn reveal_path(path: &Path) -> Result<(), String> {
    if super::command_exists("gdbus")
        && let Ok(url) = url::Url::from_file_path(path)
    {
        let items = format!("['{}']", url.as_str().replace('\'', "%27"));
        let status = Command::new("gdbus")
            .args([
                "call",
                "--session",
                "--dest",
                "org.freedesktop.FileManager1",
                "--object-path",
                "/org/freedesktop/FileManager1",
                "--method",
                "org.freedesktop.FileManager1.ShowItems",
                &items,
                "",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if status.is_ok_and(|s| s.success()) {
            return Ok(());
        }
    }
    let target = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    open_path(target)
}

pub fn open_terminal(dir: &Path) -> Result<(), String> {
    if let Ok(term) = std::env::var("TERMINAL")
        && !term.trim().is_empty()
        && super::command_exists(term.trim())
    {
        let mut cmd = Command::new(term.trim());
        cmd.current_dir(dir);
        return spawn_detached(cmd);
    }
    let Some(term) = find_terminal_program() else {
        return Err("No terminal emulator found".to_owned());
    };
    let mut cmd = Command::new(term);
    cmd.current_dir(dir);
    spawn_detached(cmd)
}

pub fn open_in_editor(path: &Path) -> Result<(), String> {
    if let Ok(visual) = std::env::var("VISUAL")
        && !visual.trim().is_empty()
        && super::command_exists(visual.trim())
    {
        let mut cmd = Command::new(visual.trim());
        cmd.arg(path);
        return spawn_detached(cmd);
    }
    open_path(path)
}

fn ensure_destination_absent(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(format!("{} already exists", path.display())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Could not inspect {}: {err}", path.display())),
    }
}

pub fn rename_path(from: &Path, to: &Path) -> Result<(), String> {
    ensure_destination_absent(to)?;
    fs::rename(from, to).map_err(|err| format!("Could not rename: {err}"))
}

pub fn create_folder(path: &Path) -> Result<(), String> {
    fs::create_dir(path).map_err(|err| format!("Could not create folder: {err}"))
}

pub fn create_file(path: &Path) -> Result<(), String> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(|_| ())
        .map_err(|err| format!("Could not create file: {err}"))
}

fn copy_dir_recursive(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir(to).map_err(|err| format!("Could not create {}: {err}", to.display()))?;
    let entries =
        fs::read_dir(from).map_err(|err| format!("Could not read {}: {err}", from.display()))?;
    for entry in entries.flatten() {
        let meta = match entry.file_type() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.is_symlink() {
            continue;
        }
        let src = entry.path();
        let dst = to.join(entry.file_name());
        if meta.is_dir() {
            copy_dir_recursive(&src, &dst)?;
        } else if meta.is_file() {
            fs::copy(&src, &dst)
                .map_err(|err| format!("Could not copy {}: {err}", src.display()))?;
        }
    }
    Ok(())
}

pub fn copy_path(from: &Path, to: &Path) -> Result<(), String> {
    ensure_destination_absent(to)?;
    let meta = fs::symlink_metadata(from)
        .map_err(|err| format!("Could not inspect {}: {err}", from.display()))?;
    if meta.is_dir() {
        copy_dir_recursive(from, to)
    } else {
        fs::copy(from, to)
            .map(|_| ())
            .map_err(|err| format!("Could not copy: {err}"))
    }
}

pub fn move_path(from: &Path, to: &Path) -> Result<(), String> {
    ensure_destination_absent(to)?;
    match fs::rename(from, to) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            copy_path(from, to)?;
            if from.is_dir() {
                fs::remove_dir_all(from)
            } else {
                fs::remove_file(from)
            }
            .map_err(|e| format!("Copied, but could not remove source: {e}"))
        }
        Err(err) => Err(format!("Could not move: {err}")),
    }
}

fn freedesktop_trash_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("Trash");
    }
    let home = std::env::var_os("HOME").unwrap_or_default();
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("Trash")
}

fn trash_pure_rust(path: &Path) -> Result<(), String> {
    let abs = path
        .canonicalize()
        .map_err(|err| format!("Could not resolve {}: {err}", path.display()))?;
    let trash = freedesktop_trash_dir();
    let files_dir = trash.join("files");
    let info_dir = trash.join("info");
    fs::create_dir_all(&files_dir)
        .map_err(|err| format!("Could not create bin files directory: {err}"))?;
    fs::create_dir_all(&info_dir)
        .map_err(|err| format!("Could not create bin info directory: {err}"))?;
    let base = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "item".to_owned());
    let mut name = base.clone();
    let mut counter = 1u32;
    while fs::symlink_metadata(files_dir.join(&name)).is_ok()
        || fs::symlink_metadata(info_dir.join(format!("{name}.trashinfo"))).is_ok()
    {
        name = format!("{base}.{counter}");
        counter += 1;
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let deletion_date = chrono::DateTime::from_timestamp(secs as i64, 0)
        .map(|dt| dt.format("%Y-%m-%dT%H:%M:%S").to_string())
        .unwrap_or_else(|| "1970-01-01T00:00:00".to_owned());
    let info_content = format!(
        "[Trash Info]\nPath={}\nDeletionDate={deletion_date}\n",
        abs.display()
    );
    fs::write(info_dir.join(format!("{name}.trashinfo")), info_content)
        .map_err(|err| format!("Could not write bin metadata: {err}"))?;
    move_path(path, &files_dir.join(&name))
}

pub fn recycle_path(path: &Path) -> Result<(), String> {
    if super::command_exists("gio") {
        let out = Command::new("gio")
            .args(["trash", "--"])
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output();
        if let Ok(out) = out
            && out.status.success()
        {
            return Ok(());
        }
    }
    if super::command_exists("trash-put") {
        let out = Command::new("trash-put")
            .arg("--")
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output();
        if let Ok(out) = out
            && out.status.success()
        {
            return Ok(());
        }
    }
    trash_pure_rust(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_move_refuses_dangling_symlink_destination() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::write(&src, "x").unwrap();
        let dst = dir.path().join("dst");
        symlink("missing-target", &dst).unwrap();
        assert!(move_path(&src, &dst).is_err());
        assert!(fs::symlink_metadata(&dst).unwrap().file_type().is_symlink());
        assert!(src.is_file());
    }

    #[test]
    fn parses_desktop_exec_and_strips_field_codes() {
        assert_eq!(
            parse_desktop_exec(r#""/usr/bin/code" --new-window %F"#),
            vec!["/usr/bin/code", "--new-window"]
        );
        assert_eq!(
            parse_desktop_exec("firefox %u %%literal"),
            vec!["firefox", "%literal"]
        );
    }

    #[test]
    fn gecko_search_fast_path_rejects_launcher_wrappers() {
        assert!(is_direct_gecko_binary("/usr/lib/firefox/firefox"));
        assert!(is_direct_gecko_binary("zen-browser"));
        assert!(!is_direct_gecko_binary("/usr/bin/flatpak"));
        assert!(!is_direct_gecko_binary("/usr/bin/snap"));
        assert!(!is_direct_gecko_binary("/usr/bin/env"));
        assert!(!is_direct_gecko_binary("sh"));
    }

    #[test]
    fn file_ops_create_copy_move_and_refuse_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("sub");
        create_folder(&folder).unwrap();
        let file = folder.join("a.txt");
        create_file(&file).unwrap();
        assert!(create_file(&file).is_err());
        let copy = dir.path().join("b.txt");
        copy_path(&file, &copy).unwrap();
        assert!(copy_path(&file, &copy).is_err());
        let moved = dir.path().join("c.txt");
        move_path(&copy, &moved).unwrap();
        assert!(moved.is_file());
        assert!(!copy.exists());
    }
}
