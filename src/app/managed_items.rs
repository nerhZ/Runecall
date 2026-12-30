use super::AppState;
use super::ManagedItemList;
use crate::model::Notice;
use rune::Tx;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

impl AppState {
    /// Known items for the Hidden & Pinned manager: (id, label, pinned, hidden).
    pub fn managed_items(&self) -> ManagedItemList {
        if let Some(cached) = self
            .catalog
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .items
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut out: Vec<(String, String, bool, bool)> = Vec::new();
        let mut emitted: HashSet<String> = HashSet::new();
        let mut push = |id: String, label: String| {
            if emitted.insert(id.clone()) {
                let pinned = self.local.is_pinned(&id);
                let hidden = self.local.is_hidden(&id);
                out.push((id, label, pinned, hidden));
            }
        };
        for app in &self.catalog.data.apps {
            if self.local.is_pinned(&app.id) || self.local.is_hidden(&app.id) {
                push(app.id.clone(), app.name.clone());
            }
        }
        for command in &self.catalog.data.commands {
            if self.local.is_pinned(&command.id) || self.local.is_hidden(&command.id) {
                push(command.id.clone(), command.name.clone());
            }
        }
        for snippet in &self.catalog.data.snippets {
            if self.local.is_pinned(&snippet.id) || self.local.is_hidden(&snippet.id) {
                push(snippet.id.clone(), snippet.name.clone());
            }
        }
        for clip in &self.clipboard.store.read().entries {
            if self.local.is_pinned(&clip.id) || self.local.is_hidden(&clip.id) {
                push(clip.id.clone(), clip.collapsed(48));
            }
        }
        for window in &self.catalog.windows {
            let id = window.id();
            if self.local.is_pinned(&id) || self.local.is_hidden(&id) {
                push(id, window.title.clone());
            }
        }
        // Pinned/hidden indexed files are few; derive their labels from their IDs instead of
        // scanning every entry in the 20k-file index on each render.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if let Some(path) = id.strip_prefix("file:") {
                let label = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or(path)
                    .to_owned();
                push(id.clone(), label);
            } else if let Some(item) = id.strip_prefix("emoji:").and_then(crate::emoji::item_by_id)
            {
                push(id.clone(), format!("{} {}", item.ch, item.name));
            }
        }
        drop(push);
        // Include any orphaned IDs (e.g., deleted/renamed items or closed windows) so users can
        // always unhide/unpin them.
        for id in self.local.pinned.iter().chain(self.local.hidden.iter()) {
            if !emitted.contains(id) {
                let pinned = self.local.is_pinned(id);
                let hidden = self.local.is_hidden(id);
                emitted.insert(id.clone());
                out.push((id.clone(), id.clone(), pinned, hidden));
            }
        }
        let items = Arc::new(out);
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.items {
            Arc::clone(existing)
        } else {
            cache.items = Some(Arc::clone(&items));
            items
        }
    }

    /// Unhide/unpin an item from the Hidden & Pinned manager.
    pub fn unhide_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.hidden.iter().any(|h| h == id) {
            self.local.toggle_hidden(id);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::success("Visible in results again")), tx);
        }
    }

    pub fn unpin_item(&mut self, id: &str, tx: &mut Tx) {
        if self.local.pinned.iter().any(|p| p == id) {
            self.local.toggle_pin(id);
            self.clipboard.store.set_pinned(&self.local.pinned);
            self.persist_local();
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(Some(Notice::info("Unpinned")), tx);
        }
    }
}
