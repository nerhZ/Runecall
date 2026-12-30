use super::AppState;
use crate::model::Modal;
use crate::model::Notice;
use crate::model::Scope;
use crate::model::SystemAction;
use rune::Tx;

impl AppState {
    pub(super) fn refresh_system_status_for_query(&mut self) {
        let active = matches!(self.search.scope, Scope::All | Scope::System)
            && crate::system_status::parse_query(&self.search.query.text).is_some();
        if active && !self.system.status_active {
            self.system.status = self.host.read_system_status();
            self.invalidate_snapshot();
        }
        self.system.status_active = active;
    }

    /// Re-read the system status snapshot (used by tests and the Refresh action).
    #[cfg(test)]
    pub fn refresh_system_status(&mut self) {
        self.system.status = self.host.read_system_status();
        self.invalidate_snapshot();
    }

    pub(super) fn refresh_brightness_for_query(&mut self) {
        let active = matches!(self.search.scope, Scope::All | Scope::System)
            && crate::brightness::parse_query(&self.search.query.text).is_some();
        if active && !self.system.brightness_active {
            self.read_brightness();
            self.invalidate_snapshot();
        }
        self.system.brightness_active = active;
    }

    pub(super) fn read_brightness(&mut self) {
        self.system.brightness = match self.host.read_brightness() {
            Ok(info) => crate::brightness::BrightnessState::Supported(info),
            Err(err) => crate::brightness::BrightnessState::Unsupported(err),
        };
    }

    pub fn run_brightness_action(
        &mut self,
        action: crate::brightness::BrightnessAction,
        tx: &mut Tx,
    ) {
        use crate::brightness::BrightnessAction;
        let target = match action {
            BrightnessAction::OpenDisplaySettings => {
                self.execute_system_action(SystemAction::DisplaySettings, tx);
                return;
            }
            BrightnessAction::Refresh => {
                self.read_brightness();
                self.overlays.notice = match &self.system.brightness {
                    crate::brightness::BrightnessState::Unsupported(err) => {
                        Some(Notice::error(err.clone()))
                    }
                    _ => None,
                };
                self.invalidate_snapshot();
                self.recompute(false);
                if !self.promote_notice_to_dependency_modal("Brightness", tx) {
                    tx.focus("query", false);
                }
                return;
            }
            BrightnessAction::Set { percent } => percent.min(100),
            BrightnessAction::Adjust { delta } => {
                // Re-read the live OS brightness before applying a relative delta.
                self.read_brightness();
                let current = match &self.system.brightness {
                    crate::brightness::BrightnessState::Supported(info) => Some(info.percent),
                    _ => None,
                };
                let Some(current) = current else {
                    if let crate::brightness::BrightnessState::Unsupported(err) =
                        &self.system.brightness
                    {
                        self.overlays.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.overlays.notice =
                            Some(Notice::error("Current brightness is unavailable"));
                    }
                    self.invalidate_snapshot();
                    self.recompute(false);
                    if !self.promote_notice_to_dependency_modal("Brightness", tx) {
                        tx.focus("query", false);
                    }
                    return;
                };
                crate::brightness::apply_delta(current, delta)
            }
        };
        match self.host.set_brightness(target) {
            Ok(info) => {
                self.system.brightness = crate::brightness::BrightnessState::Supported(info);
                self.overlays.notice = Some(Notice::success(format!(
                    "Brightness set to {}%",
                    info.percent
                )));
            }
            Err(err) => {
                self.system.brightness =
                    crate::brightness::BrightnessState::Unsupported(err.clone());
                self.overlays.notice = Some(Notice::error(err));
            }
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if !self.promote_notice_to_dependency_modal("Brightness", tx) {
            tx.focus("query", false);
        }
    }

    // ---- Audio devices & volume ------------------------------------------------------------

    pub(super) fn refresh_audio_for_query(&mut self) {
        let active = matches!(self.search.scope, Scope::All | Scope::System)
            && crate::audio::parse_query(&self.search.query.text).is_some();
        if active && !self.system.audio_active {
            self.read_audio();
            self.invalidate_snapshot();
        }
        self.system.audio_active = active;
    }

    pub(super) fn read_audio(&mut self) {
        self.system.audio = match self.host.read_audio() {
            Ok(info) => crate::audio::AudioState::Ready(info),
            Err(err) => crate::audio::AudioState::Unavailable(err),
        };
    }

    pub(super) fn audio_current(&mut self) -> Option<crate::audio::AudioInfo> {
        // Relative volume/mute actions must use live OS state, not a stale cached snapshot.
        self.read_audio();
        match &self.system.audio {
            crate::audio::AudioState::Ready(info) => Some(info.clone()),
            _ => None,
        }
    }

    pub(super) fn apply_audio_volume(&mut self, percent: u8) -> bool {
        match self.host.set_audio_volume(percent.min(100)) {
            Ok(info) => {
                let message = format!("Volume set to {}%", info.volume);
                self.system.audio = crate::audio::AudioState::Ready(info);
                self.overlays.notice = Some(Notice::success(message));
                true
            }
            Err(err) => {
                self.overlays.notice = Some(Notice::error(err));
                false
            }
        }
    }

    pub(super) fn apply_audio_mute(&mut self, muted: bool) -> bool {
        match self.host.set_audio_mute(muted) {
            Ok(info) => {
                let message = if info.muted {
                    "Volume muted"
                } else {
                    "Volume unmuted"
                };
                self.system.audio = crate::audio::AudioState::Ready(info);
                self.overlays.notice = Some(Notice::success(message));
                true
            }
            Err(err) => {
                self.overlays.notice = Some(Notice::error(err));
                false
            }
        }
    }

    pub fn run_audio_action(&mut self, action: crate::audio::AudioAction, tx: &mut Tx) {
        use crate::audio::AudioAction;
        use crate::audio::AudioState;
        match action {
            AudioAction::OpenSoundSettings => {
                self.execute_system_action(SystemAction::SoundSettings, tx);
                return;
            }
            AudioAction::Refresh => {
                self.read_audio();
                self.overlays.notice = match &self.system.audio {
                    AudioState::Unavailable(err) => Some(Notice::error(err.clone())),
                    _ => None,
                };
                self.invalidate_snapshot();
                self.recompute(false);
                if !self.promote_notice_to_dependency_modal("Audio", tx) {
                    tx.focus("query", false);
                }
                return;
            }
            _ => {}
        }
        let succeeded = match action {
            AudioAction::SwitchDevice { flow, id, name } => {
                match self.host.set_default_audio_device(flow, &id) {
                    Ok(info) => {
                        self.system.audio = AudioState::Ready(info);
                        self.overlays.notice =
                            Some(Notice::success(format!("{} set to {name}", flow.title())));
                        true
                    }
                    Err(err) => {
                        self.overlays.notice = Some(Notice::error(err));
                        false
                    }
                }
            }
            AudioAction::SetVolume { percent } => self.apply_audio_volume(percent),
            AudioAction::AdjustVolume { delta } => match self.audio_current() {
                Some(current) => {
                    let target = crate::audio::apply_delta(current.volume, delta);
                    self.apply_audio_volume(target)
                }
                None => {
                    if let AudioState::Unavailable(err) = &self.system.audio {
                        self.overlays.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.overlays.notice = Some(Notice::error("Current volume is unavailable"));
                    }
                    false
                }
            },
            AudioAction::SetMute { muted } => self.apply_audio_mute(muted),
            AudioAction::ToggleMute => match self.audio_current() {
                Some(current) => self.apply_audio_mute(!current.muted),
                None => {
                    if let AudioState::Unavailable(err) = &self.system.audio {
                        self.overlays.notice = Some(Notice::error(err.clone()));
                    } else {
                        self.overlays.notice = Some(Notice::error("Current volume is unavailable"));
                    }
                    false
                }
            },
            AudioAction::OpenSoundSettings | AudioAction::Refresh => unreachable!("handled above"),
        };
        if !succeeded {
            // Refresh endpoints after a failed action so removed or stale devices disappear.
            self.read_audio();
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if succeeded || !self.promote_notice_to_dependency_modal("Audio", tx) {
            tx.focus("query", false);
        }
    }

    // ---- SMTC media controls ----------------------------------------------------------------

    pub(super) fn is_media_query_active(&self) -> bool {
        matches!(self.search.scope, Scope::All | Scope::System)
            && crate::media::parse_query(&self.search.query.text).is_some()
    }

    pub(super) fn refresh_media_for_query(&mut self) {
        let active = self.is_media_query_active();
        if active && !self.system.media_active {
            self.read_media();
        }
        self.system.media_active = active;
    }

    pub(super) fn read_media(&mut self) {
        let state = self.host.read_media();
        self.apply_media_state(state);
    }

    pub(super) fn apply_media_state(&mut self, state: crate::media::MediaState) -> bool {
        if self.system.media == state {
            return false;
        }
        self.system.media = state;
        self.invalidate_snapshot();
        true
    }

    /// Completion hook from the real-host media worker for periodic or refreshed snapshots.
    pub fn finish_media_snapshot(&mut self, state: crate::media::MediaState, _tx: &mut Tx) {
        if self.apply_media_state(state) && self.visible && self.is_media_query_active() {
            self.recompute(false);
        }
    }

    /// Completion hook from the real-host media worker for a transport command.
    pub fn finish_media_command(
        &mut self,
        action: crate::media::MediaAction,
        result: Result<(), String>,
        state: crate::media::MediaState,
        tx: &mut Tx,
    ) {
        self.apply_media_state(state);
        match result {
            Ok(()) => {
                self.overlays.notice = Some(Notice::success(
                    crate::media::command_success_message(action, &self.system.media),
                ));
            }
            Err(err) => {
                if !self.open_dependency_for_error("Media controls", &err, tx) {
                    self.overlays.notice = Some(Notice::error(err));
                }
            }
        }
        if self.visible && self.is_media_query_active() {
            self.invalidate_snapshot();
            self.recompute(false);
        }
    }

    pub fn run_media_action(&mut self, action: crate::media::MediaAction, tx: &mut Tx) {
        use crate::media::{MediaAction, MediaCommandAck, MediaState};
        if action == MediaAction::Refresh {
            self.read_media();
            self.overlays.notice = match &self.system.media {
                MediaState::Unavailable(err) => Some(Notice::error(err.clone())),
                _ => None,
            };
            self.invalidate_snapshot();
            self.recompute(false);
            if !self.promote_notice_to_dependency_modal("Media controls", tx) {
                tx.focus("query", false);
            }
            return;
        }
        let mut promoted = false;
        match self.host.media_command(action) {
            Ok(MediaCommandAck::State(state)) => {
                self.system.media = state;
                self.overlays.notice = Some(Notice::success(
                    crate::media::command_success_message(action, &self.system.media),
                ));
                self.invalidate_snapshot();
                self.recompute(false);
            }
            Ok(MediaCommandAck::Pending) => {}
            Err(err) => {
                self.overlays.notice = Some(Notice::error(err));
                self.read_media();
                self.invalidate_snapshot();
                self.recompute(false);
                promoted = self.promote_notice_to_dependency_modal("Media controls", tx);
            }
        }
        if !promoted {
            tx.focus("query", false);
        }
    }

    // ---- Full-screen OCR --------------------------------------------------------------------
    pub fn confirm_kill_process(&mut self, tx: &mut Tx) {
        let Modal::KillProcess { pid, name } = self.overlays.modal.clone() else {
            return;
        };
        self.overlays.modal = Modal::None;
        match self.host.kill_process(pid) {
            Ok(()) => {
                self.overlays.notice = Some(Notice::success(format!("Killed {name}")));
                self.catalog.windows = self.host.list_windows();
                self.invalidate_snapshot();
                self.recompute(false);
                tx.focus("query", false);
            }
            Err(err) => {
                self.overlays.notice = Some(Notice::error(format!(
                    "Could not kill {name}: {err} (it may be protected or elevated)"
                )));
                tx.focus("query", false);
            }
        }
    }
}
