//! Scroll viewport substate for AppState.

use crate::app::{ScrollFades, list_scrollbar_thumb};
use rune::Live;

/// Offset, range, measurement flag, and edge fades for a standard scrolling surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    offset: f32,
    max: f32,
    measured: bool,
    fades: ScrollFades,
}

impl ScrollMetrics {
    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn measured(&self) -> bool {
        self.measured
    }

    pub fn fades(&self) -> ScrollFades {
        self.fades
    }

    /// Record a scroll viewport's offset and maximum range.
    pub fn update(&mut self, offset: f32, max: f32) -> bool {
        let new_max = max.max(0.0);
        let new_offset = offset.clamp(0.0, new_max);
        let old_measured = self.measured;
        let old_fades = self.fades;
        if !self.measured
            || (self.max - new_max).abs() > 0.25
            || (self.offset - new_offset).abs() > 0.25
        {
            self.max = new_max;
            self.offset = new_offset;
            self.measured = true;
        }
        self.fades = ScrollFades::from_metrics(self.measured, self.offset, self.max);
        old_measured != self.measured || old_fades != self.fades
    }

    /// Set a plugin viewport's offset within its known range and refresh immediate edge fades.
    /// Returns whether visibility changed so callers can rebuild the view when fades change.
    pub(crate) fn set_offset(&mut self, offset: f32) -> bool {
        let max = self.max.max(0.0);
        let old_fades = self.fades;
        self.offset = offset.clamp(0.0, max);
        self.fades = ScrollFades {
            top: self.offset > 4.0,
            bottom: max - self.offset > 4.0,
        };
        old_fades != self.fades
    }

    /// Reset a viewport to the top and mark it unmeasured, clearing edge fades while keeping
    /// the last known range. Stable viewport keys do not re-report unchanged geometry, so
    /// keeping `max` lets keyboard scroll targets stay valid until the next report.
    pub fn restart(&mut self) {
        self.offset = 0.0;
        self.measured = false;
        self.fades = ScrollFades::default();
    }

    /// Record a plugin viewport and its immediate edge fades using a fixed 4 px threshold.
    /// Plugin panes pad their own content (`SCROLL_END_PAD` in `plugin_view`) but keep this
    /// direct threshold instead of the app list's padded `ScrollFades::from_metrics` cutoff.
    pub fn update_viewport(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.measured;
        let old_max = self.max;
        let old_offset = self.offset;
        let old_top = self.fades.top;
        let old_bottom = self.fades.bottom;
        self.offset = offset;
        self.max = max;
        self.measured = true;
        self.fades = ScrollFades {
            top: offset > 4.0,
            bottom: max - offset > 4.0,
        };
        !old_measured
            || (old_max - max).abs() > 0.25
            || (old_offset - offset).abs() > 0.25
            || old_top != self.fades.top
            || old_bottom != self.fades.bottom
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Main results list viewport, including its shared scrollbar-thumb binding.
pub struct ListScrollState {
    offset: f32,
    max: f32,
    viewport: f32,
    measured: bool,
    fades: ScrollFades,
    thumb_offset: Live<[f32; 2]>,
}

impl Default for ListScrollState {
    fn default() -> Self {
        Self {
            offset: 0.0,
            max: 0.0,
            viewport: 0.0,
            measured: false,
            fades: ScrollFades::default(),
            thumb_offset: Live::new([0.0, 6.0]),
        }
    }
}

impl ListScrollState {
    #[cfg(test)]
    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn viewport(&self) -> f32 {
        self.viewport
    }

    pub fn measured(&self) -> bool {
        self.measured
    }

    pub fn fades(&self) -> ScrollFades {
        self.fades
    }

    pub fn thumb_offset(&self) -> &Live<[f32; 2]> {
        &self.thumb_offset
    }

    /// Record the main list viewport's scroll range. Returns true when view-visible geometry or
    /// fade flags changed; otherwise the handler can stay live-only and only move the scrollbar
    /// thumb through its `Live` offset.
    pub fn update(&mut self, offset: f32, max: f32, viewport: f32) -> bool {
        let max = max.max(0.0);
        let viewport = viewport.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.measured;
        let old_max = self.max;
        let old_viewport = self.viewport;
        let old_top = self.fades.top;
        let old_bottom = self.fades.bottom;
        let mut geometry_changed = !old_measured;
        if !old_measured || (old_max - max).abs() > 0.25 || (old_viewport - viewport).abs() > 0.25 {
            self.max = max;
            self.viewport = viewport;
            self.measured = true;
            geometry_changed = true;
        }
        self.offset = offset;
        // The results and emoji lists use `scroll_margin(SCROLL_END_PAD)` for reveal inset
        // but reserve no empty end padding, so the bottom fade stays active until the true
        // scroll end rather than the padded `ScrollFades::from_metrics` cutoff.
        self.fades.top = offset > 4.0;
        self.fades.bottom = max - offset > 4.0;
        let (_, thumb_top) = list_scrollbar_thumb(offset, max, viewport);
        self.thumb_offset.set([0.0, thumb_top]);
        geometry_changed || old_top != self.fades.top || old_bottom != self.fades.bottom
    }

    pub fn reset(&mut self) {
        self.offset = 0.0;
        self.max = 0.0;
        self.viewport = 0.0;
        self.measured = false;
        self.fades = ScrollFades::default();
        self.thumb_offset.set([0.0, 6.0]);
    }
}

/// Clipboard preview body viewport, including its "more below" indicator.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PreviewScrollState {
    offset: f32,
    max: f32,
    measured: bool,
    fades: ScrollFades,
    more: bool,
}

impl PreviewScrollState {
    pub fn measured(&self) -> bool {
        self.measured
    }

    pub fn fades(&self) -> ScrollFades {
        self.fades
    }

    pub fn more(&self) -> bool {
        self.more
    }

    /// Record the clipboard preview body's scroll range.
    pub fn update(&mut self, offset: f32, max: f32) -> bool {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        let old_measured = self.measured;
        let old_top = self.fades.top;
        let old_bottom = self.fades.bottom;
        if !self.measured || (self.max - max).abs() > 0.25 || (self.offset - offset).abs() > 0.25 {
            self.max = max;
            self.offset = offset;
            self.measured = true;
        }
        let more = self.measured && self.max > 0.5 && self.offset < self.max - 1.0;
        self.more = more;
        self.fades.top = self.measured && self.offset > 4.0;
        self.fades.bottom = more;
        old_measured != self.measured
            || old_top != self.fades.top
            || old_bottom != self.fades.bottom
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Patch notes viewport, including its pending scroll target.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PatchNotesScrollState {
    offset: f32,
    max: f32,
    measured: bool,
    target: f32,
}

impl PatchNotesScrollState {
    #[cfg(test)]
    pub fn offset(&self) -> f32 {
        self.offset
    }

    #[cfg(test)]
    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn update(&mut self, offset: f32, max: f32, resync_target: bool) {
        let max = max.max(0.0);
        let offset = offset.clamp(0.0, max);
        if !self.measured
            || (self.max - max).abs() > 0.25
            || (self.offset - offset).abs() > 0.25
            || resync_target
        {
            self.max = max;
            self.offset = offset;
            self.measured = true;
            if resync_target {
                self.target = offset;
            }
        }
    }

    /// Move the pending scroll target by `delta`, clamped to the known range.
    pub fn scroll_target_by(&mut self, delta: f32) -> f32 {
        let max = self.max.max(0.0);
        self.target = (self.target + delta).clamp(0.0, max);
        self.target
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Detached preview window viewport range and pending reset state.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowScrollState {
    offset: f32,
    max: f32,
    viewport: f32,
    pending_reset: bool,
}

impl WindowScrollState {
    pub fn offset(&self) -> f32 {
        self.offset
    }

    pub fn max(&self) -> f32 {
        self.max
    }

    pub fn viewport(&self) -> f32 {
        self.viewport
    }

    #[cfg(test)]
    pub fn pending_reset(&self) -> bool {
        self.pending_reset
    }

    pub fn set_offset(&mut self, offset: f32) {
        self.offset = offset.clamp(0.0, self.max.max(0.0));
    }

    /// Reset position and range for a newly opened preview window.
    pub fn open_reset(&mut self) {
        self.offset = 0.0;
        self.max = 0.0;
        self.pending_reset = true;
    }

    /// Consume a pending scroll reset once the preview window becomes visible.
    pub fn take_pending_reset(&mut self) -> bool {
        std::mem::take(&mut self.pending_reset)
    }

    pub fn update(&mut self, offset: f32, max: f32, viewport: f32) {
        self.offset = offset.max(0.0);
        self.max = max.max(0.0);
        self.viewport = viewport.max(0.0);
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Scroll state for every measured viewport in the app.
#[derive(Default)]
pub struct ScrollState {
    pub list: ListScrollState,
    pub preview: PreviewScrollState,
    pub settings: ScrollMetrics,
    pub eval_history: ScrollMetrics,
    pub palette: ScrollMetrics,
    pub patch_notes: PatchNotesScrollState,
    pub panel: ScrollMetrics,
    pub context_menu: ScrollMetrics,
    pub script: ScrollMetrics,
    pub screen_ocr: ScrollMetrics,
}
