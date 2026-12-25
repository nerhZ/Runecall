//! System tray icon, menu, and callbacks.

use std::sync::{Arc, Mutex};

use rune::{App, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};

use crate::app::AppState;

pub type TraySlot = Arc<Mutex<Option<Tray>>>;

const LOGO_SVG: &[u8] = include_bytes!("../packaging/linux/runecall.svg");

/// Rasterize the shared Runecall Summon Rune SVG (`packaging/linux/runecall.svg`) at `size` px.
fn logo_rgba(size: u32) -> (u32, Vec<u8>) {
    let options = rune::SvgRasterOptions::new(size);
    match rune::svg_rgba_with_options(LOGO_SVG, &options) {
        Ok((width, height, rgba)) if width == height => (width, rgba),
        Ok((width, height, rgba)) => {
            eprintln!("runecall: logo SVG rasterized non-square ({width}x{height})");
            (width.min(height), rgba)
        }
        Err(err) => {
            eprintln!("runecall: logo SVG could not be rasterized: {err}");
            (1, vec![0, 0, 0, 0])
        }
    }
}

/// The Runecall logo as RGBA pixels for in-app rendering (cached per UI thread so repeated view
/// rebuilds reuse the same texture).
pub fn logo_pixels() -> rune::Pixels {
    thread_local! {
        static LOGO: std::cell::OnceCell<rune::Pixels> = const { std::cell::OnceCell::new() };
    }
    LOGO.with(|cell| {
        cell.get_or_init(|| {
            let (size, rgba) = logo_rgba(88);
            rune::Pixels::from_rgba(size, size, rgba)
        })
        .clone()
    })
}

/// System tray glyph built from the shared Runecall logo SVG.
pub fn tray_icon() -> TrayIcon {
    let (size, pixels) = logo_rgba(64);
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
