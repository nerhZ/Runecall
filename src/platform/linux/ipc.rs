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

use rune::{AppHandle, Tx};

use crate::app::AppState;
use crate::model::Scope;

/// Path to the per-user Runecall IPC socket.
pub fn socket_path() -> PathBuf {
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        return PathBuf::from(runtime).join("runecall.sock");
    }
    let user = std::env::var("USER").unwrap_or_else(|_| "user".to_owned());
    PathBuf::from(format!("/tmp/runecall-{user}.sock"))
}

/// Supported CLI/IPC control commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IpcCommand {
    Toggle,
    Open,
    Close,
    Clipboard,
    Emoji,
    State,
    Quit,
}

impl IpcCommand {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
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

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Open => "open",
            Self::Close => "close",
            Self::Clipboard => "clipboard",
            Self::Emoji => "emoji",
            Self::State => "state",
            Self::Quit => "quit",
        }
    }
}

/// Send a command to an already-running daemon. Returns `Ok(response)` if a server answered.
pub fn send_command(cmd: IpcCommand) -> Result<String, String> {
    let mut stream = UnixStream::connect(socket_path())
        .map_err(|err| format!("No running Runecall instance: {err}"))?;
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
    let path = socket_path();
    spawn_server_at(path.clone(), handle, visible)?;
    Ok(path)
}

fn spawn_server_at(
    path: PathBuf,
    handle: AppHandle<AppState>,
    visible: Arc<AtomicBool>,
) -> Result<(), String> {
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let listener =
        UnixListener::bind(&path).map_err(|err| format!("Could not bind IPC socket: {err}"))?;
    thread::Builder::new()
        .name("runecall-ipc".to_owned())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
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
                        handle.quit();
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
    }
}
