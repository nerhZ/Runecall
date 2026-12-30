use super::AppState;
use super::LibAddMode;
use super::cmp_ascii_case_insensitive;
use super::contains_ascii_case_insensitive;
use super::ctrl_tab_shortcut;
use super::hotkey_record_key;
use crate::model::HotkeyTarget;
use crate::model::Modal;
use crate::model::Notice;
use crate::model::Scope;
use crate::model::SettingsTab;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    pub fn set_settings_tab(&mut self, tab: SettingsTab) {
        let entering_applications = tab == SettingsTab::Applications && self.settings_ui.tab != tab;
        let entering_appearance = tab == SettingsTab::Appearance && self.settings_ui.tab != tab;
        let entering_plugins = tab == SettingsTab::Plugins && self.settings_ui.tab != tab;
        self.settings_ui.tab = tab;
        if entering_appearance {
            self.sync_appearance_drafts();
        }
        if entering_plugins {
            self.refresh_plugin_settings_drafts();
        } else if tab != SettingsTab::Plugins {
            self.plugins.marketplace.confirm_install = None;
            self.plugins.settings.hovered_expand = None;
        }
        if matches!(tab, SettingsTab::Files | SettingsTab::Diagnostics) {
            self.refresh_system_drives();
        }
        if tab == SettingsTab::General {
            self.startup_enabled = self.host.startup_enabled();
        }
        self.hotkeys.recording = None;
        self.settings_ui.notice = None;
        self.scroll.settings.reset();
        if tab == SettingsTab::Applications {
            if entering_applications {
                self.catalog.icon_failed.clear();
            }
            self.refresh_applications_visible();
            self.sync_applications_icons();
        }
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab from anywhere in Settings: cycle the sidebar sections,
    /// wrapping around. Each section focuses its first control.
    pub fn cycle_settings_tab(&mut self, backwards: bool, tx: &mut Tx) {
        let tabs = SettingsTab::ALL;
        let current = tabs
            .iter()
            .position(|tab| *tab == self.settings_ui.tab)
            .unwrap_or(0);
        let next = if backwards {
            (current + tabs.len() - 1) % tabs.len()
        } else {
            (current + 1) % tabs.len()
        };
        self.hotkeys.recording = None;
        self.settings_ui.notice = None;
        let tab = tabs[next];
        self.set_settings_tab(tab);
        self.ensure_marketplace_loaded(tx);
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        let key = self.settings_initial_focus_key();
        self.settings_ui.pending_focus = Some(key.clone());
        tx.focus_when_shown(key, true);
    }

    /// Move sidebar selection with Up/Down, keeping focus on the sidebar item.
    pub(super) fn step_settings_sidebar_tab(&mut self, backwards: bool, tx: &mut Tx) {
        let tabs = SettingsTab::ALL;
        let current = tabs
            .iter()
            .position(|tab| *tab == self.settings_ui.tab)
            .unwrap_or(0);
        let next = if backwards {
            (current + tabs.len() - 1) % tabs.len()
        } else {
            (current + 1) % tabs.len()
        };
        let tab = tabs[next];
        self.hotkeys.recording = None;
        self.settings_ui.notice = None;
        self.set_settings_tab(tab);
        self.ensure_marketplace_loaded(tx);
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        self.settings_ui.pending_focus = None;
        tx.focus(format!("settings-tab-{}", tab.key()), true);
    }

    pub(super) fn compute_applications_visible(&self) -> Vec<usize> {
        let query = self
            .settings_ui
            .applications_filter
            .text
            .trim()
            .to_ascii_lowercase();
        let tokens: Vec<&str> = query.split_whitespace().collect();
        let mut indices: Vec<usize> = self
            .catalog
            .data
            .apps
            .iter()
            .enumerate()
            .filter_map(|(index, app)| {
                if tokens.is_empty() {
                    return Some(index);
                }
                let alias = self.local.alias_for(&app.id).unwrap_or("");
                tokens
                    .iter()
                    .all(|token| {
                        contains_ascii_case_insensitive(&app.name, token)
                            || contains_ascii_case_insensitive(alias, token)
                            || app
                                .keywords
                                .iter()
                                .any(|keyword| contains_ascii_case_insensitive(keyword, token))
                    })
                    .then_some(index)
            })
            .collect();
        indices.sort_by(|left, right| {
            let a = &self.catalog.data.apps[*left];
            let b = &self.catalog.data.apps[*right];
            cmp_ascii_case_insensitive(&a.name, &b.name).then_with(|| a.id.cmp(&b.id))
        });
        indices
    }

    /// Recompute the cached filtered/sorted Applications index list.
    pub fn refresh_applications_visible(&mut self) {
        self.settings_ui.applications_visible = self.compute_applications_visible();
    }

    #[cfg(debug_assertions)]
    pub fn debug_assert_applications_cache_current(&self) {
        debug_assert_eq!(
            self.settings_ui.applications_visible,
            self.compute_applications_visible(),
            "applications_visible cache is stale; refresh it from the mutating path"
        );
    }

    /// Cached installed apps matching the Applications search, sorted case-insensitively by name.
    pub fn applications_visible_indices(&self) -> &[usize] {
        &self.settings_ui.applications_visible
    }

    pub fn applications_filter_changed(&mut self) {
        self.refresh_applications_visible();
        self.sync_applications_icons();
    }

    pub fn sync_applications_icons(&mut self) {
        if !self.settings_ui.window_open || self.settings_ui.tab != SettingsTab::Applications {
            return;
        }
        let mut requests = Vec::new();
        for position in 0..self.settings_ui.applications_visible.len() {
            let Some(&index) = self.settings_ui.applications_visible.get(position) else {
                continue;
            };
            let Some(app) = self.catalog.data.apps.get(index) else {
                continue;
            };
            if self.catalog.icons.contains_key(&app.id)
                || self.catalog.icon_pending.contains(&app.id)
                || self.catalog.icon_failed.contains(&app.id)
            {
                continue;
            }
            let Some(request) = self.app_icon_request(app) else {
                continue;
            };
            self.catalog.icon_pending.insert(request.key.clone());
            requests.push(request);
        }
        if !requests.is_empty() {
            self.host.refresh_icons(requests);
        }
    }

    pub fn set_app_enabled(&mut self, id: &str, enabled: bool, _tx: &mut Tx) {
        let Some(name) = self
            .catalog
            .data
            .apps
            .iter()
            .find(|app| app.id == id)
            .map(|app| app.name.clone())
        else {
            return;
        };
        let currently_enabled = !self.local.is_hidden(id);
        if currently_enabled == enabled {
            return;
        }
        if enabled {
            self.local.hidden.retain(|hidden| hidden != id);
        } else {
            if !self.local.is_hidden(id) {
                self.local.hidden.push(id.to_owned());
            }
            self.local.pinned.retain(|pinned| pinned != id);
            self.clipboard.store.set_pinned(&self.local.pinned);
        }
        self.persist_local();
        self.invalidate_snapshot();
        self.recompute(false);
        self.settings_ui.notice = Some(if enabled {
            Notice::success(format!("{name} is shown in Runecall search"))
        } else {
            Notice::info(format!("{name} is hidden from Runecall search"))
        });
    }

    pub fn open_alias_modal(&mut self, id: String, label: String, tx: &mut Tx) {
        self.open_alias_modal_with_opener(id, label, None, tx);
    }

    pub fn open_alias_modal_with_opener(
        &mut self,
        id: String,
        label: String,
        opener_key: Option<String>,
        tx: &mut Tx,
    ) {
        let existing = self.local.alias_for(&id).unwrap_or("").to_owned();
        self.overlays.alias_draft = TextEdit::new(existing);
        self.overlays.alias_draft.focused = true;
        self.overlays.alias_opener_key = opener_key;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.settings_ui.modal_in_settings = self.in_settings_window(tx);
        self.overlays.modal = Modal::SetAlias { id, label };
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("alias-input", false);
    }

    pub fn open_view_keyword_modal(
        &mut self,
        scope: Scope,
        opener_key: Option<String>,
        tx: &mut Tx,
    ) {
        let current = crate::model::view_keyword_for(scope, &self.local.view_keywords);
        self.overlays.view_keyword_draft = TextEdit::new(current);
        self.overlays.view_keyword_draft.focused = true;
        self.overlays.view_keyword_error = None;
        self.overlays.alias_opener_key = opener_key;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.settings_ui.modal_in_settings = self.in_settings_window(tx);
        self.overlays.modal = Modal::SetViewKeyword { scope };
        self.set_notice_for_tx(None, tx);
        tx.focus_when_shown("view-keyword-input", false);
    }

    pub(crate) fn settings_initial_focus_key(&self) -> String {
        match self.settings_ui.tab {
            SettingsTab::General => "toggle-startup".to_owned(),
            SettingsTab::Appearance => format!(
                "appearance-theme-{}",
                crate::theme::ThemePreset::from_key(&self.settings.theme).key()
            ),
            SettingsTab::Hotkeys => "hotkey-main-record".to_owned(),
            SettingsTab::Evaluation => "eval-opt-highlight".to_owned(),
            SettingsTab::Applications => "applications-search".to_owned(),
            SettingsTab::Files => "toggle-file-search".to_owned(),
            SettingsTab::Commands => "lib-add-cmd".to_owned(),
            SettingsTab::Plugins => "settings-plugin-subtab-installed".to_owned(),
            SettingsTab::Guide => format!(
                "guide-alias-{}",
                crate::model::view_keyword_for(Scope::Clipboard, &self.local.view_keywords)
            ),
            SettingsTab::Aliases => {
                if !self.managed_aliases().is_empty() {
                    "alias-edit-0".to_owned()
                } else if let Some((_, _, pinned, _)) = self.managed_items().first() {
                    if *pinned {
                        "manage-unpin-0".to_owned()
                    } else {
                        "manage-unhide-0".to_owned()
                    }
                } else {
                    "settings-tab-aliases".to_owned()
                }
            }
            SettingsTab::Diagnostics => "settings-open-folder".to_owned(),
        }
    }

    /// Sidebar keyboard navigation: Up/Down move between sections, Right enters the active
    /// section body, and Left returns to the sidebar from the active section's first control.
    pub fn handle_settings_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.settings_ui.window_open || self.overlays.modal.is_open() {
            return false;
        }
        if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
            return false;
        }
        let focused = tx.focused().map(str::to_owned);
        let initial_key = self.settings_initial_focus_key();
        let left_can_leave_body = !matches!(
            self.settings_ui.tab,
            SettingsTab::Appearance | SettingsTab::Applications
        ) && focused
            .as_deref()
            .is_some_and(|key| key == initial_key && !key.ends_with("-input"));
        if ev.key == Key::Left && !ev.mods.shift && left_can_leave_body {
            let key = format!("settings-tab-{}", self.settings_ui.tab.key());
            self.settings_ui.pending_focus = None;
            tx.focus(key, true);
            return true;
        }
        if let Some(key) = focused.as_deref()
            && key.starts_with("settings-tab-")
        {
            if let Some(tab) = SettingsTab::ALL
                .into_iter()
                .find(|tab| format!("settings-tab-{}", tab.key()) == key)
                && tab != self.settings_ui.tab
            {
                self.set_settings_tab(tab);
                self.ensure_marketplace_loaded(tx);
                tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
            }
            match ev.key {
                Key::Up if !ev.mods.shift => {
                    self.step_settings_sidebar_tab(true, tx);
                    return true;
                }
                Key::Down if !ev.mods.shift => {
                    self.step_settings_sidebar_tab(false, tx);
                    return true;
                }
                Key::Right if !ev.mods.shift => {
                    let key = self.settings_initial_focus_key();
                    self.settings_ui.pending_focus = None;
                    tx.focus(key, true);
                    return true;
                }
                _ => return false,
            }
        }
        if ev.mods.shift && ev.key == Key::Tab && focused.as_deref() == Some("settings-window-root")
        {
            let key = format!("settings-tab-{}", self.settings_ui.tab.key());
            tx.focus(key, true);
            return true;
        }
        false
    }

    /// App-level key handling for the standalone Settings window (and the headless test runtime
    /// that renders the same view).
    pub fn handle_settings_window_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !self.settings_ui.window_open {
            return false;
        }
        if self.hotkeys.recording.is_some() {
            return self.handle_hotkey_record_key(ev, tx);
        }
        if self.handle_patch_notes_key(ev, tx) {
            return true;
        }
        if self.overlays.modal.is_open() && self.modal_owned_by_settings() {
            if ev.key == Key::Escape {
                self.cancel_modal(tx);
                return true;
            }
            return false;
        }
        if ctrl_tab_shortcut(ev) {
            self.cycle_settings_tab(ev.mods.shift, tx);
            return true;
        }
        if ev.key == Key::Escape {
            self.handle_settings_escape(tx);
            return true;
        }
        false
    }

    pub fn handle_settings_escape(&mut self, tx: &mut Tx) {
        if self.settings_ui.library.mode != LibAddMode::None {
            self.set_lib_mode(LibAddMode::None, tx);
        } else {
            self.close_settings_window(tx);
        }
    }

    pub fn settings_window_closed(&mut self) {
        self.flush_settings_window_placement();
        self.settings_ui.window_open = false;
        self.settings_ui.scroll_pending_top = false;
        self.hotkeys.recording = None;
        self.settings_ui.applications_filter = TextEdit::new("");
        self.refresh_applications_visible();
        self.settings_ui.library.mode = LibAddMode::None;
        self.settings_ui.library.name = TextEdit::new("");
        self.settings_ui.library.target = TextEdit::new("");
        self.settings_ui.library.extra = TextEdit::new("");
        self.overlays.backup_draft = TextEdit::new("");
        self.overlays.backup_error = None;
        self.settings_ui.pending_focus = None;
        self.settings_ui.focus_request = None;
        if self.modal_owned_by_settings() {
            self.overlays.modal = Modal::None;
        }
        self.settings_ui.modal_in_settings = false;
        self.settings_ui.notice = None;
    }

    pub fn settings_window_open_failed(&mut self, reason: &str, tx: &mut Tx) {
        self.settings_window_closed();
        if !self.visible {
            self.show(tx);
        }
        self.overlays.notice = Some(Notice::error(format!(
            "Could not open Settings window: {reason}"
        )));
    }

    pub(super) fn next_settings_window_placement(
        &self,
        placement: rune::WindowPlacement,
    ) -> Option<crate::model::SavedWindowPlacement> {
        if placement.minimized {
            return None;
        }
        let scale = if placement.scale.is_finite() && placement.scale > 0.0 {
            placement.scale
        } else {
            1.0
        };
        let previous = self.local.settings_window_placement;
        let (normal_position, normal_content_size, outer_size) = if placement.maximized {
            match placement.restore {
                Some((position, content_size)) => {
                    let outer_size = previous.and_then(|prev| {
                        let prev_scale = if prev.scale.is_finite() && prev.scale > 0.0 {
                            prev.scale
                        } else {
                            1.0
                        };
                        let prev_outer = prev.outer_size?;
                        if (prev_scale - scale).abs() <= 0.001 && prev.content_size == content_size
                        {
                            Some(prev_outer)
                        } else {
                            let border_w = ((prev_outer.0 as f32 - prev.content_size.0 as f32)
                                / prev_scale as f32)
                                .max(0.0);
                            let border_h = ((prev_outer.1 as f32 - prev.content_size.1 as f32)
                                / prev_scale as f32)
                                .max(0.0);
                            Some((
                                ((content_size.0 as f32 / scale as f32 + border_w) * scale as f32)
                                    .round()
                                    .max(1.0) as u32,
                                ((content_size.1 as f32 / scale as f32 + border_h) * scale as f32)
                                    .round()
                                    .max(1.0) as u32,
                            ))
                        }
                    });
                    (position, content_size, outer_size)
                }
                None => {
                    if let Some(prev) = previous {
                        let saved = crate::model::SavedWindowPlacement {
                            maximized: true,
                            restore: placement.restore.or(prev.restore),
                            ..prev
                        };
                        return (Some(prev) != Some(saved)).then_some(saved);
                    }
                    (placement.position, placement.content_size, None)
                }
            }
        } else {
            let outer_size = self
                .settings_ui
                .window
                .as_ref()
                .and_then(|handle| handle.outer_size())
                .map(|(width, height)| {
                    (
                        (width * scale as f32).round().max(1.0) as u32,
                        (height * scale as f32).round().max(1.0) as u32,
                    )
                });
            (placement.position, placement.content_size, outer_size)
        };
        let saved = crate::model::SavedWindowPlacement {
            position: normal_position,
            content_size: normal_content_size,
            outer_size,
            scale: placement.scale,
            maximized: placement.maximized,
            restore: placement.restore,
        };
        (previous != Some(saved)).then_some(saved)
    }

    #[cfg(test)]
    pub fn record_settings_window_placement(&mut self, placement: rune::WindowPlacement) {
        let Some(saved) = self.next_settings_window_placement(placement) else {
            return;
        };
        self.local.settings_window_placement = Some(saved);
        self.settings_ui.placement_dirty = false;
        self.settings_ui.placement_since = None;
        self.persist_local();
    }

    /// Update in-memory placement while dragging/resizing; disk persistence is debounced.
    pub fn stage_settings_window_placement(&mut self, placement: rune::WindowPlacement) -> bool {
        let Some(saved) = self.next_settings_window_placement(placement) else {
            return false;
        };
        self.local.settings_window_placement = Some(saved);
        self.settings_ui.placement_dirty = true;
        self.settings_ui.placement_since = Some(std::time::Instant::now());
        true
    }

    pub fn flush_settings_window_placement(&mut self) {
        if !self.settings_ui.placement_dirty {
            return;
        }
        self.settings_ui.placement_dirty = false;
        self.settings_ui.placement_since = None;
        self.persist_local();
    }

    pub fn poll_settings_window(&mut self, tx: &mut Tx) {
        if self.settings_ui.placement_dirty
            && self
                .settings_ui
                .placement_since
                .is_some_and(|since| since.elapsed() >= std::time::Duration::from_millis(350))
        {
            self.flush_settings_window_placement();
        }
        if self.settings_ui.window_open && self.settings_ui.scroll_pending_top {
            self.settings_ui.scroll_pending_top = false;
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        }
        if self.settings_ui.window_open
            && let Some(key) = self.settings_ui.focus_request.take()
        {
            tx.focus_when_shown(key, true);
        }
    }

    pub(super) fn modal_owned_by_settings(&self) -> bool {
        self.settings_ui.modal_in_settings
            && matches!(
                self.overlays.modal,
                Modal::SetAlias { .. }
                    | Modal::SetViewKeyword { .. }
                    | Modal::Backup { .. }
                    | Modal::ConfirmImportBackup { .. }
                    | Modal::PatchNotes
                    | Modal::ClearClipboard
            )
    }

    /// Settings-owned modals and the onboarding walkthrough survive the launcher hiding so the
    /// next summon resumes them where they left off.
    pub(super) fn modal_preserved_across_hide(&self) -> bool {
        self.modal_owned_by_settings() || matches!(self.overlays.modal, Modal::Onboarding)
    }

    pub(crate) fn render_settings_modal(&self) -> bool {
        self.overlays.modal.is_open() && self.modal_owned_by_settings()
    }

    pub(crate) fn render_launcher_modal(&self) -> bool {
        self.overlays.modal.is_open() && !self.modal_owned_by_settings()
    }

    /// Route a shared action's notice to the active Settings or launcher window.
    pub(super) fn set_notice_for_tx(&mut self, notice: Option<Notice>, tx: &Tx) {
        if self.in_settings_window(tx) {
            self.settings_ui.notice = notice;
        } else {
            self.overlays.notice = notice;
        }
    }

    /// Route a tx-less shared action to Settings when the launcher is hidden behind it.
    pub(super) fn set_context_notice(&mut self, notice: Notice) {
        if self.settings_ui.window_open && !self.visible {
            self.settings_ui.notice = Some(notice);
        } else {
            self.overlays.notice = Some(notice);
        }
    }

    pub fn in_settings_window(&self, tx: &Tx) -> bool {
        tx.window_key() == Some(crate::settings_window::KEY)
            || (self.settings_ui.window_open && !self.visible)
    }

    pub fn open_settings_window(&mut self, tab: Option<SettingsTab>, tx: &mut Tx) {
        let already_open = self.settings_ui.window_open;
        self.settings_ui.suppress_launcher_return = false;
        // Keep already decoded launcher icons across the hide so Applications can paint them
        // immediately and avoid re-extracting icons the launcher just loaded.
        let preserved_icons = if self.visible {
            Some((
                std::mem::take(&mut self.catalog.icons),
                std::mem::take(&mut self.catalog.icon_order),
                std::mem::take(&mut self.catalog.icon_pending),
            ))
        } else {
            None
        };
        if self.visible {
            self.hide(tx);
        }
        if let Some((icons, icon_order, icon_pending)) = preserved_icons {
            self.catalog.icons = icons;
            self.catalog.icon_order = icon_order;
            self.catalog.icon_pending = icon_pending;
        }
        if !already_open {
            self.catalog.icon_failed.clear();
            self.hotkeys.recording = None;
            self.settings_ui.notice = None;
        }
        let previous_tab = self.settings_ui.tab;
        if let Some(tab) = tab {
            self.settings_ui.tab = tab;
        }
        let tab_changed = self.settings_ui.tab != previous_tab;
        if (!already_open || tab_changed)
            && matches!(
                self.settings_ui.tab,
                SettingsTab::Files | SettingsTab::Diagnostics
            )
        {
            self.refresh_system_drives();
        }
        if self.settings_ui.tab == SettingsTab::General {
            self.startup_enabled = self.host.startup_enabled();
        }
        if !already_open || tab_changed {
            self.scroll.settings.reset();
            self.settings_ui.scroll_pending_top = true;
            self.settings_ui.focus_request = None;
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        }
        if self.settings_ui.tab == SettingsTab::Appearance && (!already_open || tab_changed) {
            self.sync_appearance_drafts();
        }
        if self.settings_ui.tab == SettingsTab::Plugins && (!already_open || tab_changed) {
            self.refresh_plugin_settings_drafts();
            if self.plugins.settings.subtab == crate::model::PluginSettingsSubTab::Marketplace {
                self.ensure_marketplace_loaded(tx);
            }
        }
        let key = self.settings_initial_focus_key();
        self.settings_ui.pending_focus = if already_open && !tab_changed {
            None
        } else {
            Some(key)
        };
        self.settings_ui.window_open = true;
        if self.settings_ui.tab == SettingsTab::Applications {
            self.refresh_applications_visible();
        }
        self.sync_applications_icons();
        if let Some(handle) = self.settings_ui.window.clone() {
            if !already_open {
                self.place_settings_on_launcher_monitor(&handle);
            }
            if already_open {
                handle.focus();
            } else {
                handle.open();
            }
        } else if let Some(key) = self.settings_ui.pending_focus.take() {
            tx.focus_when_shown(key, true);
        }
    }

    pub(super) fn place_settings_on_launcher_monitor(&mut self, handle: &rune::WindowHandle) {
        let Some(monitor) = self.host.launcher_monitor() else {
            return;
        };
        let monitor_scale = if monitor.scale.is_finite() && monitor.scale > 0.0 {
            monitor.scale
        } else {
            1.0
        };
        let frame =
            crate::settings_window::frame_on_monitor(self.local.settings_window_placement, monitor);
        let has_native_window = handle.outer_size().is_some();
        // Logical-coordinate monitors are already in the units Rune uses for `set_outer_frame`,
        // so they must not be divided by the window DPI scale again.
        let logical_scale = if monitor.logical_coordinates {
            monitor_scale
        } else if has_native_window {
            handle
                .placement()
                .map(|placement| placement.scale)
                .filter(|scale| scale.is_finite() && *scale > 0.0)
                .or_else(|| {
                    self.local
                        .settings_window_placement
                        .map(|placement| placement.scale)
                        .filter(|scale| scale.is_finite() && *scale > 0.0)
                })
                .unwrap_or(monitor_scale)
        } else {
            monitor_scale
        };
        // Pre-creation `set_outer_frame` feeds the window's inner size, while on a retained
        // native window it treats the size as the outer frame including custom-frame borders.
        let target_size = if has_native_window {
            (frame.size.0, frame.size.1)
        } else {
            (frame.content_size.0, frame.content_size.1)
        };
        handle.set_outer_frame(
            (
                frame.position.0 as f64 / logical_scale,
                frame.position.1 as f64 / logical_scale,
            ),
            (
                target_size.0 as f32 / logical_scale as f32,
                target_size.1 as f32 / logical_scale as f32,
            ),
        );
    }

    pub fn open_settings_tab(&mut self, tab: SettingsTab, tx: &mut Tx) {
        self.open_settings_window(Some(tab), tx);
    }

    pub fn close_settings_window(&mut self, tx: &mut Tx) {
        self.settings_window_closed();
        self.summon_launcher_after_settings(tx);
        if tx.window_key() == Some(crate::settings_window::KEY) {
            tx.close_window();
        } else if let Some(handle) = &self.settings_ui.window {
            handle.close();
        }
    }

    pub fn settings_window_closed_callback(&mut self, tx: &mut Tx) {
        let was_open = self.settings_ui.window_open;
        self.settings_window_closed();
        if was_open {
            self.summon_launcher_after_settings(tx);
        }
        self.host.schedule_memory_trim();
    }

    pub(super) fn summon_launcher_after_settings(&mut self, tx: &mut Tx) {
        if self.settings_ui.suppress_launcher_return {
            return;
        }
        if !self.visible {
            self.show(tx);
        } else {
            tx.focus_window(crate::settings_window::MAIN_WINDOW_KEY);
        }
    }

    pub(super) fn hidden_pinned_initial_focus_key(&self) -> &'static str {
        match self.managed_items().first() {
            Some((_, _, true, _)) => "manage-unpin-0",
            Some((_, _, false, _)) => "manage-unhide-0",
            None => "hidden-pinned-back",
        }
    }

    pub(super) fn eval_history_initial_focus_key(&self) -> &'static str {
        if self.eval.history.entries.is_empty() {
            "eval-hist-back"
        } else {
            "eval-hist-0"
        }
    }

    pub(super) fn script_output_initial_focus_key(&self) -> Option<&'static str> {
        let view = self.overlays.script_view.as_ref()?;
        Some(if view.status.is_running() {
            "script-cancel"
        } else {
            "script-rerun"
        })
    }

    pub(super) fn restore_hotkey_focus(&self, target: &HotkeyTarget, tx: &mut Tx) {
        if self.settings_ui.window_open && self.overlays.modal == Modal::None {
            tx.focus(hotkey_record_key(target), true);
        }
    }
    pub fn toggle_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(None, tx);
    }

    pub fn open_guide(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Guide, tx);
    }

    pub fn open_hotkeys(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Hotkeys, tx);
    }

    pub fn open_plugins(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_installed_plugins(&mut self, tx: &mut Tx) {
        self.set_plugin_settings_subtab(crate::model::PluginSettingsSubTab::Installed, tx);
        self.open_settings_tab(SettingsTab::Plugins, tx);
    }

    pub fn open_appearance(&mut self, tx: &mut Tx) {
        self.open_settings_tab(SettingsTab::Appearance, tx);
    }
    pub fn tray_open_settings(&mut self, tx: &mut Tx) {
        self.open_settings_window(Some(SettingsTab::General), tx);
    }
}
