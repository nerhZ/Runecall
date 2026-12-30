//! Shared data types for the command overlay.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

mod catalog;
mod clipboard;
mod rows;
mod scope;
mod settings;
mod ui;

/// Single source of truth for the application version, derived from `Cargo.toml`.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub(crate) use catalog::normalized_lower_path_text;
pub use catalog::{
    AppEntry, AppTier, Catalog, CommandEntry, FileEntry, Quicklink, SnippetEntry, WindowEntry,
};
#[cfg(test)]
pub use clipboard::format_relative_age;
pub use clipboard::{
    ClipEntry, ClipKind, OCR_PIPELINE_VERSION, classify_text, clip_age_display_bucket,
    format_count, format_short_age, looks_like_code,
};
pub use rows::{
    Action, BuiltinAction, ClipFilter, LaunchTarget, ResultRow, RowKind, ScriptOutputMode, Section,
    SystemAction, Workflow, WorkflowOnError, WorkflowStep, format_command_line,
};
pub(crate) use scope::view_keyword_reserved_for_plugin;
pub use scope::{
    RootFilter, Scope, TOOL_HOTKEY_SCOPES, VIEW_KEYWORDS, VIEW_SCOPES, clean_view_keyword,
    exact_view_keyword, route_root_filter, route_view_prefix, tool_hotkey_scope,
    view_keyword_conflict, view_keyword_for,
};
pub use settings::{DEFAULT_PLUGIN_REGISTRY_URL, Settings, default_plugin_registry_url};
pub use ui::{
    BackupMode, DependencyPrompt, HotkeyTarget, LocalPrefs, Modal, NewEntryKind, Notice,
    NoticeTone, PanelAction, PluginSettingsSubTab, SavedWindowPlacement, SettingsTab, SubView,
    application_control_key, entry_hotkey_key,
};

#[cfg(test)]
mod tests;
