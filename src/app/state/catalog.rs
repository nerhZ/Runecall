//! catalog substate for AppState.

use crate::app::ManagedListsCache;
use crate::model::{Catalog, WindowEntry};
use rune::Pixels;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::RwLock;

/// Application catalog, open windows, icon cache, and derived list caches.
pub struct CatalogState {
    pub(in crate::app) managed_lists_cache: RwLock<ManagedListsCache>,
    // Runtime data.
    pub data: Catalog,
    pub windows: Vec<WindowEntry>,
    pub window_count: usize,
    pub apps_loading: bool,
    pub commands_mtime: Option<std::time::SystemTime>,
    /// Extracted icon pixels keyed by app id or icon key. Monogram fallback is used on a miss.
    pub icons: HashMap<String, Pixels>,
    pub(in crate::app) icon_order: VecDeque<String>,
    pub(in crate::app) icon_pending: HashSet<String>,
    pub(in crate::app) icon_failed: HashSet<String>,
    pub(in crate::app) app_hotkey_missing_scans: HashMap<String, u8>,
}
