//! system substate for AppState.

/// System control snapshots and their in-flight query flags.
pub struct SystemControlsState {
    pub brightness: crate::brightness::BrightnessState,
    pub(in crate::app) brightness_active: bool,
    pub status: crate::system_status::SystemStatusInfo,
    pub(in crate::app) status_active: bool,
    pub audio: crate::audio::AudioState,
    pub(in crate::app) audio_active: bool,
    pub media: crate::media::MediaState,
    pub(in crate::app) media_active: bool,
}
