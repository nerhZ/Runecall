//! Focused substates owned by AppState.
mod timers;
pub(crate) use timers::TimersState;
mod onboarding;
pub(crate) use onboarding::OnboardingState;
mod updates;
pub(crate) use updates::UpdatesState;
mod system;
pub(crate) use system::SystemControlsState;
mod appearance;
pub(crate) use appearance::AppearanceState;
mod hotkeys;
pub(crate) use hotkeys::HotkeysState;
mod clipboard;
pub(crate) use clipboard::ClipboardState;
mod catalog;
pub(crate) use catalog::CatalogState;
mod eval;
pub(crate) use eval::EvalState;
