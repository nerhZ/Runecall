//! Standalone Settings window registration and lifecycle hooks.

use rune::{Chrome, SharedWindowSpec, Titlebar, Tx, WindowOptions, WindowPlacement};

use crate::app::AppState;
use crate::view;

pub const KEY: &str = "settings";
pub const MAIN_WINDOW_KEY: &str = "main";
pub const TITLE: &str = "Runecall Settings";
const PLACEMENT_WAKE: rune::WakeKey = rune::WakeKey::new(1);
pub const SIZE: (f32, f32) = (1120.0, 740.0);
pub const MIN_SIZE: (f32, f32) = (900.0, 640.0);
pub const TITLEBAR_HEIGHT: f32 = 36.0;
/// Logical margin kept between the Settings window and the target monitor's work-area edges.
const MONITOR_MARGIN: f32 = 24.0;

/// Physical frame chosen for a monitor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SettingsFrame {
    /// Top-left outer frame position in physical desktop pixels.
    pub position: (i32, i32),
    /// Physical outer frame size in pixels.
    pub size: (u32, u32),
    /// Physical content size in pixels (outer size minus the custom frame borders).
    pub content_size: (u32, u32),
}

fn sanitize_scale(scale: f64) -> f64 {
    if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    }
}

/// Pick the Settings frame on `monitor`: keep the saved logical size (clamped to the new minimum
/// and the work area) and always center the window on that monitor, ignoring the last position.
pub fn frame_on_monitor(
    saved: Option<crate::model::SavedWindowPlacement>,
    monitor: crate::platform::LauncherMonitor,
) -> SettingsFrame {
    let target_scale = sanitize_scale(monitor.scale);
    let ((work_x, work_y), (work_w, work_h)) = monitor.work_area;
    let work_w = work_w.max(1);
    let work_h = work_h.max(1);
    let margin_px = (MONITOR_MARGIN * target_scale as f32).round().max(0.0) as i32;
    let inner_left = work_x.saturating_add(margin_px);
    let inner_top = work_y.saturating_add(margin_px);
    let inner_right = work_x
        .saturating_add(work_w as i32)
        .saturating_sub(margin_px);
    let inner_bottom = work_y
        .saturating_add(work_h as i32)
        .saturating_sub(margin_px);
    let inner_w = (inner_right - inner_left).max(1);
    let inner_h = (inner_bottom - inner_top).max(1);

    let (content_logical, border_logical) = match saved {
        Some(saved) if saved.content_size.0 > 0 && saved.content_size.1 > 0 => {
            let scale = sanitize_scale(saved.scale);
            let content = (
                saved.content_size.0 as f32 / scale as f32,
                saved.content_size.1 as f32 / scale as f32,
            );
            let border = saved
                .outer_size
                .filter(|outer| outer.0 > 0 && outer.1 > 0)
                .map(|outer| {
                    (
                        (outer.0 as f32 / scale as f32 - content.0).max(0.0),
                        (outer.1 as f32 / scale as f32 - content.1).max(0.0),
                    )
                })
                .unwrap_or((0.0, 0.0));
            (content, border)
        }
        _ => (SIZE, (0.0, 0.0)),
    };
    let desired_outer_logical = (
        content_logical.0 + border_logical.0,
        content_logical.1 + border_logical.1,
    );
    let max_logical_w = inner_w as f32 / target_scale as f32;
    let max_logical_h = inner_h as f32 / target_scale as f32;
    let width_logical = desired_outer_logical.0.clamp(
        (MIN_SIZE.0 + border_logical.0).min(max_logical_w),
        max_logical_w.max(1.0),
    );
    let height_logical = desired_outer_logical.1.clamp(
        (MIN_SIZE.1 + border_logical.1).min(max_logical_h),
        max_logical_h.max(1.0),
    );
    let content_width_logical = (width_logical - border_logical.0).max(1.0);
    let content_height_logical = (height_logical - border_logical.1).max(1.0);
    let size = (
        (width_logical * target_scale as f32).round().max(1.0) as u32,
        (height_logical * target_scale as f32).round().max(1.0) as u32,
    );
    let content_size = (
        (content_width_logical * target_scale as f32)
            .round()
            .max(1.0) as u32,
        (content_height_logical * target_scale as f32)
            .round()
            .max(1.0) as u32,
    );

    let (x, y) = (
        inner_left + (inner_w - size.0 as i32) / 2,
        inner_top + (inner_h - size.1 as i32) / 2,
    );
    SettingsFrame {
        position: (x, y),
        size,
        content_size,
    }
}

fn placement(saved: crate::model::SavedWindowPlacement) -> WindowPlacement {
    WindowPlacement {
        position: saved.position,
        content_position: saved.position,
        content_size: saved.content_size,
        scale: saved.scale,
        maximized: false,
        minimized: false,
        full_screen: false,
        restore: None,
        display: None,
        work_area: None,
    }
}

pub fn window_spec(
    saved: Option<crate::model::SavedWindowPlacement>,
) -> SharedWindowSpec<AppState> {
    let options = WindowOptions::default()
        .visible(false)
        .resizable(true)
        .transparent(true);
    let titlebar = Titlebar::new(TITLEBAR_HEIGHT)
        .controls(false)
        .own_frame(true);
    let mut spec = SharedWindowSpec::new(KEY, TITLE, SIZE, view::settings_window_view)
        .options(options)
        .titlebar(titlebar)
        .chrome(Chrome {
            drag_regions: true,
            ..Chrome::DEFAULT
        })
        .min_size(MIN_SIZE)
        .keep_running()
        .on_created(disable_native_frame)
        .on_key(on_key)
        .on_close(on_close)
        .on_open_failed(on_open_failed)
        .on_visibility(on_visibility)
        .on_placement(on_placement)
        .poll(poll_settings_window);
    if let Some(saved) = saved {
        spec = spec.window_placement(placement(saved));
    } else {
        spec = spec.centered();
    }
    spec
}

/// Strip the Windows native non-client outline so the 28 pt rounded card is the only edge.
pub fn disable_native_frame(handle: rune::WindowHandle) {
    #[cfg(windows)]
    {
        use rune::raw_window_handle::RawWindowHandle;
        let _ = handle.with_raw_handle(|raw| {
            if let RawWindowHandle::Win32(win) = raw.as_raw() {
                crate::platform::windows::windows::disable_native_frame(win.hwnd.get());
            }
        });
    }
    #[cfg(not(windows))]
    {
        let _ = handle;
    }
}

fn on_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
    s.handle_settings_window_key(ev, tx)
}

fn on_close(s: &mut AppState, tx: &mut Tx) {
    s.settings_window_closed_callback(tx);
}

fn on_open_failed(s: &mut AppState, reason: &str, tx: &mut Tx) {
    s.settings_window_open_failed(reason, tx);
}

fn on_visibility(s: &mut AppState, visible: bool, tx: &mut Tx) {
    if tx.window_key() != Some(KEY) {
        return;
    }
    if !visible {
        s.flush_settings_window_placement();
        return;
    }
    if s.settings_ui.scroll_pending_top {
        s.settings_ui.scroll_pending_top = false;
        tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
    }
    if let Some(key) = s.settings_ui.pending_focus.take() {
        tx.focus_when_shown(key, true);
    }
}

fn on_placement(s: &mut AppState, placement: WindowPlacement, tx: &mut Tx) -> bool {
    if s.stage_settings_window_placement(placement) {
        // One keyed wake replaces earlier deadlines while dragging instead of accumulating them.
        tx.wake_after_key(PLACEMENT_WAKE, std::time::Duration::from_millis(400));
    }
    false
}

fn poll_settings_window(s: &mut AppState, _now: f64, tx: &mut Tx) -> bool {
    s.poll_settings_window(tx);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::SavedWindowPlacement;
    use crate::platform::LauncherMonitor;

    fn monitor(x: i32, y: i32, w: u32, h: u32, scale: f64) -> LauncherMonitor {
        LauncherMonitor {
            work_area: ((x, y), (w, h)),
            scale,
            logical_coordinates: false,
        }
    }

    fn saved(
        pos: (i32, i32),
        size: (u32, u32),
        scale: f64,
        maximized: bool,
    ) -> SavedWindowPlacement {
        SavedWindowPlacement {
            position: pos,
            content_size: size,
            outer_size: None,
            scale,
            maximized,
            restore: None,
        }
    }

    #[test]
    fn settings_without_saved_placement_centers_on_launcher_monitor() {
        let frame = frame_on_monitor(None, monitor(1920, 0, 2560, 1400, 1.5));
        assert_eq!(frame.size, (1680, 1110));
        assert_eq!(frame.position, (2360, 145));
    }

    #[test]
    fn settings_on_another_monitor_moves_and_centers_at_saved_logical_size() {
        let frame = frame_on_monitor(
            Some(saved((100, 100), (1600, 1200), 2.0, false)),
            monitor(1920, 0, 2560, 1400, 1.5),
        );
        // Saved logical 800x600 clamps to the new 900x640 minimum, then scales to 1350x960.
        assert_eq!(frame.size, (1350, 960));
        assert_eq!(frame.position, (2525, 220));
    }

    #[test]
    fn settings_reopen_ignores_saved_position_and_centers_on_launcher_monitor() {
        let frame = frame_on_monitor(
            Some(saved((2500, 200), (1680, 1110), 1.5, false)),
            monitor(1920, 0, 2560, 1400, 1.5),
        );
        assert_eq!(frame.size, (1680, 1110));
        assert_eq!(frame.position, (2360, 145));

        let moved = frame_on_monitor(
            Some(saved((3000, 300), (1680, 1110), 1.5, false)),
            monitor(1920, 0, 2560, 1400, 1.5),
        );
        assert_eq!(moved.position, frame.position);
    }

    #[test]
    fn settings_off_screen_or_maximized_placement_centers_normally() {
        let frame = frame_on_monitor(
            Some(saved((-2400, 100), (1120, 740), 1.0, true)),
            monitor(0, 0, 1920, 1040, 1.0),
        );
        assert_eq!(frame.size, (1120, 740));
        assert_eq!(frame.position, (400, 150));
    }

    #[test]
    fn settings_reopen_uses_saved_outer_size_without_shrinking_content() {
        let mut placement = saved((2500, 200), (1680, 1110), 1.5, false);
        placement.outer_size = Some((1704, 1134));
        let first = frame_on_monitor(Some(placement), monitor(1920, 0, 2560, 1400, 1.5));
        assert_eq!(first.size, (1704, 1134));
        assert_eq!(first.content_size, (1680, 1110));
        let second = frame_on_monitor(Some(placement), monitor(1920, 0, 2560, 1400, 1.5));
        assert_eq!(second.size, first.size);
        assert_eq!(second.content_size, first.content_size);
        assert_eq!(second.position, first.position);
    }

    #[test]
    fn settings_clamps_to_smaller_work_area() {
        let frame = frame_on_monitor(None, monitor(0, 0, 1280, 720, 1.0));
        assert_eq!(frame.size, (1120, 672));
        assert_eq!(frame.position, (80, 24));
    }
}
