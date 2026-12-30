use super::AppState;
use crate::model::SubView;
use crate::plugins::PluginHostRequest;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::rpc::FormSubmittedParams;
use std::collections::BTreeMap;

impl AppState {
    /// Keep the text-field edit models in sync with the active FormView entry.
    pub(crate) fn sync_plugin_form_edits(&mut self) {
        use runecall_plugin_proto::ui::{FormFieldKind, View};

        let mut next = BTreeMap::new();
        if let Some(view) = self.plugins.view.as_ref()
            && let Some(entry) = view.top()
            && let View::Form(form) = &entry.view
        {
            for field in &form.fields {
                let value = match &field.kind {
                    FormFieldKind::Text { value, .. }
                    | FormFieldKind::Password { value, .. }
                    | FormFieldKind::TextArea { value, .. } => entry
                        .form_values
                        .get(&field.id)
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| value.clone()),
                    FormFieldKind::Checkbox { .. } | FormFieldKind::Dropdown { .. } => continue,
                };
                let mut edit = TextEdit::new(value);
                if let Some(old) = view.form_edits.get(&field.id)
                    && old.text == edit.text
                {
                    edit.focused = old.focused;
                    edit.anchor = old.anchor.min(edit.text.len());
                    edit.focus = old.focus.min(edit.text.len());
                }
                if matches!(&field.kind, FormFieldKind::Password { .. }) {
                    edit = edit.secure();
                }
                next.insert(field.id.clone(), edit);
            }
        }
        if let Some(view) = self.plugins.view.as_mut() {
            view.form_edits = next;
        }
    }

    pub fn on_plugin_form_field_changed(&mut self, field_id: &str, tx: &mut Tx) {
        let Some(text) = self
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.form_edits.get(field_id))
            .map(|edit| edit.text.clone())
        else {
            return;
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.set_form_value(field_id, serde_json::Value::String(text));
        }
        self.animate_if_enabled(tx);
    }
    /// Focus key to restore when the plugin action drawer closes: the control that held
    /// keyboard focus before the drawer opened. Model focus flags are authoritative for
    /// bound text inputs (query and form fields); tx.focused() covers element-only controls.
    pub(super) fn plugin_drawer_return_focus_key(&self, tx: &Tx) -> Option<String> {
        if self.search.query.focused {
            return Some("query".to_owned());
        }
        if let Some(view) = self.plugins.view.as_ref()
            && let Some(entry) = view.top()
            && let runecall_plugin_proto::ui::View::Form(form) = &entry.view
        {
            for field in &form.fields {
                if view
                    .form_edits
                    .get(&field.id)
                    .is_some_and(|edit| edit.focused)
                {
                    return Some(crate::plugin_view::plugin_form_control_key(field));
                }
            }
        }
        // Element-only controls fall back to the framework's focused key; unkeyed
        // elements report fragile "#n" sibling-index pseudo-keys, which must not be
        // recorded as a restore target.
        tx.focused()
            .filter(|key| !key.starts_with('#'))
            .map(str::to_owned)
    }

    /// Index of the form field whose control key matches, for exact-field restoration.
    pub(super) fn plugin_form_field_index_for_key(&self, key: &str) -> Option<usize> {
        let entry = self.plugins.view.as_ref()?.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields
            .iter()
            .position(|field| crate::plugin_view::plugin_form_control_key(field) == key)
    }

    /// Return keyboard focus to a control key, re-asserting the model focus flags that
    /// Rune text inputs bind to so the requested control wins deterministically.
    pub(super) fn restore_plugin_focus_key(&mut self, key: &str, tx: &mut Tx) {
        self.search.query.focused = key == "query";
        if let Some(view) = self.plugins.view.as_mut() {
            for edit in view.form_edits.values_mut() {
                edit.focused = false;
            }
            if let Some(field_id) = key.strip_prefix("plugin-form-input-")
                && let Some(edit) = view.form_edits.get_mut(field_id)
            {
                edit.focused = true;
            }
        }
        if let Some(index) = self.plugin_form_field_index_for_key(key)
            && let Some(entry) = self.plugins.view.as_mut().and_then(|view| view.top_mut())
        {
            entry.form_focus_index = index;
        }
        tx.focus(key, false);
    }

    /// Index of the form field currently holding model focus, for exact-field restoration.
    pub(super) fn focused_plugin_form_field_index(&self) -> Option<usize> {
        let view = self.plugins.view.as_ref()?;
        let entry = view.top()?;
        let runecall_plugin_proto::ui::View::Form(form) = &entry.view else {
            return None;
        };
        form.fields.iter().position(|field| {
            view.form_edits
                .get(&field.id)
                .is_some_and(|edit| edit.focused)
        })
    }
    pub(super) fn plugin_view_is_form(&self) -> bool {
        self.plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .is_some_and(|entry| matches!(entry.view, runecall_plugin_proto::ui::View::Form(_)))
    }

    /// Active plugin forms (such as API key or OAuth setup flows) survive hide/reopen so the
    /// user can switch to a browser to copy a token or open a dashboard link without losing progress.
    pub(super) fn plugin_form_preserved_across_hide(&self) -> bool {
        self.overlays.subview == Some(SubView::Plugin) && self.plugin_view_is_form()
    }

    pub fn invoke_plugin_form_action(
        &mut self,
        action: runecall_plugin_proto::ui::Action,
        tx: &mut Tx,
    ) {
        self.execute_plugin_action(action, "", tx);
    }

    pub(super) fn plugin_form_field_target(
        &self,
        index: usize,
    ) -> Option<(String, Option<String>)> {
        self.plugins
            .view
            .as_ref()
            .and_then(|view| view.top())
            .and_then(|entry| match &entry.view {
                runecall_plugin_proto::ui::View::Form(form) => form
                    .fields
                    .get(index)
                    .map(|field| {
                        (
                            crate::plugin_view::plugin_form_control_key(field),
                            Some(format!("plugin-form-field-{}", field.id)),
                        )
                    })
                    .or_else(|| Some(("plugin-form-submit".to_owned(), None))),
                _ => None,
            })
    }

    /// Re-assert model focus flags so the requested control wins over any stale flag.
    pub(super) fn apply_plugin_form_control_focus(&mut self, control_key: &str) {
        self.search.query.focused = false;
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        for edit in view.form_edits.values_mut() {
            edit.focused = false;
        }
        if let Some(field_id) = control_key.strip_prefix("plugin-form-input-")
            && let Some(edit) = view.form_edits.get_mut(field_id)
        {
            edit.focused = true;
        }
    }

    pub(super) fn focus_plugin_form_field(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.action_took_focus = true;
        }
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus(&control_key, false);
    }

    /// Deferred variant for re-show paths where the form controls remount on a later commit:
    /// a plain tx.focus ask is dropped when the element is not yet presented.
    pub(super) fn focus_plugin_form_field_when_shown(&mut self, index: usize, tx: &mut Tx) {
        let Some((control_key, block_key)) = self.plugin_form_field_target(index) else {
            return;
        };
        self.apply_plugin_form_control_focus(&control_key);
        if let Some(block_key) = block_key {
            tx.scroll_into_view(block_key);
        }
        tx.focus_when_shown(&control_key, false);
    }

    pub(super) fn submit_plugin_form(&mut self, tx: &mut Tx) {
        let values = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            match view.validate_form() {
                Ok(values) => values,
                Err(index) => {
                    self.focus_plugin_form_field(index, tx);
                    self.animate_if_enabled(tx);
                    return;
                }
            }
        };
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host
            .plugin_request(PluginHostRequest::EventFormSubmitted {
                plugin_id,
                session_id,
                generation,
                params: FormSubmittedParams {
                    command_id,
                    view_id,
                    values,
                },
            });
    }
}
