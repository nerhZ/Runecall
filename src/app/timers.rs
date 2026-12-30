use super::AppState;
use crate::model::Notice;
use crate::model::Scope;
use rune::Tx;

impl AppState {
    pub fn persist_timers(&mut self) {
        if !self.timers.writable {
            return;
        }
        let Some(path) = self.paths.timers.clone() else {
            return;
        };
        if let Err(err) = self.timers.data.save_file(&path, self.now) {
            eprintln!("runecall: timers: {err}");
        }
    }

    pub fn advance_timers(&mut self, seconds: u64, tx: &mut Tx) {
        let active_before = self.timers.data.has_running() || self.timers.data.active_count() > 0;
        let mut notifications = if seconds == 0 {
            Vec::new()
        } else {
            self.timers.data.advance(seconds)
        };
        let reminder_notifications = self.timers.data.advance_reminders(self.now);
        notifications.extend(reminder_notifications);
        if active_before || !notifications.is_empty() {
            self.invalidate_snapshot();
        }
        if !notifications.is_empty() {
            self.persist_timers();
            self.timers.save_ticks = 0;
            for note in &notifications {
                self.host.notify(&note.title, &note.body);
            }
            if self.visible {
                self.overlays.notice = notifications
                    .first()
                    .map(|n| Notice::success(format!("{}: {}", n.title, n.body)));
            }
        } else if self.timers.data.has_running() {
            self.timers.save_ticks = self.timers.save_ticks.saturating_add(1);
            if self.timers.save_ticks >= 5 {
                self.timers.save_ticks = 0;
                self.persist_timers();
            }
        }
        let reminder_preview_active = matches!(self.search.scope, Scope::All | Scope::System)
            && crate::timers::parse_reminder_query(&self.search.query.text, self.now).is_some();
        if self.visible
            && (active_before || reminder_preview_active)
            && self.overlays.subview.is_none()
        {
            let shows_timers = matches!(self.search.scope, Scope::All | Scope::System)
                && (self.search.query.text.trim().is_empty()
                    || crate::timers::parse_query(&self.search.query.text).is_some()
                    || crate::timers::parse_reminder_query(&self.search.query.text, self.now)
                        .is_some());
            if shows_timers {
                self.invalidate_snapshot();
                self.recompute(false);
                let _ = tx;
            }
        }
        self.sync_timer_worker();
    }

    pub fn run_timer_action(&mut self, action: crate::timers::TimerAction, tx: &mut Tx) {
        use crate::timers::TimerAction;
        self.tick_timers(tx);
        let now = self.now;
        let mut started: Option<String> = None;
        let mut started_title = "Timer started";
        let mut changed = true;
        match action {
            TimerAction::AddReminder { mut spec } => {
                let due_result = if spec.due_unix <= now {
                    if spec.explicit_date {
                        Err("That reminder time is in the past.".to_owned())
                    } else {
                        crate::timers::next_reminder_due(now, spec.hour, spec.minute, spec.repeat)
                            .map(|due| spec.due_unix = due)
                    }
                } else {
                    Ok(())
                };
                match due_result.and_then(|_| self.timers.data.add_reminder(spec, now)) {
                    Ok(entry) => {
                        started_title = "Reminder set";
                        started = Some(format!(
                            "{} - {}",
                            entry.title(),
                            crate::timers::format_reminder_due(entry.due_unix, now)
                        ));
                    }
                    Err(err) => {
                        self.overlays.notice = Some(Notice::error(err));
                        changed = false;
                    }
                }
            }
            TimerAction::CancelReminder { id } => {
                changed = self.timers.data.cancel_reminder(&id);
            }
            TimerAction::Start {
                duration_secs,
                label,
            } => {
                if let Some(entry) =
                    self.timers
                        .data
                        .start_countdown(label.clone(), duration_secs, now)
                {
                    started = Some(if entry.label == "Timer" {
                        entry.display_title()
                    } else {
                        format!("{} - {}", entry.label, entry.display_title())
                    });
                } else {
                    self.overlays.notice = Some(Notice::error(format!(
                        "Timers are limited to {} active timers",
                        crate::timers::MAX_TIMERS
                    )));
                    changed = false;
                }
            }
            TimerAction::StartPomodoro {
                focus_secs,
                break_secs,
            } => {
                if let Some(entry) = self.timers.data.start_pomodoro(focus_secs, break_secs, now) {
                    started = Some(format!("Pomodoro - {} focus", entry.display_title()));
                } else {
                    self.overlays.notice = Some(Notice::error(format!(
                        "Timers are limited to {} active timers",
                        crate::timers::MAX_TIMERS
                    )));
                    changed = false;
                }
            }
            TimerAction::StartStopwatch => {
                self.timers.data.start_stopwatch();
                started = Some("Stopwatch started".to_owned());
            }
            TimerAction::Pause { id } => {
                changed = self.timers.data.pause(&id);
            }
            TimerAction::Resume { id } => {
                changed = self.timers.data.resume(&id);
            }
            TimerAction::Reset { id } => {
                changed = self.timers.data.reset(&id);
            }
            TimerAction::Cancel { id } => {
                changed = self.timers.data.cancel(&id);
            }
        }
        if !changed {
            return;
        }
        self.sync_timer_worker();
        self.persist_timers();
        if let Some(message) = started {
            self.hide(tx);
            self.host.show_hud(started_title, &message);
            return;
        }
        self.invalidate_snapshot();
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Keep the timer worker parked while the overlay is hidden and no timer is running.
    /// While visible it ticks once per second so the clock, relative ages, and timestamped
    /// actions stay current.
    pub(super) fn sync_timer_worker(&self) {
        if let Some(service) = &self.timers.service {
            service.set_active(
                self.visible || self.timers.data.has_running() || self.timers.data.has_reminders(),
            );
        }
    }
}
