//! Focused substates owned by AppState.

mod appearance;
pub(crate) use appearance::AppearanceState;

mod catalog;
pub(crate) use catalog::CatalogState;

mod clipboard;
pub(crate) use clipboard::ClipboardState;

mod eval;
pub(crate) use eval::EvalState;

mod files;
pub(crate) use files::{
    FileIndexState, FilePreviewState, FilePreviewWindowState, FilesState, PathBrowserState,
};

mod hotkeys;
pub(crate) use hotkeys::HotkeysState;

mod onboarding;
pub(crate) use onboarding::OnboardingState;

mod overlays;
pub(crate) use overlays::{ContextMenuState, OverlayState};

mod plugins;
pub(crate) use plugins::{
    PluginMarketplaceState, PluginSettingsUiState, PluginUpdatesState, PluginsState,
};

mod scroll;
pub(crate) use scroll::{ScrollMetrics, ScrollState, WindowScrollState};

mod search;
pub(crate) use search::SearchState;

mod settings_ui;
pub(crate) use settings_ui::{LibraryFormState, SettingsUiState};

mod system;
pub(crate) use system::SystemControlsState;

mod timers;
pub(crate) use timers::TimersState;

mod updates;
pub(crate) use updates::UpdatesState;

mod weather;
pub(crate) use weather::WeatherState;
