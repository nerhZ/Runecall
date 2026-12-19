//! Debounced filesystem watcher for `commands.toml`.
//!
//! Editors often save by writing a temporary file and renaming it over the target, so we watch
//! the containing directory and filter events to the file name. Bursts of change notifications
//! are coalesced into one reload after roughly 300 ms of quiet.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use rune::{AppHandle, Tx};

use crate::app::AppState;

const QUIET: Duration = Duration::from_millis(300);
const MAX_BATCH: Duration = Duration::from_millis(2_000);

/// Keeps the watcher and its debounce thread alive for the app lifetime.
pub struct CommandsWatcher {
    _watcher: RecommendedWatcher,
}

/// Watch `commands.toml` and call `AppState::on_commands_file_changed` after debounced edits.
pub fn spawn_commands_watcher(
    handle: AppHandle<AppState>,
    path: PathBuf,
) -> Result<CommandsWatcher, String> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    fs::create_dir_all(&dir).map_err(|err| format!("could not create {}: {err}", dir.display()))?;
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_ascii_lowercase());
    let (tx, rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |event: Result<Event, notify::Error>| {
        let event = match event {
            Ok(event) => event,
            Err(err) => {
                eprintln!("runecall: commands watcher error: {err}");
                return;
            }
        };
        if matches!(event.kind, notify::EventKind::Access(_)) {
            return;
        }
        let relevant = !event.paths.is_empty()
            && event.paths.iter().any(|changed| {
                changed
                    .file_name()
                    .map(|n| n.to_string_lossy().to_ascii_lowercase())
                    == file_name
            });
        if relevant {
            let _ = tx.send(());
        }
    })
    .map_err(|err| format!("could not create commands watcher: {err}"))?;
    watcher
        .watch(&dir, RecursiveMode::NonRecursive)
        .map_err(|err| format!("could not watch {}: {err}", dir.display()))?;

    thread::Builder::new()
        .name("runecall-watch".to_owned())
        .spawn(move || {
            while rx.recv().is_ok() {
                let start = Instant::now();
                loop {
                    match rx.recv_timeout(QUIET) {
                        Ok(()) => {
                            if start.elapsed() >= MAX_BATCH {
                                break;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                let handle = handle.clone();
                handle.update(|s: &mut AppState, _tx: &mut Tx| {
                    s.on_commands_file_changed();
                });
            }
        })
        .map_err(|err| format!("could not start commands watcher thread: {err}"))?;

    Ok(CommandsWatcher { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watcher_can_be_created_and_dropped_for_an_existing_directory() {
        // Construction only (no AppHandle is needed for the notify half); this catches API or
        // permission regressions in the directory watch setup.
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("commands.toml");
        fs::write(&file, "").unwrap();
        let (tx, rx) = mpsc::channel::<()>();
        let mut watcher = notify::recommended_watcher(move |_: Result<Event, notify::Error>| {
            let _ = tx.send(());
        })
        .unwrap();
        watcher
            .watch(dir.path(), RecursiveMode::NonRecursive)
            .unwrap();
        fs::write(&file, "changed").unwrap();
        // Some filesystems deliver events asynchronously; accept either a delivered event or a
        // clean timeout without failing the suite on a slow CI volume.
        let _ = rx.recv_timeout(Duration::from_millis(800));
        drop(watcher);
    }
}
