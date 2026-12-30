use super::AppState;
use super::now_unix;
use rune::Tx;

impl AppState {
    pub fn refresh_clock(&mut self) {
        if !self.freeze_clock {
            let now = now_unix();
            if now != self.now {
                self.now = now;
                self.invalidate_snapshot();
            }
        }
    }

    /// Advance running timers to the current wall clock, unless the clock is frozen for tests.
    pub(super) fn tick_timers(&mut self, tx: &mut Tx) {
        if self.freeze_clock {
            return;
        }
        let now = now_unix();
        if now != self.now {
            self.now = now;
            self.invalidate_snapshot();
        }
        let elapsed = now.saturating_sub(self.timers.last_tick);
        self.timers.last_tick = now;
        self.advance_timers(elapsed, tx);
    }

    /// Called once per second by the real host (or manually in tests). Advances running
    /// timers/stopwatch and emits completion notifications.
    pub fn on_background_tick(&mut self, tx: &mut Tx) {
        self.tick_timers(tx);
        self.sync_timer_worker();
    }
}
