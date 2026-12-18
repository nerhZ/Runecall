#![forbid(unsafe_code)]

//! Rune Command — a keyboard-first command overlay for Windows.

mod app;
mod clipboard;
mod config;
mod fixtures;
mod model;
mod platform;
mod search;
mod theme;
mod usage;
mod view;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{App, AppSpec, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx, WindowOptions};

use app::{AppState, StateInit, StatePaths};
use clipboard::ClipboardStore;
use model::Catalog;
use platform::fake::FakeHost;
use platform::real::RealHost;
use platform::UiHost;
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
}

fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { ((px - ax) * dx + (py - ay) * dy) / len2 } else { 0.0 }.clamp(0.0, 1.0);
    let (cx, cy) = (ax + dx * t, ay + dy * t);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

fn tray_icon() -> TrayIcon {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let (bg, fg) = ([112u8, 118, 255], [255u8, 255, 255]);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let dist = ((px - 22.0).powi(2) + (py - 22.0).powi(2)).sqrt();
            let coverage = (19.0 - dist + 0.5).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let chevron = segment_distance(px, py, 15.5, 26.5, 22.0, 17.0)
                .min(segment_distance(px, py, 22.0, 17.0, 28.5, 26.5));
            let mark = (1.8 - chevron + 0.5).clamp(0.0, 1.0);
            let mut c = [0u8; 3];
            for i in 0..3 {
                c[i] = (bg[i] as f32 + (fg[i] as f32 - bg[i] as f32) * mark).round() as u8;
            }
            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[c[0], c[1], c[2], (coverage * 255.0).round() as u8]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels)
}

fn tray_menu() -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Rune Command"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Rune Command"),
    ]
}

fn build_tray(app: &App<AppState>) -> (Option<Tray>, Option<String>) {
    let tray_app = app.handle();
    let spec = TraySpec::new("dev.rune.rune-command", "Rune Command", tray_icon())
        .tooltip("Rune Command — Alt+Space")
        .menu(tray_menu());
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => {
            let _ = tray_app.update(|s: &mut AppState, tx: &mut Tx| s.toggle(tx));
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => {
                let _ = tray_app.update(|s: &mut AppState, tx: &mut Tx| {
                    if !s.visible {
                        s.show(tx);
                    }
                });
            }
            "quit" => tray_app.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => (Some(tray), None),
        Err(err) => (None, Some(format!("System tray unavailable: {err}"))),
    }
}

fn main() {
    if !rune::single_instance("dev.rune.rune-command") {
        return;
    }
    let headless = rune::is_headless();

    let spec = AppSpec::<AppState> {
        on_key: Some(app::handle_app_key),
        scenes: fixtures::SCENES,
        ..AppSpec::new("Rune Command", theme::WINDOW_SIZE, || unreachable!(), view::view)
    };
    let mut app = App::new(spec)
        .window_options(window_options())
        .keep_running()
        .global_shortcut("alt+space", on_hotkey)
        .on_focus(|s: &mut AppState, focused: bool, tx: &mut Tx| s.on_window_focus(focused, tx));

    let shortcut_probe = app.handle();
    app = app.on_ready(move |_| {
        let errors = shortcut_probe.take_shortcut_errors();
        if !errors.is_empty() {
            let message = format!(
                "Could not register Alt+Space: {:?}. Use the tray icon or edit config.toml.",
                errors[0]
            );
            shortcut_probe.update(move |s: &mut AppState, _: &mut Tx| {
                s.startup_warning = Some(message);
            });
        }
    });

    let (tray, tray_warning) = if headless { (None, None) } else { build_tray(&app) };
    let _tray = tray;

    let me = app.handle();
    app = app.init(move || {
        let clipboard = Arc::new(ClipboardStore::new(Vec::new()));
        let paused_signal = Arc::new(AtomicBool::new(false));
        let visible_signal = Arc::new(AtomicBool::new(false));
        let host: Box<dyn UiHost> = if headless {
            Box::new(FakeHost::new())
        } else {
            Box::new(RealHost::new(me.clone()))
        };
        let mut state = AppState::new(StateInit {
            host,
            clipboard,
            paused_signal,
            visible_signal,
            catalog: Catalog::default(),
            usage: Usage::default(),
            paths: StatePaths::default(),
            paused: false,
            startup_warning: tray_warning,
            config_issue: None,
        });
        if headless {
            fixtures::apply_demo(&mut state);
        }
        state
    });
    app.run();
}
