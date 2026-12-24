//! Vicinae-style Unix domain socket IPC for Wayland/compositor keybindings.
//!
//! Allows commands such as `runecall toggle`, `runecall open`, `runecall close`,
//! `runecall clipboard`, `runecall emoji`, `runecall state`, and `runecall quit`
//! to control the running daemon instance without relying on global X11 grabs.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use rune::{AppHandle, Tx};

use crate::app::AppState;
use crate::model::Scope;

fn socket_file_name() -> &'static str {
    if cfg!(debug_assertions) {
        "runecall-debug.sock"
    } else {
        "runecall.sock"
    }
}

/// Path to the per-user Runecall IPC socket inside `$XDG_RUNTIME_DIR`. Returns `None` when no
/// private runtime directory exists, rather than falling back to the shared temp root.
pub fn socket_path() -> Option<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty())?;
    Some(PathBuf::from(runtime).join(socket_file_name()))
}

/// Supported CLI/IPC control commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle,
    Open,
    Close,
    Clipboard,
    Emoji,
    State,
    Quit,
    Trigger(String),
}

impl IpcCommand {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let lower = trimmed.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("trigger ") {
            let id = trimmed[trimmed.len() - rest.len()..].trim();
            if id.is_empty() {
                return None;
            }
            return Some(Self::Trigger(id.to_owned()));
        }
        match lower.as_str() {
            "toggle" => Some(Self::Toggle),
            "open" | "show" => Some(Self::Open),
            "close" | "hide" => Some(Self::Close),
            "clipboard" | "cb" => Some(Self::Clipboard),
            "emoji" | "em" => Some(Self::Emoji),
            "state" | "status" => Some(Self::State),
            "quit" | "exit" => Some(Self::Quit),
            _ => None,
        }
    }

    pub fn as_str(&self) -> String {
        match self {
            Self::Toggle => "toggle".to_owned(),
            Self::Open => "open".to_owned(),
            Self::Close => "close".to_owned(),
            Self::Clipboard => "clipboard".to_owned(),
            Self::Emoji => "emoji".to_owned(),
            Self::State => "state".to_owned(),
            Self::Quit => "quit".to_owned(),
            Self::Trigger(id) => format!("trigger {id}"),
        }
    }
}

/// Send a command to an already-running daemon. Returns `Ok(response)` if a server answered.
pub fn send_command(cmd: &IpcCommand) -> Result<String, String> {
    let path = socket_path()
        .ok_or_else(|| "XDG_RUNTIME_DIR is not set; Runecall IPC is unavailable".to_owned())?;
    let mut stream =
        UnixStream::connect(path).map_err(|err| format!("No running Runecall instance: {err}"))?;
    writeln!(stream, "{}", cmd.as_str()).map_err(|err| format!("IPC write failed: {err}"))?;
    stream
        .flush()
        .map_err(|err| format!("IPC flush failed: {err}"))?;
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    let _ = reader.read_line(&mut response);
    Ok(response.trim().to_owned())
}

/// Start the Unix socket IPC listener thread for the running Runecall instance.
pub fn spawn_server(
    handle: AppHandle<AppState>,
    visible: Arc<AtomicBool>,
) -> Result<PathBuf, String> {
    let path = socket_path()
        .ok_or_else(|| "XDG_RUNTIME_DIR is not set; Runecall IPC is unavailable".to_owned())?;
    spawn_server_at(path.clone(), handle, visible)?;
    Ok(path)
}

fn spawn_server_at(
    path: PathBuf,
    handle: AppHandle<AppState>,
    visible: Arc<AtomicBool>,
) -> Result<(), String> {
    if path.exists() {
        // Never unlink a socket that answers: another live instance still owns it.
        if UnixStream::connect(&path).is_ok() {
            return Err(format!(
                "IPC socket {} is already in use by another Runecall instance",
                path.display()
            ));
        }
        let _ = fs::remove_file(&path);
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create IPC runtime directory: {err}"))?;
    }
    let listener =
        UnixListener::bind(&path).map_err(|err| format!("Could not bind IPC socket: {err}"))?;
    thread::Builder::new()
        .name("runecall-ipc".to_owned())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let mut reader = BufReader::new(&stream);
                let mut line = String::new();
                if reader.read_line(&mut line).is_err() {
                    continue;
                }
                let Some(cmd) = IpcCommand::parse(&line) else {
                    let mut writer = &stream;
                    let _ = writeln!(writer, "error: unknown command");
                    continue;
                };
                let reply = match cmd {
                    IpcCommand::Toggle => {
                        handle.update(|s: &mut AppState, tx: &mut Tx| s.toggle(tx));
                        "ok"
                    }
                    IpcCommand::Open => {
                        handle.update(|s: &mut AppState, tx: &mut Tx| {
                            if !s.visible {
                                s.show(tx);
                            } else {
                                tx.focus("query", false);
                            }
                        });
                        "ok"
                    }
                    IpcCommand::Close => {
                        handle.update(|s: &mut AppState, tx: &mut Tx| {
                            if s.visible {
                                s.hide(tx);
                            }
                        });
                        "ok"
                    }
                    IpcCommand::Clipboard => {
                        handle.update(|s: &mut AppState, tx: &mut Tx| {
                            s.toggle_clipboard_scope(tx);
                        });
                        "ok"
                    }
                    IpcCommand::Emoji => {
                        handle.update(|s: &mut AppState, tx: &mut Tx| {
                            if s.visible && s.scope == Scope::Emoji {
                                s.hide(tx);
                            } else {
                                s.set_scope(Scope::Emoji, tx);
                                if !s.visible {
                                    s.show(tx);
                                }
                            }
                        });
                        "ok"
                    }
                    IpcCommand::State => {
                        if visible.load(Ordering::Acquire) {
                            "open"
                        } else {
                            "closed"
                        }
                    }
                    IpcCommand::Quit => {
                        handle.update(|s: &mut AppState, _tx: &mut Tx| s.quit_application());
                        "ok"
                    }
                    IpcCommand::Trigger(id) => {
                        handle.update(move |s: &mut AppState, tx: &mut Tx| {
                            s.run_entry_hotkey(&id, tx);
                        });
                        "ok"
                    }
                };
                let mut writer = &stream;
                let _ = writeln!(writer, "{reply}");
            }
        })
        .map_err(|err| format!("Could not start IPC listener thread: {err}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vicinae_style_ipc_commands() {
        assert_eq!(IpcCommand::parse("toggle"), Some(IpcCommand::Toggle));
        assert_eq!(IpcCommand::parse("OPEN\n"), Some(IpcCommand::Open));
        assert_eq!(IpcCommand::parse("cb"), Some(IpcCommand::Clipboard));
        assert_eq!(IpcCommand::parse("emoji"), Some(IpcCommand::Emoji));
        assert_eq!(IpcCommand::parse("unknown"), None);
        assert_eq!(
            IpcCommand::parse("trigger cmd:open-github"),
            Some(IpcCommand::Trigger("cmd:open-github".to_owned()))
        );
        assert_eq!(IpcCommand::parse("trigger "), None);
        assert_eq!(
            IpcCommand::parse("TRIGGER snippet:sign-off")
                .unwrap()
                .as_str(),
            "trigger snippet:sign-off"
        );
    }
}
