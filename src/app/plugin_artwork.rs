use super::*;

impl AppState {
    /// Request bounded artwork for the icons visible in the active plugin view.
    pub(crate) fn queue_plugin_view_artwork(&mut self) {
        let Some(view) = self.plugins.view.as_ref() else {
            return;
        };
        let plugin_id = view.plugin_id.clone();
        let mut requests: Vec<(IconSource, u32, u32, bool)> = Vec::new();
        let push_icon = |requests: &mut Vec<(IconSource, u32, u32, bool)>,
                         icon: &Option<runecall_plugin_proto::ui::IconRef>,
                         width: u32,
                         height: u32,
                         priority: bool| {
            if let Some(icon) = icon
                && matches!(icon.source, IconSource::File(_) | IconSource::Url(_))
            {
                requests.push((icon.source.clone(), width, height, priority));
            }
        };
        if let Some(view) = self.plugins.view.as_ref()
            && let Some(bar) = &view.status_bar
        {
            push_icon(&mut requests, &bar.icon, 64, 64, true);
        }
        if let Some(entry) = view.top() {
            match &entry.view {
                runecall_plugin_proto::ui::View::List(list) => {
                    if let Some(item) = view.selected_list_item()
                        && let Some(detail) = item.detail
                    {
                        if let Some(image) = &detail.image {
                            push_icon(&mut requests, &Some(image.clone()), 480, 360, true);
                        }
                        for meta in detail.metadata {
                            if let runecall_plugin_proto::ui::MetadataItem::TagList {
                                tags, ..
                            } = meta
                            {
                                for tag in tags {
                                    push_icon(&mut requests, &tag.icon, 64, 64, false);
                                }
                            }
                        }
                    }
                    let indices = entry.list_item_indices();
                    let window = 48usize;
                    let scroll_start =
                        ((entry.scroll_offset / 64.0).floor() as usize).saturating_sub(8);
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
                                push_icon(&mut requests, &item.icon, 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Grid(grid) => {
                    if let Some(item) = view.selected_grid_item()
                        && let Some(detail) = item.detail
                        && let Some(image) = &detail.image
                    {
                        push_icon(&mut requests, &Some(image.clone()), 480, 360, true);
                    }
                    let (width, height) = match grid.aspect {
                        runecall_plugin_proto::ui::GridAspect::Square => (240, 240),
                        runecall_plugin_proto::ui::GridAspect::Portrait2x3 => (240, 360),
                        runecall_plugin_proto::ui::GridAspect::Landscape16x9 => (360, 203),
                    };
                    let sections = view.filtered_grid_items();
                    let items: Vec<_> = sections
                        .iter()
                        .flat_map(|section| section.items.iter())
                        .collect();
                    let columns = crate::plugins::ui_state::effective_grid_columns(grid.columns);
                    let window = 64usize;
                    let scroll_row = (entry.scroll_offset / 160.0).floor() as usize;
                    let scroll_start = scroll_row.saturating_sub(1) * columns;
                    let sel_start = (entry.selected_index / columns).saturating_sub(1) * columns;
                    for start in [scroll_start, sel_start] {
                        let end = start.saturating_add(window).min(items.len());
                        let start = start.min(end);
                        for item in &items[start..end] {
                            push_icon(
                                &mut requests,
                                &Some(item.image.clone()),
                                width,
                                height,
                                false,
                            );
                            if let Some(badge) = &item.badge {
                                push_icon(&mut requests, &badge.icon, 64, 64, false);
                            }
                        }
                    }
                }
                runecall_plugin_proto::ui::View::Detail(detail) => {
                    push_icon(&mut requests, &detail.content.image, 480, 360, true);
                    for meta in &detail.content.metadata {
                        if let runecall_plugin_proto::ui::MetadataItem::TagList { tags, .. } = meta
                        {
                            for tag in tags {
                                push_icon(&mut requests, &tag.icon, 64, 64, false);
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
        let mut fs_vars = crate::plugins::default_fs_vars(Some(&plugin_dir));
        let plugin_paths = PluginPaths::from_state_paths(&self.paths);
        let store = PluginStore::new(plugin_paths.clone());
        crate::plugins::merge_preference_fs_vars(&mut fs_vars, &store, &plugin_id, &preferences);
        let generation = self.plugins.artwork_generation;
        for (source, max_width, max_height, priority) in requests {
            let key = artwork_cache_key(&plugin_id, &source, max_width, max_height);
            if self.plugins.artwork.contains_key(&key)
                || self.plugins.artwork_pending.contains(&key)
                || self.plugins.artwork_failed.contains(&key)
            {
                continue;
            }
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
                fs_vars: fs_vars.clone(),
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

    /// Resolve Marketplace artwork in display order: registry icon, installed icon, then None
    /// for the view's monogram fallback.
    pub fn marketplace_icon_for(
        &self,
        plugin_id: &str,
        icon_url: Option<&str>,
        installed: bool,
    ) -> Option<(&Pixels, bool)> {
        if let Some(icon_url) = icon_url {
            let key = marketplace_icon_cache_key(plugin_id, icon_url);
            if let Some(pixels) = self.plugins.marketplace.icons.get(&key) {
                return Some((
                    pixels,
                    self.plugins.marketplace.icon_monochrome.contains(&key),
                ));
            }
        }
        if installed {
            return self.plugin_icon_for(plugin_id, None);
        }
        None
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
        self.plugins
            .marketplace
            .icon_order
            .retain(|existing| existing != &result.key);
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
        const MAX_CACHED_ARTWORK: usize = 256;
        self.plugins
            .artwork_order
            .retain(|existing| existing != &result.key);
        while self.plugins.artwork.len() >= MAX_CACHED_ARTWORK {
            let Some(oldest) = self.plugins.artwork_order.pop_front() else {
                break;
            };
            self.plugins.artwork.remove(&oldest);
        }
        self.plugins.artwork_order.push_back(result.key.clone());
        self.plugins
            .artwork
            .insert(result.key, Pixels::from_rgba(width, height, rgba));
        self.animate_if_enabled(tx);
    }

    pub(super) fn set_plugin_query_text(&mut self, text: &str) {
        let focused = self.search.query.focused;
        let mut edit = TextEdit::new(text);
        edit.focused = focused;
        self.search.query = edit;
    }

    pub(super) fn schedule_active_plugin_toast_dismiss(&mut self) {
        self.plugins.toast_seq = self.plugins.toast_seq.wrapping_add(1);
        let seq = self.plugins.toast_seq;
        let delay = self
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.toast.as_ref())
            .and_then(|toast| match toast.style {
                runecall_plugin_proto::ui::ToastStyle::Success
                | runecall_plugin_proto::ui::ToastStyle::Info => {
                    Some(std::time::Duration::from_secs(3))
                }
                runecall_plugin_proto::ui::ToastStyle::Error => {
                    Some(std::time::Duration::from_secs(5))
                }
                runecall_plugin_proto::ui::ToastStyle::Loading => None,
            });
        if let Some(delay) = delay {
            self.host.schedule_plugin_toast_clear(seq, delay);
        }
    }

    pub fn clear_plugin_toast_if_seq(&mut self, seq: u64, tx: &mut Tx) {
        if self.plugins.toast_seq != seq {
            return;
        }
        if let Some(view) = self.plugins.view.as_mut()
            && view.toast.is_some()
        {
            view.toast = None;
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn plugin_toast_error(&mut self, message: impl Into<String>, tx: &mut Tx) {
        let toast = Toast {
            title: message.into(),
            message: None,
            style: ToastStyle::Error,
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.overlays.notice = Some(Notice::error(toast.title));
        }
        self.animate_if_enabled(tx);
    }

    pub(super) fn plugin_toast_success(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        tx: &mut Tx,
    ) {
        let toast = Toast {
            title: title.into(),
            message,
            style: ToastStyle::Success,
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.overlays.notice = Some(Notice::success(toast.title));
        }
        self.animate_if_enabled(tx);
    }

    pub fn open_plugin_command(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        tx: &mut Tx,
    ) {
        self.open_plugin_command_with_query(plugin_id, command_id, _title, String::new(), tx);
    }

    pub fn open_plugin_command_with_query(
        &mut self,
        plugin_id: String,
        command_id: String,
        _title: String,
        query: String,
        tx: &mut Tx,
    ) {
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        tx.focus("query", false);
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    pub(super) fn open_plugin_command_without_tx(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        self.prepare_plugin_command_state(plugin_id.clone(), command_id.clone(), query.clone());
        self.send_plugin_command_open(plugin_id, command_id, query);
    }

    pub(super) fn alloc_plugin_session_id(&mut self) -> u64 {
        let session_id = self.plugins.next_session_id;
        self.plugins.next_session_id = self.plugins.next_session_id.wrapping_add(1).max(1);
        session_id
    }

    pub(super) fn prepare_plugin_command_state(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        self.record_usage(&format!("plugin:{plugin_id}:{command_id}"));
        let plugin_name = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
            .map(|plugin| plugin.manifest.name.clone())
            .unwrap_or_else(|| plugin_id.clone());
        let mut view = PluginViewState::new(plugin_id, plugin_name, command_id);
        view.session_id = self.alloc_plugin_session_id();
        view.generation = 1;
        view.loading = true;
        view.initial_query = (!query.is_empty()).then_some(query.clone());
        self.plugins.view = Some(view);
        self.sync_plugin_status_ticker();
        self.search.query = TextEdit::new(&query);
        self.search.query.focused = true;
        let previous = self.overlays.subview;
        if previous == Some(SubView::ScriptOutput) {
            self.abort_script_view();
        }
        self.reset_panel_state();
        self.overlays.subview = Some(SubView::Plugin);
        self.overlays.notice = None;
        self.scroll.settings.reset();
        self.scroll.eval_history.reset();
        self.scroll.palette.reset();
        self.overlays.palette_selected = 0;
        if previous == Some(SubView::ScreenOcr) {
            self.scroll.screen_ocr.reset();
        }
        self.rebuild_entries();
        self.refresh_panel_actions();
    }

    pub(super) fn send_plugin_command_open(
        &mut self,
        plugin_id: String,
        command_id: String,
        query: String,
    ) {
        let (session_id, generation) = self
            .plugins
            .view
            .as_ref()
            .map(|view| (view.session_id, view.generation))
            .unwrap_or((0, 1));
        self.host.plugin_request(PluginHostRequest::CommandOpen {
            plugin_id,
            session_id,
            generation,
            params: CommandOpenParams {
                command_id,
                query,
                arguments: serde_json::Value::Null,
            },
        });
    }

    pub(super) fn plugin_command_for_prefix(
        &self,
        text: &str,
    ) -> Option<(String, String, String, String)> {
        let plugins = self.enabled_plugins();
        let (plugin, command, rest) = crate::plugins::route_plugin_prefix(
            text,
            &plugins,
            &self.local.view_keywords,
            &self.local.plugin_keywords,
        )?;
        Some((
            plugin.manifest.id.clone(),
            command.id.clone(),
            command.title.clone(),
            rest.to_owned(),
        ))
    }

    pub fn run_plugin_no_view(&mut self, plugin_id: String, command_id: String) {
        self.host.plugin_request(PluginHostRequest::CommandNoView {
            plugin_id,
            params: CommandNoViewParams {
                command_id,
                arguments: serde_json::Value::Null,
            },
        });
    }

    pub(super) fn open_plugin_uri_for(&mut self, plugin_id: &str, uri: &str, tx: &mut Tx) {
        let Some(permissions) = self.plugin_permissions(plugin_id) else {
            self.plugin_toast_error("Plugin is no longer available", tx);
            return;
        };
        if let Err(error) = crate::plugins::permissions::check_open_uri(&permissions, uri) {
            self.plugin_toast_error(format!("Could not open link: {error}"), tx);
            return;
        }
        let restore_previous = self.visible;
        self.hide(tx);
        if let Err(error) = self
            .host
            .launch(&LaunchTarget::Url(uri.to_owned()), restore_previous)
        {
            self.reopen_with_error(format!("Could not open link: {error}"), tx);
        }
    }

    pub(crate) fn paste_external_text(&mut self, text: &str, tx: &mut Tx) {
        match self.host.copy_text(text) {
            Ok(()) => {
                let restore_previous = self.visible;
                self.hide(tx);
                if let Err(error) = self.host.paste_text(text, 0, restore_previous) {
                    self.host.show_hud("Copied - couldn't paste here", &error);
                }
            }
            Err(error) => self.plugin_toast_error(format!("Could not copy: {error}"), tx),
        }
    }

    pub(super) fn check_plugin_clipboard_allowed(&self, plugin_id: &str) -> bool {
        let Some(plugin) = self
            .plugins
            .installed
            .iter()
            .find(|plugin| plugin.manifest.id == plugin_id)
        else {
            return false;
        };
        crate::plugins::permissions::check_clipboard(&plugin.manifest.permissions).is_ok()
    }

    pub fn execute_plugin_index_entry(
        &mut self,
        plugin_id: String,
        entry: runecall_plugin_proto::rpc::IndexEntry,
        tx: &mut Tx,
    ) {
        match entry.action {
            PluginActionKind::OpenUri { uri } => {
                self.open_plugin_uri_for(&plugin_id, &uri, tx);
            }
            PluginActionKind::CopyText { text, conceal } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.overlays.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                let title = if conceal {
                    "Copied privately"
                } else {
                    "Copied"
                };
                self.copy_with_hud(&text, title, tx);
            }
            PluginActionKind::PasteText { text } => {
                if !self.check_plugin_clipboard_allowed(&plugin_id) {
                    self.overlays.notice = Some(Notice::error(
                        "Plugin is not permitted to access the clipboard",
                    ));
                    return;
                }
                self.paste_external_text(&text, tx);
            }
            PluginActionKind::Callback { payload } => {
                let Some(command_id) = payload
                    .get("command_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                else {
                    return;
                };
                let Some(plugin) = self
                    .plugins
                    .installed
                    .iter()
                    .find(|plugin| plugin.manifest.id == plugin_id)
                    .cloned()
                else {
                    return;
                };
                let Some(command) = plugin
                    .manifest
                    .commands
                    .iter()
                    .find(|command| command.id == command_id)
                    .cloned()
                else {
                    return;
                };
                let arguments = payload
                    .get("arguments")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null);
                match command.mode {
                    CommandMode::View => {
                        let query = payload
                            .get("query")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let mut view = PluginViewState::new(
                            plugin_id.clone(),
                            plugin.manifest.name.clone(),
                            command_id.clone(),
                        );
                        view.session_id = self.alloc_plugin_session_id();
                        view.generation = 1;
                        view.loading = true;
                        view.initial_query = (!query.is_empty()).then_some(query.clone());
                        let session_id = view.session_id;
                        let generation = view.generation;
                        self.plugins.view = Some(view);
                        self.search.query = TextEdit::new(query.clone());
                        self.search.query.focused = true;
                        self.open_subview(SubView::Plugin, tx);
                        self.host.plugin_request(PluginHostRequest::CommandOpen {
                            plugin_id,
                            session_id,
                            generation,
                            params: CommandOpenParams {
                                command_id,
                                query,
                                arguments,
                            },
                        });
                    }
                    CommandMode::NoView => {
                        self.host.plugin_request(PluginHostRequest::CommandNoView {
                            plugin_id,
                            params: CommandNoViewParams {
                                command_id,
                                arguments,
                            },
                        });
                    }
                    CommandMode::Index => {
                        self.host
                            .plugin_request(PluginHostRequest::CommandIndexSync {
                                plugin_id,
                                params: CommandIndexSyncParams { command_id },
                            });
                    }
                }
            }
            PluginActionKind::Pop
            | PluginActionKind::PopToRoot
            | PluginActionKind::ToggleDetail
            | PluginActionKind::SubmitForm => {}
        }
    }
}
