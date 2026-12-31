//! Background timers, stopwatch, and Pomodoro state.
//!
//! The UI owns a [`TimerState`] snapshot; a lightweight real-host worker ticks it once per
//! second while the overlay is visible or a timer/stopwatch is running, and sleeps without
//! waking while hidden and idle. State is persisted to DPAPI-encrypted `timers.json`.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use chrono::{
    Datelike, Duration as ChronoDuration, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone,
    Weekday,
};
use serde::{Deserialize, Serialize};

pub const MAX_TIMERS: usize = 16;
pub const MAX_REMINDERS: usize = 16;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReminderRepeat {
    #[default]
    Once,
    Daily,
    Weekdays,
    Weekly {
        /// Monday = 0 through Sunday = 6.
        weekday: u8,
    },
}

impl ReminderRepeat {
    pub fn label(self) -> String {
        match self {
            ReminderRepeat::Once => "One-shot".to_owned(),
            ReminderRepeat::Daily => "Daily".to_owned(),
            ReminderRepeat::Weekdays => "Weekdays".to_owned(),
            ReminderRepeat::Weekly { weekday } => format!("Every {}", weekday_name(weekday)),
        }
    }
}

fn weekday_name(weekday: u8) -> &'static str {
    match weekday % 7 {
        0 => "Monday",
        1 => "Tuesday",
        2 => "Wednesday",
        3 => "Thursday",
        4 => "Friday",
        5 => "Saturday",
        _ => "Sunday",
    }
}

fn parse_weekday_name(token: &str) -> Option<u8> {
    Some(match token.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => 0,
        "tue" | "tues" | "tuesday" => 1,
        "wed" | "wednesday" => 2,
        "thu" | "thur" | "thurs" | "thursday" => 3,
        "fri" | "friday" => 4,
        "sat" | "saturday" => 5,
        "sun" | "sunday" => 6,
        _ => return None,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReminderEntry {
    pub id: String,
    pub label: String,
    pub hour: u8,
    pub minute: u8,
    pub repeat: ReminderRepeat,
    /// Next firing time as a Unix timestamp (local wall clock converted to UTC).
    pub due_unix: u64,
}

impl ReminderEntry {
    pub fn time_text(&self) -> String {
        format!("{:02}:{:02}", self.hour, self.minute)
    }

    pub fn title(&self) -> String {
        format!("{} at {}", self.label, self.time_text())
    }

    pub fn status_text(&self, now_unix: u64) -> String {
        format!(
            "{} - {}",
            self.repeat.label(),
            format_reminder_due(self.due_unix, now_unix)
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReminderSpec {
    pub label: String,
    pub hour: u8,
    pub minute: u8,
    pub repeat: ReminderRepeat,
    pub due_unix: u64,
    /// True when the query carried an explicit date (so a past due time is an error rather than
    /// rolling forward to the next occurrence).
    pub explicit_date: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReminderQuery {
    List,
    Add(ReminderSpec),
    Invalid(String),
}

fn local_timestamp(date: NaiveDate, hour: u8, minute: u8) -> Option<u64> {
    let time = NaiveTime::from_hms_opt(u32::from(hour), u32::from(minute), 0)?;
    let naive = NaiveDateTime::new(date, time);
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|dt| dt.timestamp().max(0) as u64)
}

fn next_occurrence(
    now_unix: u64,
    hour: u8,
    minute: u8,
    repeat: ReminderRepeat,
) -> Result<u64, String> {
    let now_local = Local
        .timestamp_opt(now_unix as i64, 0)
        .earliest()
        .ok_or_else(|| "Could not read the local clock".to_owned())?;
    let today = now_local.date_naive();
    let max_days = match repeat {
        ReminderRepeat::Once | ReminderRepeat::Daily => 8,
        ReminderRepeat::Weekdays => 16,
        ReminderRepeat::Weekly { .. } => 21,
    };
    for offset in 0..=max_days {
        let date = today + ChronoDuration::days(offset);
        match repeat {
            ReminderRepeat::Weekdays if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) => {
                continue;
            }
            ReminderRepeat::Weekly { weekday }
                if date.weekday().num_days_from_monday() as u8 != weekday % 7 =>
            {
                continue;
            }
            _ => {}
        }
        if let Some(timestamp) = local_timestamp(date, hour, minute)
            && timestamp > now_unix
        {
            return Ok(timestamp);
        }
    }
    Err("Could not schedule that reminder time".to_owned())
}

fn parse_reminder_time(token: &str) -> Option<(u8, u8)> {
    let lower = token.trim().to_ascii_lowercase();
    let (core, meridiem) = if let Some(core) = lower.strip_suffix("am") {
        (core, Some(false))
    } else if let Some(core) = lower.strip_suffix("pm") {
        (core, Some(true))
    } else {
        (lower.as_str(), None)
    };
    let (hour_s, minute_s) = match core.split_once(':') {
        Some((hour, minute)) => (hour, minute),
        None if meridiem.is_some() => (core, "0"),
        None => return None,
    };
    let mut hour: u32 = hour_s.parse().ok()?;
    let minute: u32 = minute_s.parse().ok()?;
    if minute > 59 {
        return None;
    }
    match meridiem {
        Some(pm) => {
            if hour == 0 || hour > 12 {
                return None;
            }
            if pm && hour < 12 {
                hour += 12;
            }
            if !pm && hour == 12 {
                hour = 0;
            }
        }
        None => {
            if hour > 23 {
                return None;
            }
        }
    }
    Some((hour as u8, minute as u8))
}

fn parse_reminder_date(raw: &str, today: NaiveDate) -> Option<NaiveDate> {
    let trimmed = raw.trim();
    match trimmed.to_ascii_lowercase().as_str() {
        "today" => return Some(today),
        "tomorrow" => return Some(today + ChronoDuration::days(1)),
        _ => {}
    }
    for format in [
        "%Y-%m-%d",
        "%Y/%m/%d",
        "%d %b %Y",
        "%d %B %Y",
        "%b %d %Y",
        "%B %d %Y",
        "%b %d, %Y",
        "%B %d, %Y",
    ] {
        if let Ok(date) = NaiveDate::parse_from_str(trimmed, format) {
            return Some(date);
        }
    }
    None
}

/// Parse a `remind` query at `now_unix`. Returns `None` for unrelated input.
/// `reminder` and `reminders` are accepted as aliases for `remind`.
pub fn parse_reminder_query(input: &str, now_unix: u64) -> Option<ReminderQuery> {
    let trimmed = input.trim();
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "remind" | "reminder" | "reminders") {
        return Some(ReminderQuery::List);
    }
    let rest = lower
        .strip_prefix("remind ")
        .or_else(|| lower.strip_prefix("reminder "))
        .or_else(|| lower.strip_prefix("reminders "))?;
    let original_rest = trimmed[trimmed.len() - rest.len()..].trim();
    Some(parse_reminder_request(original_rest, now_unix))
}

fn is_meridiem_token(token: &str) -> bool {
    token.eq_ignore_ascii_case("am") || token.eq_ignore_ascii_case("pm")
}

fn parse_reminder_request(rest: &str, now_unix: u64) -> ReminderQuery {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let mut found_time = None;
    for (index, token) in tokens.iter().enumerate() {
        let next = tokens.get(index + 1).copied();
        let attached_meridiem = {
            let lower = token.to_ascii_lowercase();
            lower.ends_with("am") || lower.ends_with("pm")
        };
        if let Some(hm) = parse_reminder_time(token) {
            if !attached_meridiem
                && let Some(next_token) = next
                && is_meridiem_token(next_token)
                && let Some(combined) = parse_reminder_time(&format!("{token}{next_token}"))
            {
                found_time = Some((index, combined, true));
                break;
            }
            found_time = Some((index, hm, false));
            break;
        }
        // Bare hour followed by a separate am/pm token, e.g. `remind 5 pm tea`.
        if token.chars().all(|ch| ch.is_ascii_digit())
            && let Some(next_token) = next
            && is_meridiem_token(next_token)
            && let Some(combined) = parse_reminder_time(&format!("{token}{next_token}"))
        {
            found_time = Some((index, combined, true));
            break;
        }
    }
    let Some((time_index, (hour, minute), consumed_meridiem)) = found_time else {
        return ReminderQuery::Invalid(
            "Use remind 17:00 standup, remind daily 09:00 standup, or remind weekdays 09:00 standup."
                .to_owned(),
        );
    };
    let prefix = &tokens[..time_index];
    let now_local = match Local.timestamp_opt(now_unix as i64, 0).earliest() {
        Some(dt) => dt,
        None => return ReminderQuery::Invalid("Could not read the local clock.".to_owned()),
    };
    let today = now_local.date_naive();
    let (repeat, explicit_date): (ReminderRepeat, Option<NaiveDate>) = match prefix {
        [] => (ReminderRepeat::Once, None),
        [one] if one.eq_ignore_ascii_case("daily") => (ReminderRepeat::Daily, None),
        [a, b] if a.eq_ignore_ascii_case("every") && b.eq_ignore_ascii_case("day") => {
            (ReminderRepeat::Daily, None)
        }
        [one] if one.eq_ignore_ascii_case("weekdays") => (ReminderRepeat::Weekdays, None),
        [a, b]
            if a.eq_ignore_ascii_case("every")
                && (b.eq_ignore_ascii_case("weekday") || b.eq_ignore_ascii_case("weekdays")) =>
        {
            (ReminderRepeat::Weekdays, None)
        }
        [a, b] if a.eq_ignore_ascii_case("weekly") => match parse_weekday_name(b) {
            Some(weekday) => (ReminderRepeat::Weekly { weekday }, None),
            None => {
                return ReminderQuery::Invalid(format!(
                    "Unknown weekday `{b}`. Use mon, tue, wed, thu, fri, sat, or sun."
                ));
            }
        },
        [a, b] if a.eq_ignore_ascii_case("every") => match parse_weekday_name(b) {
            Some(weekday) => (ReminderRepeat::Weekly { weekday }, None),
            None => {
                return ReminderQuery::Invalid(format!(
                    "Unknown reminder repeat `{b}`. Use daily, weekdays, weekly mon, today, tomorrow, or a date."
                ));
            }
        },
        _ => {
            let date_text = prefix.join(" ");
            match parse_reminder_date(&date_text, today) {
                Some(date) => (ReminderRepeat::Once, Some(date)),
                None => {
                    return ReminderQuery::Invalid(format!(
                        "Unknown reminder date or repeat `{date_text}`. Use daily, weekdays, weekly mon, today, tomorrow, or YYYY-MM-DD."
                    ));
                }
            }
        }
    };
    let due_unix = if let Some(date) = explicit_date {
        let Some(timestamp) = local_timestamp(date, hour, minute) else {
            return ReminderQuery::Invalid(
                "That local time does not exist on that date.".to_owned(),
            );
        };
        if timestamp <= now_unix {
            return ReminderQuery::Invalid("That reminder time is in the past.".to_owned());
        }
        timestamp
    } else {
        match next_occurrence(now_unix, hour, minute, repeat) {
            Ok(timestamp) => timestamp,
            Err(message) => return ReminderQuery::Invalid(message),
        }
    };
    let label_start = time_index + 1 + usize::from(consumed_meridiem);
    let label_raw = tokens[label_start.min(tokens.len())..].join(" ");
    let label = if label_raw.trim().is_empty() {
        "Reminder".to_owned()
    } else {
        label_raw.trim().chars().take(80).collect()
    };
    ReminderQuery::Add(ReminderSpec {
        label,
        hour,
        minute,
        repeat,
        due_unix,
        explicit_date: explicit_date.is_some(),
    })
}

/// Next local firing time strictly after `now_unix` for a reminder schedule.
pub fn next_reminder_due(
    now_unix: u64,
    hour: u8,
    minute: u8,
    repeat: ReminderRepeat,
) -> Result<u64, String> {
    next_occurrence(now_unix, hour, minute, repeat)
}

/// Zero-allocation display bucket matching [`format_reminder_due`] exactly so callers can
/// detect countdown label transitions without formatting strings.
pub fn reminder_due_bucket(due_unix: u64, now_unix: u64) -> (u8, u64, u64) {
    if due_unix <= now_unix {
        return (0, 0, 0);
    }
    let secs = due_unix - now_unix;
    if secs < 60 {
        (1, secs, 0)
    } else if secs < 3600 {
        (2, secs / 60, 0)
    } else if secs < 86_400 {
        (3, secs / 3600, (secs % 3600) / 60)
    } else {
        (4, secs / 86_400, (secs % 86_400) / 3600)
    }
}

/// Short relative description of a reminder's next firing time.
pub fn format_reminder_due(due_unix: u64, now_unix: u64) -> String {
    if due_unix <= now_unix {
        return "due now".to_owned();
    }
    let secs = due_unix - now_unix;
    if secs < 60 {
        format!("in {secs}s")
    } else if secs < 3600 {
        format!("in {}m", secs / 60)
    } else if secs < 86_400 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        if mins > 0 {
            format!("in {hours}h {mins}m")
        } else {
            format!("in {hours}h")
        }
    } else {
        let days = secs / 86_400;
        let hours = (secs % 86_400) / 3600;
        if hours > 0 {
            format!("in {days}d {hours}h")
        } else {
            format!("in {days}d")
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
    pub reminders: Vec<ReminderEntry>,
}

impl Default for TimerState {
    fn default() -> Self {
        Self {
            version: 1,
            saved_at: 0,
            next_id: 1,
            timers: Vec::new(),
            stopwatch: StopwatchState::default(),
            reminders: Vec::new(),
        }
    }
}

impl TimerState {
    pub fn load_file(path: &Path, now_unix: u64) -> Result<Self, String> {
        let raw = match crate::secure_store::read_json_to_string(path)? {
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
        state.reminders.truncate(MAX_REMINDERS);
        let mut reminder_ids = std::collections::HashSet::new();
        state.reminders.retain(|reminder| {
            !reminder.id.trim().is_empty() && reminder_ids.insert(reminder.id.clone())
        });
        for reminder in &mut state.reminders {
            reminder.label = reminder.label.trim().chars().take(80).collect();
            if reminder.label.is_empty() {
                reminder.label = "Reminder".to_owned();
            }
            if reminder.hour > 23 {
                reminder.hour = 0;
            }
            if reminder.minute > 59 {
                reminder.minute = 0;
            }
            if let ReminderRepeat::Weekly { weekday } = &mut reminder.repeat {
                *weekday %= 7;
            }
            if reminder.repeat != ReminderRepeat::Once
                && reminder.due_unix == 0
                && let Ok(due) =
                    next_occurrence(now_unix, reminder.hour, reminder.minute, reminder.repeat)
            {
                reminder.due_unix = due;
            }
        }
        // Running timers continue across restarts.
        if state.saved_at > 0 && now_unix > state.saved_at {
            let elapsed = now_unix - state.saved_at;
            let _ = state.advance(elapsed);
        }
        state.saved_at = now_unix;
        Ok(state)
    }

    pub(crate) fn save_owned_file(mut self, path: &Path, now_unix: u64) -> Result<(), String> {
        self.version = 1;
        self.saved_at = now_unix;
        self.timers.truncate(MAX_TIMERS);
        self.reminders.truncate(MAX_REMINDERS);
        let json = serde_json::to_vec(&self)
            .map_err(|err| format!("Could not encode timer data: {err}"))?;
        crate::secure_store::write_encrypted(path, &json)
    }

    pub fn save_file(&self, path: &Path, now_unix: u64) -> Result<(), String> {
        self.clone().save_owned_file(path, now_unix)
    }

    pub fn has_running(&self) -> bool {
        self.stopwatch.running || self.timers.iter().any(|timer| timer.running)
    }

    pub fn active_count(&self) -> usize {
        self.timers.len() + usize::from(self.stopwatch.is_active()) + self.reminders.len()
    }

    #[cfg(test)]
    pub fn has_reminders(&self) -> bool {
        !self.reminders.is_empty()
    }

    pub fn next_reminder_due_unix(&self) -> Option<u64> {
        self.reminders.iter().map(|r| r.due_unix).min()
    }

    fn next_reminder_id(&mut self) -> String {
        for _ in 0..=MAX_REMINDERS {
            let id = format!("reminder-{}", self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            if !self.reminders.iter().any(|reminder| reminder.id == id) {
                return id;
            }
            if self.next_id == u64::MAX {
                break;
            }
        }
        format!("reminder-{}", u64::MAX)
    }

    pub fn add_reminder(
        &mut self,
        spec: ReminderSpec,
        _now_unix: u64,
    ) -> Result<ReminderEntry, String> {
        if self.reminders.len() >= MAX_REMINDERS {
            return Err(format!(
                "Reminders are limited to {MAX_REMINDERS} active reminders"
            ));
        }
        let entry = ReminderEntry {
            id: self.next_reminder_id(),
            label: if spec.label.trim().is_empty() {
                "Reminder".to_owned()
            } else {
                spec.label.trim().chars().take(80).collect()
            },
            hour: spec.hour.min(23),
            minute: spec.minute.min(59),
            repeat: spec.repeat,
            due_unix: spec.due_unix,
        };
        self.reminders.insert(0, entry.clone());
        Ok(entry)
    }

    pub fn cancel_reminder(&mut self, id: &str) -> bool {
        if let Some(pos) = self.reminders.iter().position(|reminder| reminder.id == id) {
            self.reminders.remove(pos);
            true
        } else {
            false
        }
    }

    /// Fire due reminders at `now_unix`, removing one-shots and rescheduling repeats.
    pub fn advance_reminders(&mut self, now_unix: u64) -> Vec<TimerNotification> {
        let mut notifications = Vec::new();
        let mut remove = Vec::new();
        for reminder in &mut self.reminders {
            if reminder.due_unix > now_unix {
                continue;
            }
            notifications.push(TimerNotification {
                title: "Reminder".to_owned(),
                body: format!("{} ({})", reminder.label, reminder.time_text()),
            });
            match reminder.repeat {
                ReminderRepeat::Once => remove.push(reminder.id.clone()),
                repeat => match next_occurrence(now_unix, reminder.hour, reminder.minute, repeat) {
                    Ok(next) => reminder.due_unix = next,
                    Err(_) => remove.push(reminder.id.clone()),
                },
            }
        }
        self.reminders
            .retain(|reminder| !remove.contains(&reminder.id));
        notifications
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
    AddReminder { spec: ReminderSpec },
    CancelReminder { id: String },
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
            TimerAction::AddReminder { .. } => "Set",
            TimerAction::Pause { .. } => "Pause",
            TimerAction::Resume { .. } => "Resume",
            TimerAction::Reset { .. } => "Reset",
            TimerAction::Cancel { .. } | TimerAction::CancelReminder { .. } => "Cancel",
        }
    }

    pub fn timer_id(&self) -> Option<&str> {
        match self {
            TimerAction::Pause { id }
            | TimerAction::Resume { id }
            | TimerAction::Reset { id }
            | TimerAction::Cancel { id } => Some(id),
            TimerAction::AddReminder { .. } | TimerAction::CancelReminder { .. } => None,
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

struct TimerPersistJob {
    path: PathBuf,
    data: TimerState,
    now_unix: u64,
}

#[derive(Default)]
struct PersistSlot {
    pending: Option<TimerPersistJob>,
    seq_queued: u64,
    seq_written: u64,
    stopped: bool,
}

fn flush_pending_persist(shared: &Arc<(Mutex<PersistSlot>, Condvar)>) -> bool {
    let mut wrote = false;
    let (lock, condvar) = &**shared;
    loop {
        let next = {
            let mut slot = lock.lock().unwrap_or_else(|err| err.into_inner());
            let Some(job) = slot.pending.take() else {
                break;
            };
            (job, slot.seq_queued)
        };
        let (job, job_seq) = next;
        if let Err(err) = job.data.save_owned_file(&job.path, job.now_unix) {
            eprintln!("runecall: timers: {err}");
        }
        wrote = true;
        let mut slot = lock.lock().unwrap_or_else(|err| err.into_inner());
        slot.seq_written = slot.seq_written.max(job_seq);
        condvar.notify_all();
    }
    wrote
}

/// Background pulse for live countdown rows, completion notifications, and serialized async
/// persistence of `timers.json`. The worker parks indefinitely while hidden with no timers or
/// reminders, ticks every 1 s when visible or a timer/stopwatch is running, and sleeps until the
/// next reminder due time (capped at 60 s so wall-clock/DST adjustments stay accurate) when hidden
/// with only reminders.
/// `AppState` updates the schedule through [`TimerService::set_next_due`]. Tests drive
/// `AppState::on_background_tick` or `advance_timers` directly.
pub struct TimerService {
    signal: Sender<TimerSignal>,
    /// 0 = parked, 1 = 1 s interval, >= 2 = Unix timestamp deadline for next reminder.
    schedule: Arc<std::sync::atomic::AtomicU64>,
    persist: Arc<(Mutex<PersistSlot>, Condvar)>,
    worker: Option<std::thread::JoinHandle<()>>,
}

const TIMER_PARKED: u64 = 0;
const TIMER_TICK_1S: u64 = 1;
const MAX_REMINDER_SLEEP_SECS: u64 = 60;

impl TimerService {
    pub fn spawn(handle: rune::AppHandle<crate::app::AppState>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<TimerSignal>();
        let schedule = Arc::new(std::sync::atomic::AtomicU64::new(TIMER_PARKED));
        let worker_schedule = Arc::clone(&schedule);
        let persist = Arc::new((Mutex::new(PersistSlot::default()), Condvar::new()));
        let worker_persist = Arc::clone(&persist);
        let worker = std::thread::Builder::new()
            .name("runecall-timers".to_owned())
            .spawn(move || {
                let mut last_mode = TIMER_PARKED;
                let mut next_tick_at = Instant::now() + Duration::from_secs(1);
                loop {
                    flush_pending_persist(&worker_persist);
                    let mode = worker_schedule.load(Ordering::Acquire);
                    if mode != last_mode {
                        last_mode = mode;
                        if mode == TIMER_TICK_1S {
                            next_tick_at = Instant::now() + Duration::from_secs(1);
                        }
                    }
                    let signal = if mode == TIMER_PARKED {
                        match rx.recv() {
                            Ok(signal) => Some(signal),
                            Err(_) => break,
                        }
                    } else if mode == TIMER_TICK_1S {
                        let wait = next_tick_at.saturating_duration_since(Instant::now());
                        if wait.is_zero() {
                            None
                        } else {
                            match rx.recv_timeout(wait) {
                                Ok(signal) => Some(signal),
                                Err(RecvTimeoutError::Timeout) => None,
                                Err(RecvTimeoutError::Disconnected) => break,
                            }
                        }
                    } else {
                        let now = std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs())
                            .unwrap_or(0);
                        let secs = mode.saturating_sub(now).clamp(1, MAX_REMINDER_SLEEP_SECS);
                        match rx.recv_timeout(Duration::from_secs(secs)) {
                            Ok(signal) => Some(signal),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    };
                    match signal {
                        Some(TimerSignal::Stop) => break,
                        Some(TimerSignal::Wake) => {}
                        None => {
                            if mode == TIMER_TICK_1S {
                                next_tick_at = Instant::now() + Duration::from_secs(1);
                            }
                            handle.update(|state: &mut crate::app::AppState, tx: &mut rune::Tx| {
                                state.on_background_tick(tx);
                            });
                        }
                    }
                }
                flush_pending_persist(&worker_persist);
                let (lock, condvar) = &*worker_persist;
                let mut slot = lock.lock().unwrap_or_else(|err| err.into_inner());
                slot.stopped = true;
                condvar.notify_all();
            })
            .map_err(|err| format!("could not start timer worker: {err}"))?;
        Ok(Self {
            signal: tx,
            schedule,
            persist,
            worker: Some(worker),
        })
    }

    /// Update the worker schedule. Wakes the worker whenever the mode or deadline changes.
    pub fn set_next_due(&self, tick_every_sec: bool, next_reminder_due: Option<u64>) {
        let next = if tick_every_sec {
            TIMER_TICK_1S
        } else if let Some(due) = next_reminder_due {
            due.max(2)
        } else {
            TIMER_PARKED
        };
        let prev = self.schedule.swap(next, Ordering::AcqRel);
        if prev != next {
            let _ = self.signal.send(TimerSignal::Wake);
        }
    }

    /// Queue the latest timer snapshot for serialized background persistence. Returns `false`
    /// if the worker is stopped so the caller can fall back to a synchronous write.
    pub fn schedule_persist(&self, path: PathBuf, data: TimerState, now_unix: u64) -> bool {
        let (lock, condvar) = &*self.persist;
        let seq = {
            let mut slot = lock.lock().unwrap_or_else(|err| err.into_inner());
            if slot.stopped {
                return false;
            }
            slot.seq_queued = slot.seq_queued.wrapping_add(1);
            slot.pending = Some(TimerPersistJob {
                path,
                data,
                now_unix,
            });
            slot.seq_queued
        };
        if self.signal.send(TimerSignal::Wake).is_err() {
            let mut slot = lock.lock().unwrap_or_else(|err| err.into_inner());
            slot.stopped = true;
            if slot.seq_queued == seq {
                slot.pending = None;
            }
            condvar.notify_all();
            return false;
        }
        true
    }

    /// Block up to `timeout` waiting for queued timer writes to finish.
    pub fn flush_blocking(&self, timeout: Duration) {
        let (lock, condvar) = &*self.persist;
        let slot = lock.lock().unwrap_or_else(|err| err.into_inner());
        let target = slot.seq_queued;
        let _ = condvar.wait_timeout_while(slot, timeout, |s| !s.stopped && s.seq_written < target);
    }
}

impl Drop for TimerService {
    fn drop(&mut self) {
        let _ = self.signal.send(TimerSignal::Stop);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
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
            reminders: Vec::new(),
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
            reminders: Vec::new(),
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

    fn local_ts(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> u64 {
        Local
            .with_ymd_and_hms(year, month, day, hour, minute, 0)
            .unwrap()
            .timestamp() as u64
    }

    #[test]
    fn load_defaults_missing_reminders_field_from_older_timers_json() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let legacy = r#"{"version":1,"saved_at":100,"next_id":3,"timers":[],"stopwatch":{"running":false,"elapsed_secs":12}}"#;
        crate::secure_store::write_encrypted(&path, legacy.as_bytes()).unwrap();
        let loaded = TimerState::load_file(&path, 100).unwrap();
        assert!(loaded.reminders.is_empty());
        assert_eq!(loaded.stopwatch.elapsed_secs, 12);
    }

    #[test]
    fn parses_reminder_queries_with_schedules_and_dates() {
        let now = local_ts(2026, 1, 1, 12, 0); // Thursday
        assert_eq!(
            parse_reminder_query("remind", now),
            Some(ReminderQuery::List)
        );
        assert_eq!(
            parse_reminder_query("reminders", now),
            Some(ReminderQuery::List)
        );
        assert_eq!(
            parse_reminder_query("reminder", now),
            Some(ReminderQuery::List)
        );
        let add = |query: &str| match parse_reminder_query(query, now) {
            Some(ReminderQuery::Add(spec)) => spec,
            other => panic!("expected reminder add for {query}: {other:?}"),
        };
        let invalid = |query: &str| match parse_reminder_query(query, now) {
            Some(ReminderQuery::Invalid(message)) => message,
            other => panic!("expected invalid for {query}: {other:?}"),
        };

        let one = add("remind 17:00 standup");
        assert_eq!(one.label, "standup");
        let singular = add("reminder 17:00 standup");
        assert_eq!((singular.hour, singular.minute), (17, 0));
        assert_eq!(singular.label, "standup");
        let plural = add("reminders 17:00 standup");
        assert_eq!((plural.hour, plural.minute), (17, 0));
        assert_eq!(plural.label, "standup");
        assert_eq!((one.hour, one.minute), (17, 0));
        assert_eq!(one.repeat, ReminderRepeat::Once);
        assert_eq!(one.due_unix, local_ts(2026, 1, 1, 17, 0));

        let next_day = add("remind 09:00 standup");
        assert_eq!(next_day.repeat, ReminderRepeat::Once);
        assert_eq!(next_day.due_unix, local_ts(2026, 1, 2, 9, 0));

        let default_label = add("remind 17:00");
        assert_eq!(default_label.label, "Reminder");
        let twelve_hour = add("remind 5pm tea");
        assert_eq!((twelve_hour.hour, twelve_hour.minute), (17, 0));
        assert_eq!(twelve_hour.label, "tea");
        let spaced_hm = add("remind 5:30 pm tea");
        assert_eq!((spaced_hm.hour, spaced_hm.minute), (17, 30));
        assert_eq!(spaced_hm.label, "tea");
        assert_eq!(spaced_hm.due_unix, local_ts(2026, 1, 1, 17, 30));
        let spaced_hour = add("remind 5 pm tea");
        assert_eq!((spaced_hour.hour, spaced_hour.minute), (17, 0));
        assert_eq!(spaced_hour.label, "tea");
        let midnight = add("remind 12 am reset");
        assert_eq!((midnight.hour, midnight.minute), (0, 0));
        assert_eq!(midnight.label, "reset");
        assert_eq!(midnight.due_unix, local_ts(2026, 1, 2, 0, 0));
        let noon = add("remind 12 pm lunch");
        assert_eq!((noon.hour, noon.minute), (12, 0));
        assert_eq!(noon.label, "lunch");

        for query in [
            "remind daily 09:00 standup",
            "remind every day 09:00 standup",
        ] {
            let daily = add(query);
            assert_eq!(daily.repeat, ReminderRepeat::Daily);
            assert_eq!(daily.due_unix, local_ts(2026, 1, 2, 9, 0));
        }
        let weekdays = add("remind weekdays 09:00 standup");
        assert_eq!(weekdays.repeat, ReminderRepeat::Weekdays);
        assert_eq!(weekdays.due_unix, local_ts(2026, 1, 2, 9, 0));
        let weekly = add("remind weekly mon 09:00 standup");
        assert_eq!(weekly.repeat, ReminderRepeat::Weekly { weekday: 0 });
        assert_eq!(weekly.due_unix, local_ts(2026, 1, 5, 9, 0));
        let weekly_alias = add("remind every fri 08:30 review");
        assert_eq!(weekly_alias.repeat, ReminderRepeat::Weekly { weekday: 4 });
        assert_eq!(weekly_alias.due_unix, local_ts(2026, 1, 2, 8, 30));

        let tomorrow = add("remind tomorrow 08:00 gym");
        assert_eq!(tomorrow.repeat, ReminderRepeat::Once);
        assert_eq!(tomorrow.due_unix, local_ts(2026, 1, 2, 8, 0));
        let dated = add("remind 2026-01-03 08:00 gym");
        assert_eq!(dated.due_unix, local_ts(2026, 1, 3, 8, 0));

        assert!(invalid("remind 2025-01-01 08:00 past").contains("past"));
        assert!(invalid("remind daily").contains("remind 17:00"));
        assert!(invalid("remind weekly funday 09:00").contains("weekday"));
        assert!(invalid("remind someday 09:00").contains("date or repeat"));
        assert_eq!(
            parse_reminder_query("reminder", now),
            Some(ReminderQuery::List)
        );
        assert_eq!(parse_reminder_query("timer 15m", now), None);
    }

    #[test]
    fn reminder_state_fires_once_reschedules_repeat_and_persists() {
        let now = local_ts(2026, 1, 1, 12, 0);
        let mut state = TimerState::default();
        let once = state
            .add_reminder(
                ReminderSpec {
                    label: "standup".into(),
                    hour: 17,
                    minute: 0,
                    repeat: ReminderRepeat::Once,
                    due_unix: now + 60,
                    explicit_date: false,
                },
                now,
            )
            .unwrap();
        assert_eq!(once.id, "reminder-1");
        assert!(state.has_reminders());
        assert!(state.advance_reminders(now + 59).is_empty());
        let fired = state.advance_reminders(now + 60);
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].title, "Reminder");
        assert!(fired[0].body.contains("standup"));
        assert!(state.reminders.is_empty());

        state
            .add_reminder(
                ReminderSpec {
                    label: "meds".into(),
                    hour: 9,
                    minute: 0,
                    repeat: ReminderRepeat::Daily,
                    due_unix: now + 60,
                    explicit_date: false,
                },
                now,
            )
            .unwrap();
        let fired = state.advance_reminders(now + 60);
        assert_eq!(fired.len(), 1);
        assert_eq!(state.reminders.len(), 1);
        let next = state.reminders[0].due_unix;
        assert!(next > now + 60);
        // Catch-up after sleeping for days fires once and schedules the next future occurrence.
        let fired = state.advance_reminders(next + 5 * 86_400);
        assert_eq!(fired.len(), 1);
        assert_eq!(state.reminders.len(), 1);
        assert!(state.reminders[0].due_unix > next + 5 * 86_400);
        let id = state.reminders[0].id.clone();
        assert!(state.cancel_reminder(&id));
        assert!(!state.cancel_reminder(&id));

        let mut capped = TimerState::default();
        for index in 0..MAX_REMINDERS {
            capped
                .add_reminder(
                    ReminderSpec {
                        label: format!("r{index}"),
                        hour: 9,
                        minute: 0,
                        repeat: ReminderRepeat::Daily,
                        due_unix: now + 60,
                        explicit_date: false,
                    },
                    now,
                )
                .unwrap();
        }
        let err = capped
            .add_reminder(
                ReminderSpec {
                    label: "overflow".into(),
                    hour: 9,
                    minute: 0,
                    repeat: ReminderRepeat::Daily,
                    due_unix: now + 60,
                    explicit_date: false,
                },
                now,
            )
            .unwrap_err();
        assert!(err.contains("limited to 16"));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let mut saved = TimerState::default();
        saved
            .add_reminder(
                ReminderSpec {
                    label: "persist".into(),
                    hour: 9,
                    minute: 30,
                    repeat: ReminderRepeat::Weekdays,
                    due_unix: now + 3600,
                    explicit_date: false,
                },
                now,
            )
            .unwrap();
        saved.save_file(&path, now).unwrap();
        let loaded = TimerState::load_file(&path, now).unwrap();
        assert_eq!(loaded.reminders.len(), 1);
        assert_eq!(loaded.reminders[0].label, "persist");
        assert_eq!(loaded.reminders[0].repeat, ReminderRepeat::Weekdays);
        assert_eq!(loaded.reminders[0].due_unix, now + 3600);
        assert_eq!(loaded.reminders[0].time_text(), "09:30");
    }

    #[test]
    fn reminder_due_bucket_matches_formatted_transitions() {
        let due = 10_000u64;
        assert_ne!(
            reminder_due_bucket(due, due - 120),
            reminder_due_bucket(due, due - 119)
        );
        assert_eq!(format_reminder_due(due, due - 120), "in 2m");
        assert_eq!(format_reminder_due(due, due - 119), "in 1m");
        assert_eq!(
            reminder_due_bucket(due, due - 119),
            reminder_due_bucket(due, due - 118)
        );
        assert_ne!(
            reminder_due_bucket(due, due - 3600),
            reminder_due_bucket(due, due - 3599)
        );
        assert_eq!(format_reminder_due(due, due - 3600), "in 1h");
        assert_eq!(format_reminder_due(due, due - 3599), "in 59m");
        assert_ne!(
            reminder_due_bucket(due, due - 60),
            reminder_due_bucket(due, due - 59)
        );
        assert_ne!(
            reminder_due_bucket(due, due - 1),
            reminder_due_bucket(due, due)
        );
    }

    #[test]
    fn pending_timer_persist_coalesces_to_latest_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timers.json");
        let shared = Arc::new((Mutex::new(PersistSlot::default()), Condvar::new()));

        let mut first = TimerState::default();
        first.start_countdown("first".to_owned(), 60, 100);
        let mut second = TimerState::default();
        second.start_countdown("second".to_owned(), 120, 105);

        {
            let (lock, _) = &*shared;
            let mut slot = lock.lock().unwrap();
            slot.seq_queued = 1;
            slot.pending = Some(TimerPersistJob {
                path: path.clone(),
                data: first,
                now_unix: 100,
            });
            slot.seq_queued = 2;
            slot.pending = Some(TimerPersistJob {
                path: path.clone(),
                data: second,
                now_unix: 105,
            });
        }

        assert!(flush_pending_persist(&shared));
        assert!(!flush_pending_persist(&shared));
        let (lock, _) = &*shared;
        let slot = lock.lock().unwrap();
        assert_eq!(slot.seq_written, 2);
        assert!(slot.pending.is_none());
        drop(slot);

        let loaded = TimerState::load_file(&path, 105).unwrap();
        assert_eq!(loaded.timers.len(), 1);
        assert_eq!(loaded.timers[0].label, "second");
        assert_eq!(loaded.timers[0].remaining_secs, 120);
    }
}
