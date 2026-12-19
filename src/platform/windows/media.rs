//! Windows SMTC media session access and background worker.
//!
//! Uses `Windows.Media.Control` to read the current session's metadata and playback state and
//! to invoke transport controls. A dedicated worker thread polls while the overlay is visible
//! (and slowly while hidden), executes commands off the UI thread, and delivers snapshots and
//! command results through the existing `AppHandle::update` pattern.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use rune::{AppHandle, Tx};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};

use crate::app::AppState;
use crate::media::{MediaAction, MediaInfo, MediaPlayback, MediaState, state_from_snapshot};

const POLL_INTERVAL: Duration = Duration::from_secs(1);
const HIDDEN_POLL_TICKS: u32 = 5;

fn request_manager() -> Result<GlobalSystemMediaTransportControlsSessionManager, String> {
    GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|err| format!("Media controls are unavailable: {err}"))?
        .get()
        .map_err(|err| format!("Media controls are unavailable: {err}"))
}

fn current_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<GlobalSystemMediaTransportControlsSession> {
    manager.GetCurrentSession().ok()
}

fn playback_status(session: &GlobalSystemMediaTransportControlsSession) -> MediaPlayback {
    let Ok(info) = session.GetPlaybackInfo() else {
        return MediaPlayback::Unknown;
    };
    let Ok(status) = info.PlaybackStatus() else {
        return MediaPlayback::Unknown;
    };
    if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing {
        MediaPlayback::Playing
    } else if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused {
        MediaPlayback::Paused
    } else if status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped {
        MediaPlayback::Stopped
    } else {
        MediaPlayback::Unknown
    }
}

fn read_session(session: &GlobalSystemMediaTransportControlsSession) -> MediaInfo {
    let playback = playback_status(session);
    let properties = session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|operation| operation.get().ok());
    let (title, artist, album) = match properties {
        Some(properties) => (
            properties
                .Title()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default(),
            properties
                .Artist()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default(),
            properties
                .AlbumTitle()
                .map(|value| value.to_string_lossy())
                .unwrap_or_default(),
        ),
        None => (String::new(), String::new(), String::new()),
    };
    let app = session
        .SourceAppUserModelId()
        .map(|value| value.to_string_lossy())
        .unwrap_or_default();
    MediaInfo {
        title,
        artist,
        album,
        app,
        playback,
    }
}

fn snapshot_inner() -> Result<Option<MediaInfo>, String> {
    let manager = request_manager()?;
    let Some(session) = current_session(&manager) else {
        return Ok(None);
    };
    Ok(Some(read_session(&session)))
}

/// Read the current SMTC session synchronously. `Ok(None)` means no active session.
pub fn snapshot() -> Result<Option<MediaInfo>, String> {
    let _com = super::shortcut::ComGuard::init_sta();
    snapshot_inner()
}

fn command_inner(action: MediaAction) -> Result<(), String> {
    if action == MediaAction::Refresh {
        return Ok(());
    }
    let manager = request_manager()?;
    let Some(session) = current_session(&manager) else {
        return Err("No active media session".to_owned());
    };
    let (label, operation) = match action {
        MediaAction::Play => ("Play", session.TryPlayAsync()),
        MediaAction::Pause => ("Pause", session.TryPauseAsync()),
        MediaAction::TogglePlayPause => ("Play/Pause", session.TryTogglePlayPauseAsync()),
        MediaAction::Next => ("Next track", session.TrySkipNextAsync()),
        MediaAction::Previous => ("Previous track", session.TrySkipPreviousAsync()),
        MediaAction::Refresh => return Ok(()),
    };
    let applied = operation
        .map_err(|err| format!("{label} failed: {err}"))?
        .get()
        .map_err(|err| format!("{label} failed: {err}"))?;
    if applied {
        Ok(())
    } else {
        Err(format!("{label} is not supported by the active media app"))
    }
}

enum MediaWorkerRequest {
    Refresh,
    Command(MediaAction),
}

/// Handle to the background SMTC polling and command worker owned by `RealHost`.
pub struct MediaWorker {
    tx: Sender<MediaWorkerRequest>,
}

impl MediaWorker {
    pub fn spawn(handle: AppHandle<AppState>, visible: Arc<AtomicBool>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .name("runecall-media".to_owned())
            .spawn(move || worker_loop(rx, handle, visible))
            .map_err(|err| format!("could not start media worker: {err}"))?;
        Ok(Self { tx })
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(MediaWorkerRequest::Refresh);
    }

    pub fn command(&self, action: MediaAction) -> Result<(), String> {
        self.tx
            .send(MediaWorkerRequest::Command(action))
            .map_err(|_| "Media worker is unavailable".to_owned())
    }
}

fn deliver_snapshot(handle: &AppHandle<AppState>, last: &mut Option<MediaState>, next: MediaState) {
    if last.as_ref() == Some(&next) {
        return;
    }
    *last = Some(next.clone());
    let handle = handle.clone();
    handle.update(move |s: &mut AppState, tx: &mut Tx| {
        s.finish_media_snapshot(next, tx);
    });
}

fn worker_loop(
    rx: Receiver<MediaWorkerRequest>,
    handle: AppHandle<AppState>,
    visible: Arc<AtomicBool>,
) {
    let _com = super::shortcut::ComGuard::init_mta();
    let mut last: Option<MediaState> = None;
    deliver_snapshot(&handle, &mut last, state_from_snapshot(snapshot_inner()));
    let mut hidden_ticks = 0u32;
    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(MediaWorkerRequest::Refresh) => {
                deliver_snapshot(&handle, &mut last, state_from_snapshot(snapshot_inner()));
                hidden_ticks = 0;
            }
            Ok(MediaWorkerRequest::Command(action)) => {
                let result = command_inner(action);
                let state = state_from_snapshot(snapshot_inner());
                last = Some(state.clone());
                let handle = handle.clone();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_media_command(action, result, state, tx);
                });
                hidden_ticks = 0;
            }
            Err(RecvTimeoutError::Timeout) => {
                if visible.load(Ordering::Acquire) {
                    hidden_ticks = 0;
                    deliver_snapshot(&handle, &mut last, state_from_snapshot(snapshot_inner()));
                } else {
                    hidden_ticks = hidden_ticks.wrapping_add(1);
                    if hidden_ticks >= HIDDEN_POLL_TICKS {
                        hidden_ticks = 0;
                        deliver_snapshot(&handle, &mut last, state_from_snapshot(snapshot_inner()));
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
}
