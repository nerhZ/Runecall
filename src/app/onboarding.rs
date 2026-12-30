use super::AppState;
use super::shortcut_string_from_event;
use crate::model::Modal;
use rune::Key;
use rune::KeyEvent;
use rune::Tx;

impl AppState {
    pub(super) fn maybe_show_onboarding(&mut self, tx: &mut Tx) {
        if matches!(self.overlays.modal, Modal::Onboarding) {
            self.resume_onboarding(tx);
        } else if self.onboarding.show && self.local.onboarding_complete != Some(true) {
            self.open_onboarding(tx);
        }
    }

    pub(super) fn resume_onboarding(&mut self, tx: &mut Tx) {
        self.onboarding.direction = 0;
        self.reset_onboarding_motion();
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.overlays.notice = None;
        tx.focus_when_shown("onboarding-dialog", true);
    }

    pub(super) fn reset_onboarding_motion(&mut self) {
        self.onboarding.motion_started = None;
        self.onboarding.pulse.set(1.0);
        self.onboarding.caret.set(1.0);
    }

    pub fn open_onboarding(&mut self, tx: &mut Tx) {
        self.overlays.modal = Modal::Onboarding;
        self.settings_ui.modal_in_settings = false;
        self.onboarding.slide = 0;
        self.onboarding.direction = 0;
        self.reset_onboarding_motion();
        self.onboarding.hotkey_ok = false;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.overlays.notice = None;
        tx.focus_when_shown("onboarding-dialog", true);
    }

    /// Replay the walkthrough from Settings, returning to the launcher with slide 1 open.
    pub fn replay_onboarding(&mut self, tx: &mut Tx) {
        let from_settings = self.in_settings_window(tx);
        if from_settings {
            self.close_settings_window(tx);
            if !self.visible {
                self.show(tx);
            }
        }
        self.open_onboarding(tx);
    }

    pub(super) fn complete_onboarding(&mut self) {
        self.local.onboarding_complete = Some(true);
        self.local.onboarding_version = crate::onboarding::CURRENT_ONBOARDING_VERSION;
        self.onboarding.show = false;
        self.onboarding.hotkey_ok = false;
        self.onboarding.slide = 0;
        self.onboarding.direction = 0;
        self.reset_onboarding_motion();
        self.persist_local();
    }

    pub fn dismiss_onboarding(&mut self, tx: &mut Tx) {
        self.complete_onboarding();
        self.overlays.modal = Modal::None;
        self.maybe_show_patch_notes(tx);
        if !matches!(self.overlays.modal, Modal::PatchNotes) {
            tx.focus("query", false);
        }
    }

    pub(super) fn onboarding_go_to(&mut self, slide: usize) {
        if !matches!(self.overlays.modal, Modal::Onboarding) {
            return;
        }
        let slide = slide.min(crate::onboarding::SLIDE_COUNT - 1);
        if slide == self.onboarding.slide {
            return;
        }
        self.onboarding.direction = if slide > self.onboarding.slide { 1 } else { -1 };
        self.onboarding.slide = slide;
        self.reset_onboarding_motion();
    }

    pub fn onboarding_next(&mut self, tx: &mut Tx) {
        if !matches!(self.overlays.modal, Modal::Onboarding) {
            return;
        }
        if self.onboarding.slide + 1 >= crate::onboarding::SLIDE_COUNT {
            self.dismiss_onboarding(tx);
        } else {
            self.onboarding_go_to(self.onboarding.slide + 1);
        }
    }

    pub fn onboarding_back(&mut self, _tx: &mut Tx) {
        if self.onboarding.slide > 0 {
            self.onboarding_go_to(self.onboarding.slide - 1);
        }
    }

    pub fn onboarding_jump(&mut self, slide: usize, _tx: &mut Tx) {
        self.onboarding_go_to(slide);
    }

    /// Drive the walkthrough's subtle looping illustration cues while the modal is visible.
    pub fn poll_onboarding_animation(&mut self, now: f64, tx: &mut Tx) {
        if !matches!(self.overlays.modal, Modal::Onboarding) || !self.visible {
            return;
        }
        if self.settings.reduced_motion || self.freeze_clock {
            self.onboarding.motion_started = None;
            self.onboarding.pulse.set(1.0);
            self.onboarding.caret.set(1.0);
            return;
        }
        let start = *self.onboarding.motion_started.get_or_insert(now);
        let t = (now - start).max(0.0) as f32;
        self.onboarding.pulse.set(1.0 + 0.055 * (t * 3.4).sin());
        self.onboarding
            .caret
            .set(if (t % 1.15) < 0.62 { 1.0 } else { 0.22 });
        tx.wake_after(std::time::Duration::from_millis(33));
    }

    /// Handle onboarding keys: Enter/Right advance, Left goes back, Esc skips via the modal unwind,
    /// and the configured main hotkey marks the live hotkey test as passed.
    pub(super) fn handle_onboarding_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::Onboarding) {
            return false;
        }
        let plain = !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift;
        let focused = tx.focused().map(str::to_owned);
        let on_control = focused
            .as_deref()
            .is_some_and(|key| key.starts_with("onboarding-") && key != "onboarding-dialog");
        if plain {
            match ev.key {
                Key::Enter if !on_control => {
                    self.onboarding_next(tx);
                    return true;
                }
                Key::Right => {
                    if self.onboarding.slide + 1 < crate::onboarding::SLIDE_COUNT {
                        self.onboarding_next(tx);
                    }
                    return true;
                }
                Key::Left => {
                    self.onboarding_back(tx);
                    return true;
                }
                _ => {}
            }
        }
        let Some(chord) = shortcut_string_from_event(ev) else {
            return false;
        };
        if chord.eq_ignore_ascii_case(self.settings.hotkey.trim()) {
            self.onboarding.hotkey_ok = true;
            self.invalidate_snapshot();
            return true;
        }
        false
    }

    pub(super) fn maybe_show_patch_notes(&mut self, tx: &mut Tx) {
        if crate::patch_notes::for_version(crate::model::APP_VERSION).is_none() {
            return;
        }
        let seen = crate::patch_notes::normalize_version(&self.local.patch_notes_seen_version);
        if seen != crate::model::APP_VERSION {
            self.open_patch_notes(tx);
        }
    }
}
