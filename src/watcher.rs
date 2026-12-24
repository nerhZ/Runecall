//! Debounced filesystem watchers for `commands.toml` and indexed file roots.
//!
//! Editors often save by writing a temporary file and renaming it over the target, so we watch
//! the containing directory and filter events to the file name. Bursts of change notifications
//! are coalesced into one reload after roughly 300 ms of quiet. Indexed file roots use a recursive
//! watcher that batches create/remove/rename paths for incremental index updates.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use rune::{AppHandle, Tx};

use crate::app::AppState;

const QUIET: Duration = Duration::from_millis(300);
const MAX_BATCH: Duration = Duration::from_millis(2_000);
const FILE_QUIET: Duration = Duration::from_millis(400);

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

/// Keeps the recursive file-root watcher and its debounce thread alive for the app lifetime.
pub struct FileWatcher {
    _watcher: RecommendedWatcher,
}

enum WatchMessage {
    Paths(Vec<PathBuf>),
    Rescan,
}

fn watch_root_key(path: &Path) -> String {
    let mut raw = path.to_string_lossy().replace('/', "\\");
    let root_len = if cfg!(windows) { 3 } else { 1 };
    while raw.len() > root_len && raw.ends_with('\\') {
        raw.pop();
    }
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw
    }
}

fn watch_key_within(key: &str, parent: &str) -> bool {
    if key == parent {
        return true;
    }
    if !key.starts_with(parent) {
        return false;
    }
    if parent.ends_with('\\') {
        key.len() > parent.len()
    } else {
        key.as_bytes().get(parent.len()) == Some(&b'\\')
    }
}

#[cfg(target_os = "linux")]
fn is_pseudo_root_dir(name: &str) -> bool {
    name.starts_with('.')
        || matches!(
            name.to_ascii_lowercase().as_str(),
            "proc" | "sys" | "dev" | "run" | "snap" | "tmp" | "lost+found"
        )
}

/// Deduplicate overlapping roots (a parent already covers descendants) and, on Linux, avoid
/// recursively watching pseudo-filesystems at `/` (which exhausts inotify watches and loops).
fn prepare_watch_roots(mut roots: Vec<PathBuf>) -> Vec<(PathBuf, RecursiveMode)> {
    roots.retain(|root| root.is_dir());
    roots.sort_by_key(|root| (watch_root_key(root).len(), watch_root_key(root)));
    let mut accepted: Vec<(String, PathBuf)> = Vec::new();
    let mut plans: Vec<(PathBuf, RecursiveMode)> = Vec::new();
    for root in roots {
        let key = watch_root_key(&root);
        if accepted
            .iter()
            .any(|(parent_key, _)| watch_key_within(&key, parent_key))
        {
            continue;
        }
        accepted.push((key, root.clone()));
        #[cfg(target_os = "linux")]
        if root == Path::new("/") {
            plans.push((root.clone(), RecursiveMode::NonRecursive));
            if let Ok(read) = fs::read_dir(&root) {
                let mut children: Vec<PathBuf> = read
                    .filter_map(Result::ok)
                    .filter_map(|entry| {
                        let name = entry.file_name();
                        let name = name.to_string_lossy();
                        if is_pseudo_root_dir(&name) {
                            return None;
                        }
                        let file_type = entry.file_type().ok()?;
                        if file_type.is_symlink() || !file_type.is_dir() {
                            return None;
                        }
                        Some(entry.path())
                    })
                    .collect();
                children.sort();
                plans.extend(
                    children
                        .into_iter()
                        .map(|child| (child, RecursiveMode::Recursive)),
                );
            }
            continue;
        }
        plans.push((root, RecursiveMode::Recursive));
    }
    plans
}

/// Watch indexed roots recursively and call `AppState::on_file_paths_changed` after debounced
/// create/remove/rename bursts. Watcher errors and buffer-overflow rescan events trigger a full
/// background re-index. Returns an error only when no root could be watched.
pub fn spawn_file_watcher(
    handle: AppHandle<AppState>,
    roots: Vec<PathBuf>,
) -> Result<FileWatcher, String> {
    let watch_plan = prepare_watch_roots(roots);
    let (tx, rx) = mpsc::channel::<WatchMessage>();
    let mut watcher = notify::recommended_watcher(move |event: Result<Event, notify::Error>| {
        let event = match event {
            Ok(event) => event,
            Err(err) => {
                eprintln!("runecall: file watcher error: {err}");
                let _ = tx.send(WatchMessage::Rescan);
                return;
            }
        };
        if event.need_rescan() {
            let _ = tx.send(WatchMessage::Rescan);
            return;
        }
        let gitignore_edit = matches!(
            event.kind,
            EventKind::Modify(notify::event::ModifyKind::Data(_))
                | EventKind::Modify(notify::event::ModifyKind::Any)
        ) && event.paths.iter().any(|path| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(".gitignore"))
        });
        let relevant = matches!(
            event.kind,
            EventKind::Create(_)
                | EventKind::Remove(_)
                | EventKind::Modify(notify::event::ModifyKind::Name(_))
        ) || gitignore_edit;
        if relevant && !event.paths.is_empty() {
            let _ = tx.send(WatchMessage::Paths(event.paths));
        }
    })
    .map_err(|err| format!("could not create file watcher: {err}"))?;

    let mut watched = 0usize;
    for (root, mode) in watch_plan {
        match watcher.watch(&root, mode) {
            Ok(()) => watched += 1,
            Err(err) => eprintln!(
                "runecall: could not watch file search folder {}: {err}",
                root.display()
            ),
        }
    }
    if watched == 0 {
        return Err("no file search folders could be watched".to_owned());
    }

    thread::Builder::new()
        .name("runecall-file-watch".to_owned())
        .spawn(move || {
            while let Ok(first) = rx.recv() {
                let start = Instant::now();
                let mut pending: HashSet<PathBuf> = HashSet::new();
                let mut rescan = false;
                match first {
                    WatchMessage::Rescan => rescan = true,
                    WatchMessage::Paths(paths) => pending.extend(paths),
                }
                loop {
                    match rx.recv_timeout(FILE_QUIET) {
                        Ok(message) => {
                            match message {
                                WatchMessage::Rescan => rescan = true,
                                WatchMessage::Paths(paths) => pending.extend(paths),
                            }
                            if start.elapsed() >= MAX_BATCH {
                                break;
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => break,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
                if rescan {
                    let handle = handle.clone();
                    handle.update(|s: &mut AppState, _tx: &mut Tx| {
                        s.on_file_watch_rescan();
                    });
                } else if !pending.is_empty() {
                    let batch: Vec<PathBuf> = pending.into_iter().collect();
                    let handle = handle.clone();
                    handle.update(move |s: &mut AppState, _tx: &mut Tx| {
                        s.on_file_paths_changed(batch);
                    });
                }
            }
        })
        .map_err(|err| format!("could not start file watcher thread: {err}"))?;

    Ok(FileWatcher { _watcher: watcher })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlapping_watch_roots_are_deduplicated() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().join("parent");
        let child = parent.join("child");
        fs::create_dir_all(&child).unwrap();
        let plan = prepare_watch_roots(vec![child.clone(), parent.clone()]);
        assert_eq!(
            plan,
            vec![(parent.clone(), RecursiveMode::Recursive)],
            "child root is already covered by its parent"
        );
    }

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
