use super::AppState;
use super::ManagedAliasList;
use crate::model::Modal;
use crate::model::Notice;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;
use std::collections::HashMap;
use std::sync::Arc;

impl AppState {
    pub fn handle_alias_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::SetAlias { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_set_alias(tx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn focus_after_alias_close(&mut self, id: Option<&str>, tx: &mut Tx) {
        if let Some(key) = self.overlays.alias_opener_key.take() {
            let target = if let Some(index) = key
                .strip_prefix("alias-edit-")
                .and_then(|suffix| suffix.parse::<usize>().ok())
            {
                let len = self.managed_aliases().len();
                if len == 0 {
                    "settings-tab-aliases".to_owned()
                } else {
                    format!("alias-edit-{}", index.min(len - 1))
                }
            } else if self.managed_aliases().is_empty() && key.starts_with("hotkeys-alias-edit-") {
                "hotkey-main-record".to_owned()
            } else {
                key
            };
            tx.focus_when_shown(target, true);
            return;
        }
        if self.in_settings_window(tx) {
            let still_visible = id.is_some_and(|id| {
                self.applications_visible_indices().iter().any(|&index| {
                    self.catalog
                        .data
                        .apps
                        .get(index)
                        .is_some_and(|app| app.id == id)
                })
            });
            let key = if still_visible {
                crate::model::application_control_key("alias", id.unwrap_or_default())
            } else {
                "applications-search".to_owned()
            };
            tx.focus_when_shown(key, true);
        } else {
            tx.focus("query", false);
        }
    }

    pub fn confirm_set_alias(&mut self, tx: &mut Tx) {
        let Modal::SetAlias { id, label } = self.overlays.modal.clone() else {
            return;
        };
        let saved = self.local.set_alias(&id, &self.overlays.alias_draft.text);
        self.persist_local();
        self.overlays.modal = Modal::None;
        self.invalidate_snapshot();
        self.refresh_applications_visible();
        self.recompute(false);
        self.set_notice_for_tx(
            Some(match saved {
                Some(alias) => Notice::success(format!("Alias \"{alias}\" set for {label}")),
                None => Notice::info(format!("Cleared alias for {label}")),
            }),
            tx,
        );
        self.focus_after_alias_close(Some(&id), tx);
    }

    pub fn clear_alias(&mut self, tx: &mut Tx) {
        self.overlays.alias_draft = TextEdit::new("");
        self.confirm_set_alias(tx);
    }

    pub fn handle_view_keyword_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::SetViewKeyword { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_set_view_keyword(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_set_view_keyword(&mut self, tx: &mut Tx) {
        let Modal::SetViewKeyword { scope } = self.overlays.modal.clone() else {
            return;
        };
        let label = scope.view_title().unwrap_or(scope.label());
        let raw = self.overlays.view_keyword_draft.text.trim();
        if raw.is_empty() {
            self.local.view_keywords.remove(scope.key());
            self.overlays.view_keyword_error = None;
            self.persist_local();
            self.overlays.modal = Modal::None;
            self.invalidate_snapshot();
            self.recompute(false);
            self.set_notice_for_tx(
                Some(Notice::info(format!(
                    "{label} keyword reset to {}",
                    scope.view_keyword()
                ))),
                tx,
            );
            self.focus_after_alias_close(None, tx);
            return;
        }
        let keyword = match crate::model::clean_view_keyword(raw) {
            Ok(keyword) => keyword,
            Err(err) => {
                self.overlays.view_keyword_error = Some(err.to_owned());
                tx.focus("view-keyword-input", false);
                return;
            }
        };
        if let Some(other) =
            crate::model::view_keyword_conflict(scope, &keyword, &self.local.view_keywords)
        {
            self.overlays.view_keyword_error = Some(format!(
                "\"{keyword}\" is already used by {}",
                other.view_title().unwrap_or(other.label())
            ));
            tx.focus("view-keyword-input", false);
            return;
        }
        if keyword == scope.view_keyword() {
            self.local.view_keywords.remove(scope.key());
        } else {
            self.local
                .view_keywords
                .insert(scope.key().to_owned(), keyword.clone());
        }
        self.overlays.view_keyword_error = None;
        self.persist_local();
        self.overlays.modal = Modal::None;
        self.invalidate_snapshot();
        self.recompute(false);
        self.set_notice_for_tx(
            Some(Notice::success(format!(
                "{label} keyword set to \"{keyword}\""
            ))),
            tx,
        );
        self.focus_after_alias_close(None, tx);
    }

    pub fn clear_view_keyword(&mut self, tx: &mut Tx) {
        self.overlays.view_keyword_draft = TextEdit::new("");
        self.confirm_set_view_keyword(tx);
    }

    // ---- Catalogue / config reloads ----------------------------------------------------------
    pub fn remove_alias(&mut self, id: &str) {
        if self.local.aliases.remove(id).is_some() {
            self.persist_local();
            self.invalidate_snapshot();
            self.refresh_applications_visible();
            self.recompute(false);
            self.settings_ui.notice = Some(Notice::info("Removed alias"));
        }
    }

    pub fn managed_aliases(&self) -> ManagedAliasList {
        if let Some(cached) = self
            .catalog
            .managed_lists_cache
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .aliases
            .as_ref()
        {
            return Arc::clone(cached);
        }
        let mut labels: HashMap<&str, &str> = HashMap::new();
        for app in &self.catalog.data.apps {
            labels.insert(app.id.as_str(), app.name.as_str());
        }
        for command in &self.catalog.data.commands {
            labels.insert(command.id.as_str(), command.name.as_str());
        }
        for snippet in &self.catalog.data.snippets {
            labels.insert(snippet.id.as_str(), snippet.name.as_str());
        }
        let aliases = Arc::new(
            self.local
                .aliases
                .iter()
                .map(|(id, alias)| {
                    let label = labels
                        .get(id.as_str())
                        .map(|label| (*label).to_owned())
                        .unwrap_or_else(|| id.clone());
                    (id.clone(), alias.clone(), label)
                })
                .collect::<Vec<_>>(),
        );
        let mut cache = self
            .catalog
            .managed_lists_cache
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if let Some(existing) = &cache.aliases {
            Arc::clone(existing)
        } else {
            cache.aliases = Some(Arc::clone(&aliases));
            aliases
        }
    }
}
