use super::*;

pub(super) fn timer_entry_row(entry: &crate::timers::TimerEntry) -> ResultRow {
    let action = if entry.running {
        TimerAction::Pause {
            id: entry.id.clone(),
        }
    } else {
        TimerAction::Resume {
            id: entry.id.clone(),
        }
    };
    ResultRow::new(
        format!("timer:{}", entry.id),
        RowKind::Timer,
        entry.display_title(),
        entry.status_text(),
        Action::Timer(action),
    )
    .in_section(Section::Timers)
}

pub(super) fn stopwatch_row(state: &crate::timers::StopwatchState) -> ResultRow {
    let action = if state.running {
        TimerAction::Pause {
            id: "stopwatch".to_owned(),
        }
    } else {
        TimerAction::Resume {
            id: "stopwatch".to_owned(),
        }
    };
    ResultRow::new(
        "timer:stopwatch",
        RowKind::Timer,
        state.display_title(),
        state.status_text(),
        Action::Timer(action),
    )
    .in_section(Section::Timers)
}

pub(super) fn active_timer_rows(input: &SearchInput<'_>) -> Vec<ResultRow> {
    let mut rows: Vec<ResultRow> = input
        .timers
        .timers
        .iter()
        .take(input.max_rows)
        .map(timer_entry_row)
        .collect();
    if input.timers.stopwatch.is_active() && rows.len() < input.max_rows {
        rows.push(stopwatch_row(&input.timers.stopwatch));
    }
    rows
}

pub(super) fn reminder_row(entry: &crate::timers::ReminderEntry, now: u64) -> ResultRow {
    ResultRow::new(
        format!("reminder:{}", entry.id),
        RowKind::Timer,
        entry.title(),
        entry.status_text(now),
        Action::Timer(TimerAction::CancelReminder {
            id: entry.id.clone(),
        }),
    )
    .in_section(Section::Timers)
}

pub(super) fn active_reminder_rows(input: &SearchInput<'_>) -> Vec<ResultRow> {
    input
        .timers
        .reminders
        .iter()
        .take(input.max_rows)
        .map(|entry| reminder_row(entry, input.now))
        .collect()
}

pub(super) fn reminder_query_output(
    input: &SearchInput<'_>,
    raw_query: &str,
) -> Option<SearchOutput> {
    let query = crate::timers::parse_reminder_query(raw_query, input.now)?;
    let mut rows = Vec::new();
    match query {
        crate::timers::ReminderQuery::Add(spec) => {
            let when = crate::timers::format_reminder_due(spec.due_unix, input.now);
            rows.push(
                ResultRow::new(
                    format!("reminder:new:{}:{}:{}", spec.hour, spec.minute, spec.label),
                    RowKind::Timer,
                    format!("Set reminder - {}", spec.label),
                    format!(
                        "{:02}:{:02} - {} - {when}",
                        spec.hour,
                        spec.minute,
                        spec.repeat.label()
                    ),
                    Action::Timer(TimerAction::AddReminder { spec }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_reminder_rows(input));
        }
        crate::timers::ReminderQuery::List => {
            rows = active_reminder_rows(input);
            if rows.is_empty() {
                rows.push(
                    ResultRow::new(
                        "reminder:help",
                        RowKind::Timer,
                        "Set a reminder",
                        "Type remind 17:00 standup, remind daily 09:00 standup, or remind weekdays 09:00 standup",
                        Action::CompleteQuery {
                            query: "remind ".to_owned(),
                        },
                    )
                    .in_section(Section::Top),
                );
            }
        }
        crate::timers::ReminderQuery::Invalid(message) => {
            rows.push(
                ResultRow::new(
                    "reminder:invalid",
                    RowKind::Timer,
                    "Reminder",
                    message,
                    Action::CompleteQuery {
                        query: "remind ".to_owned(),
                    },
                )
                .in_section(Section::Top),
            );
        }
    }
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows,
        calc_error: None,
    })
}

pub(super) fn timer_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::timers::parse_query(raw_query)?;
    let mut rows = Vec::new();
    match query {
        TimerQuery::Timer {
            duration_secs,
            label,
        } => {
            let subtitle = if label.is_empty() {
                "Countdown".to_owned()
            } else {
                format!("Countdown - {label}")
            };
            rows.push(
                ResultRow::new(
                    format!("timer:new:{duration_secs}:{label}"),
                    RowKind::Timer,
                    format!(
                        "Start timer - {}",
                        crate::timers::format_countdown(duration_secs)
                    ),
                    subtitle,
                    Action::Timer(TimerAction::Start {
                        duration_secs,
                        label,
                    }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_timer_rows(input));
        }
        TimerQuery::Pomodoro {
            focus_secs,
            break_secs,
        } => {
            rows.push(
                ResultRow::new(
                    format!("timer:new:pomodoro:{focus_secs}:{break_secs}"),
                    RowKind::Timer,
                    format!(
                        "Start Pomodoro - {} / {}",
                        crate::timers::format_countdown(focus_secs),
                        crate::timers::format_countdown(break_secs)
                    ),
                    format!("Focus {}m, break {}m", focus_secs / 60, break_secs / 60),
                    Action::Timer(TimerAction::StartPomodoro {
                        focus_secs,
                        break_secs,
                    }),
                )
                .in_section(Section::Top),
            );
            rows.extend(active_timer_rows(input));
        }
        TimerQuery::Stopwatch => {
            if input.timers.stopwatch.is_active() {
                rows.push(stopwatch_row(&input.timers.stopwatch).in_section(Section::Top));
            } else {
                rows.push(
                    ResultRow::new(
                        "timer:new:stopwatch",
                        RowKind::Timer,
                        "Start stopwatch",
                        "Stopwatch - count elapsed time",
                        Action::Timer(TimerAction::StartStopwatch),
                    )
                    .in_section(Section::Top),
                );
            }
        }
        TimerQuery::List => {
            rows = active_timer_rows(input);
            if rows.is_empty() {
                rows.push(
                    ResultRow::new(
                        "timer:help",
                        RowKind::Timer,
                        "Set a timer",
                        "Type timer 15m tea, stopwatch, or pomodoro",
                        Action::CompleteQuery {
                            query: "timer ".to_owned(),
                        },
                    )
                    .in_section(Section::Top),
                );
            }
        }
        TimerQuery::Invalid(message) => {
            rows.push(
                ResultRow::new(
                    "timer:invalid",
                    RowKind::Timer,
                    "Timer",
                    message,
                    Action::CompleteQuery {
                        query: "timer ".to_owned(),
                    },
                )
                .in_section(Section::Top),
            );
        }
    }
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows,
        calc_error: None,
    })
}
