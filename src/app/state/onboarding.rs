//! onboarding substate for AppState.

use super::super::*;

/// First-run walkthrough state and animation bindings.
pub struct OnboardingState {
    /// True for a real fresh install until onboarding is dismissed.
    pub show: bool,
    /// Current first-run walkthrough slide.
    pub slide: usize,
    /// Last slide navigation direction (-1 back, 1 forward) for the slide transition.
    pub direction: i8,
    /// Monotonic start time of the current slide's demo animation loop.
    pub motion_started: Option<f64>,
    /// Live loop bindings for the walkthrough illustration cues.
    pub pulse: Live<f32>,
    pub caret: Live<f32>,
    /// True once the configured main hotkey has been pressed on the welcome screen.
    pub hotkey_ok: bool,
}
