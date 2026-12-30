use super::AppState;
use super::alt_result_index;
use super::ctrl_char;
use super::ctrl_space_shortcut;
use super::new_entry_shortcut;
use super::panel_shortcut_action;
use super::paste_files_shortcut;
use crate::eval::live::weather;
use crate::model::Action;
use crate::model::Modal;
use crate::model::PanelAction;
use crate::model::Scope;
use crate::model::SubView;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    /// Called by the native worker after it persists the store (and cleans orphaned images).
    pub fn on_clipboard_changed(&mut self) {
        self.prune_clip_icons();
        self.ensure_clipboard_ocr();
        self.scroll.list.reset();
        self.invalidate_snapshot();
        if self.visible {
            self.recompute(false);
        }
    }

    /// Replace the query from tests, fixtures, or shortcut commands.
    pub fn set_query_text(&mut self, text: &str) {
        if let Some((plugin_id, command_id, _title, query)) = self.plugin_command_for_prefix(text) {
            self.open_plugin_command_without_tx(plugin_id, command_id, query);
            return;
        }
        let focused = self.search.query.focused;
        self.search.query = TextEdit::new(text);
        self.search.query.focused = focused;
        self.overlays.notice = None;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.abort_script_view();
        self.overlays.subview = None;
        self.search.tab_switch_anim = false;
        self.hotkeys.recording = None;
        self.files.browser.multi_selected.clear();
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.invalidate_snapshot();
        self.maybe_schedule_live_eval();
        self.recompute(true);
    }

    /// Rebuild rows and panel actions after fixture mutation.
    pub fn refresh_overlays(&mut self) {
        self.rebuild_entries();
        self.refresh_panel_actions();
        self.auto_close_panel_if_empty();
    }

    // ---- Keyboard routing --------------------------------------------------------------------

    /// Key handler for the query input. Returns true when the key was consumed.
    pub fn handle_query_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.hotkeys.recording.is_some() {
            return self.handle_hotkey_record_key(ev, tx);
        }
        if self.overlays.modal.is_open() {
            return false;
        }
        if self.overlays.panel_open {
            return self.handle_panel_filter_key(ev, tx);
        }
        if self.overlays.context_menu.is_some() {
            return self.handle_context_menu_key(ev, tx);
        }
        if self.search.scope == Scope::Emoji
            && self.overlays.subview.is_none()
            && self.handle_emoji_picker_key(ev, tx)
        {
            return true;
        }
        if self.overlays.subview == Some(SubView::ScreenOcr)
            && (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.shift
            && ev.key == Key::Enter
        {
            self.copy_screen_ocr_text(tx);
            return true;
        }
        if self.overlays.subview == Some(SubView::Plugin) && self.handle_plugin_key(ev, tx) {
            return true;
        }
        if self.overlays.subview == Some(SubView::Weather) {
            if self.handle_weather_shortcut(ev, tx) {
                return true;
            }
            if ev.key == Key::Tab && !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && !ev.mods.shift
            {
                let unit = if self.weather_display_imperial() {
                    weather::WeatherUnit::Celsius
                } else {
                    weather::WeatherUnit::Fahrenheit
                };
                self.set_weather_unit(unit, tx);
                return true;
            }
            if ev.key == Key::Escape {
                if self.weather_search_active() {
                    self.clear_weather_city_search(tx);
                } else {
                    self.handle_escape(tx);
                }
                return true;
            }
            if !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
                && matches!(ev.key, Key::Up | Key::Down)
                && !self.weather.search_results.is_empty()
            {
                self.move_weather_search(if ev.key == Key::Up { -1 } else { 1 }, tx);
                return true;
            }
        }
        if self.overlays.subview.is_some() {
            if ev.key == Key::Escape {
                self.handle_escape(tx);
                return true;
            }
            if let Some(ch) = ctrl_char(ev)
                && ch == ','
            {
                self.toggle_settings(tx);
                return true;
            }
            if self.handle_color_palette_key(ev, tx) {
                return true;
            }
            return false;
        }
        if !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
            && matches!(&ev.key, Key::Text(text) if text == " ")
            && self.weather_space_opens_view()
        {
            self.open_weather_view(tx);
            return true;
        }
        // Alt+1..9 opens the corresponding numbered result directly. Action Drawer, modals,
        // subviews, and the Emoji grid keep their own keyboard models.
        if let Some(index) = alt_result_index(ev) {
            if self.search.scope != Scope::Emoji && index < self.search.results.len() {
                self.activate_index(index, tx);
            }
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && (ev.key == Key::Left || ev.key == Key::Right)
            && self.overlays.subview.is_none()
            && self.navigate_path_history(ev.key == Key::Right, tx)
        {
            return true;
        }
        if ev.mods.alt
            && ev.key == Key::Up
            && self.overlays.subview.is_none()
            && self.overlays.modal == Modal::None
            && self.browse_parent_folder(tx)
        {
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && self.overlays.subview.is_none()
            && (ev.key == Key::Up || ev.key == Key::Down)
        {
            self.move_section_selection(if ev.key == Key::Up { -1 } else { 1 }, tx);
            return true;
        }
        if let Some(kind) = new_entry_shortcut(ev) {
            self.start_create_entry(kind, tx);
            return true;
        }
        if ctrl_space_shortcut(ev) && self.toggle_multi_select(tx) {
            return true;
        }
        if paste_files_shortcut(ev)
            && self.path_browse_dir().is_some()
            && self.files.browser.clipboard.is_some()
        {
            self.paste_file_clipboard(tx);
            return true;
        }
        if ev.key == Key::Right
            && !(ev.mods.ctrl || ev.mods.cmd || ev.mods.alt || ev.mods.shift)
            && self.search.query.anchor == self.search.query.focus
            && (self.search.query.text.is_empty()
                || self.search.query.focus == self.search.query.text.len())
            && self.selected_row().is_some()
            && self.open_panel(tx)
        {
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if let Some(ch) = ctrl_char(ev) {
            match ch {
                'k' => {
                    self.open_panel(tx);
                    return true;
                }
                'n' => {
                    self.move_selection(1, tx);
                    return true;
                }
                'p' => {
                    self.move_selection(-1, tx);
                    return true;
                }
                't' if self.search.scope == Scope::Clipboard => {
                    self.cycle_clip_filter(tx);
                    return true;
                }
                ',' => {
                    self.toggle_settings(tx);
                    return true;
                }
                '/' | '?' => {
                    self.open_guide(tx);
                    return true;
                }
                _ => {}
            }
        }
        // Shifted Ctrl combos map to Action Panel shortcuts (for example Ctrl+Shift+P to pin,
        // Ctrl+Shift+Enter to run as admin or copy extracted image text) instead of triggering
        // plain Ctrl actions.
        if (ev.mods.ctrl || ev.mods.cmd)
            && ev.mods.shift
            && let Some(action) = panel_shortcut_action(ev, &self.overlays.panel_actions)
        {
            self.run_panel_action(action, tx);
            return true;
        }
        // Never let an unmatched shifted Ctrl+Enter fall through to plain submit.
        if (ev.mods.ctrl || ev.mods.cmd) && ev.mods.shift && ev.key == Key::Enter {
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.shift {
            match ev.key {
                Key::Enter => {
                    self.ctrl_enter_selected(tx);
                    return true;
                }
                Key::Delete => return self.delete_selected_clip(tx),
                _ => {}
            }
        }
        // `Ctrl+Tab` drills into the highlighted folder while browsing a path;
        // `Ctrl+Shift+Tab` goes to the parent.
        if ev.key == Key::Tab && (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            if ev.mods.shift {
                if self.is_path_browsing() && self.browse_parent_folder(tx) {
                    return true;
                }
            } else if let Some(Action::BrowseFolder { path }) =
                self.selected_row().map(|row| row.action.clone())
            {
                self.browse_folder(&path, tx);
                return true;
            }
        }
        if ev.key == Key::Tab
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.alt
            && self.invocation_context().is_some()
        {
            self.cycle_invocation_arg(ev.mods.shift, tx);
            return true;
        }
        match &ev.key {
            Key::Up => {
                self.move_selection(-1, tx);
                true
            }
            Key::Down => {
                self.move_selection(1, tx);
                true
            }
            Key::PageUp => {
                self.move_selection(-6, tx);
                true
            }
            Key::PageDown => {
                self.move_selection(6, tx);
                true
            }
            // Plain Tab is reserved for quicklink/script arguments above; with no invocation
            // context it has no view-cycling role.
            Key::Tab => true,
            _ => false,
        }
    }

    pub(crate) fn handle_weather_shortcut(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.subview != Some(SubView::Weather)
            || self.overlays.modal != Modal::None
            || self.overlays.panel_open
            || self.overlays.context_menu.is_some()
        {
            return false;
        }
        if ctrl_char(ev) == Some('p') {
            self.toggle_weather_pin(tx);
            return true;
        }
        if let Some(index) = alt_result_index(ev) {
            self.select_weather_pin(index, tx);
            return true;
        }
        false
    }

    /// Key handler for the Action Panel filter input. Unhandled keys edit the filter text.
    pub fn handle_panel_filter_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.overlays.panel_open {
            return false;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if ctrl_char(ev) == Some(',') {
            self.toggle_settings(tx);
            return true;
        }
        if self.search.scope == Scope::Emoji
            && let Some(ch) = ctrl_char(ev)
        {
            let dropdown = match ch {
                't' => Some(crate::emoji::EmojiDropdown::Category),
                'y' => Some(crate::emoji::EmojiDropdown::Tone),
                _ => None,
            };
            if let Some(dropdown) = dropdown {
                self.close_panel(tx);
                self.open_emoji_dropdown(dropdown, tx);
                return true;
            }
        }
        if ev.mods.alt
            && ev.key == Key::Up
            && self
                .overlays
                .panel_actions
                .contains(&PanelAction::ParentFolder)
        {
            self.run_panel_action(PanelAction::ParentFolder, tx);
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && ev.key == Key::Left
            && self.overlays.panel_actions.contains(&PanelAction::PathBack)
        {
            self.run_panel_action(PanelAction::PathBack, tx);
            return true;
        }
        if ev.mods.alt
            && !ev.mods.ctrl
            && !ev.mods.cmd
            && !ev.mods.shift
            && ev.key == Key::Right
            && self
                .overlays
                .panel_actions
                .contains(&PanelAction::PathForward)
        {
            self.run_panel_action(PanelAction::PathForward, tx);
            return true;
        }
        if !(ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            match &ev.key {
                Key::Up => {
                    self.move_panel(-1, tx);
                    return true;
                }
                Key::Down => {
                    self.move_panel(1, tx);
                    return true;
                }
                Key::PageUp => {
                    self.move_panel(-5, tx);
                    return true;
                }
                Key::PageDown => {
                    self.move_panel(5, tx);
                    return true;
                }
                Key::Left if !ev.mods.shift && self.overlays.panel_filter.text.is_empty() => {
                    self.close_panel(tx);
                    return true;
                }
                Key::Tab => return true,
                Key::Enter if !ev.mods.shift => {
                    self.activate_panel(tx);
                    return true;
                }
                _ => {}
            }
        }
        if (ev.mods.ctrl || ev.mods.cmd)
            && !ev.mods.alt
            && !ev.mods.shift
            && let Some(ch) = ctrl_char(ev)
        {
            match ch {
                'k' => {
                    self.close_panel(tx);
                    return true;
                }
                'n' => {
                    self.move_panel(1, tx);
                    return true;
                }
                'p' => {
                    self.move_panel(-1, tx);
                    return true;
                }
                _ => {}
            }
        }
        if let Some(action) = panel_shortcut_action(ev, &self.overlays.panel_actions) {
            self.run_panel_action(action, tx);
            return true;
        }
        false
    }

    /// Key handler while the floating right-click context menu is open.
    pub fn handle_context_menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.context_menu.is_none() {
            return false;
        }
        if ev.key == Key::Escape {
            self.handle_escape(tx);
            return true;
        }
        if ctrl_char(ev) == Some(',') {
            self.toggle_settings(tx);
            return true;
        }
        if (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt && !ev.mods.shift {
            match ctrl_char(ev) {
                Some('k') => {
                    self.open_panel(tx);
                    return true;
                }
                Some('n') => {
                    self.move_context_menu(1, tx);
                    return true;
                }
                Some('p') => {
                    self.move_context_menu(-1, tx);
                    return true;
                }
                _ => {}
            }
        }
        if !(ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt {
            match &ev.key {
                Key::Up => {
                    self.move_context_menu(-1, tx);
                    return true;
                }
                Key::Down => {
                    self.move_context_menu(1, tx);
                    return true;
                }
                Key::PageUp => {
                    self.move_context_menu(-5, tx);
                    return true;
                }
                Key::PageDown => {
                    self.move_context_menu(5, tx);
                    return true;
                }
                Key::Home => {
                    self.set_context_menu_selected(0, tx);
                    return true;
                }
                Key::End => {
                    let last = self.overlays.panel_actions.len().saturating_sub(1);
                    self.set_context_menu_selected(last, tx);
                    return true;
                }
                Key::Enter if !ev.mods.shift => {
                    self.activate_context_menu(tx);
                    return true;
                }
                Key::Tab => return true,
                _ => {}
            }
        }
        if let Some(action) = panel_shortcut_action(ev, &self.overlays.panel_actions) {
            self.run_panel_action(action, tx);
            return true;
        }
        true
    }
}
