#![deny(unsafe_code)]

//! Rune Command — a keyboard-first command overlay for Windows.

mod app;
mod catalog;
mod clipboard;
mod config;
mod file_index;
mod fixtures;
mod hud;
mod model;
mod platform;
mod prefs;
mod search;
mod snippets;
mod theme;
mod tray;
mod usage;
mod view;
mod watcher;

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

fn on_hotkey(s: &mut AppState, tx: &mut Tx) {
    s.toggle(tx);
}

fn window_options() -> WindowOptions {
    WindowOptions::default()
        .visible(false)
        .borderless(true)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .min_size((0.0, 0.0))
        // A tool window stays off the taskbar and out of Alt-Tab while remaining activatable.
        .windows(|w| w.tool_window(true))
}

fn main() {
    if !rune::single_instance("dev.rune.rune-command") {
        return;
    }
    let headless = rune::is_headless();

    // Headless snapshots and scripts use deterministic fixtures and never touch user files.
    let app_paths = config::AppPaths::discover();
    let mut config_issues: Vec<String> = Vec::new();
    let settings = if headless {
        Settings::default()
    } else {
        config_issues.extend(config::ensure_default_files(&app_paths));
        let mut issues = Vec::new();
        let settings = config::load_settings(&app_paths.settings, &mut issues);
        config_issues.extend(issues);
        settings
    };
    let hotkey = settings.hotkey.clone();
    let clipboard_enabled = settings.clipboard_history;
    let initial_paused = !clipboard_enabled;
    let hotkey_label = config::hotkey_label(&hotkey);

    let spec = AppSpec::<AppState> {
        on_key: Some(app::handle_app_key),
        scenes: fixtures::SCENES,
        ..AppSpec::new(
            "Rune Command",
            theme::WINDOW_SIZE,
            || unreachable!(),
            view::view,
        )
    };
    let mut app = App::new(spec)
        .window_options(window_options())
        .keep_running()
        .global_shortcut(&hotkey, on_hotkey)
        .on_focus(|s: &mut AppState, focused: bool, tx: &mut Tx| s.on_window_focus(focused, tx))
        .on_close(app::on_window_closed);

    let shortcut_probe = app.handle();
    let hotkey_for_warning = hotkey.clone();
    app = app.on_ready(move |_| {
        let errors = shortcut_probe.take_shortcut_errors();
        if !errors.is_empty() {
            let message = format!(
                "Could not register {}: {:?}. Use the tray icon or edit config.toml.",
                config::hotkey_label(&hotkey_for_warning),
                errors[0]
            );
            eprintln!("rune-command: {message}");
            shortcut_probe.update(move |s: &mut AppState, _: &mut Tx| {
                s.startup_warning = Some(message);
            });
        }
    });

    let tray_tooltip = if hotkey_label.is_empty() {
        "Rune Command".to_owned()
    } else {
        format!("Rune Command — {hotkey_label}")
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
        Some(app.overlay(
            rune::OverlaySpec::new("Rune Command HUD", hud::HUD_SIZE, hud::hud_view).options(
                rune::OverlayOptions {
                    placement: Some(hud::overlay_placement()),
                    display: rune::DisplayTarget::UnderPointer,
                    keys: rune::KeyPolicy::None,
                    input: rune::OverlayInput::None,
                    exclude_from_capture: true,
                    ..Default::default()
                },
            ),
            hud::HudState::default(),
        ))
    };

    let me = app.handle();
    let init_hotkey = hotkey.clone();
    let init_paths = app_paths.clone();
    let init_settings = settings.clone();
    app = app.init(move || {
        let paths = init_paths.state_paths();
        let mut issues = config_issues;
        let now = now_unix();

        // Load clipboard history from local app data; a corrupt file is reported and left alone
        // until the next capture rewrites valid JSON.
        let clipboard_path = if headless {
            None
        } else {
            paths.clipboard.clone()
        };
        let clip_entries = if let Some(path) = &clipboard_path {
            match clipboard::load_file(path, now) {
                Ok(entries) => entries,
                Err(err) => {
                    issues.push(format!("{err} (starting clipboard history empty)"));
                    Vec::new()
                }
            }
        } else {
            Vec::new()
        };
        let clipboard = Arc::new(ClipboardStore::new(clip_entries));
        let paused_signal = Arc::new(AtomicBool::new(!clipboard_enabled));
        let visible_signal = Arc::new(AtomicBool::new(false));

        // Local usage data; a corrupt cache falls back to empty with an inline note.
        let usage = if headless {
            Usage::default()
        } else if let Some(usage_path) = &paths.usage {
            match Usage::load_file(usage_path) {
                Ok(usage) => usage,
                Err(err) => {
                    issues.push(format!("{err} (usage history starts fresh)"));
                    Usage::default()
                }
            }
        } else {
            Usage::default()
        };

        // Pinned/hidden IDs live in local state JSON, separate from config.toml.
        let local = if headless {
            model::LocalPrefs::default()
        } else if let Some(state_path) = &paths.state {
            match prefs::load_file(state_path) {
                Ok(local) => local,
                Err(err) => {
                    issues.push(format!("{err} (pinned and hidden items start empty)"));
                    model::LocalPrefs::default()
                }
            }
        } else {
            model::LocalPrefs::default()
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
            icons: std::collections::HashMap::new(),
        });
        state.hotkey = init_hotkey;
        if headless {
            // Headless runs start hidden with demo data primed, just like the real background
            // app. Scenes make the deck visible; scripts can summon it with the virtual shortcut.
            fixtures::arm_hidden(&mut state);
        } else {
            config::reload_commands_if_changed(&mut state);
            state.start_initial_index();
            state.start_file_index();
        }
        state
    });
    app.run();
}
