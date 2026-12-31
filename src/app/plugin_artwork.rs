use super::AppState;
use crate::plugins::PluginPaths;
use crate::plugins::artwork::ArtworkLifecycle;
use crate::plugins::artwork::MARKETPLACE_ARTWORK_GENERATION;
use crate::plugins::artwork::MARKETPLACE_ICON_SIZE;
use crate::plugins::artwork::PluginArtworkRequest;
use crate::plugins::artwork::PluginArtworkResult;
use crate::plugins::artwork::artwork_cache_key;
use crate::plugins::artwork::marketplace_icon_cache_key;
use crate::plugins::artwork::marketplace_icon_network_host;
use rune::Pixels;
use rune::Tx;
use runecall_plugin_proto::ui::IconSource;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

impl AppState {
    /// Request bounded artwork for the icons visible in the active plugin view.
    pub(crate) fn queue_plugin_view_artwork(&mut self) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let plugin_id = view.plugin_id.clone();
        let mut requests: Vec<(&IconSource, u32, u32, bool)> = Vec::new();
        fn push_source<'a>(
            requests: &mut Vec<(&'a IconSource, u32, u32, bool)>,
            source: &'a IconSource,
            width: u32,
            height: u32,
            priority: bool,
        ) {
            if matches!(source, IconSource::File(_) | IconSource::Url(_)) {
                requests.push((source, width, height, priority));
            }
        }
        fn push_icon<'a>(
            requests: &mut Vec<(&'a IconSource, u32, u32, bool)>,
            icon: Option<&'a runecall_plugin_proto::ui::IconRef>,
            width: u32,
            height: u32,
            priority: bool,
        ) {
            if let Some(icon) = icon {
                push_source(requests, &icon.source, width, height, priority);
            }
        }
        if let Some(bar) = &view.status_bar {
            push_icon(&mut requests, bar.icon.as_ref(), 64, 64, true);
        }
        if let Some(entry) = view.top() {
            match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => {
                    if let Some(item) = view.selected_list_item_ref()
                        && let Some(detail) = item.detail.as_ref()
                    {
                        if let Some(image) = &detail.image {
                            push_source(&mut requests, &image.source, 480, 360, true);
                        }
                        for meta in &detail.metadata {
                            if let runecall_plugin_proto::ui::MetadataItem::TagList {
                                tags, ..
                            } = meta
                            {
                                for tag in tags {
                                    push_icon(&mut requests, tag.icon.as_ref(), 64, 64, false);
                                }
                            }
                        }
                    }
                    let indices = entry.list_item_indices();
                    let window = 48usize;
                    let scroll_start =
                        ((entry.scroll.offset() / 64.0).floor() as usize).saturating_sub(8);
                    let sel_start = entry.selected_index.saturating_sub(12);
                    for start in [scroll_start, sel_start] {
                        let end = start.saturating_add(window).min(indices.len());
                        let start = start.min(end);
                        for &(section_index, item_index) in &indices[start..end] {
                            if let Some(item) = list
                                .sections
                                .get(section_index)
                                .and_then(|section| section.items.get(item_index))
                            {
                                push_icon(&mut requests, item.icon.as_ref(), 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Grid(grid) => {
                    if let Some(item) = view.selected_grid_item_ref()
                        && let Some(detail) = item.detail.as_ref()
                        && let Some(image) = &detail.image
                    {
                        push_source(&mut requests, &image.source, 480, 360, true);
                    }
                    let (width, height) = match grid.aspect {
                        runecall_plugin_proto::ui::GridAspect::Square => (240, 240),
                        runecall_plugin_proto::ui::GridAspect::Portrait2x3 => (240, 360),
                        runecall_plugin_proto::ui::GridAspect::Landscape16x9 => (360, 203),
                    };
                    let indices = entry.grid_item_indices();
                    let columns = crate::plugins::ui_state::effective_grid_columns(grid.columns);
                    let window = 64usize;
                    let scroll_row = (entry.scroll.offset() / 160.0).floor() as usize;
                    let scroll_start = scroll_row.saturating_sub(1) * columns;
                    let sel_start = (entry.selected_index / columns).saturating_sub(1) * columns;
                    for start in [scroll_start, sel_start] {
                        let end = start.saturating_add(window).min(indices.len());
                        let start = start.min(end);
                        for &(section_index, item_index) in &indices[start..end] {
                            if let Some(item) = grid
                                .sections
                                .get(section_index)
                                .and_then(|section| section.items.get(item_index))
                            {
                                push_source(
                                    &mut requests,
                                    &item.image.source,
                                    width,
                                    height,
                                    false,
                                );
                                if let Some(badge) = &item.badge {
                                    push_icon(&mut requests, badge.icon.as_ref(), 64, 64, false);
                                }
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Detail(detail) => {
                    push_icon(&mut requests, detail.content.image.as_ref(), 480, 360, true);
                    for meta in &detail.content.metadata {
                        if let runecall_plugin_proto::ui::MetadataItem::TagList { tags, .. } = meta
                        {
                            for tag in tags {
                                push_icon(&mut requests, tag.icon.as_ref(), 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Form(_) => {}
            }
        }
        if requests.is_empty() {
            return;
        }
        // Filter against caches and deduplicate before cloning sources or looking up plugin metadata.
        let mut seen = HashSet::with_capacity(requests.len());
        let mut uncached = Vec::new();
        for (source, max_width, max_height, priority) in requests {
            let key = artwork_cache_key(&plugin_id, source, max_width, max_height);
            if self.plugins.artwork.contains_key(&key)
                || self.plugins.artwork_pending.contains(&key)
                || self.plugins.artwork_failed.contains(&key)
                || !seen.insert(key.clone())
            {
                continue;
            }
            uncached.push((key, source.clone(), max_width, max_height, priority));
        }
        if uncached.is_empty() {
            return;
        }
        let Some((permissions, plugin_dir, preferences)) = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| {
                (
                    plugin.manifest.permissions.clone(),
                    plugin.plugin_dir.clone(),
                    plugin.manifest.preferences.clone(),
                )
            })
        else {
            return;
        };
        let cache_dir = self
            .paths
            .plugin_cache_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-plugin-cache"))
            .join(&plugin_id);
        let plugin_paths = PluginPaths::from_state_paths(&self.paths);
        let generation = self.plugins.artwork_generation;
        for (key, source, max_width, max_height, priority) in uncached {
            self.plugins.artwork_pending.insert(key.clone());
            self.host.load_plugin_artwork(PluginArtworkRequest {
                generation,
                lifecycle: ArtworkLifecycle::Plugin,
                plugin_id: plugin_id.clone(),
                key,
                source,
                max_width,
                max_height,
                permissions: permissions.clone(),
                cache_dir: cache_dir.clone(),
                plugin_dir: plugin_dir.clone(),
                fs_vars: HashMap::new(),
                preferences: preferences.clone(),
                plugin_paths: plugin_paths.clone(),
                priority,
            });
        }
    }

    pub(super) fn remember_marketplace_icon_failure(&mut self, key: String) {
        if self.plugins.marketplace.icons.contains_key(&key) {
            return;
        }
        const MAX_FAILED_MARKETPLACE_ICONS: usize = 512;
        if self.plugins.marketplace.icon_failed.len() >= MAX_FAILED_MARKETPLACE_ICONS {
            self.plugins.marketplace.icon_failed.clear();
        }
        self.plugins.marketplace.icon_failed.insert(key);
    }

    /// Resolve Marketplace artwork when the caller already computed the cache key.
    pub fn marketplace_icon_for_key(
        &self,
        plugin_id: &str,
        icon_key: Option<&str>,
        installed: bool,
    ) -> Option<(&Pixels, bool)> {
        if let Some(key) = icon_key
            && let Some(pixels) = self.plugins.marketplace.icons.get(key)
        {
            return Some((
                pixels,
                self.plugins.marketplace.icon_monochrome.contains(key),
            ));
        }
        if installed {
            return self.plugin_icon_for(plugin_id, None);
        }
        None
    }

    /// Resolve Marketplace artwork in display order: registry icon, installed icon, then None
    /// for the view's monogram fallback.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn marketplace_icon_for(
        &self,
        plugin_id: &str,
        icon_url: Option<&str>,
        installed: bool,
    ) -> Option<(&Pixels, bool)> {
        let key = icon_url.map(|url| marketplace_icon_cache_key(plugin_id, url));
        self.marketplace_icon_for_key(plugin_id, key.as_deref(), installed)
    }

    /// Queue one registry icon when its Marketplace card mounts. The exact URL host is the
    /// request's entire network allowlist; no installed manifest permissions are inherited.
    pub fn queue_marketplace_icon(&mut self, plugin_id: &str) {
        let Some(icon_url) = self
            .plugins
            .marketplace
            .plugins
            .iter()
            .find(|plugin| plugin.id == plugin_id)
            .and_then(|plugin| plugin.icon_url.clone())
        else {
            return;
        };
        let key = marketplace_icon_cache_key(plugin_id, &icon_url);
        if self.plugins.marketplace.icons.contains_key(&key)
            || self.plugins.marketplace.icon_pending.contains(&key)
            || self.plugins.marketplace.icon_failed.contains(&key)
        {
            return;
        }
        let Some(network_host) = marketplace_icon_network_host(&icon_url) else {
            self.remember_marketplace_icon_failure(key);
            return;
        };
        let cache_dir = self
            .paths
            .plugin_cache_dir
            .clone()
            .unwrap_or_else(|| std::env::temp_dir().join("runecall-plugin-cache"))
            .join("marketplace-icons");
        let request = PluginArtworkRequest {
            generation: MARKETPLACE_ARTWORK_GENERATION,
            lifecycle: ArtworkLifecycle::Marketplace,
            plugin_id: plugin_id.to_owned(),
            key: key.clone(),
            source: IconSource::Url(icon_url),
            max_width: MARKETPLACE_ICON_SIZE,
            max_height: MARKETPLACE_ICON_SIZE,
            permissions: runecall_plugin_proto::manifest::PermissionsSpec {
                network: vec![network_host],
                ..runecall_plugin_proto::manifest::PermissionsSpec::default()
            },
            cache_dir,
            plugin_dir: PathBuf::new(),
            fs_vars: HashMap::new(),
            preferences: Vec::new(),
            plugin_paths: PluginPaths::from_state_paths(&self.paths),
            priority: false,
        };
        self.plugins.marketplace.icon_pending.insert(key);
        self.host.load_plugin_artwork(request);
    }

    pub(super) fn finish_marketplace_icon(&mut self, result: PluginArtworkResult, tx: &mut Tx) {
        self.plugins.marketplace.icon_pending.remove(&result.key);
        let Some((width, height, mut rgba)) = result.pixels else {
            self.remember_marketplace_icon_failure(result.key);
            return;
        };
        let monochrome = crate::plugins::artwork::normalize_monochrome_light_icon(&mut rgba);
        const MAX_CACHED_MARKETPLACE_ICONS: usize = 128;
        if self.plugins.marketplace.icons.contains_key(&result.key) {
            self.plugins
                .marketplace
                .icon_order
                .retain(|existing| existing != &result.key);
        }
        self.plugins.marketplace.icons.remove(&result.key);
        self.plugins.marketplace.icon_monochrome.remove(&result.key);
        while self.plugins.marketplace.icons.len() >= MAX_CACHED_MARKETPLACE_ICONS {
            let Some(oldest) = self.plugins.marketplace.icon_order.pop_front() else {
                break;
            };
            self.plugins.marketplace.icons.remove(&oldest);
            self.plugins.marketplace.icon_monochrome.remove(&oldest);
        }
        self.plugins
            .marketplace
            .icon_order
            .push_back(result.key.clone());
        if monochrome {
            self.plugins
                .marketplace
                .icon_monochrome
                .insert(result.key.clone());
        } else {
            self.plugins.marketplace.icon_monochrome.remove(&result.key);
        }
        self.plugins.marketplace.icon_failed.remove(&result.key);
        self.plugins
            .marketplace
            .icons
            .insert(result.key, Pixels::from_rgba(width, height, rgba));
        self.animate_if_enabled(tx);
    }

    pub fn finish_plugin_artwork(&mut self, result: PluginArtworkResult, tx: &mut Tx) {
        if result.lifecycle == ArtworkLifecycle::Marketplace {
            self.finish_marketplace_icon(result, tx);
            return;
        }
        if result.generation != self.plugins.artwork_generation {
            return;
        }
        self.plugins.artwork_pending.remove(&result.key);
        let Some((width, height, rgba)) = result.pixels else {
            const MAX_FAILED_ARTWORK: usize = 512;
            if self.plugins.artwork_failed.len() >= MAX_FAILED_ARTWORK {
                self.plugins.artwork_failed.clear();
            }
            self.plugins.artwork_failed.insert(result.key);
            return;
        };
        let entry_bytes = rgba.len();
        if entry_bytes > crate::app::PluginsState::MAX_CACHED_ARTWORK_BYTES {
            return;
        }
        if !self.plugins.insert_artwork(
            result.key,
            Pixels::from_rgba(width, height, rgba),
            entry_bytes,
        ) {
            return;
        }
        self.animate_if_enabled(tx);
    }
}
