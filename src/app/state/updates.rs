//! updates substate for AppState.

/// App update check and installer state.
pub struct UpdatesState {
    pub checking: bool,
    pub status: Option<String>,
    pub manual: bool,
    pub installing: bool,
}
