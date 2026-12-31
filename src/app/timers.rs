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
        if let Some(service) = &self.timers.service
            && service.schedule_persist(path.clone(), self.timers.data.clone(), self.now)
        {
            return;
        }
        if let Err(err) = self.timers.data.save_file(&path, self.now) {
            eprintln!("runecall: timers: {err}");
        }
    }

    pub(super) fn flush_timer_persist(&self) {
        if let Some(service) = &self.timers.service {
            service.flush_blocking(std::time::Duration::from_millis(750));
        }
    }

    #[cfg(test)]
    pub fn advance_timers(&mut self, seconds: u64, tx: &mut Tx) {
        let prev_now = self.now.saturating_sub(seconds);
        self.advance_timers_inner(seconds, prev_now, tx);
    }

    pub(super) fn advance_timers_inner(&mut self, seconds: u64, prev_now: u64, tx: &mut Tx) {
        let running_before = self.timers.data.has_running();
        let reminder_changed = prev_now != self.now
            && self.timers.data.reminders.iter().any(|r| {
                crate::timers::reminder_due_bucket(r.due_unix, prev_now)
                    != crate::timers::reminder_due_bucket(r.due_unix, self.now)
            });
        let minute_rolled = prev_now / 60 != self.now / 60;
        let mut notifications = if seconds == 0 {
            Vec::new()
        } else {
            self.timers.data.advance(seconds)
        };
        let reminder_notifications = self.timers.data.advance_reminders(self.now);
        notifications.extend(reminder_notifications);
        if running_before || reminder_changed || !notifications.is_empty() {
            self.invalidate_snapshot_clock();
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
        if self.visible && self.overlays.subview.is_none() {
            let mut needs_recompute = false;
            if running_before
                || reminder_changed
                || !notifications.is_empty()
                || reminder_preview_active
                || minute_rolled
            {
                let shows_timers = matches!(self.search.scope, Scope::All | Scope::System)
                    && (self.search.query.text.trim().is_empty()
                        || crate::timers::parse_query(&self.search.query.text).is_some()
                        || crate::timers::parse_reminder_query(&self.search.query.text, self.now)
                            .is_some());
                if shows_timers {
                    needs_recompute = true;
                }
            }
            if !needs_recompute
                && prev_now != self.now
                && matches!(self.search.scope, Scope::All | Scope::Clipboard)
                && self.clipboard.store.read().entries.iter().any(|clip| {
                    crate::model::clip_age_display_bucket(prev_now.saturating_sub(clip.copied_at))
                        != crate::model::clip_age_display_bucket(
                            self.now.saturating_sub(clip.copied_at),
                        )
                })
            {
                needs_recompute = true;
            }
            if needs_recompute {
                self.invalidate_snapshot_clock();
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

    /// Keep the timer worker parked while the overlay is hidden with no timers or reminders,
    /// ticking every second while visible or a timer/stopwatch runs, and waking on the next
    /// reminder due time (capped at 60 s) when hidden with only reminders.
    pub(super) fn sync_timer_worker(&self) {
        if let Some(service) = &self.timers.service {
            service.set_next_due(
                self.visible || self.timers.data.has_running(),
                self.timers.data.next_reminder_due_unix(),
            );
        }
    }
}
