//! Background timers, stopwatch, and Pomodoro state.
//!
//! The UI owns a [`TimerState`] snapshot; a lightweight real-host worker ticks it once per
//! second while the overlay is visible, a timer/stopwatch is running, or notes have a pending
//! save, and sleeps without waking while hidden and idle. State is persisted to DPAPI-encrypted
//! `timers.json`.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const MAX_TIMERS: usize = 16;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TimerKind {
    #[default]
    Countdown,
    Pomodoro {
        focus_secs: u64,
        break_secs: u64,
        on_break: bool,
        completed_focus_rounds: u32,
    },
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerEntry {
    pub id: String,
    pub label: String,
    pub kind: TimerKind,
    pub total_secs: u64,
    pub remaining_secs: u64,
    pub running: bool,
}

impl TimerEntry {
    #[cfg(test)]
    pub fn is_on_break(&self) -> bool {
        matches!(self.kind, TimerKind::Pomodoro { on_break: true, .. })
    }

    pub fn status_text(&self) -> String {
        match &self.kind {
            TimerKind::Countdown => {
                if self.running {
                    format!("{} - running", self.label)
                } else {
                    format!("{} - paused", self.label)
                }
            }
            TimerKind::Pomodoro { on_break, .. } => {
                let phase = if *on_break { "Break" } else { "Focus" };
                let state = if self.running { "running" } else { "paused" };
                format!("Pomodoro - {phase} - {state}")
            }
        }
    }

    pub fn display_title(&self) -> String {
        format_countdown(self.remaining_secs)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StopwatchState {
    pub running: bool,
    pub elapsed_secs: u64,
}

impl StopwatchState {
    pub fn is_active(&self) -> bool {
        self.running || self.elapsed_secs > 0
    }

    pub fn display_title(&self) -> String {
        format_stopwatch(self.elapsed_secs)
    }

    pub fn status_text(&self) -> String {
        if self.running {
            "Stopwatch - running".to_owned()
        } else {
            "Stopwatch - paused".to_owned()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimerNotification {
    pub title: String,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerState {
    pub version: u32,
    pub saved_at: u64,
    pub next_id: u64,
    pub timers: Vec<TimerEntry>,
    pub stopwatch: StopwatchState,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            version: 1,
            saved_at: 0,
            next_id: 1,
            timers: Vec::new(),
            stopwatch: StopwatchState::default(),
        }
    }
}

impl TimerState {
    pub fn load_file(path: &Path, now_unix: u64) -> Result<Self, String> {
        let raw = match crate::secure_store::read_to_string(path)? {
            Some(raw) => raw,
            None => return Ok(Self::default()),
        };
        let mut state: Self = serde_json::from_str(&raw)
            .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
        if state.version > 1 {
            return Err(format!(
                "{} was written by a newer version (file v{})",
                path.display(),
                state.version
            ));
        }
        state.version = 1;
        state.timers.truncate(MAX_TIMERS);
        let mut seen_ids = std::collections::HashSet::new();
        state
            .timers
            .retain(|timer| !timer.id.trim().is_empty() && seen_ids.insert(timer.id.clone()));
        for timer in &mut state.timers {
            timer.label = timer.label.trim().chars().take(80).collect();
            if timer.label.is_empty() {
                timer.label = "Timer".to_owned();
            }
            match &mut timer.kind {
                TimerKind::Countdown => {
                    if timer.total_secs == 0 {
                        timer.total_secs = timer.remaining_secs.max(1);
                    }
                    if timer.remaining_secs == 0 {
                        timer.remaining_secs = timer.total_secs.max(1);
                    }
                    timer.remaining_secs = timer.remaining_secs.min(timer.total_secs);
                }
                TimerKind::Pomodoro {
                    focus_secs,
                    break_secs,
                    on_break,
                    ..
                } => {
                    if *focus_secs == 0 {
                        *focus_secs = 25 * 60;
                    }
                    if *break_secs == 0 {
                        *break_secs = 5 * 60;
                    }
                    let expected = if *on_break { *break_secs } else { *focus_secs };
                    timer.total_secs = expected;
                    if timer.remaining_secs == 0 || timer.remaining_secs > expected {
                        timer.remaining_secs = expected;
                    }
                }
            }
        }
        let max_existing = state
            .timers
            .iter()
            .filter_map(|timer| timer.id.strip_prefix("timer-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        state.next_id = state.next_id.max(max_existing.saturating_add(1)).max(1);
        // Running timers continue across restarts.
        if state.saved_at > 0 && now_unix > state.saved_at {
            let elapsed = now_unix - state.saved_at;
            let _ = state.advance(elapsed);
        }
        state.saved_at = now_unix;
        Ok(state)
    }

    pub fn save_file(&self, path: &Path, now_unix: u64) -> Result<(), String> {
        let mut clean = self.clone();
        clean.version = 1;
        clean.saved_at = now_unix;
        clean.timers.truncate(MAX_TIMERS);
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|err| format!("Could not encode timer data: {err}"))?;
        crate::secure_store::write_encrypted(path, json.as_bytes())
    }

    pub fn has_running(&self) -> bool {
        self.stopwatch.running || self.timers.iter().any(|timer| timer.running)
    }

    pub fn active_count(&self) -> usize {
        self.timers.len() + usize::from(self.stopwatch.is_active())
    }

    fn next_id(&mut self) -> String {
        for _ in 0..=MAX_TIMERS {
            let id = format!("timer-{}", self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            if !self.timers.iter().any(|timer| timer.id == id) {
                return id;
            }
            if self.next_id == u64::MAX {
                break;
            }
        }
        // Practically unreachable with at most MAX_TIMERS entries and monotonic IDs.
        format!("timer-{}", u64::MAX)
    }

    pub fn start_countdown(
        &mut self,
        label: impl Into<String>,
        duration_secs: u64,
        _now_unix: u64,
    ) -> Option<TimerEntry> {
        if self.timers.len() >= MAX_TIMERS || duration_secs == 0 {
            return None;
        }
        let label = label.into();
        let label = if label.trim().is_empty() {
            "Timer".to_owned()
        } else {
            label.trim().chars().take(80).collect()
        };
        let entry = TimerEntry {
            id: self.next_id(),
            label,
            kind: TimerKind::Countdown,
            total_secs: duration_secs,
            remaining_secs: duration_secs,
            running: true,
        };
        self.timers.insert(0, entry.clone());
        Some(entry)
    }

    pub fn start_pomodoro(
        &mut self,
        focus_secs: u64,
        break_secs: u64,
        _now_unix: u64,
    ) -> Option<TimerEntry> {
        if self.timers.len() >= MAX_TIMERS || focus_secs == 0 || break_secs == 0 {
            return None;
        }
        let entry = TimerEntry {
            id: self.next_id(),
            label: "Pomodoro".to_owned(),
            kind: TimerKind::Pomodoro {
                focus_secs,
                break_secs,
                on_break: false,
                completed_focus_rounds: 0,
            },
            total_secs: focus_secs,
            remaining_secs: focus_secs,
            running: true,
        };
        self.timers.insert(0, entry.clone());
        Some(entry)
    }

    pub fn start_stopwatch(&mut self) {
        self.stopwatch.elapsed_secs = 0;
        self.stopwatch.running = true;
    }

    pub fn pause(&mut self, id: &str) -> bool {
        if id == "stopwatch" {
            self.stopwatch.running = false;
            return true;
        }
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.running = false;
            return true;
        }
        false
    }

    pub fn resume(&mut self, id: &str) -> bool {
        if id == "stopwatch" {
            self.stopwatch.running = true;
            return true;
        }
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.running = true;
            return true;
        }
        false
    }

    pub fn reset(&mut self, id: &str) -> bool {
        if id == "stopwatch" {
            self.stopwatch.elapsed_secs = 0;
            self.stopwatch.running = false;
            return true;
        }
        if let Some(timer) = self.timers.iter_mut().find(|timer| timer.id == id) {
            timer.running = false;
            match timer.kind.clone() {
                TimerKind::Countdown => {
                    timer.remaining_secs = timer.total_secs;
                }
                TimerKind::Pomodoro { focus_secs, .. } => {
                    timer.kind = TimerKind::Pomodoro {
                        focus_secs,
                        break_secs: match timer.kind.clone() {
                            TimerKind::Pomodoro { break_secs, .. } => break_secs,
                            TimerKind::Countdown => 0,
                        },
                        on_break: false,
                        completed_focus_rounds: 0,
                    };
                    timer.total_secs = focus_secs;
                    timer.remaining_secs = focus_secs;
                }
            }
            return true;
        }
        false
    }

    pub fn cancel(&mut self, id: &str) -> bool {
        if id == "stopwatch" {
            self.stopwatch = StopwatchState::default();
            return true;
        }
        if let Some(pos) = self.timers.iter().position(|timer| timer.id == id) {
            self.timers.remove(pos);
            return true;
        }
        false
    }

    pub fn find(&self, id: &str) -> Option<&TimerEntry> {
        self.timers.iter().find(|timer| timer.id == id)
    }

    /// Advance running timers and the stopwatch by `seconds`, returning completion events.
    pub fn advance(&mut self, seconds: u64) -> Vec<TimerNotification> {
        if seconds == 0 {
            return Vec::new();
        }
        if self.stopwatch.running {
            self.stopwatch.elapsed_secs = self.stopwatch.elapsed_secs.saturating_add(seconds);
        }
        let mut notifications = Vec::new();
        let mut remove = Vec::new();
        for timer in &mut self.timers {
            if !timer.running {
                continue;
            }
            if timer.remaining_secs > seconds {
                timer.remaining_secs -= seconds;
                continue;
            }
            match &mut timer.kind {
                TimerKind::Countdown => {
                    notifications.push(TimerNotification {
                        title: "Timer complete".to_owned(),
                        body: if timer.label.is_empty() {
                            "Your timer finished.".to_owned()
                        } else {
                            format!("{} is done.", timer.label)
                        },
                    });
                    remove.push(timer.id.clone());
                }
                TimerKind::Pomodoro {
                    focus_secs,
                    break_secs,
                    on_break,
                    completed_focus_rounds,
                } => {
                    let focus = (*focus_secs).max(1);
                    let brk = (*break_secs).max(1);
                    let was_break = *on_break;
                    let overflow = seconds - timer.remaining_secs;
                    let next_on_break = !was_break;
                    let cycle = focus.saturating_add(brk);
                    let full_cycles = overflow / cycle;
                    let rem = overflow % cycle;
                    let mut rounds_added = if was_break { 1u32 } else { 0 };
                    rounds_added =
                        rounds_added.saturating_add(u32::try_from(full_cycles).unwrap_or(u32::MAX));
                    let (first_dur, second_dur) = if next_on_break {
                        (brk, focus)
                    } else {
                        (focus, brk)
                    };
                    let (ending_on_break, remaining_secs) = if rem < first_dur {
                        (next_on_break, first_dur - rem)
                    } else {
                        if next_on_break {
                            rounds_added = rounds_added.saturating_add(1);
                        }
                        (!next_on_break, second_dur - (rem - first_dur))
                    };
                    *completed_focus_rounds = completed_focus_rounds.saturating_add(rounds_added);
                    *on_break = ending_on_break;
                    timer.total_secs = if ending_on_break { brk } else { focus };
                    timer.remaining_secs = remaining_secs.max(1);
                    // One aggregated notification per timer per tick prevents sleep/wake bursts.
                    let (title, body) = if ending_on_break {
                        (
                            "Focus complete".to_owned(),
                            format!("Take a {} break.", format_short_words(brk)),
                        )
                    } else {
                        (
                            "Break complete".to_owned(),
                            format!("Back to focus for {}.", format_short_words(focus)),
                        )
                    };
                    notifications.push(TimerNotification { title, body });
                }
            }
        }
        self.timers.retain(|timer| !remove.contains(&timer.id));
        notifications
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimerAction {
    Start { duration_secs: u64, label: String },
    StartPomodoro { focus_secs: u64, break_secs: u64 },
    StartStopwatch,
    Pause { id: String },
    Resume { id: String },
    Reset { id: String },
    Cancel { id: String },
}

impl TimerAction {
    pub const fn primary_verb(&self) -> &'static str {
        match self {
            TimerAction::Start { .. }
            | TimerAction::StartPomodoro { .. }
            | TimerAction::StartStopwatch => "Start",
            TimerAction::Pause { .. } => "Pause",
            TimerAction::Resume { .. } => "Resume",
            TimerAction::Reset { .. } => "Reset",
            TimerAction::Cancel { .. } => "Cancel",
        }
    }

    pub fn timer_id(&self) -> Option<&str> {
        match self {
            TimerAction::Pause { id }
            | TimerAction::Resume { id }
            | TimerAction::Reset { id }
            | TimerAction::Cancel { id } => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimerQuery {
    Timer { duration_secs: u64, label: String },
    Pomodoro { focus_secs: u64, break_secs: u64 },
    Stopwatch,
    List,
    Invalid(String),
}

pub fn parse_query(input: &str) -> Option<TimerQuery> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "timer" || lower == "timers" {
        return Some(TimerQuery::List);
    }
    if let Some(rest) = lower.strip_prefix("timer ") {
        let original_rest = trimmed[trimmed.len() - rest.len()..].trim();
        return Some(parse_timer_request(original_rest));
    }
    if lower == "stopwatch" || lower == "stop watch" {
        return Some(TimerQuery::Stopwatch);
    }
    if lower == "pomodoro" {
        return Some(TimerQuery::Pomodoro {
            focus_secs: 25 * 60,
            break_secs: 5 * 60,
        });
    }
    if let Some(rest) = lower.strip_prefix("pomodoro ") {
        let original_rest = trimmed[trimmed.len() - rest.len()..].trim();
        return Some(parse_pomodoro(original_rest));
    }
    None
}

/// Parse a standalone duration string like `15m`, `1h30m`, or `90s` (1 second to 24 hours).
pub fn parse_duration(input: &str) -> Option<u64> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }
    let mut total = 0u64;
    for token in tokens {
        total = total.saturating_add(parse_duration_token(token)?);
    }
    (total > 0 && total <= 24 * 3600).then_some(total)
}

fn parse_timer_request(rest: &str) -> TimerQuery {
    let mut total = 0u64;
    let mut consumed = 0usize;
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    for token in &tokens {
        // A bare number is minutes only as the first token; after a duration, digits are label
        // text (for example `timer 10m 3 eggs` is a 10-minute timer labelled "3 eggs").
        if consumed > 0 && token.chars().all(|ch| ch.is_ascii_digit()) {
            break;
        }
        let Some(secs) = parse_duration_token(token) else {
            break;
        };
        total = total.saturating_add(secs);
        consumed += 1;
    }
    if consumed == 0 || total == 0 {
        return TimerQuery::Invalid(
            "Use a duration like timer 15m tea, timer 1h30m, or timer 90s.".to_owned(),
        );
    }
    if total > 24 * 3600 {
        return TimerQuery::Invalid("Timers can be at most 24 hours long.".to_owned());
    }
    let label = tokens[consumed..].join(" ");
    TimerQuery::Timer {
        duration_secs: total,
        label,
    }
}

fn parse_pomodoro(rest: &str) -> TimerQuery {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.len() != 1 {
        return TimerQuery::Invalid("Use pomodoro or pomodoro 25/5 (minutes).".to_owned());
    }
    let Some((focus, brk)) = tokens[0].split_once('/') else {
        return TimerQuery::Invalid("Use pomodoro 25/5 (focus/break minutes).".to_owned());
    };
    let parse_mins = |raw: &str| -> Option<u64> {
        let mins: u64 = raw.parse().ok()?;
        (1..=180).contains(&mins).then_some(mins * 60)
    };
    match (parse_mins(focus), parse_mins(brk)) {
        (Some(focus_secs), Some(break_secs)) => TimerQuery::Pomodoro {
            focus_secs,
            break_secs,
        },
        _ => TimerQuery::Invalid(
            "Pomodoro focus and break must be between 1 and 180 minutes.".to_owned(),
        ),
    }
}

fn parse_duration_token(token: &str) -> Option<u64> {
    let lower = token.trim().to_ascii_lowercase();
    if lower.is_empty() || !lower.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    if lower.chars().all(|c| c.is_ascii_digit()) {
        let mins: u64 = lower.parse().ok()?;
        return Some(mins.saturating_mul(60));
    }
    let mut total = 0u64;
    let mut number = String::new();
    let mut found = false;
    for ch in lower.chars() {
        if ch.is_ascii_digit() {
            number.push(ch);
            continue;
        }
        if number.is_empty() {
            return None;
        }
        let value: u64 = number.parse().ok()?;
        number.clear();
        let mult = match ch {
            'h' => 3600,
            'm' => 60,
            's' => 1,
            _ => return None,
        };
        total = total.saturating_add(value.saturating_mul(mult));
        found = true;
    }
    if !number.is_empty() {
        return None;
    }
    found.then_some(total)
}

pub fn format_countdown(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_stopwatch(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m:02}:{s:02}")
    }
}

pub fn format_short_words(seconds: u64) -> String {
    let h = seconds / 3600;
    let m = (seconds % 3600) / 60;
    let s = seconds % 60;
    if h > 0 && m == 0 {
        format!("{h}h")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 && s == 0 {
        format!("{m} minute{}", if m == 1 { "" } else { "s" })
    } else if m > 0 {
        format!("{m}m {s}s")
    } else {
        format!("{s} second{}", if s == 1 { "" } else { "s" })
    }
}

enum TimerSignal {
    Wake,
    Stop,
}

/// One-second background pulse for live countdown rows, completion notifications, and the
/// debounced notes save. The worker sleeps without waking while the overlay is hidden with no
/// timer running and notes clean; `AppState` wakes it through [`TimerService::set_active`] when
/// visible or when work appears. Tests drive `AppState::on_background_tick` or `advance_timers`
/// directly.
pub struct TimerService {
    signal: Sender<TimerSignal>,
    active: Arc<AtomicBool>,
}

impl TimerService {
    pub fn spawn(handle: rune::AppHandle<crate::app::AppState>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<TimerSignal>();
        let active = Arc::new(AtomicBool::new(false));
        let worker_active = Arc::clone(&active);
        std::thread::Builder::new()
            .name("runecall-timers".to_owned())
            .spawn(move || {
                loop {
                    let signal = if worker_active.load(Ordering::Acquire) {
                        match rx.recv_timeout(Duration::from_secs(1)) {
                            Ok(signal) => Some(signal),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match rx.recv() {
                            Ok(signal) => Some(signal),
                            Err(_) => break,
                        }
                    };
                    match signal {
                        Some(TimerSignal::Stop) => break,
                        Some(TimerSignal::Wake) => {}
                        None => {
                            handle.update(|state: &mut crate::app::AppState, tx: &mut rune::Tx| {
                                state.on_background_tick(tx);
                            });
                        }
                    }
                }
            })
            .map_err(|err| format!("could not start timer worker: {err}"))?;
        Ok(Self { signal: tx, active })
    }

    /// Tell the worker whether it needs to pulse once per second. Wakes a parked worker when
    /// work appears and lets an active worker park promptly once everything is idle.
    pub fn set_active(&self, active: bool) {
        let was_active = self.active.swap(active, Ordering::AcqRel);
        if was_active != active {
            let _ = self.signal.send(TimerSignal::Wake);
        }
    }
}

impl Drop for TimerService {
    fn drop(&mut self) {
        let _ = self.signal.send(TimerSignal::Stop);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timer_stopwatch_and_pomodoro_queries() {
        assert_eq!(
            parse_query("timer 15m tea"),
            Some(TimerQuery::Timer {
                duration_secs: 900,
                label: "tea".to_owned(),
            })
        );
        assert_eq!(
            parse_query("timer 90s"),
            Some(TimerQuery::Timer {
                duration_secs: 90,
                label: String::new(),
            })
        );
        assert_eq!(
            parse_query("timer 1h30m focus"),
            Some(TimerQuery::Timer {
                duration_secs: 5400,
                label: "focus".to_owned(),
            })
        );
        assert_eq!(
            parse_query("timer 10m 3 eggs"),
            Some(TimerQuery::Timer {
                duration_secs: 600,
                label: "3 eggs".to_owned(),
            })
        );
        assert_eq!(
            parse_query("timer 10 3 eggs"),
            Some(TimerQuery::Timer {
                duration_secs: 600,
                label: "3 eggs".to_owned(),
            })
        );
        assert!(matches!(
            parse_query("timer soon"),
            Some(TimerQuery::Invalid(_))
        ));
        assert_eq!(parse_query("stopwatch"), Some(TimerQuery::Stopwatch));
        assert_eq!(
            parse_query("pomodoro"),
            Some(TimerQuery::Pomodoro {
                focus_secs: 1500,
                break_secs: 300,
            })
        );
        assert_eq!(
            parse_query("pomodoro 50/10"),
            Some(TimerQuery::Pomodoro {
                focus_secs: 3000,
                break_secs: 600,
            })
        );
        assert_eq!(parse_query("timer"), Some(TimerQuery::List));
        assert_eq!(parse_query("not a timer"), None);
    }

    #[test]
    fn counts_down_pauses_resets_and_completes() {
        let mut state = TimerState::default();
        let entry = state.start_countdown("tea", 5, 100).unwrap();
        assert_eq!(state.advance(2), Vec::new());
        assert_eq!(state.timers[0].remaining_secs, 3);
        assert!(state.pause(&entry.id));
        assert_eq!(state.advance(10), Vec::new());
        assert_eq!(state.timers[0].remaining_secs, 3);
        assert!(state.resume(&entry.id));
        let events = state.advance(3);
        assert_eq!(events.len(), 1);
        assert!(events[0].body.contains("tea"));
        assert!(state.timers.is_empty());
        let entry = state.start_countdown("x", 10, 100).unwrap();
        state.advance(4);
        assert!(state.reset(&entry.id));
        assert_eq!(state.timers[0].remaining_secs, 10);
        assert!(!state.timers[0].running);
    }

    #[test]
    fn pomodoro_switches_between_focus_and_break() {
        let mut state = TimerState::default();
        state.start_pomodoro(60, 10, 100).unwrap();
        let events = state.advance(60);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].title, "Focus complete");
        assert!(state.timers[0].is_on_break());
        assert_eq!(state.timers[0].remaining_secs, 10);
        let events = state.advance(10);
        assert_eq!(events[0].title, "Break complete");
        assert!(!state.timers[0].is_on_break());
        assert_eq!(state.timers[0].remaining_secs, 60);
    }

    #[test]
    fn pomodoro_handles_large_sleeps_without_notification_bursts() {
        let mut state = TimerState::default();
        state.start_pomodoro(60, 10, 100).unwrap();
        // Focus + many full cycles plus 25 seconds into the next focus phase.
        let cycle = 70u64;
        let events = state.advance(60 + cycle * 10 + 25);
        assert_eq!(
            events.len(),
            1,
            "one aggregated notification per timer tick"
        );
        let timer = &state.timers[0];
        assert!(!timer.is_on_break());
        assert_eq!(timer.remaining_secs, 45);
        match timer.kind {
            TimerKind::Pomodoro {
                completed_focus_rounds,
                ..
            } => assert_eq!(completed_focus_rounds, 11),
            _ => unreachable!(),
        }
    }

    #[test]
    fn reload_repairs_zero_pomodoro_and_uses_max_timer_suffix() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let raw = TimerState {
            version: 1,
            saved_at: 100,
            next_id: 1,
            timers: vec![
                TimerEntry {
                    id: "timer-9".into(),
                    label: "P".into(),
                    kind: TimerKind::Pomodoro {
                        focus_secs: 0,
                        break_secs: 0,
                        on_break: false,
                        completed_focus_rounds: 0,
                    },
                    total_secs: 0,
                    remaining_secs: 0,
                    running: true,
                },
                TimerEntry {
                    id: "timer-12".into(),
                    label: "tea".into(),
                    kind: TimerKind::Countdown,
                    total_secs: 60,
                    remaining_secs: 60,
                    running: true,
                },
            ],
            stopwatch: StopwatchState::default(),
        };
        crate::secure_store::write_encrypted(
            &path,
            serde_json::to_string(&raw).unwrap().as_bytes(),
        )
        .unwrap();
        let mut loaded = TimerState::load_file(&path, 100).unwrap();
        match &loaded.timers[0].kind {
            TimerKind::Pomodoro {
                focus_secs,
                break_secs,
                ..
            } => {
                assert!(*focus_secs > 0 && *break_secs > 0);
            }
            _ => unreachable!(),
        }
        assert!(loaded.next_id >= 13);
        let created = loaded.start_countdown("x", 5, 100).unwrap();
        assert_eq!(created.id, "timer-13");
        // Zero durations never spin or emit bursts.
        let events = loaded.advance(1);
        assert!(events.len() <= 2);
    }

    #[test]
    fn load_drops_empty_and_duplicate_timer_ids() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let raw = TimerState {
            version: 1,
            saved_at: 100,
            next_id: 1,
            timers: vec![
                TimerEntry {
                    id: "timer-1".into(),
                    label: "first".into(),
                    kind: TimerKind::Countdown,
                    total_secs: 60,
                    remaining_secs: 60,
                    running: true,
                },
                TimerEntry {
                    id: "timer-1".into(),
                    label: "duplicate".into(),
                    kind: TimerKind::Countdown,
                    total_secs: 30,
                    remaining_secs: 30,
                    running: true,
                },
                TimerEntry {
                    id: "  ".into(),
                    label: "blank".into(),
                    kind: TimerKind::Countdown,
                    total_secs: 10,
                    remaining_secs: 10,
                    running: true,
                },
                TimerEntry {
                    id: "timer-4".into(),
                    label: "second".into(),
                    kind: TimerKind::Countdown,
                    total_secs: 20,
                    remaining_secs: 20,
                    running: true,
                },
            ],
            stopwatch: StopwatchState::default(),
        };
        crate::secure_store::write_encrypted(
            &path,
            serde_json::to_string(&raw).unwrap().as_bytes(),
        )
        .unwrap();
        let loaded = TimerState::load_file(&path, 100).unwrap();
        assert_eq!(
            loaded
                .timers
                .iter()
                .map(|timer| timer.id.as_str())
                .collect::<Vec<_>>(),
            vec!["timer-1", "timer-4"]
        );
        assert!(loaded.next_id >= 5);
    }

    #[test]
    fn stopwatch_advances_and_resets() {
        let mut state = TimerState::default();
        state.start_stopwatch();
        state.advance(65);
        assert_eq!(state.stopwatch.elapsed_secs, 65);
        assert_eq!(state.stopwatch.display_title(), "01:05");
        assert!(state.pause("stopwatch"));
        state.advance(30);
        assert_eq!(state.stopwatch.elapsed_secs, 65);
        assert!(state.reset("stopwatch"));
        assert_eq!(state.stopwatch.elapsed_secs, 0);
        assert!(!state.stopwatch.running);
    }

    #[test]
    fn persists_and_rejects_newer_or_corrupt_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let mut state = TimerState::default();
        state.start_countdown("tea", 900, 100);
        state.start_stopwatch();
        state.advance(5);
        state.save_file(&path, 100).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&raw));
        let loaded = TimerState::load_file(&path, 100).unwrap();
        assert_eq!(loaded.timers[0].remaining_secs, 895);
        assert_eq!(loaded.stopwatch.elapsed_secs, 5);
        // Catch up while closed.
        let catch_up = TimerState::load_file(&path, 110).unwrap();
        assert_eq!(catch_up.timers[0].remaining_secs, 885);
        assert_eq!(catch_up.stopwatch.elapsed_secs, 15);

        let newer = state;
        let mut raw_newer = newer.clone();
        raw_newer.version = 2;
        crate::secure_store::write_encrypted(&path, raw_newer_json(&raw_newer).as_bytes()).unwrap();
        assert!(
            TimerState::load_file(&path, 100)
                .unwrap_err()
                .contains("newer")
        );
        std::fs::write(&path, "not json").unwrap();
        assert!(
            TimerState::load_file(&path, 100)
                .unwrap_err()
                .contains("parse")
        );
    }

    fn raw_newer_json(state: &TimerState) -> String {
        serde_json::to_string(state).unwrap()
    }
}
