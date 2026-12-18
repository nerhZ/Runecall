//! System tray icon, menu, and callbacks.

use std::sync::{Arc, Mutex};

use rune::{App, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};

use crate::app::AppState;

pub type TraySlot = Arc<Mutex<Option<Tray>>>;

fn segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        ((px - ax) * dx + (py - ay) * dy) / len2
    } else {
        0.0
    }
    .clamp(0.0, 1.0);
    let (cx, cy) = (ax + dx * t, ay + dy * t);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Programmatic 44×44 tray glyph: iris disc with a white command chevron.
pub fn tray_icon() -> TrayIcon {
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
            pixels[idx..idx + 4].copy_from_slice(&[
                c[0],
                c[1],
                c[2],
                (coverage * 255.0).round() as u8,
            ]);
        }
    }
    TrayIcon::rgba(SIZE, SIZE, pixels)
}

/// Tray menu; the clipboard item is a checkable "record" toggle.
pub fn tray_menu(paused: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Runekey"),
        TrayItem::Separator,
        TrayItem::check("toggle-clipboard", "Record clipboard history", !paused),
        TrayItem::action("clear-clipboard", "Clear clipboard history…"),
        TrayItem::Separator,
        TrayItem::action("commands", "Edit commands.toml"),
        TrayItem::action("config-folder", "Open config folder"),
        TrayItem::action("reload", "Reload commands & apps"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Runekey"),
    ]
}

/// Create the tray and return a shared slot that lets the host refresh its menu.
pub fn spawn(app: &App<AppState>, tooltip: &str, paused: bool) -> (TraySlot, Option<String>) {
    let slot: TraySlot = Arc::new(Mutex::new(None));
    let tray_app = app.handle();
    let spec = TraySpec::new("dev.rune.runekey", "Runekey", tray_icon())
        .tooltip(tooltip)
        .menu(tray_menu(paused));
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => {
            tray_app.update(|s: &mut AppState, tx: &mut Tx| s.toggle(tx));
        }
        TrayEvent::Menu(id) => match id.as_str() {
            "open" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| {
                    if !s.visible {
                        s.show(tx);
                    } else {
                        tx.focus("query", false);
                    }
                });
            }
            "toggle-clipboard" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_toggle_clipboard(tx));
            }
            "clear-clipboard" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_clear_clipboard(tx));
            }
            "commands" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_open_commands(tx));
            }
            "config-folder" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_open_config_folder(tx));
            }
            "reload" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_reload(tx));
            }
            "quit" => tray_app.quit(),
            _ => {}
        },
        _ => {}
    }) {
        Ok(tray) => {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(tray);
            (slot, None)
        }
        Err(err) => (slot, Some(format!("System tray unavailable: {err}"))),
    }
}

/// Replace the live tray menu (no-op before tray creation or in headless runs).
pub fn sync_menu(slot: &TraySlot, paused: bool) {
    let guard = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(tray) = guard.as_ref() {
        tray.set_menu(tray_menu(paused));
    }
}
