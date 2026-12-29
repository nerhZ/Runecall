use super::*;

impl AppState {
    pub fn new(init: StateInit) -> Self {
        let StateInit {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            catalog,
            usage,
            paths,
            paused,
            startup_warning,
            config_issues,
            settings,
            local,
            search_service,
            live_eval_service,
            weather_service,
            icons,
            timers,
            timer_service,
            settings_window,
            preview_window,
        } = init;
        paused_signal.store(paused, Ordering::SeqCst);
        visible_signal.store(false, Ordering::Release);
        clipboard.set_pinned(&local.pinned);
        host.set_reduced_motion(settings.reduced_motion);
        crate::theme::set_appearance(
            &settings.theme,
            settings.panel_opacity,
            settings.font_scale,
            settings.acrylic_material,
        );
        let startup_enabled = host.startup_enabled();
        let mut query = TextEdit::new("");
        query.focused = true;
        let apps_loading = !catalog.apps_loaded;
        let clipboard_count = clipboard.len();
        let hotkey = settings.hotkey.clone();
        let currency = paths
            .clipboard
            .as_deref()
            .and_then(|p| p.parent())
            .map(|dir| crate::eval::CurrencyRates::load_cache(&dir.join("currency.json")))
            .unwrap_or_default();
        let now = now_unix();
        let eval_history = paths
            .eval_history
            .as_deref()
            .and_then(|p| crate::eval::history::load_file(p, now).ok())
            .unwrap_or_default();
        let locale = crate::eval::LocaleFormat::resolve(
            &settings.evaluation.locale,
            &settings.evaluation.default_currency,
        );
        let weather_cache = paths
            .weather_cache
            .as_deref()
            .and_then(|path| crate::eval::live::weather::load_cache(path).ok())
            .unwrap_or_default();
        let weather_selected = weather_cache.selected_location.clone();
        let rem_base_draft = TextEdit::new(format!("{}", settings.evaluation.rem_base_px));
        let show_onboarding = local.onboarding_complete == Some(false);
        let eval_currency_draft = TextEdit::new(settings.evaluation.default_currency.clone());
        let eval_locale_draft = TextEdit::new(settings.evaluation.locale.clone());
        let eval_tz_draft = TextEdit::new(settings.evaluation.default_time_zone.clone());
        let eval_location_draft = TextEdit::new(settings.evaluation.default_location.clone());
        let panel_opacity_draft = TextEdit::new(settings.panel_opacity.to_string());
        let font_scale_draft = TextEdit::new(settings.font_scale.to_string());
        let mut state = Self {
            host,
            clipboard: ClipboardState {
                store: clipboard,
                count: clipboard_count,
                paused,
                thumbs: HashMap::new(),
                thumb_order: VecDeque::new(),
                preview: None,
                image_pending: HashSet::new(),
                image_failed: HashSet::new(),
                asset_generation: 0,
                preview_sequence: 0,
                ocr_pending: HashSet::new(),
                ocr_failed: HashSet::new(),
            },
            paused_signal,
            visible_signal,
            visible: false,
            entered: false,
            focused_once: false,
            startup_warning,
            query,
            alias_draft: TextEdit::new(""),
            alias_opener_key: None,
            view_keyword_draft: TextEdit::new(""),
            view_keyword_error: None,
            rename_draft: TextEdit::new(""),
            rename_error: None,
            create_draft: TextEdit::new(""),
            create_error: None,
            move_draft: TextEdit::new(""),
            move_error: None,
            save_draft: TextEdit::new(""),
            save_error: None,
            backup_draft: TextEdit::new(""),
            backup_error: None,
            files: FilesState {
                browser: PathBrowserState {
                    multi_selected: Vec::new(),
                    clipboard: None,
                    back: Vec::new(),
                    forward: Vec::new(),
                    active: false,
                },
                preview_window: FilePreviewWindowState {
                    open: false,
                    handle: preview_window,
                    wrap: true,
                    scroll_offset: 0.0,
                    scroll_max: 0.0,
                    scroll_viewport: 0.0,
                    scroll_pending_reset: false,
                },
                index: FileIndexState {
                    entries: Arc::new(Vec::new()),
                    loading: false,
                    dirs_scanned: 0,
                    files_found: 0,
                    scan_progress: Live::new(0.35),
                    issues: Vec::new(),
                    generation: 0,
                    roots: Vec::new(),
                    options: crate::file_index::FileScanOptions::default(),
                    drives: crate::platform::system_index_roots(),
                    privileged_routes: Vec::new(),
                    privileged_loading: false,
                    privileged_scanned_routes: Vec::new(),
                    privileged_files: Arc::new(Vec::new()),
                },
                preview: FilePreviewState {
                    current: None,
                    generation: 0,
                    path: None,
                },
            },
            scope: Scope::All,
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: crate::emoji::EmojiCategory::from_index(usize::from(
                local.emoji_category,
            )),
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_menu: None,
            emoji_menu_index: 0,
            clip_filter: ClipFilter::All,
            selected: 0,
            results: Vec::new(),
            entries: Vec::new(),
            show_sections: false,
            eval: EvalState {
                calc_error: None,
                currency,
                history: eval_history,
                locale,
                live: None,
                live_intent: None,
                live_intent_active: false,
                live_generation: 0,
                live_service: live_eval_service,
                rem_base_draft,
                currency_draft: eval_currency_draft,
                locale_draft: eval_locale_draft,
                tz_draft: eval_tz_draft,
                location_draft: eval_location_draft,
            },
            modal: Modal::None,
            notice: None,
            panel_open: false,
            panel_selected: 0,
            panel_actions: Vec::new(),
            panel_filter: TextEdit::new(""),
            subview: None,
            script_view: None,
            screen_ocr: None,
            screen_ocr_generation: 0,
            color_pick_generation: 0,
            script_toasts: HashMap::new(),
            script_run_seq: 0,
            timers: TimersState {
                data: timers,
                writable: true,
                last_tick: now,
                save_ticks: 0,
                service: timer_service,
            },
            system: SystemControlsState {
                brightness: crate::brightness::BrightnessState::Unknown,
                brightness_active: false,
                status: crate::system_status::SystemStatusInfo::default(),
                status_active: false,
                audio: crate::audio::AudioState::Unknown,
                audio_active: false,
                media: crate::media::MediaState::Unknown,
                media_active: false,
            },
            settings_ui: SettingsUiState {
                tab: SettingsTab::General,
                window_open: false,
                window: settings_window,
                notice: None,
                pending_focus: None,
                focus_request: None,
                scroll_pending_top: false,
                modal_in_settings: false,
                placement_dirty: false,
                placement_since: None,
                suppress_launcher_return: false,
                applications_filter: TextEdit::new(""),
                applications_visible: Vec::new(),
                library: LibraryFormState {
                    mode: LibAddMode::None,
                    name: TextEdit::new(""),
                    target: TextEdit::new(""),
                    extra: TextEdit::new(""),
                },
            },
            plugins: PluginsState {
                settings: PluginSettingsUiState {
                    subtab: crate::model::PluginSettingsSubTab::Installed,
                    selected: None,
                    keyword_edits: BTreeMap::new(),
                    pref_edits: BTreeMap::new(),
                    pref_errors: BTreeMap::new(),
                    fs_root_statuses: BTreeMap::new(),
                    uninstall_confirm: None,
                    dev_path_draft: TextEdit::new(""),
                    expanded_cards: BTreeSet::new(),
                    hovered_expand: None,
                },
                marketplace: PluginMarketplaceState {
                    plugins: Vec::new(),
                    loading: false,
                    error: None,
                    search: TextEdit::new(""),
                    confirm_install: None,
                    busy_plugin: None,
                    status: None,
                    loaded: false,
                    icons: HashMap::new(),
                    icon_order: VecDeque::new(),
                    icon_pending: HashSet::new(),
                    icon_failed: HashSet::new(),
                    icon_monochrome: HashSet::new(),
                },
                updates: PluginUpdatesState {
                    auto_update_check_active: false,
                    manual_update_check_active: false,
                    manual_update_status_active: false,
                    manual_update_terminal_status: None,
                    manual_update_ids: HashSet::new(),
                    auto_update_queue: VecDeque::new(),
                    auto_update_active: None,
                    permission_updates: Vec::new(),
                    permission_banner_dismissed: false,
                },
                installed: Vec::new(),
                issues: Vec::new(),
                indices: HashMap::new(),
                view: None,
                capabilities: HashMap::new(),
                toast_seq: 0,
                artwork: HashMap::new(),
                artwork_order: VecDeque::new(),
                artwork_pending: HashSet::new(),
                artwork_failed: HashSet::new(),
                artwork_generation: 0,
                icons: HashMap::new(),
                icons_monochrome: HashSet::new(),
                icon_mtimes: HashMap::new(),
                next_session_id: 1,
                oauth_in_flight: false,
                initialized: false,
            },
            catalog: CatalogState {
                managed_lists_cache: std::sync::RwLock::new(ManagedListsCache::default()),
                data: catalog,
                windows: Vec::new(),
                window_count: 0,
                apps_loading,
                commands_mtime: None,
                icons,
                icon_order: VecDeque::new(),
                icon_pending: HashSet::new(),
                icon_failed: HashSet::new(),
                app_hotkey_missing_scans: HashMap::new(),
            },
            hotkeys: HotkeysState {
                recording: None,
                registered: HashMap::new(),
                issues: Vec::new(),
                label: hotkey,
                ready: false,
                attempts: 0,
            },
            weather: WeatherState {
                cache: weather_cache,
                inflight: HashSet::new(),
                search_cache: HashMap::new(),
                search_results: Vec::new(),
                search_selected: 0,
                search_generation: 0,
                search_pending: false,
                search_error: None,
                city_query: TextEdit::new(""),
                selected: weather_selected,
                retained_snapshot: None,
                return_query: String::new(),
                error: None,
                hero_prev: None,
                hero_seen: None,
                hero_token: 0,
                stationary: false,
                service: weather_service,
            },
            appearance: AppearanceState {
                opacity_draft: panel_opacity_draft,
                font_scale_draft,
                edit_field: None,
                replace_pending: false,
                select_all_pending: false,
                aero: crate::aero::AeroBackdropState::default(),
                raw_scene: crate::aero::AeroRawScene::None,
            },
            list_scroll_offset: 0.0,
            list_scroll_max: 0.0,
            list_scroll_viewport: 0.0,
            list_scroll_measured: false,
            preview_scroll_offset: 0.0,
            preview_scroll_max: 0.0,
            preview_scroll_measured: false,
            settings_scroll_offset: 0.0,
            settings_scroll_max: 0.0,
            settings_scroll_measured: false,
            eval_hist_scroll_offset: 0.0,
            eval_hist_scroll_max: 0.0,
            eval_hist_scroll_measured: false,
            palette_scroll_offset: 0.0,
            palette_scroll_max: 0.0,
            palette_scroll_measured: false,
            palette_selected: 0,
            patch_notes_scroll_offset: 0.0,
            patch_notes_scroll_max: 0.0,
            patch_notes_scroll_measured: false,
            patch_notes_scroll_target: 0.0,
            panel_scroll_offset: 0.0,
            panel_scroll_max: 0.0,
            panel_scroll_measured: false,
            script_scroll_offset: 0.0,
            script_scroll_max: 0.0,
            script_scroll_measured: false,
            screen_ocr_scroll_offset: 0.0,
            screen_ocr_scroll_max: 0.0,
            screen_ocr_scroll_measured: false,
            list_fade_top: false,
            list_fade_bottom: false,
            list_scroll_thumb_offset: Live::new([0.0, 6.0]),
            preview_fade_top: false,
            preview_fade_bottom: false,
            preview_more: false,
            panel_fades: ScrollFades::default(),
            palette_fades: ScrollFades::default(),
            screen_ocr_fades: ScrollFades::default(),
            eval_hist_fades: ScrollFades::default(),
            script_fades: ScrollFades::default(),
            settings_fades: ScrollFades::default(),
            config_issues,
            usage,
            paths,
            settings,
            local,
            local_writable: true,
            startup_enabled,
            usage_writable: true,
            search_service,
            search_generation: 0,
            search_pending: false,
            search_status_visible: false,
            search_pending_since: None,
            search_status_shown_at: None,
            search_status_hide_at: None,
            search_snapshot: None,
            snapshot_dirty: true,
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            #[cfg(test)]
            snapshot_builds: 0,
            pending_reset: true,
            pending_selection: None,
            tab_switch_anim: false,
            updates: UpdatesState {
                checking: false,
                status: None,
                manual: false,
                installing: false,
            },
            onboarding: OnboardingState {
                show: show_onboarding,
                slide: 0,
                direction: 0,
                motion_started: None,
                pulse: Live::new(1.0),
                caret: Live::new(1.0),
                hotkey_ok: false,
            },
            freeze_clock: false,
            now: now_unix(),
        };
        state.reload_plugins();
        state.sync_timer_worker();
        state
    }
}
