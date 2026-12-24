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

fn rounded_rect_sdf(px: f32, py: f32, half: f32, radius: f32) -> f32 {
    let qx = (px - 22.0).abs() - (half - radius);
    let qy = (py - 22.0).abs() - (half - radius);
    let out = ((qx.max(0.0)).powi(2) + (qy.max(0.0)).powi(2)).sqrt();
    out + qx.max(qy).min(0.0) - radius
}

/// Programmatic 44×44 tray glyph matching the `Warm Carbon` / `Prompt + Dot` mark.
/// Shared by the tray icon and the in-app Settings header: matte carbon rounded tile, subtle
/// charcoal rim, crisp white terminal chevron, and warm orange dot.
fn logo_rgba() -> (u32, Vec<u8>) {
    const SIZE: u32 = 44;
    let mut pixels = vec![0u8; (SIZE * SIZE * 4) as usize];
    let bg = [21u8, 20, 18]; // #151412
    let border = [44u8, 42, 39]; // #2C2A27
    let chevron_fg = [236u8, 234, 229]; // #ECEAE5
    let dot_fg = [235u8, 123, 62]; // #EB7B3E
    let blend = |base: [u8; 3], top: [u8; 3], t: f32| -> [u8; 3] {
        [
            (base[0] as f32 + (top[0] as f32 - base[0] as f32) * t).round() as u8,
            (base[1] as f32 + (top[1] as f32 - base[1] as f32) * t).round() as u8,
            (base[2] as f32 + (top[2] as f32 - base[2] as f32) * t).round() as u8,
        ]
    };
    for y in 0..SIZE {
        for x in 0..SIZE {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let sdf = rounded_rect_sdf(px, py, 19.0, 7.5);
            let coverage = (0.5 - sdf).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            let mut color = bg;
            let rim = (1.5 - sdf.abs()).clamp(0.0, 1.0) * 0.85;
            color = blend(color, border, rim);

            // Crisp white terminal chevron `>`.
            let chevron = segment_distance(px, py, 14.0, 16.0, 24.0, 23.0)
                .min(segment_distance(px, py, 24.0, 23.0, 14.0, 30.0));
            let mark = (2.1 - chevron + 0.5).clamp(0.0, 1.0);
            color = blend(color, chevron_fg, mark);

            // Warm orange dot in the top-right corner (`lymbery.dev •`).
            let dot_dist = ((px - 31.5).powi(2) + (py - 12.5).powi(2)).sqrt();
            let dot = (3.4 - dot_dist + 0.5).clamp(0.0, 1.0);
            color = blend(color, dot_fg, dot);

            let idx = ((y * SIZE + x) * 4) as usize;
            pixels[idx..idx + 4].copy_from_slice(&[
                color[0],
                color[1],
                color[2],
                (coverage * 255.0).round() as u8,
            ]);
        }
    }
    (SIZE, pixels)
}

/// The Runecall logo as RGBA pixels for in-app rendering (cached per UI thread so repeated view
/// rebuilds reuse the same texture).
pub fn logo_pixels() -> rune::Pixels {
    thread_local! {
        static LOGO: std::cell::OnceCell<rune::Pixels> = const { std::cell::OnceCell::new() };
    }
    LOGO.with(|cell| {
        cell.get_or_init(|| {
            let (size, rgba) = logo_rgba();
            rune::Pixels::from_rgba(size, size, rgba)
        })
        .clone()
    })
}

/// System tray glyph built from the shared Runecall logo pixels.
pub fn tray_icon() -> TrayIcon {
    let (size, pixels) = logo_rgba();
    TrayIcon::rgba(size, size, pixels)
}

/// Minimal tray menu: open the launcher, open Settings, or quit.
pub fn tray_menu(_paused: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open Runecall"),
        TrayItem::action("settings", "Settings"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit Runecall"),
    ]
}

/// Create the tray and return a shared slot that lets the host refresh its menu.
pub fn spawn(app: &App<AppState>, tooltip: &str, paused: bool) -> (TraySlot, Option<String>) {
    let slot: TraySlot = Arc::new(Mutex::new(None));
    let tray_app = app.handle();
    let spec = TraySpec::new(crate::instance_id(), "Runecall", tray_icon())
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
            "settings" => {
                tray_app.update(|s: &mut AppState, tx: &mut Tx| s.tray_open_settings(tx));
            }
            "quit" => {
                tray_app.update(|s: &mut AppState, _tx: &mut Tx| {
                    s.quit_application();
                });
            }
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
