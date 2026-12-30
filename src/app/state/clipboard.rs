//! clipboard substate for AppState.

use crate::clipboard::ClipboardStore;
use rune::Pixels;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// System clipboard store, cached image assets, and OCR job state.
pub struct ClipboardState {
    pub store: Arc<ClipboardStore>,
    pub count: usize,
    pub paused: bool,
    /// Bounded 64 px thumbnails for clipboard image rows, loaded only while visible.
    pub thumbs: HashMap<String, Pixels>,
    pub(in crate::app) thumb_order: VecDeque<String>,
    /// Bounded preview for the selected clipboard image: `(clip_id, pixels)`.
    pub preview: Option<(String, Pixels)>,
    pub(in crate::app) image_pending: HashSet<String>,
    pub(in crate::app) image_failed: HashSet<String>,
    pub(in crate::app) asset_generation: u64,
    pub(in crate::app) preview_sequence: u64,
    /// Clipboard image IDs with an OCR request currently in flight.
    pub ocr_pending: HashSet<String>,
    /// Image IDs whose OCR request failed this session (retried after restart/toggle).
    pub ocr_failed: HashSet<String>,
}
