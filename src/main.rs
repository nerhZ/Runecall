#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![deny(unsafe_code)]

//! Runecall - a fast, keyboard-first command overlay for Windows and Linux.

mod aero;
mod app;
mod audio;
mod backup;
mod brightness;
mod catalog;
mod clipboard;
mod color_palette;
mod color_picker;
mod config;
mod emoji;
mod emoji_font;
mod eval;
mod file_index;
mod file_preview;
mod file_preview_window;
mod fixtures;
mod hud;
mod kaomoji;
mod legacy_notes;
mod markdown;
mod media;
mod model;
mod onboarding;
mod paste_stack;
mod patch_notes;
mod path_browse;
mod platform;
mod plugin_view;
mod plugins;
mod prefs;
mod privileged_scan;
mod quicklink;
mod screen_ocr;
mod search;
mod secure_store;
mod settings_window;
mod snippets;
mod system_status;
mod theme;
mod timers;
mod transforms;
mod tray;
mod ui_icons;
mod updater;
mod usage;
mod view;
mod watcher;
mod zip_writer;

#[cfg(test)]
mod tests;

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use rune::{App, AppSpec, Tray, Tx, WindowOptions};

use app::{AppState, StateInit, StatePaths, now_unix};
use clipboard::ClipboardStore;
use model::{Catalog, Settings};
use platform::UiHost;
use platform::fake::FakeHost;
use platform::real::RealHost;
use tray::TraySlot;
use usage::Usage;

/// Per-build single-instance / tray identity so `cargo run` never reopens or fights an installed
/// release instance.
pub fn instance_id() -> &'static str {
    if cfg!(debug_assertions) {
        "dev.rune.runecall.debug"
    } else {
        "dev.rune.runecall"
    }
}

fn window_options() -> WindowOptions {
    let opts = WindowOptions::default()
        .visible(false)
        .borderless(true)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0.0, 0.0));
    // A tool window stays off the taskbar and out of Alt-Tab while remaining activatable.
    #[cfg(windows)]
    let opts = opts.windows(|w| w.tool_window(true));
    opts
}

fn main() {
    if let Some(code) = privileged_scan::run_cli_if_requested() {
        std::process::exit(code);
    }
    let headless = rune::is_headless();

    // Vicinae-style CLI control commands on Linux (`runecall toggle|open|close|clipboard|emoji|state|quit`).
    #[cfg(target_os = "linux")]
    let mut initial_ipc_command: Option<platform::linux::ipc::IpcCommand> = None;
    #[cfg(target_os = "linux")]
    let cli_arg = {
        let args: Vec<String> = std::env::args().skip(1).collect();
        (!args.is_empty()).then(|| args.join(" "))
    };
    #[cfg(target_os = "linux")]
    if !headless
        && let Some(arg) = cli_arg
        && let Some(cmd) = platform::linux::ipc::IpcCommand::parse(&arg)
    {
        match platform::linux::ipc::send_command(&cmd) {
            Ok(reply) => {
                if cmd == platform::linux::ipc::IpcCommand::State {
                    println!("{reply}");
                }
                return;
            }
            Err(platform::linux::ipc::IpcSendError::Unavailable(_)) => {}
            Err(err) => {
                eprintln!("runecall: IPC command failed: {err}");
                std::process::exit(1);
            }
        }
        // No running daemon: exit cleanly for close/quit/state, otherwise boot with that action.
        if matches!(
            cmd,
            platform::linux::ipc::IpcCommand::Close
                | platform::linux::ipc::IpcCommand::Quit
                | platform::linux::ipc::IpcCommand::State
        ) {
            return;
        }
        initial_ipc_command = Some(cmd);
    }

    if !headless && !rune::single_instance(instance_id()) {
        return;
    }
    if !headless {
        updater::cleanup_temp_installers();
    }

    // Headless snapshots and scripts use deterministic fixtures and never touch user files.
    let app_paths = config::AppPaths::discover();
    let fresh_install = !headless && !config::has_existing_install(&app_paths);
    let mut config_issues: Vec<String> = Vec::new();
    let settings = if headless {
        Settings::default()
    } else {
        config_issues.extend(config::ensure_default_files(&app_paths));
        // Built-in Notes was removed without migration. Only interactive startups purge its data.
        config_issues.extend(legacy_notes::delete_legacy_notes(&app_paths.data_dir));
        let mut issues = Vec::new();
        let settings = config::load_settings(&app_paths.settings, &mut issues);
        config_issues.extend(issues);
        settings
    };
    let hotkey = settings.hotkey.clone();
    let clipboard_enabled = settings.clipboard_history;
    let initial_paused = !clipboard_enabled;
    let hotkey_label = config::hotkey_label(&hotkey);

    // Register the bundled colour emoji font process-wide without replacing Rune's bundled
    // Inter faces (`AppSpec::fonts` would replace the default faces).
    rune::ensure_el_hooks();
    let _ = rune::text::add_static_font(emoji_font::BYTES);
    let _ = rune::text::add_static_font(emoji_font::EMOJI18_BYTES);

    let spec = AppSpec::<AppState> {
        on_key: Some(app::handle_app_key),
        poll: if headless { None } else { Some(app::poll_app) },
        scenes: fixtures::SCENES,
        families: (emoji_font::SANS_STACK, emoji_font::MONO_STACK),
        ..AppSpec::new(
            "Runecall",
            theme::WINDOW_SIZE,
            || unreachable!(),
            view::view,
        )
    };
    let mut app = App::new(spec)
        .emoji_family(emoji_font::FAMILY)
        .tab_visits_controls(true)
        .window_options(window_options())
        .windowless()
        .release_gpu_when_closed()
        .on_focus(|s: &mut AppState, focused: bool, tx: &mut Tx| s.on_window_focus(focused, tx))
        .on_reopen(|s: &mut AppState, _has_visible: bool, tx: &mut Tx| {
            // Dev builds start hidden and stay hidden until invoked via hotkey, tray, or CLI, so
            // running `cargo run` again does not pop the launcher open.
            if cfg!(debug_assertions) {
                return true;
            }
            s.show(tx);
            true
        })
        .on_close(app::on_window_closed);
    if !headless && !settings.reduced_motion {
        let mut shaders = vec![view::action_glow_shader_spec()];
        if theme::ThemePreset::from_key(&settings.theme).uses_animated_backdrop() {
            shaders.push(aero::shader_spec());
        }
        app = app.prewarm_shaders(shaders);
    }
    let pre_init_local = if headless {
        Ok(model::LocalPrefs::default())
    } else {
        prefs::load_file(&app_paths.state)
    };
    let saved_settings_placement = pre_init_local
        .as_ref()
        .ok()
        .and_then(|local| local.settings_window_placement);
    let init_settings_window =
        app.shared_window(settings_window::window_spec(saved_settings_placement));
    let init_preview_window = app.shared_window(file_preview_window::window_spec());

    let tray_tooltip = if hotkey_label.is_empty() {
        "Runecall".to_owned()
    } else {
        format!("Runecall - {hotkey_label}")
    };
    let (tray_slot, tray_warning): (TraySlot, Option<String>) = if headless {
        (Arc::new(Mutex::new(None)), None)
    } else {
        tray::spawn(&app, &tray_tooltip, initial_paused)
    };
    let _tray_slot: Arc<Mutex<Option<Tray>>> = Arc::clone(&tray_slot);

    // Non-activating HUD used for post-hide feedback (Copied, Pasted, errors). Optional: if the
    // overlay cannot be created the app still works, only without the toast.
    let hud_handle = if headless {
        None
    } else {
        Some(
            app.overlay(
                rune::OverlaySpec::new("Runecall HUD", hud::HUD_SIZE, hud::hud_view)
                    .options(rune::OverlayOptions {
                        placement: Some(hud::overlay_placement()),
                        display: rune::DisplayTarget::UnderPointer,
                        keys: rune::KeyPolicy::None,
                        input: rune::OverlayInput::None,
                        exclude_from_capture: true,
                        ..Default::default()
                    })
                    .renderer(rune::RendererKind::Cpu)
                    .release_gpu_when_hidden(),
                hud::HudState::default(),
            ),
        )
    };

    let me = app.handle();
    let visible_signal = Arc::new(AtomicBool::new(false));
    #[cfg(target_os = "linux")]
    if !headless
        && let Err(err) =
            platform::linux::ipc::spawn_server(me.clone(), Arc::clone(&visible_signal))
    {
        eprintln!("runecall: IPC server unavailable: {err}");
    }
    let init_hotkey = hotkey.clone();
    let init_paths = app_paths.clone();
    let init_settings = settings.clone();
    app = app.init(move || {
        let paths = init_paths.state_paths();
        let mut issues = config_issues;
        let now = now_unix();
        if !headless {
            // Proactively migrate only complete legacy documents. A damaged or
            // unrecognized file is left byte-for-byte untouched for diagnosis.
            for (label, path) in [
                ("state", paths.state.as_deref()),
                ("usage", paths.usage.as_deref()),
                ("eval history", paths.eval_history.as_deref()),
                ("timers", paths.timers.as_deref()),
                ("clipboard", paths.clipboard.as_deref()),
            ] {
                if let Some(path) = path
                    && let Err(err) = crate::secure_store::migrate_file_if_plaintext_with_format(
                        path,
                        crate::secure_store::LegacyFormat::Json,
                    )
                {
                    eprintln!("runecall: {label} encryption migration: {err}");
                }
            }
            if let Some(path) = paths.file_index.as_deref() {
                let roots = crate::file_index::configured_roots_with_drives(
                    &init_settings,
                    &crate::platform::system_index_roots(),
                );
                let options = crate::file_index::FileScanOptions::from_settings(&init_settings);
                if let Err(err) =
                    crate::file_index::migrate_cache_if_plaintext(path, &roots, &options)
                {
                    eprintln!("runecall: file index encryption migration: {err}");
                }
            }
        }

        // Load pinned/hidden IDs first so clipboard startup pruning respects pinned entries.
        let mut local_writable = true;
        let mut local = if headless {
            model::LocalPrefs::default()
        } else {
            match pre_init_local {
                Ok(local) => local,
                Err(err) => {
                    local_writable = false;
                    issues.push(format!(
                        "{err} (pinned and hidden items start empty; file left untouched)"
                    ));
                    model::LocalPrefs::default()
                }
            }
        };
        if !headless {
            if let Err(err) = prefs::initialize_patch_notes_seen(
                &mut local,
                fresh_install,
                paths.state.as_deref(),
                local_writable,
            ) {
                eprintln!("runecall: initial local state: {err}");
            }
            if let Err(err) = prefs::initialize_onboarding_seen(
                &mut local,
                fresh_install,
                paths.state.as_deref(),
                local_writable,
            ) {
                eprintln!("runecall: onboarding state: {err}");
            }
        }

        // Load clipboard history from local app data; a corrupt/newer file is left untouched
        // (and persistence + orphan-image cleanup stay disabled for this session).
        let clipboard_path = if headless {
            None
        } else {
            paths.clipboard.clone()
        };
        let mut clipboard_writable = true;
        let clip_entries = if let Some(path) = &clipboard_path {
            match clipboard::load_file_with_pins(path, now, &local.pinned) {
                Ok(entries) => entries,
                Err(err) => {
                    clipboard_writable = false;
                    issues.push(format!("{err} (clipboard history left untouched on disk)"));
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        let clipboard = Arc::new(ClipboardStore::new(clip_entries));
        // Mirror pins before spawning the clipboard worker so a capture in the tiny startup
        // window cannot prune pinned entries using an empty pin set.
        clipboard.set_pinned(&local.pinned);
        clipboard.set_persist_enabled(clipboard_writable);
        let paused_signal = Arc::new(AtomicBool::new(!clipboard_enabled));

        // Local usage data; a corrupt cache falls back to empty and stays untouched on disk.
        let mut usage_writable = true;
        let usage = if headless {
            Usage::default()
        } else if let Some(usage_path) = &paths.usage {
            match Usage::load_file(usage_path) {
                Ok(usage) => usage,
                Err(err) => {
                    usage_writable = false;
                    issues.push(format!("{err} (usage file left untouched on disk)"));
                    Usage::default()
                }
            }
        } else {
            Usage::default()
        };

        let search_service = if headless {
            None
        } else {
            match search::worker::SearchService::spawn(me.clone()) {
                Ok(service) => Some(service),
                Err(err) => {
                    issues.push(format!("{err} (using synchronous search)"));
                    None
                }
            }
        };

        let live_eval_service = if headless {
            None
        } else {
            eval::live::LiveEvalService::spawn(me.clone()).ok()
        };
        let weather_service = if headless {
            None
        } else {
            eval::live::weather::WeatherService::spawn(me.clone()).ok()
        };

        let mut timers_writable = true;
        let timers = if headless {
            timers::TimerState::default()
        } else if let Some(timers_path) = &paths.timers {
            match timers::TimerState::load_file(timers_path, now) {
                Ok(state) => state,
                Err(err) => {
                    timers_writable = false;
                    issues.push(format!("{err} (timers left untouched on disk)"));
                    timers::TimerState::default()
                }
            }
        } else {
            timers::TimerState::default()
        };
        let timer_service = if headless {
            None
        } else {
            match timers::TimerService::spawn(me.clone()) {
                Ok(service) => Some(service),
                Err(err) => {
                    issues.push(format!("{err} (timers will still work while visible)"));
                    None
                }
            }
        };

        let host: Box<dyn UiHost> = if headless {
            Box::new(FakeHost::new())
        } else {
            Box::new(RealHost::new(
                me.clone(),
                Arc::clone(&clipboard),
                Arc::clone(&paused_signal),
                Arc::clone(&visible_signal),
                clipboard_path,
                init_paths.commands.clone().into(),
                init_settings.clipboard_denylist.clone(),
                hud_handle,
                Arc::clone(&tray_slot),
                crate::plugins::PluginPaths::from_state_paths(&paths),
                init_settings.plugin_dev_paths.clone(),
                local.plugin_keep_loaded.clone(),
            ))
        };
        let mut state = AppState::new(StateInit {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            catalog: Catalog::default(),
            usage,
            paths: if headless {
                StatePaths::default()
            } else {
                paths
            },
            paused: !clipboard_enabled,
            startup_warning: tray_warning,
            config_issues: issues,
            settings: init_settings,
            local,
            search_service,
            live_eval_service,
            weather_service,
            icons: std::collections::HashMap::new(),
            timers,
            timer_service,
            settings_window: Some(init_settings_window),
            preview_window: Some(init_preview_window),
        });
        state.hotkeys.label = init_hotkey;
        state.local_writable = local_writable;
        state.usage_writable = usage_writable;
        state.timers.writable = timers_writable;
        if headless {
            // Headless runs start hidden with demo data primed, just like the real background
            // app. Scenes make the deck visible; scripts can summon it with the virtual shortcut.
            fixtures::arm_hidden(&mut state);
        } else {
            state.report_updated_on_launch();
            config::reload_commands_if_changed(&mut state);
            state.start_weather_prewarm();
            state.start_initial_index();
            state.start_file_index();
            state.start_auto_update_check();
            state.start_plugin_auto_update_check();
            state.start_plugin_startup_preload();
            #[cfg(target_os = "linux")]
            if let Some(cmd) = initial_ipc_command {
                let handle = me.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_millis(80));
                    handle.update(move |s: &mut AppState, tx: &mut Tx| match cmd {
                        platform::linux::ipc::IpcCommand::Clipboard => {
                            s.toggle_clipboard_scope(tx);
                        }
                        platform::linux::ipc::IpcCommand::Emoji => {
                            s.set_scope(model::Scope::Emoji, tx);
                            if !s.visible {
                                s.show(tx);
                            }
                        }
                        platform::linux::ipc::IpcCommand::Trigger(id) => {
                            s.run_entry_hotkey(&id, tx);
                        }
                        _ => s.show(tx),
                    });
                });
            }
        }
        state
    });
    // Rune does not load the executable's icon resource by itself; build.rs embeds
    // `icons\icon.ico` as resource ID 1 for every window's title bar, taskbar, and Alt+Tab icon.
    #[cfg(target_os = "windows")]
    if !headless {
        rune::set_app_icon_resource(1);
    }
    app.run();
}
