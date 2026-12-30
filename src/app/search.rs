use super::AppState;
use crate::plugins::DiscoveredPlugin;
use crate::search::MAX_ROWS;
use crate::search::SearchOptions;
use crate::search::SearchSnapshot;
use std::collections::HashMap;
use std::sync::Arc;

impl AppState {
    pub fn invalidate_snapshot(&mut self) {
        self.search.snapshot_dirty = true;
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        cache.aliases = None;
        cache.items = None;
    }

    pub(super) fn search_options(&self) -> SearchOptions {
        SearchOptions {
            include_noise: self.settings.include_start_menu_noise,
            web_fallback: self.settings.web_fallback,
            run_command_fallback: self.settings.run_command_fallback,
        }
    }

    pub(super) fn build_snapshot(&mut self) -> Arc<SearchSnapshot> {
        if !self.search.snapshot_dirty
            && let Some(snapshot) = &self.search.snapshot
        {
            return Arc::clone(snapshot);
        }
        let clips = self.clipboard.store.read().entries.clone();
        #[cfg(test)]
        {
            self.search.snapshot_builds += 1;
        }
        let enabled_plugins: Vec<DiscoveredPlugin> = self.enabled_plugins();
        let plugin_indices: HashMap<_, _> = self
            .plugins
            .indices
            .iter()
            .filter(|(plugin_id, _)| {
                crate::plugins::plugin_enabled(plugin_id, &self.local.disabled_plugins)
            })
            .map(|(plugin_id, entries)| (plugin_id.clone(), entries.clone()))
            .collect();
        let snapshot = Arc::new(SearchSnapshot {
            catalog: self.catalog.data.clone(),
            windows: self.catalog.windows.clone(),
            clipboard: clips,
            usage: self.usage.clone(),
            paused: self.clipboard.paused,
            now: self.now,
            max_rows: MAX_ROWS,
            pinned: self.local.pinned.clone(),
            hidden: self.local.hidden.clone(),
            aliases: self.local.aliases.clone(),
            clip_filter: self.search.clip_filter,
            eval_history: self.eval.history.entries.clone(),
            currency: self.eval.currency.clone(),
            eval_config: self.settings.evaluation.clone(),
            locale: self.eval.locale.clone(),
            live_eval: self.eval.live.clone(),
            options: self.search_options(),
            files: Arc::clone(&self.files.index.entries),
            timers: self.timers.data.clone(),
            brightness: self.system.brightness.clone(),
            system_status: self.system.status.clone(),
            audio: self.system.audio.clone(),
            media: self.system.media.clone(),
            paste_stack: self.local.paste_stack.clone(),
            emoji_tab: self.search.emoji_tab,
            emoji_category: self.search.emoji_category,
            emoticon_category: self.search.emoticon_category,
            emoji_skin_tone: self.local.emoji_skin_tone,
            view_keywords: self.local.view_keywords.clone(),
            plugin_keywords: self.local.plugin_keywords.clone(),
            plugins: enabled_plugins,
            plugin_indices,
        });
        self.search.snapshot = Some(Arc::clone(&snapshot));
        self.search.snapshot_dirty = false;
        snapshot
    }
}
