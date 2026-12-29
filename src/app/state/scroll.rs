//! Scroll viewport substate for AppState.

use super::super::*;

/// Offset, range, measurement flag, and edge fades for a standard scrolling surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScrollMetrics {
    pub offset: f32,
    pub max: f32,
    pub measured: bool,
    pub fades: ScrollFades,
}

impl ScrollMetrics {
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

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Main results list viewport, including its shared scrollbar-thumb binding.
pub struct ListScrollState {
    pub offset: f32,
    pub max: f32,
    pub viewport: f32,
    pub measured: bool,
    pub fades: ScrollFades,
    pub thumb_offset: Live<[f32; 2]>,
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
    pub offset: f32,
    pub max: f32,
    pub measured: bool,
    pub fades: ScrollFades,
    pub more: bool,
}

impl PreviewScrollState {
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
    pub offset: f32,
    pub max: f32,
    pub measured: bool,
    pub target: f32,
}

impl PatchNotesScrollState {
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
    pub script: ScrollMetrics,
    pub screen_ocr: ScrollMetrics,
}
