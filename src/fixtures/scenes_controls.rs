use super::*;

pub fn scene_timers(state: &mut AppState) {
    use crate::timers::{StopwatchState, TimerKind, TimerState};
    apply_demo(state);
    let mut timers = TimerState::default();
    let _ = timers.start_countdown("Tea", 15 * 60, NOW);
    if let Some(entry) = timers.timers.first_mut() {
        entry.remaining_secs = 14 * 60 + 35;
    }
    let _ = timers.start_pomodoro(25 * 60, 5 * 60, NOW);
    if let Some(entry) = timers.timers.first_mut() {
        entry.total_secs = 5 * 60;
        entry.remaining_secs = 4 * 60 + 12;
        if let TimerKind::Pomodoro { on_break, .. } = &mut entry.kind {
            *on_break = true;
        }
    }
    timers.stopwatch = StopwatchState {
        running: true,
        elapsed_secs: 12 * 60 + 34,
    };
    state.timers.data = timers;
    state.set_query_text("timer");
}

pub fn scene_brightness(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("brightness");
}

pub fn scene_brightness_unsupported(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("brightness");
    state.system.brightness = crate::brightness::BrightnessState::Unsupported(
        "Brightness control is not supported on this display.".to_owned(),
    );
    state.invalidate_snapshot();
    state.recompute(true);
}

pub fn scene_audio_volume(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("volume");
}

pub fn scene_audio_devices(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("output devices");
}

pub fn scene_media(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("now playing");
}

pub fn scene_media_none(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("now playing");
    state.system.media = crate::media::MediaState::NoSession;
    state.invalidate_snapshot();
    state.recompute(true);
}

pub fn scene_screen_ocr(state: &mut AppState) {
    apply_demo(state);
    state.overlays.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Text(
        "Quarterly roadmap\n\nCopy text from screenshots\nDesign review notes\nSelect text on screen with Runecall"
            .to_owned(),
    ));
    state.overlays.subview = Some(SubView::ScreenOcr);
    state.reset_screen_ocr_scroll();
    state.refresh_overlays();
}

pub fn scene_screen_ocr_empty(state: &mut AppState) {
    apply_demo(state);
    state.overlays.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Empty);
    state.overlays.subview = Some(SubView::ScreenOcr);
    state.reset_screen_ocr_scroll();
    state.refresh_overlays();
}

pub fn scene_color_picker(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("eyedropper");
}

pub fn scene_picked_color(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("#3a86ff");
    state.overlays.notice = Some(crate::model::Notice::success("Picked #3a86ff"));
}

pub fn scene_color_palette(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("all colours");
    state.overlays.subview = Some(SubView::ColorPalette);
    state.reset_palette_scroll();
    state.overlays.palette_selected = 0;
    state.refresh_overlays();
}
