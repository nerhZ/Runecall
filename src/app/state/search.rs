//! search substate for AppState.

use crate::app::ListEntry;
use crate::model::{ClipFilter, ResultRow, Scope};
use crate::search::SearchSnapshot;
use crate::search::worker::SearchService;
use rune::TextEdit;
use std::sync::Arc;
use std::time::Instant;

/// Query, scope filters, result selection, and search worker/snapshot state.
pub struct SearchState {
    // Query + results.
    pub query: TextEdit,
    pub scope: Scope,
    pub emoji_tab: crate::emoji::EmojiTab,
    pub emoji_category: crate::emoji::EmojiCategory,
    pub emoticon_category: crate::kaomoji::EmoticonCategory,
    pub emoji_menu: Option<crate::emoji::EmojiDropdown>,
    pub emoji_menu_index: usize,
    pub clip_filter: ClipFilter,
    pub selected: usize,
    pub results: Vec<ResultRow>,
    pub entries: Vec<ListEntry>,
    pub show_sections: bool,
    // Search worker / snapshot cache.
    #[cfg(test)]
    pub(crate) service: Option<SearchService>,
    #[cfg(not(test))]
    pub(in crate::app) service: Option<SearchService>,
    pub(crate) generation: u64,
    pub pending: bool,
    /// Debounced "Searching files..." indicator state.
    pub status_visible: bool,
    pub(crate) pending_since: Option<Instant>,
    pub(crate) status_shown_at: Option<Instant>,
    pub(crate) status_hide_at: Option<Instant>,
    pub(in crate::app) snapshot: Option<Arc<SearchSnapshot>>,
    pub(in crate::app) snapshot_dirty: bool,
    /// True when heavy collections (`catalog`, `usage`, `eval_history`, `plugins`,
    /// `plugin_indices`) may have changed since `snapshot`; clock/window/live-eval/clipboard-only
    /// updates leave this false so `build_snapshot()` reuses their existing `Arc`s.
    pub(in crate::app) snapshot_content_dirty: bool,
    #[cfg(test)]
    pub snapshot_builds: u64,
    #[cfg(test)]
    pub(crate) pending_reset: bool,
    #[cfg(not(test))]
    pub(in crate::app) pending_reset: bool,
    #[cfg(test)]
    pub(crate) pending_selection: Option<String>,
    #[cfg(not(test))]
    pub(in crate::app) pending_selection: Option<String>,
    /// True after scope/filter tab switches so newly mounted rows settle crisply instead of flowing in.
    pub tab_switch_anim: bool,
}
