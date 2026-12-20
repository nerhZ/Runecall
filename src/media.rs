//! Windows SMTC media session state, query parsing, and display formatting.
//!
//! Platform access lives behind `UiHost`; this module stays pure so query parsing, command
//! messages, and row text are deterministic in tests.

/// Playback state reported by the active media session.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaPlayback {
    #[default]
    Unknown,
    Playing,
    Paused,
    Stopped,
}

impl MediaPlayback {
    pub const fn label(self) -> &'static str {
        match self {
            MediaPlayback::Unknown => "Media",
            MediaPlayback::Playing => "Playing",
            MediaPlayback::Paused => "Paused",
            MediaPlayback::Stopped => "Stopped",
        }
    }
}

/// Metadata and playback state for the active SMTC session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub app: String,
    pub playback: MediaPlayback,
}

impl MediaInfo {
    pub fn display_title(&self) -> &str {
        let title = self.title.trim();
        if title.is_empty() {
            "Unknown track"
        } else {
            title
        }
    }

    /// Human-friendly app label from an AUMID or executable name.
    pub fn app_label(&self) -> String {
        let raw = self.app.trim();
        if raw.is_empty() {
            return String::new();
        }
        let tail = raw.rsplit('!').next().unwrap_or(raw).trim();
        let tail = tail.rsplit(['\\', '/']).next().unwrap_or(tail).trim();
        let clean =
            if tail.len() >= 4 && tail.as_bytes()[tail.len() - 4..].eq_ignore_ascii_case(b".exe") {
                &tail[..tail.len() - 4]
            } else {
                tail
            };
        if clean.is_empty() {
            raw.to_owned()
        } else {
            clean.to_owned()
        }
    }

    pub fn artist_or_app(&self) -> String {
        let artist = self.artist.trim();
        if artist.is_empty() {
            self.app_label()
        } else {
            artist.to_owned()
        }
    }

    /// One-line summary used as the Now Playing row subtitle.
    pub fn status_line(&self) -> String {
        let mut parts = vec![self.playback.label().to_owned()];
        if !self.artist.trim().is_empty() {
            parts.push(self.artist.trim().to_owned());
        }
        if !self.album.trim().is_empty() {
            parts.push(self.album.trim().to_owned());
        }
        let app = self.app_label();
        if !app.is_empty() {
            parts.push(app);
        }
        parts.join(" - ")
    }

    /// Subtitle for Play/Pause/Next/Previous command rows.
    pub fn command_subtitle(&self) -> String {
        let artist = self.artist_or_app();
        if artist.is_empty() {
            format!("{} ({})", self.display_title(), self.playback.label())
        } else {
            format!(
                "{} - {} ({})",
                self.display_title(),
                artist,
                self.playback.label()
            )
        }
    }

    /// Text copied by the Action Panel's Copy Track Info action.
    pub fn copy_text(&self) -> String {
        if self.artist.trim().is_empty() {
            self.display_title().to_owned()
        } else {
            format!("{} - {}", self.display_title(), self.artist.trim())
        }
    }
}

/// Cached media state: active session metadata, no session, or why SMTC is unavailable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum MediaState {
    #[default]
    Unknown,
    Ready(MediaInfo),
    NoSession,
    Unavailable(String),
}

impl MediaState {
    pub fn ready(&self) -> Option<&MediaInfo> {
        match self {
            MediaState::Ready(info) => Some(info),
            _ => None,
        }
    }

    pub fn is_playing(&self) -> bool {
        matches!(
            self,
            MediaState::Ready(MediaInfo {
                playback: MediaPlayback::Playing,
                ..
            })
        )
    }
}

/// What Enter on a media row or an Action Panel item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaAction {
    Refresh,
    TogglePlayPause,
    Play,
    Pause,
    Next,
    Previous,
}

impl MediaAction {
    pub const fn primary_verb(self) -> &'static str {
        match self {
            MediaAction::Refresh => "Refresh",
            MediaAction::TogglePlayPause => "Play/Pause",
            MediaAction::Play => "Play",
            MediaAction::Pause => "Pause",
            MediaAction::Next => "Next",
            MediaAction::Previous => "Previous",
        }
    }
}

/// Result of dispatching a media action through the host.
///
/// `Pending` means the real-host media worker accepted the command and will deliver the
/// refreshed snapshot (plus success or error notice) through `AppState::finish_media_command`.
/// `State` is used by deterministic hosts such as `FakeHost` that apply it immediately.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MediaCommandAck {
    Pending,
    State(MediaState),
}

/// Parsed media query entered in the search box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaQuery {
    Status,
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
}

/// Recognise Now Playing and transport commands. Returns `None` for unrelated queries.
pub fn parse_query(raw: &str) -> Option<MediaQuery> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    if matches!(
        collapsed.as_str(),
        "now playing"
            | "nowplaying"
            | "now-playing"
            | "media"
            | "current track"
            | "what's playing"
            | "whats playing"
    ) {
        return Some(MediaQuery::Status);
    }
    let (command, prefixed) = match collapsed.strip_prefix("media ") {
        Some(rest) => (rest, true),
        None => (collapsed.as_str(), false),
    };
    match command {
        "play" if prefixed => Some(MediaQuery::Play),
        // Bare `pause` stays the clipboard-history toggle; explicit `media pause` targets media.
        "pause" if prefixed => Some(MediaQuery::Pause),
        "toggle" | "next" | "previous" | "prev" | "skip" if prefixed => match command {
            "toggle" => Some(MediaQuery::Toggle),
            "next" | "skip" => Some(MediaQuery::Next),
            _ => Some(MediaQuery::Previous),
        },
        "play pause" | "play/pause" | "toggle play" | "toggle play pause" => {
            Some(MediaQuery::Toggle)
        }
        "next track" | "skip next" | "skip forward" => Some(MediaQuery::Next),
        "previous track" | "skip previous" | "previous song" => Some(MediaQuery::Previous),
        _ => None,
    }
}

/// Convert a host snapshot result into cached media state.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn state_from_snapshot(result: Result<Option<MediaInfo>, String>) -> MediaState {
    match result {
        Ok(Some(info)) => MediaState::Ready(info),
        Ok(None) => MediaState::NoSession,
        Err(err) => MediaState::Unavailable(err),
    }
}

/// Confirmation notice text for a successful media command.
pub fn command_success_message(action: MediaAction, state: &MediaState) -> String {
    match action {
        MediaAction::Play => "Playing".to_owned(),
        MediaAction::Pause => "Paused".to_owned(),
        MediaAction::TogglePlayPause => match state {
            MediaState::Ready(info) => match info.playback {
                MediaPlayback::Playing => "Playing".to_owned(),
                MediaPlayback::Paused => "Paused".to_owned(),
                _ => "Toggled play/pause".to_owned(),
            },
            _ => "Toggled play/pause".to_owned(),
        },
        MediaAction::Next => "Next track".to_owned(),
        MediaAction::Previous => "Previous track".to_owned(),
        MediaAction::Refresh => "Media refreshed".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_media_queries_and_commands() {
        assert_eq!(parse_query("now playing"), Some(MediaQuery::Status));
        assert_eq!(parse_query("  Now   Playing "), Some(MediaQuery::Status));
        assert_eq!(parse_query("media"), Some(MediaQuery::Status));
        assert_eq!(parse_query("play"), None);
        assert_eq!(parse_query("media play"), Some(MediaQuery::Play));
        assert_eq!(parse_query("pause"), None);
        assert_eq!(parse_query("media pause"), Some(MediaQuery::Pause));
        assert_eq!(parse_query("play/pause"), Some(MediaQuery::Toggle));
        assert_eq!(parse_query("next"), None);
        assert_eq!(parse_query("media next"), Some(MediaQuery::Next));
        assert_eq!(parse_query("prev"), None);
        assert_eq!(parse_query("media prev"), Some(MediaQuery::Previous));
        assert_eq!(parse_query("toggle"), None);
        assert_eq!(parse_query("next track"), Some(MediaQuery::Next));
        assert_eq!(parse_query("skip previous"), Some(MediaQuery::Previous));
        assert_eq!(parse_query("player"), None);
        assert_eq!(parse_query("next-generation"), None);
        assert_eq!(parse_query(""), None);
    }

    #[test]
    fn formats_track_metadata_and_command_results() {
        let info = MediaInfo {
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
            playback: MediaPlayback::Playing,
        };
        assert_eq!(info.display_title(), "Midnight City");
        assert_eq!(info.app_label(), "Spotify");
        assert_eq!(
            info.status_line(),
            "Playing - M83 - Hurry Up, We're Dreaming - Spotify"
        );
        assert_eq!(info.copy_text(), "Midnight City - M83");
        assert_eq!(info.command_subtitle(), "Midnight City - M83 (Playing)");
        let mut exe = info.clone();
        exe.app = r"C:\Program Files\Spotify\Spotify.EXE".into();
        assert_eq!(exe.app_label(), "Spotify");
        exe.app = "Spotify.exe".into();
        assert_eq!(exe.app_label(), "Spotify");
        let state = MediaState::Ready(info);
        assert!(state.is_playing());
        assert_eq!(
            command_success_message(MediaAction::TogglePlayPause, &state),
            "Playing"
        );
        assert_eq!(state_from_snapshot(Ok(None)), MediaState::NoSession);
        assert!(matches!(
            state_from_snapshot(Err("boom".into())),
            MediaState::Unavailable(ref message) if message == "boom"
        ));
    }
}
