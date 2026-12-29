use super::*;

impl AppState {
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

    pub fn refresh_clock(&mut self) {
        if !self.freeze_clock {
            let now = now_unix();
            if now != self.now {
                self.now = now;
                self.invalidate_snapshot();
            }
        }
    }
}
