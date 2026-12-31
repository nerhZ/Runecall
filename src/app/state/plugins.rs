//! plugins substate for AppState.

use crate::app::PluginPreferenceDraft;
use crate::model::Notice;
use crate::plugins::ui_state::PluginViewState;
use crate::plugins::{DiscoveredPlugin, PluginIssue};
use rune::{Pixels, TextEdit};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;

/// Installed plugins, active plugin view, artwork, icons, marketplace, updates, and settings UI state.
pub struct PluginsState {
    pub settings: PluginSettingsUiState,
    pub marketplace: PluginMarketplaceState,
    pub updates: PluginUpdatesState,
    pub installed: Vec<DiscoveredPlugin>,
    pub issues: Vec<PluginIssue>,
    pub indices: HashMap<String, Vec<runecall_plugin_proto::rpc::IndexEntry>>,
    pub view: Option<PluginViewState>,
    /// Retained view stacks for `keep_loaded` plugins across overlay hides, keyed by
    /// `(plugin_id, command_id)`. Decoded artwork is still cleared on hide.
    pub(crate) retained_views: HashMap<(String, String), PluginViewState>,
    /// Capabilities each plugin declared during its handshake, keyed by plugin
    /// id. Used to reserve Right arrow for navigation plugin-wide when a
    /// plugin declares `grid`.
    pub capabilities: HashMap<String, Vec<String>>,
    /// Animation phase for plugin status-bar spinners and equalizer icons.
    pub viz_phase: u8,
    pub(in crate::app) toast_seq: u64,
    pub artwork: HashMap<String, Pixels>,
    pub(crate) artwork_sizes: HashMap<String, usize>,
    pub(crate) artwork_bytes: usize,
    pub(in crate::app) artwork_order: VecDeque<String>,
    pub artwork_pending: HashSet<String>,
    pub artwork_failed: HashSet<String>,
    pub artwork_generation: u64,
    pub icons: HashMap<String, Pixels>,
    pub icons_monochrome: HashSet<String>,
    pub(in crate::app) icon_mtimes: HashMap<String, (PathBuf, Option<std::time::SystemTime>)>,
    pub(in crate::app) next_session_id: u64,
    pub(in crate::app) oauth_in_flight: bool,
    pub(in crate::app) initialized: bool,
    /// Lightweight dir/manifest/index mtime+size snapshot to skip unchanged summon reloads.
    pub(in crate::app) discovery_signature:
        Option<Vec<(PathBuf, Option<std::time::SystemTime>, u64)>>,
}

impl PluginsState {
    pub(crate) const MAX_CACHED_ARTWORK: usize = 256;
    pub(crate) const MAX_CACHED_ARTWORK_BYTES: usize = 48 * 1024 * 1024;

    /// Insert decoded plugin artwork while keeping LRU order and count/byte caps in sync.
    /// Entries larger than `MAX_CACHED_ARTWORK_BYTES` are skipped so they never wipe the cache.
    pub(crate) fn insert_artwork(
        &mut self,
        key: String,
        pixels: Pixels,
        entry_bytes: usize,
    ) -> bool {
        if entry_bytes > Self::MAX_CACHED_ARTWORK_BYTES {
            return false;
        }
        if let Some(prev_bytes) = self.artwork_sizes.remove(&key) {
            self.artwork_bytes = self.artwork_bytes.saturating_sub(prev_bytes);
            self.artwork_order.retain(|existing| existing != &key);
        }
        self.artwork.remove(&key);
        while self.artwork.len() >= Self::MAX_CACHED_ARTWORK
            || (!self.artwork.is_empty()
                && self.artwork_bytes.saturating_add(entry_bytes) > Self::MAX_CACHED_ARTWORK_BYTES)
        {
            let Some(oldest) = self.artwork_order.pop_front() else {
                break;
            };
            self.artwork.remove(&oldest);
            if let Some(old_bytes) = self.artwork_sizes.remove(&oldest) {
                self.artwork_bytes = self.artwork_bytes.saturating_sub(old_bytes);
            }
        }
        self.artwork_order.push_back(key.clone());
        self.artwork_sizes.insert(key.clone(), entry_bytes);
        self.artwork_bytes = self.artwork_bytes.saturating_add(entry_bytes);
        self.artwork.insert(key, pixels);
        true
    }

    /// Clear decoded artwork together with its byte, LRU order, pending, and failed trackers.
    pub(crate) fn clear_artwork_cache(&mut self) {
        self.artwork.clear();
        self.artwork_sizes.clear();
        self.artwork_bytes = 0;
        self.artwork_order.clear();
        self.artwork_pending.clear();
        self.artwork_failed.clear();
    }

    pub(crate) fn clear_retained_views_for_plugin(&mut self, plugin_id: &str) {
        self.retained_views.retain(|(pid, _), _| pid != plugin_id);
    }

    #[cfg(test)]
    pub(crate) fn artwork_order_len(&self) -> usize {
        self.artwork_order.len()
    }
}

/// Settings -> Plugins tab state and preference drafts.
pub struct PluginSettingsUiState {
    pub subtab: crate::model::PluginSettingsSubTab,
    pub selected: Option<String>,
    pub keyword_edits: BTreeMap<String, TextEdit>,
    pub pref_edits: BTreeMap<String, PluginPreferenceDraft>,
    pub pref_errors: BTreeMap<String, String>,
    /// Resolved `$PREF_...` filesystem root statuses per plugin for Settings display.
    pub fs_root_statuses: BTreeMap<String, Vec<crate::plugins::PluginFsRootStatus>>,
    pub uninstall_confirm: Option<String>,
    pub dev_path_draft: TextEdit,
    pub expanded_cards: BTreeSet<String>,
    pub hovered_expand: Option<String>,
}

/// Plugin marketplace browse, install, and registry-icon state.
pub struct PluginMarketplaceState {
    pub plugins: Vec<crate::plugins::marketplace::MarketplacePlugin>,
    pub loading: bool,
    pub error: Option<String>,
    pub search: TextEdit,
    pub confirm_install: Option<String>,
    pub busy_plugin: Option<String>,
    pub status: Option<Notice>,
    pub(in crate::app) loaded: bool,
    /// Registry-provided Marketplace icons, independent of plugin-view artwork invalidation.
    pub icons: HashMap<String, Pixels>,
    pub(in crate::app) icon_order: VecDeque<String>,
    pub icon_pending: HashSet<String>,
    pub icon_failed: HashSet<String>,
    pub icon_monochrome: HashSet<String>,
}

/// Automatic and manual plugin update lifecycle state.
pub struct PluginUpdatesState {
    pub auto_update_check_active: bool,
    /// A manual app-update check also checks the marketplace, even when automatic plugin
    /// updates are disabled. This is set while that manual fetch is in flight or attached to
    /// an already-running registry fetch.
    pub manual_update_check_active: bool,
    /// Whether the transient Marketplace status belongs to the explicit plugin-update lifecycle.
    /// This keeps unrelated install completions from replacing its in-progress notice and lets
    /// the final drain clear only that notice.
    pub manual_update_status_active: bool,
    /// Terminal notice owned by the most recent manual plugin-update lifecycle. A later explicit
    /// check retires it only when it is still the displayed Marketplace notice.
    pub manual_update_terminal_status: Option<Notice>,
    /// Plugin IDs authorized by the current manual check. Keeping this per ID lets the existing
    /// queue retain its automatic-update behavior without weakening the disabled setting for
    /// unrelated entries.
    pub manual_update_ids: HashSet<String>,
    pub auto_update_queue: VecDeque<String>,
    pub auto_update_active: Option<String>,
    pub permission_updates: Vec<crate::plugins::marketplace::PendingPluginPermissionUpdate>,
    pub permission_banner_dismissed: bool,
}
