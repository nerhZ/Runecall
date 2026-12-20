//! Linux MPRIS2 media session worker backed by `playerctl`.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use rune::{AppHandle, Tx};

use crate::app::AppState;
use crate::media::{MediaAction, MediaInfo, MediaPlayback, MediaState};

const POLL_INTERVAL: Duration = Duration::from_secs(1);

enum MediaWorkerRequest {
    Refresh,
    Command(MediaAction),
}

pub struct MediaWorker {
    tx: Sender<MediaWorkerRequest>,
    cache: Arc<Mutex<Option<MediaState>>>,
}

impl MediaWorker {
    pub fn spawn(handle: AppHandle<AppState>, visible: Arc<AtomicBool>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let cache: Arc<Mutex<Option<MediaState>>> = Arc::new(Mutex::new(None));
        let worker_cache = Arc::clone(&cache);
        thread::Builder::new()
            .name("runecall-media".to_owned())
            .spawn(move || worker_loop(rx, handle, visible, worker_cache))
            .map_err(|err| format!("could not start media worker: {err}"))?;
        Ok(Self { tx, cache })
    }

    pub fn refresh(&self) {
        let _ = self.tx.send(MediaWorkerRequest::Refresh);
    }

    pub fn cached(&self) -> Option<MediaState> {
        self.cache
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub fn command(&self, action: MediaAction) -> Result<(), String> {
        self.tx
            .send(MediaWorkerRequest::Command(action))
            .map_err(|_| "Media worker is unavailable".to_owned())
    }
}

/// Parse one line formatted with `{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{album}}`.
pub fn parse_playerctl_line(line: &str) -> Option<MediaInfo> {
    let mut cols = line.splitn(5, '\t');
    let app = cols.next()?.trim().to_owned();
    let status = cols.next()?.trim();
    let title = cols.next().unwrap_or("").trim().to_owned();
    let artist = cols.next().unwrap_or("").trim().to_owned();
    let album = cols.next().unwrap_or("").trim().to_owned();
    let playback = match status.to_ascii_lowercase().as_str() {
        "playing" => MediaPlayback::Playing,
        "paused" => MediaPlayback::Paused,
        "stopped" => MediaPlayback::Stopped,
        _ => MediaPlayback::Unknown,
    };
    Some(MediaInfo {
        title,
        artist,
        album,
        app,
        playback,
    })
}

fn select_best_player(players: &[MediaInfo]) -> Option<MediaInfo> {
    players
        .iter()
        .find(|p| p.playback == MediaPlayback::Playing)
        .or_else(|| players.iter().find(|p| p.playback == MediaPlayback::Paused))
        .or_else(|| players.first())
        .cloned()
}

fn read_media_state() -> MediaState {
    if !super::command_exists("playerctl") {
        return MediaState::Unavailable("playerctl is not installed".to_owned());
    }
    let out = match super::run_output(
        "playerctl",
        &[
            "-a",
            "metadata",
            "--format",
            "{{playerName}}\t{{status}}\t{{title}}\t{{artist}}\t{{album}}",
        ],
    ) {
        Ok(out) => out,
        Err(err) => return MediaState::Unavailable(err),
    };
    if !out.status.success() {
        return MediaState::NoSession;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let players: Vec<MediaInfo> = text.lines().filter_map(parse_playerctl_line).collect();
    match select_best_player(&players) {
        Some(info) => MediaState::Ready(info),
        None => MediaState::NoSession,
    }
}

fn run_media_command(action: MediaAction, player: Option<&str>) -> Result<(), String> {
    if action == MediaAction::Refresh {
        return Ok(());
    }
    if !super::command_exists("playerctl") {
        return Err("playerctl is not installed".to_owned());
    }
    let verb = match action {
        MediaAction::Refresh => return Ok(()),
        MediaAction::Play => "play",
        MediaAction::Pause => "pause",
        MediaAction::TogglePlayPause => "play-pause",
        MediaAction::Next => "next",
        MediaAction::Previous => "previous",
    };
    let out = if let Some(name) = player.filter(|n| !n.trim().is_empty()) {
        super::run_output("playerctl", &["-p", name, verb])?
    } else {
        super::run_output("playerctl", &[verb])?
    };
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Media command failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

fn deliver_snapshot(
    handle: &AppHandle<AppState>,
    last: &mut Option<MediaState>,
    cache: &Mutex<Option<MediaState>>,
    next: MediaState,
) {
    *cache.lock().unwrap_or_else(|err| err.into_inner()) = Some(next.clone());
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
    cache: Arc<Mutex<Option<MediaState>>>,
) {
    let mut last: Option<MediaState> = None;
    deliver_snapshot(&handle, &mut last, &cache, read_media_state());
    let mut hidden_ticks = 0u32;
    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(MediaWorkerRequest::Refresh) => {
                deliver_snapshot(&handle, &mut last, &cache, read_media_state());
                hidden_ticks = 0;
            }
            Ok(MediaWorkerRequest::Command(action)) => {
                let target_player = last
                    .as_ref()
                    .and_then(|s| s.ready())
                    .map(|info| info.app.as_str())
                    .filter(|s| !s.is_empty());
                let result = run_media_command(action, target_player);
                if action != MediaAction::Refresh {
                    thread::sleep(Duration::from_millis(120));
                }
                let state = read_media_state();
                *cache.lock().unwrap_or_else(|err| err.into_inner()) = Some(state.clone());
                last = Some(state.clone());
                let handle = handle.clone();
                handle.update(move |s: &mut AppState, tx: &mut Tx| {
                    s.finish_media_command(action, result, state, tx);
                });
                hidden_ticks = 0;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if visible.load(Ordering::Acquire) {
                    deliver_snapshot(&handle, &mut last, &cache, read_media_state());
                    hidden_ticks = 0;
                } else {
                    hidden_ticks += 1;
                    if hidden_ticks >= 5 {
                        hidden_ticks = 0;
                        deliver_snapshot(&handle, &mut last, &cache, read_media_state());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_prefers_playing_player() {
        let p1 = parse_playerctl_line("firefox\tPaused\tVideo\tChannel\t").unwrap();
        let p2 = parse_playerctl_line("spotify\tPlaying\tSong\tArtist\tAlbum").unwrap();
        let best = select_best_player(&[p1, p2]).unwrap();
        assert_eq!(best.app, "spotify");
        assert_eq!(best.playback, MediaPlayback::Playing);
        assert_eq!(best.title, "Song");
    }
}
