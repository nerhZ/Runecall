//! Detached log/text preview window registration, placement, and lifecycle hooks.

use rune::{Chrome, SharedWindowSpec, Tx, WindowOptions};

use crate::app::AppState;
use crate::platform::LauncherMonitor;
use crate::view;

pub const KEY: &str = "file-preview";
pub const MAIN_WINDOW_KEY: &str = "main";
pub const TITLE: &str = "Runecall Preview";
pub const SIZE: (f32, f32) = (880.0, 560.0);
pub const MIN_SIZE: (f32, f32) = (520.0, 320.0);

/// Physical frame chosen for the preview window relative to the launcher monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewFrame {
    pub position: (i32, i32),
    pub size: (u32, u32),
    pub content_size: (u32, u32),
}

fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Center the preview horizontally and anchor its top near the launcher's top, shifted down far
/// enough to leave the search header visible above it (matching the detached Quick Look feel).
pub fn frame_on_monitor(monitor: LauncherMonitor) -> PreviewFrame {
    let scale = sanitize_scale(monitor.scale);
    let ((mut work_x, mut work_y), (mut work_w, mut work_h)) = monitor.work_area;
    if monitor.logical_coordinates {
        let to_physical = |value: i32| (value as f64 * scale).round() as i32;
        work_x = to_physical(work_x);
        work_y = to_physical(work_y);
        work_w = (work_w as f64 * scale).round().max(1.0) as u32;
        work_h = (work_h as f64 * scale).round().max(1.0) as u32;
    }
    let work_w = work_w.max(1) as f32;
    let work_h = work_h.max(1) as f32;
    let margin = (20.0 * scale as f32)
        .min(work_w / 4.0)
        .min(work_h / 4.0)
        .max(0.0);
    let max_w = (work_w - margin * 2.0).max(1.0);
    let max_h = (work_h - margin * 2.0).max(1.0);
    let preview_w = (SIZE.0 * scale as f32).min(max_w).max(1.0);
    let preview_h = (SIZE.1 * scale as f32).min(max_h).max(1.0);
    let launcher_w = crate::theme::WINDOW_SIZE.0 * scale as f32;
    let launcher_h = crate::theme::WINDOW_SIZE.1 * scale as f32;
    let launcher_left = work_x as f32 + (work_w - launcher_w) * 0.5;
    let launcher_top = work_y as f32 + (work_h - launcher_h) * 0.5;
    let x = launcher_left + (launcher_w - preview_w) * 0.5;
    let desired_top = launcher_top + 126.0 * scale as f32;
    let max_top = work_y as f32 + work_h - preview_h - margin;
    let y = desired_top.min(max_top).max(work_y as f32 + margin);
    let x = x.clamp(
        work_x as f32 + margin,
        work_x as f32 + work_w - preview_w - margin,
    );
    let size = (
        preview_w.round().max(1.0) as u32,
        preview_h.round().max(1.0) as u32,
    );
    PreviewFrame {
        position: (x.round() as i32, y.round() as i32),
        size,
        content_size: size,
    }
}

pub fn window_spec() -> SharedWindowSpec<AppState> {
    let options = WindowOptions::default()
        .visible(false)
        .borderless(true)
        .transparent(true)
        .resizable(true)
        .always_on_top(true);
    SharedWindowSpec::new(KEY, TITLE, SIZE, view::file_preview_window_view)
        .options(options)
        .chrome(Chrome {
            drag_regions: true,
            ..Chrome::DEFAULT
        })
        .min_size(MIN_SIZE)
        .keep_running()
        .on_key(on_key)
        .on_close(on_close)
        .on_open_failed(on_open_failed)
        .on_visibility(on_visibility)
        .poll(on_poll)
}

fn on_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    s.handle_preview_window_key(ev, tx)
}

fn on_visibility(s: &mut AppState, visible: bool, tx: &mut Tx) {
    if visible && tx.window_key() == Some(KEY) {
        s.poll_preview_window(tx);
    }
}

fn on_poll(s: &mut AppState, _now: f64, tx: &mut Tx) -> bool {
    s.poll_preview_window(tx);
    false
}

fn on_close(s: &mut AppState, tx: &mut Tx) {
    s.preview_window_closed(tx);
}

fn on_open_failed(s: &mut AppState, _reason: &str, tx: &mut Tx) {
    s.preview_window_closed(tx);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(x: i32, y: i32, w: u32, h: u32, scale: f64) -> LauncherMonitor {
        LauncherMonitor {
            work_area: ((x, y), (w, h)),
            scale,
            logical_coordinates: false,
        }
    }

    #[test]
    fn preview_window_is_centered_over_launcher_and_clamped_to_work_area() {
        let frame = frame_on_monitor(monitor(0, 0, 2560, 1440, 1.0));
        assert_eq!(frame.size, (880, 560));
        assert_eq!(frame.position.0, (2560 - 880) / 2);
        assert!(frame.position.1 > (1440 - 608) / 2);
        assert!(frame.position.1 + 560 <= 1440);

        let small = frame_on_monitor(monitor(0, 0, 1000, 640, 1.0));
        assert!(small.size.0 <= 960 && small.size.1 <= 600);
        assert!(small.position.0 >= 20);
        assert!(small.position.1 >= 20);
        assert!(small.position.1 + small.size.1 as i32 <= 620);

        let logical = LauncherMonitor {
            work_area: ((0, 0), (1280, 720)),
            scale: 2.0,
            logical_coordinates: true,
        };
        let logical_frame = frame_on_monitor(logical);
        assert_eq!(logical_frame.size, (1760, 1120));
        assert!(logical_frame.position.0 > 0);
        assert!(logical_frame.position.0 + 1760 <= 2560);
        assert!(logical_frame.position.1 + 1120 <= 1440);

        let tiny = frame_on_monitor(monitor(-10, -10, 40, 40, 1.0));
        assert!(tiny.size.0 >= 1 && tiny.size.1 >= 1);
        assert!(tiny.position.0 >= -10 && tiny.position.1 >= -10);
    }
}
