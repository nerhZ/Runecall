use super::AppState;
use crate::model::LaunchTarget;
use crate::model::Notice;
use crate::model::SubView;
use rune::Tx;
use std::sync::atomic::Ordering;

impl AppState {
    pub fn start_screen_ocr(&mut self, tx: &mut Tx) {
        let missing = self.host.missing_screen_ocr_tools();
        if !missing.is_empty() {
            let prompt = self.missing_dependencies_prompt("Text from Screen", &missing);
            self.open_dependency_modal(prompt, tx);
            return;
        }
        // Hide first: hide cancels older in-flight captures, then this new generation starts below.
        self.hide(tx);
        self.overlays.screen_ocr_generation = self.overlays.screen_ocr_generation.wrapping_add(1);
        let generation = self.overlays.screen_ocr_generation;
        self.overlays.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Running);
        self.scroll.screen_ocr.reset();
        self.overlays.notice = None;
        if let Err(err) = self.host.run_screen_ocr(generation)
            && generation == self.overlays.screen_ocr_generation
        {
            self.overlays.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Error(err));
            self.open_screen_ocr_view(tx);
        }
    }

    pub fn retry_screen_ocr(&mut self, tx: &mut Tx) {
        self.start_screen_ocr(tx);
    }

    pub fn finish_screen_ocr(
        &mut self,
        generation: u64,
        result: Result<Option<String>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.overlays.screen_ocr_generation {
            return;
        }
        let outcome = match result {
            Ok(Some(text)) if text.trim().is_empty() => crate::screen_ocr::ScreenOcrOutcome::Empty,
            Ok(Some(text)) => crate::screen_ocr::ScreenOcrOutcome::Text(text),
            Ok(None) => {
                self.overlays.screen_ocr = None;
                self.rebuild_entries();
                self.reopen_overlay_preserving(tx);
                tx.focus("query", false);
                return;
            }
            Err(err) => {
                if self.open_dependency_for_error("Text from Screen", &err, tx) {
                    self.overlays.screen_ocr = None;
                    return;
                }
                crate::screen_ocr::ScreenOcrOutcome::Error(err)
            }
        };
        self.overlays.screen_ocr = Some(outcome);
        self.scroll.screen_ocr.reset();
        self.animate_if_enabled(tx);
        self.open_screen_ocr_view(tx);
    }

    pub(super) fn open_screen_ocr_view(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.visible = true;
            self.entered = true;
            self.focused_once = false;
            self.visible_signal.store(true, Ordering::Release);
            self.activate_aero_backdrop(tx);
            self.host.set_visible(true, tx);
            self.restore_windows_after_reopen();
        }
        self.open_subview(SubView::ScreenOcr, tx);
    }

    pub fn copy_screen_ocr_text(&mut self, tx: &mut Tx) {
        let Some(text) = self
            .overlays
            .screen_ocr
            .as_ref()
            .and_then(|outcome| outcome.text())
            .map(str::to_owned)
        else {
            self.overlays.notice = Some(Notice::info("No screen text to copy"));
            return;
        };
        match self.host.copy_text(&text) {
            Ok(()) => self.overlays.notice = Some(Notice::success("Copied screen text")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    /// Copy screen OCR text, hide the overlay, and show the HUD confirmation.
    pub fn copy_screen_ocr_text_and_close(&mut self, tx: &mut Tx) {
        let Some(text) = self
            .overlays
            .screen_ocr
            .as_ref()
            .and_then(|outcome| outcome.text())
            .map(str::to_owned)
        else {
            self.overlays.notice = Some(Notice::info("No screen text to copy"));
            return;
        };
        self.copy_with_hud(&text, "Copied screen text", tx);
    }

    // ---- Colour picker / eyedropper --------------------------------------------------------

    pub fn start_color_pick(&mut self, tx: &mut Tx) {
        let missing = self.host.missing_color_picker_tools();
        if !missing.is_empty() {
            let prompt = self.missing_dependencies_prompt("Pick Colour", &missing);
            self.open_dependency_modal(prompt, tx);
            return;
        }
        // Hide first so resetting transient capture state does not cancel this new pick.
        self.hide(tx);
        self.overlays.color_pick_generation = self.overlays.color_pick_generation.wrapping_add(1);
        let generation = self.overlays.color_pick_generation;
        self.overlays.notice = None;
        if let Err(err) = self.host.pick_screen_color(generation)
            && generation == self.overlays.color_pick_generation
        {
            self.reopen_overlay_preserving(tx);
            self.overlays.notice = Some(Notice::error(err));
            tx.focus("query", false);
        }
    }

    pub(super) fn reopen_overlay_preserving(&mut self, tx: &mut Tx) {
        if !self.visible {
            self.visible = true;
            self.entered = true;
            self.focused_once = false;
            self.visible_signal.store(true, Ordering::Release);
            self.activate_aero_backdrop(tx);
            self.host.set_visible(true, tx);
            self.restore_windows_after_reopen();
            self.refresh_panel_actions();
        }
    }

    pub fn finish_color_pick(
        &mut self,
        generation: u64,
        result: Result<Option<String>, String>,
        tx: &mut Tx,
    ) {
        if generation != self.overlays.color_pick_generation {
            return;
        }
        match result {
            Ok(Some(hex)) => {
                self.reopen_overlay_preserving(tx);
                self.apply_query_prefix(&hex, tx);
                self.overlays.notice = Some(Notice::success(format!("Picked {hex}")));
            }
            Ok(None) => {
                self.reopen_overlay_preserving(tx);
                tx.focus("query", false);
            }
            Err(err) => {
                if self.open_dependency_for_error("Pick Colour", &err, tx) {
                    return;
                }
                self.reopen_overlay_preserving(tx);
                self.overlays.notice = Some(Notice::error(err));
                tx.focus("query", false);
            }
        }
    }

    pub fn open_markdown_link(&mut self, url: &str, tx: &mut Tx) {
        let Some(url) = crate::markdown::safe_link_url(url) else {
            return;
        };
        let restore_previous = self.visible;
        self.hide(tx);
        if let Err(err) = self.host.launch(&LaunchTarget::Url(url), restore_previous) {
            self.reopen_with_error(format!("Could not open link: {err}"), tx);
        }
    }
    pub(super) fn cancel_capture_operations(&mut self) {
        self.overlays.screen_ocr_generation = self.overlays.screen_ocr_generation.wrapping_add(1);
        self.overlays.color_pick_generation = self.overlays.color_pick_generation.wrapping_add(1);
        self.overlays.screen_ocr = None;
    }
}
