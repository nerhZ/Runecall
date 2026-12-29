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
mod weather;
pub(crate) use weather::WeatherState;
mod plugins;
pub(crate) use plugins::{
    PluginMarketplaceState, PluginSettingsUiState, PluginUpdatesState, PluginsState,
};
mod scroll;
pub(crate) use scroll::ScrollState;
mod settings_ui;
pub(crate) use settings_ui::{LibraryFormState, SettingsUiState};
mod files;
pub(crate) use files::{
    FileIndexState, FilePreviewState, FilePreviewWindowState, FilesState, PathBrowserState,
};
mod search;
pub(crate) use search::SearchState;
mod overlays;
pub(crate) use overlays::OverlayState;
