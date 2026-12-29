//! timers substate for AppState.

/// Timer data and its background worker handle.
pub struct TimersState {
    pub data: crate::timers::TimerState,
    pub writable: bool,
    pub last_tick: u64,
    pub save_ticks: u8,
    pub(in crate::app) service: Option<crate::timers::TimerService>,
}
