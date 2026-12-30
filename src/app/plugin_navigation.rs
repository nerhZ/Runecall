use super::AppState;
use crate::plugins::PluginHostRequest;
use rune::TextEdit;
use rune::Tx;
use runecall_plugin_proto::rpc::LoadMoreParams;
use runecall_plugin_proto::rpc::SearchChangedParams;
use runecall_plugin_proto::rpc::SelectionChangedParams;

impl AppState {
    pub(super) fn clear_plugin_query(&mut self, tx: &mut Tx) {
        let query = String::new();
        let request = {
            let Some(view) = self.plugins.view.as_mut() else {
                return;
            };
            let Some(entry) = view.top_mut() else {
                return;
            };
            entry.query.clear();
            entry.selected_index = 0;
            entry.scroll.restart();
            if entry.client_filtering() {
                None
            } else {
                let view_id = entry.view_id().to_owned();
                let filter_id = entry.filter_id();
                view.generation = view.generation.wrapping_add(1);
                view.loading = true;
                Some((
                    view.plugin_id.clone(),
                    view.command_id.clone(),
                    view_id,
                    filter_id,
                    view.session_id,
                    view.generation,
                ))
            }
        };
        let focused = self.search.query.focused;
        let mut edit = TextEdit::new("");
        edit.focused = focused;
        self.search.query = edit;
        if let Some((plugin_id, command_id, view_id, filter_id, session_id, generation)) = request {
            self.host
                .plugin_request(PluginHostRequest::EventSearchChanged {
                    plugin_id,
                    session_id,
                    generation,
                    debounce: false,
                    params: SearchChangedParams {
                        command_id,
                        view_id,
                        query,
                        filter_id,
                    },
                });
        } else {
            self.queue_plugin_view_artwork();
        }
        self.animate_if_enabled(tx);
    }

    pub fn pop_plugin_level(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.pop();
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.context_menu = None;
        view.context_menu_scroll_fades = crate::app::ScrollFades::default();
        view.context_menu_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.search.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    pub(super) fn pop_plugin_to_root(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        if view.stack.len() <= 1 {
            self.exit_plugin_view(tx);
            return;
        }
        let popped_view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.stack.truncate(1);
        view.refresh_loading_from_top();
        let active_view_id = view.active_view_id().unwrap_or_default().to_owned();
        let query = view
            .top()
            .map(|entry| entry.query.clone())
            .unwrap_or_default();
        view.action_panel_open = false;
        view.action_panel_index = 0;
        view.action_panel_return_focus = None;
        view.context_menu = None;
        view.context_menu_scroll_fades = crate::app::ScrollFades::default();
        view.context_menu_return_focus = None;
        view.pending_confirm = None;
        view.generation = view.generation.wrapping_add(1);
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.set_plugin_query_text(&query);
        self.sync_plugin_form_edits();
        if self.plugin_view_is_form() {
            self.focus_plugin_form_field(0, tx);
        } else {
            self.search.query.focused = true;
            tx.focus("query", false);
        }
        self.host.plugin_request(PluginHostRequest::EventNavPopped {
            plugin_id,
            session_id,
            generation,
            params: runecall_plugin_proto::rpc::NavPoppedParams {
                command_id,
                popped_view_id,
                active_view_id,
            },
        });
        self.animate_if_enabled(tx);
        self.queue_plugin_view_artwork();
    }

    pub(super) fn bump_plugin_generation(&mut self) -> Option<(String, String, String, u64, u64)> {
        let view = self.plugins.view.as_mut()?;
        view.pending_status_action_id = None;
        if let Some(entry) = view.top_mut() {
            entry.auto_loading = false;
        }
        let view_id = view.active_view_id().unwrap_or_default().to_owned();
        view.generation = view.generation.wrapping_add(1);
        Some((
            view.plugin_id.clone(),
            view.command_id.clone(),
            view_id,
            view.session_id,
            view.generation,
        ))
    }

    pub(super) fn send_plugin_selection_changed(&mut self) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let item_id = view.selected_item_id();
        let Some(view_id) = view.active_view_id().map(str::to_owned) else {
            return;
        };
        if item_id.is_empty() {
            return;
        }
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.host
            .plugin_request(PluginHostRequest::EventSelectionChanged {
                plugin_id,
                session_id,
                generation,
                params: SelectionChangedParams {
                    command_id,
                    view_id,
                    item_id,
                },
            });
    }

    pub(super) fn plugin_selected_anchor_key(&self) -> Option<String> {
        let view = self.plugins.view.as_ref()?;
        let entry = view.top()?;
        if view.selected_is_load_more() {
            return Some(if entry.is_grid() {
                "plugin-grid-load-more".to_owned()
            } else {
                "plugin-load-more".to_owned()
            });
        }
        match &entry.view {
            runecall_plugin_proto::ui::View::List(_) => {
                Some(format!("plugin-list-item-{}", entry.selected_index))
            }
            runecall_plugin_proto::ui::View::Grid(grid) => {
                let columns = crate::plugins::ui_state::effective_grid_columns(grid.columns);
                let ranges = entry.grid_section_ranges();
                for &(_, start, count) in ranges.iter() {
                    if entry.selected_index >= start && entry.selected_index < start + count {
                        let row_start =
                            start + ((entry.selected_index - start) / columns) * columns;
                        return Some(format!("plugin-grid-row-{row_start}"));
                    }
                }
                None
            }
            runecall_plugin_proto::ui::View::Detail(_)
            | runecall_plugin_proto::ui::View::Form(_) => None,
        }
    }

    pub(super) fn move_plugin_selection(
        &mut self,
        delta_row: isize,
        delta_col: isize,
        tx: &mut Tx,
    ) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        let grid = view.top().is_some_and(|entry| entry.is_grid());
        if grid {
            view.move_grid_selection(delta_row, delta_col);
        } else {
            view.move_vertical_selection(delta_row);
        }
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll.restart();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn jump_plugin_section(&mut self, delta: isize, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let before = view.top().map(|entry| entry.selected_index);
        view.jump_section_selection(delta);
        let after = view.top().map(|entry| entry.selected_index);
        if before != after {
            if let Some(entry) = view.top_mut() {
                entry.split_detail_scroll.restart();
            }
            tx.scroll_to_instant("plugin-split-detail-scroll", 0.0, 0.0);
            if let Some(key) = self.plugin_selected_anchor_key() {
                tx.scroll_into_view(key);
            }
            self.send_plugin_selection_changed();
            self.queue_plugin_view_artwork();
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn request_plugin_load_more(&mut self, tx: &mut Tx) {
        let Some(view) = self.plugins.view.as_mut() else {
            return;
        };
        let Some(entry) = view.top() else {
            return;
        };
        if !entry.has_more() {
            return;
        }
        let cursor = entry.next_cursor();
        let view_id = entry.view_id().to_owned();
        view.generation = view.generation.wrapping_add(1);
        view.loading = true;
        let session_id = view.session_id;
        let generation = view.generation;
        let plugin_id = view.plugin_id.clone();
        let command_id = view.command_id.clone();
        self.animate_if_enabled(tx);
        self.host.plugin_request(PluginHostRequest::EventLoadMore {
            plugin_id,
            session_id,
            generation,
            params: LoadMoreParams {
                command_id,
                view_id,
                cursor,
            },
        });
    }
}
