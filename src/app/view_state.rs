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

    /// Record the main list viewport's scroll range. Returns true when view-visible geometry or
    /// fade flags changed; otherwise the handler can stay live-only and only move the scrollbar
    /// thumb through its `Live` offset.
    pub fn update_list_scroll(&mut self, offset: f32, max: f32, viewport: f32) -> bool {
        let max = max.max(0.0);
        let viewport = viewport.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.list_scroll_measured;
        let old_max = self.list_scroll_max;
        let old_viewport = self.list_scroll_viewport;
        let old_top = self.list_fade_top;
        let old_bottom = self.list_fade_bottom;
        let mut geometry_changed = !old_measured;
        if !old_measured || (old_max - max).abs() > 0.25 || (old_viewport - viewport).abs() > 0.25 {
            self.list_scroll_max = max;
            self.list_scroll_viewport = viewport;
            self.list_scroll_measured = true;
            geometry_changed = true;
        }
        self.list_scroll_offset = offset;
        self.list_fade_top = offset > 4.0;
        self.list_fade_bottom = max - offset > 4.0;
        let (_, thumb_top) = list_scrollbar_thumb(offset, max, viewport);
        self.list_scroll_thumb_offset.set([0.0, thumb_top]);
        geometry_changed || old_top != self.list_fade_top || old_bottom != self.list_fade_bottom
    }

    /// Record the clipboard preview body's scroll range.
    pub fn update_preview_scroll(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.preview_scroll_measured;
        let old_top = self.preview_fade_top;
        let old_bottom = self.preview_fade_bottom;
        if !self.preview_scroll_measured
            || (self.preview_scroll_max - max).abs() > 0.25
            || (self.preview_scroll_offset - offset).abs() > 0.25
        {
            self.preview_scroll_max = max;
            self.preview_scroll_offset = offset;
            self.preview_scroll_measured = true;
        }
        let more = self.preview_scroll_measured
            && self.preview_scroll_max > 0.5
            && self.preview_scroll_offset < self.preview_scroll_max - 1.0;
        self.preview_more = more;
        self.preview_fade_top = self.preview_scroll_measured && self.preview_scroll_offset > 4.0;
        self.preview_fade_bottom = more;
        old_measured != self.preview_scroll_measured
            || old_top != self.preview_fade_top
            || old_bottom != self.preview_fade_bottom
    }

    pub fn reset_list_scroll(&mut self) {
        self.list_scroll_offset = 0.0;
        self.list_scroll_max = 0.0;
        self.list_scroll_viewport = 0.0;
        self.list_scroll_measured = false;
        self.list_fade_top = false;
        self.list_fade_bottom = false;
        self.list_scroll_thumb_offset.set([0.0, 6.0]);
    }

    pub fn reset_preview_scroll(&mut self) {
        self.preview_scroll_offset = 0.0;
        self.preview_scroll_max = 0.0;
        self.preview_scroll_measured = false;
        self.preview_fade_top = false;
        self.preview_fade_bottom = false;
        self.preview_more = false;
    }

    pub fn update_settings_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.settings_scroll_measured,
            &mut self.settings_scroll_offset,
            &mut self.settings_scroll_max,
            &mut self.settings_fades,
            offset,
            max,
        )
    }

    pub fn reset_settings_scroll(&mut self) {
        self.settings_scroll_offset = 0.0;
        self.settings_scroll_max = 0.0;
        self.settings_scroll_measured = false;
        self.settings_fades = ScrollFades::default();
    }

    pub fn update_eval_hist_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.eval_hist_scroll_measured,
            &mut self.eval_hist_scroll_offset,
            &mut self.eval_hist_scroll_max,
            &mut self.eval_hist_fades,
            offset,
            max,
        )
    }

    pub fn reset_eval_hist_scroll(&mut self) {
        self.eval_hist_scroll_offset = 0.0;
        self.eval_hist_scroll_max = 0.0;
        self.eval_hist_scroll_measured = false;
        self.eval_hist_fades = ScrollFades::default();
    }

    pub fn update_palette_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.palette_scroll_measured,
            &mut self.palette_scroll_offset,
            &mut self.palette_scroll_max,
            &mut self.palette_fades,
            offset,
            max,
        )
    }

    pub fn reset_palette_scroll(&mut self) {
        self.palette_scroll_offset = 0.0;
        self.palette_scroll_max = 0.0;
        self.palette_scroll_measured = false;
        self.palette_fades = ScrollFades::default();
    }

    pub fn update_patch_notes_scroll(&mut self, offset: f32, max: f32, resync_target: bool) {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        if !self.patch_notes_scroll_measured
            || (self.patch_notes_scroll_max - max).abs() > 0.25
            || (self.patch_notes_scroll_offset - offset).abs() > 0.25
            || resync_target
        {
            self.patch_notes_scroll_max = max;
            self.patch_notes_scroll_offset = offset;
            self.patch_notes_scroll_measured = true;
            if resync_target {
                self.patch_notes_scroll_target = offset;
            }
        }
    }

    pub fn reset_patch_notes_scroll(&mut self) {
        self.patch_notes_scroll_offset = 0.0;
        self.patch_notes_scroll_max = 0.0;
        self.patch_notes_scroll_measured = false;
        self.patch_notes_scroll_target = 0.0;
    }

    pub fn update_panel_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.panel_scroll_measured,
            &mut self.panel_scroll_offset,
            &mut self.panel_scroll_max,
            &mut self.panel_fades,
            offset,
            max,
        )
    }

    pub fn reset_panel_scroll(&mut self) {
        self.panel_scroll_offset = 0.0;
        self.panel_scroll_max = 0.0;
        self.panel_scroll_measured = false;
        self.panel_fades = ScrollFades::default();
    }

    pub fn update_script_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.script_scroll_measured,
            &mut self.script_scroll_offset,
            &mut self.script_scroll_max,
            &mut self.script_fades,
            offset,
            max,
        )
    }

    pub fn reset_script_scroll(&mut self) {
        self.script_scroll_offset = 0.0;
        self.script_scroll_max = 0.0;
        self.script_scroll_measured = false;
        self.script_fades = ScrollFades::default();
    }

    pub fn update_screen_ocr_scroll(&mut self, offset: f32, max: f32) -> bool {
        update_scroll_fades(
            &mut self.screen_ocr_scroll_measured,
            &mut self.screen_ocr_scroll_offset,
            &mut self.screen_ocr_scroll_max,
            &mut self.screen_ocr_fades,
            offset,
            max,
        )
    }

    pub fn reset_screen_ocr_scroll(&mut self) {
        self.screen_ocr_scroll_offset = 0.0;
        self.screen_ocr_scroll_max = 0.0;
        self.screen_ocr_scroll_measured = false;
        self.screen_ocr_fades = ScrollFades::default();
    }
}
