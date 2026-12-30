use super::AppState;
use super::InvocationContext;
use super::LibAddMode;
use super::ListEntry;
use super::command_invocation_pattern;
use super::ctrl_char;
use super::snippet_invocation_pattern;
use crate::model::Action;
use crate::model::ClipFilter;
use crate::model::Notice;
use crate::model::PanelAction;
use crate::model::RowKind;
use crate::model::Scope;
use crate::platform::ClipboardCommand;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;
use std::collections::HashSet;

impl AppState {
    /// Active invocation-pattern argument context for the selected quicklink, parameterised
    /// script command, or parameterised snippet whose keyword begins the current query.
    pub fn invocation_context(&self) -> Option<InvocationContext> {
        let row = self.selected_row()?;
        let pattern_str = match row.kind {
            RowKind::Quicklink | RowKind::Command => {
                let command = self
                    .catalog
                    .data
                    .commands
                    .iter()
                    .find(|cmd| cmd.id == row.id)?;
                command_invocation_pattern(command)?
            }
            RowKind::Snippet => {
                let snippet = self
                    .catalog
                    .data
                    .snippets
                    .iter()
                    .find(|snippet| snippet.id == row.id)?;
                snippet_invocation_pattern(snippet)?
            }
            _ => return None,
        };
        let pattern = crate::quicklink::parse_pattern(pattern_str).ok()?;
        if !pattern.has_arguments() {
            return None;
        }
        let input = crate::quicklink::parse_input_with(&pattern, &self.search.query.text)?;
        let active = crate::quicklink::active_arg_index(
            &input,
            self.search.query.anchor,
            self.search.query.focus,
        );
        Some(InvocationContext {
            pattern,
            input,
            active,
        })
    }

    #[cfg(test)]
    pub fn quicklink_context(&self) -> Option<InvocationContext> {
        self.invocation_context()
    }

    #[cfg(test)]
    pub fn search_generation_for_test(&self) -> u64 {
        self.search.generation
    }

    /// Select an argument range in the query field (or position the caret for a missing value).
    pub fn focus_invocation_arg(&mut self, index: usize, tx: &mut Tx) -> bool {
        let Some(context) = self.invocation_context() else {
            return false;
        };
        let Some(range) = context.input.ranges.get(index).cloned() else {
            return false;
        };
        if range.is_empty() {
            let mut appended = false;
            if !self.search.query.text.is_empty()
                && !self.search.query.text.ends_with(char::is_whitespace)
            {
                self.search.query.text.push(' ');
                appended = true;
            }
            let end = self.search.query.text.len();
            self.search.query.anchor = end;
            self.search.query.focus = end;
            tx.focus("query", false);
            if appended {
                self.search.query.focused = true;
                self.on_query_changed(tx);
            }
            return true;
        }
        self.search.query.anchor = range.start;
        self.search.query.focus = range.end;
        tx.focus("query", false);
        true
    }

    /// `Tab` / `Shift+Tab` through the active invocation pattern's argument placeholders.
    pub fn cycle_invocation_arg(&mut self, backwards: bool, tx: &mut Tx) -> bool {
        let Some(context) = self.invocation_context() else {
            return false;
        };
        let count = context.pattern.placeholders.len();
        if count == 0 {
            return false;
        }
        let active = context.active.unwrap_or(0).min(count - 1);
        let first_missing = context.input.missing_index();
        let target = if backwards {
            if active > 0 {
                active - 1
            } else if first_missing.is_none() {
                count - 1
            } else {
                active
            }
        } else if let Some(missing) = first_missing {
            if active < missing {
                (active + 1).min(missing)
            } else {
                missing
            }
        } else {
            (active + 1) % count
        };
        self.focus_invocation_arg(target, tx)
    }

    /// Block launching an incomplete parameterised quicklink/script: focus its first missing
    /// argument, or move a fuzzy title match into the keyword's argument flow.
    pub(super) fn handle_incomplete_invocation_submit(&mut self, tx: &mut Tx) -> bool {
        let Some(row) = self.selected_row() else {
            return false;
        };
        let pattern_str = match row.kind {
            RowKind::Quicklink | RowKind::Command => {
                let Some(command) = self
                    .catalog
                    .data
                    .commands
                    .iter()
                    .find(|cmd| cmd.id == row.id)
                else {
                    return false;
                };
                let Some(pattern) = command_invocation_pattern(command) else {
                    return false;
                };
                pattern
            }
            RowKind::Snippet => {
                let Some(snippet) = self
                    .catalog
                    .data
                    .snippets
                    .iter()
                    .find(|snippet| snippet.id == row.id)
                else {
                    return false;
                };
                let Some(pattern) = snippet_invocation_pattern(snippet) else {
                    return false;
                };
                pattern
            }
            _ => return false,
        };
        let Ok(pattern) = crate::quicklink::parse_pattern(pattern_str) else {
            return false;
        };
        if !pattern.has_arguments() {
            return false;
        }
        if let Some(input) = crate::quicklink::parse_input_with(&pattern, &self.search.query.text) {
            if input.is_complete() {
                return false;
            }
            let missing = input.missing_index().unwrap_or(0);
            self.focus_invocation_arg(missing, tx);
            return true;
        }
        let text = format!("{} ", pattern.keyword);
        self.search.query = TextEdit::new(text);
        self.search.query.focused = true;
        self.search.query.anchor = self.search.query.text.len();
        self.search.query.focus = self.search.query.text.len();
        self.on_query_changed(tx);
        if self.invocation_context().is_some() {
            self.focus_invocation_arg(0, tx);
        } else {
            tx.focus("query", false);
        }
        true
    }

    pub(super) fn previous_row_id(&self) -> Option<String> {
        self.search
            .results
            .get(self.search.selected)
            .map(|row| row.id.clone())
    }

    pub(super) fn select_preserving_id(&mut self, previous_id: Option<String>) {
        if let Some(id) = previous_id
            && let Some(pos) = self.search.results.iter().position(|row| row.id == id)
        {
            self.search.selected = pos;
        }
        if self.search.selected >= self.search.results.len() {
            self.search.selected = self.search.results.len().saturating_sub(1);
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
        self.auto_close_panel_if_empty();
    }

    pub fn hover_index(&mut self, index: usize) {
        if !self.overlays.modal.is_open()
            && self.overlays.subview.is_none()
            && !self.overlays.panel_open
            && self.overlays.context_menu.is_none()
            && index < self.search.results.len()
            && self.search.selected != index
        {
            self.search.selected = index;
            self.scroll.preview.reset();
            self.refresh_panel_actions();
        }
    }

    pub fn hover_panel(&mut self, index: usize) {
        if self.overlays.panel_open
            && index < self.overlays.panel_actions.len()
            && self.overlays.panel_selected != index
        {
            self.overlays.panel_selected = index;
        }
    }

    /// Jump to the first row of the previous or next visible result section, wrapping at the
    /// ends. Returns `false` when there are fewer than two section groups (for example inside a
    /// dedicated scope or a single-section result list).
    pub fn move_section_selection(&mut self, delta: isize, tx: &mut Tx) -> bool {
        if self.overlays.subview.is_some()
            || self.overlays.modal.is_open()
            || self.overlays.panel_open
            || self.overlays.context_menu.is_some()
        {
            return false;
        }
        let mut starts = Vec::new();
        let mut after_header = false;
        for entry in &self.search.entries {
            match entry {
                ListEntry::Header { .. } => after_header = true,
                ListEntry::Row(index) if after_header => {
                    starts.push(*index);
                    after_header = false;
                }
                _ => {}
            }
        }
        if starts.len() < 2 {
            return false;
        }
        let current = starts
            .iter()
            .rposition(|&start| start <= self.search.selected)
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(starts.len() as isize) as usize;
        let target = starts[next];
        if target != self.search.selected {
            self.search.selected = target;
            self.scroll.preview.reset();
            self.refresh_panel_actions();
            tx.scroll_into_view(self.anchor_key(target));
        }
        true
    }

    pub(super) fn handle_emoji_picker_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let ctrl = ev.mods.ctrl || ev.mods.cmd;
        if ctrl_char(ev) == Some('p') {
            self.search.emoji_menu = None;
            self.run_panel_action(PanelAction::TogglePin, tx);
            return true;
        }
        if ctrl && ev.mods.shift && !ev.mods.alt {
            let ch = match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
                _ => None,
            };
            if let Some(ch) = ch {
                match ch.to_ascii_lowercase() {
                    'v' => {
                        self.search.emoji_menu = None;
                        self.run_panel_action(PanelAction::PasteEmoji, tx);
                        return true;
                    }
                    // Pin moved to plain Ctrl+P; keep the old chord from reaching the shared
                    // Action Panel pin shortcut in the emoji grid.
                    'p' => return true,
                    _ => {}
                }
            }
        }
        if let Some(dropdown) = self.search.emoji_menu {
            if let Some(ch) = ctrl_char(ev) {
                match ch {
                    't' => {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx);
                        return true;
                    }
                    'y' => {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Tone, tx);
                        return true;
                    }
                    _ => {
                        self.search.emoji_menu = None;
                        return false;
                    }
                }
            }
            if !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt {
                match &ev.key {
                    Key::Up => {
                        self.move_emoji_menu(-1);
                        return true;
                    }
                    Key::Down => {
                        self.move_emoji_menu(1);
                        return true;
                    }
                    Key::Home => {
                        self.search.emoji_menu_index = 0;
                        return true;
                    }
                    Key::End => {
                        self.search.emoji_menu_index =
                            self.emoji_menu_option_count(dropdown).saturating_sub(1);
                        return true;
                    }
                    Key::Enter => {
                        self.confirm_emoji_menu(tx);
                        return true;
                    }
                    Key::Escape => {
                        self.close_emoji_dropdown(tx);
                        return true;
                    }
                    Key::Left | Key::Right | Key::PageUp | Key::PageDown => {
                        // Close the dropdown without also moving the grid selection.
                        self.close_emoji_dropdown(tx);
                        return true;
                    }
                    _ => {}
                }
            }
            self.search.emoji_menu = None;
        }
        if let Some(ch) = ctrl_char(ev) {
            match ch {
                't' => {
                    self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Category, tx);
                    return true;
                }
                'y' => {
                    if self.search.emoji_tab == crate::emoji::EmojiTab::Emoji {
                        self.toggle_emoji_dropdown(crate::emoji::EmojiDropdown::Tone, tx);
                    }
                    return true;
                }
                _ => {}
            }
        }
        if ev.key == Key::Tab && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift {
            self.toggle_emoji_tab(tx);
            return true;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift {
            return false;
        }
        let direction = match &ev.key {
            Key::Left => "left",
            Key::Right => "right",
            Key::Up => "up",
            Key::Down => "down",
            Key::PageUp => "page_up",
            Key::PageDown => "page_down",
            Key::Home => "home",
            Key::End => "end",
            _ => return false,
        };
        let len = self.search.results.len();
        if len == 0 {
            return true;
        }
        if let Some((next, row)) = crate::emoji::move_grid_selection(
            self.search.selected,
            len,
            self.emoji_pinned_count(),
            self.emoji_grid_columns(),
            direction,
        ) {
            if next != self.search.selected {
                self.search.selected = next;
                self.refresh_panel_actions();
            }
            tx.scroll_into_view(format!("emoji-grid-row-{row}"));
        }
        true
    }

    pub fn move_selection(&mut self, delta: isize, tx: &mut Tx) {
        if self.overlays.subview.is_some() || self.overlays.modal.is_open() {
            return;
        }
        if self.overlays.panel_open {
            self.move_panel(delta, tx);
            return;
        }
        if self.overlays.context_menu.is_some() {
            self.move_context_menu(delta, tx);
            return;
        }
        let len = self.search.results.len();
        if len == 0 {
            return;
        }
        let next = (self.search.selected as isize + delta).rem_euclid(len as isize) as usize;
        self.search.selected = next;
        self.scroll.preview.reset();
        self.refresh_panel_actions();
        tx.scroll_into_view(self.anchor_key(next));
    }

    pub fn set_scope(&mut self, scope: Scope, tx: &mut Tx) {
        self.reset_panel_state();
        self.abort_script_view();
        if self.plugins.view.is_some() {
            self.plugins.view = None;
        }
        self.overlays.subview = None;
        if self.search.scope == scope {
            self.rebuild_entries();
            tx.focus("query", false);
            return;
        }
        let was_emoji = self.search.scope == Scope::Emoji;
        let is_emoji = scope == Scope::Emoji;
        let emoji_transition = was_emoji || is_emoji;
        if emoji_transition {
            // The emoji grid and list views share no geometry; land transitions in one frame
            // instead of animating across unrelated layouts (mirrors set_emoji_tab/category).
            tx.instant();
        }
        self.search.scope = scope;
        self.search.tab_switch_anim = !emoji_transition;
        self.search.selected = 0;
        self.overlays.notice = None;
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.settings_ui.library.mode = LibAddMode::None;
        self.cancel_capture_operations();
        self.reset_file_preview();
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        let sync_emoji = (self.visible || self.search.service.is_none())
            && (is_emoji
                || (was_emoji && scope == Scope::All && self.search.query.text.trim().is_empty()));
        if sync_emoji {
            self.recompute_sync(true);
        } else {
            if was_emoji {
                // Never leave stale ~2k emoji rows in `results` while an async scope switch runs;
                // body() leaves emoji_picker_view immediately and would mount them in results-list.
                self.search.results.clear();
                self.search.entries.clear();
            }
            self.recompute(true);
        }
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        if is_emoji {
            tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        }
        tx.focus("query", false);
    }

    pub fn set_clip_filter(&mut self, filter: ClipFilter, tx: &mut Tx) {
        self.reset_panel_state();
        if self.search.clip_filter == filter {
            self.search.query.focused = true;
            tx.focus("query", false);
            return;
        }
        self.search.query.focused = true;
        self.search.clip_filter = filter;
        self.search.tab_switch_anim = true;
        self.search.selected = 0;
        self.overlays.notice = None;
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.invalidate_snapshot();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn cycle_clip_filter(&mut self, tx: &mut Tx) {
        self.set_clip_filter(self.search.clip_filter.next(), tx);
    }

    #[cfg(test)]
    pub fn available_scopes(&self) -> Vec<Scope> {
        Scope::ALL.to_vec()
    }

    pub fn delete_selected_clip(&mut self, tx: &mut Tx) -> bool {
        if self.search.scope != Scope::Clipboard
            || self.overlays.panel_open
            || self.overlays.context_menu.is_some()
            || self.overlays.subview.is_some()
        {
            return false;
        }
        let Some(row) = self.search.results.get(self.search.selected) else {
            return false;
        };
        let id = match &row.action {
            Action::PasteClipboard { id, .. } => id.clone(),
            _ => return false,
        };
        if !self.clipboard.store.remove(&id) {
            return false;
        }
        self.evict_clip_icon(&id);
        self.overlays.panel_open = false;
        self.scroll.list.reset();
        self.host.clipboard_command(ClipboardCommand::Persist);
        self.overlays.notice = Some(Notice::success("Removed clipboard entry"));
        self.invalidate_snapshot();
        self.recompute(false);
        tx.scroll_into_view(self.anchor_key(self.search.selected));
        tx.focus("query", false);
        true
    }

    pub(super) fn evict_clip_icon(&mut self, id: &str) {
        self.clipboard.thumbs.remove(id);
        self.clipboard.thumb_order.retain(|existing| existing != id);
        if self
            .clipboard
            .preview
            .as_ref()
            .is_some_and(|(current, _)| current == id)
        {
            self.clipboard.preview = None;
        }
        for key in [format!("thumb:{id}"), format!("preview:{id}")] {
            self.clipboard.image_pending.remove(&key);
            self.clipboard.image_failed.remove(&key);
        }
    }

    pub(super) fn evict_all_clip_icons(&mut self) {
        self.clipboard.thumbs.clear();
        self.clipboard.thumb_order.clear();
        self.clipboard.preview = None;
        self.clipboard.image_pending.clear();
        self.clipboard.image_failed.clear();
    }

    pub(super) fn prune_clip_icons(&mut self) {
        let live: HashSet<String> = self
            .clipboard
            .store
            .read()
            .entries
            .iter()
            .filter(|clip| clip.kind == crate::model::ClipKind::Image)
            .map(|clip| clip.id.clone())
            .collect();
        self.clipboard.thumbs.retain(|id, _| live.contains(id));
        self.clipboard.thumb_order.retain(|id| live.contains(id));
        if self
            .clipboard
            .preview
            .as_ref()
            .is_some_and(|(id, _)| !live.contains(id))
        {
            self.clipboard.preview = None;
        }
        let id_live = |key: &str| key.split_once(':').is_some_and(|(_, id)| live.contains(id));
        self.clipboard.image_pending.retain(|key| id_live(key));
        self.clipboard.image_failed.retain(|key| id_live(key));
    }

    // ---- Plugin views ------------------------------------------------------------------------
}
