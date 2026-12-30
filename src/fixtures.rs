//! Deterministic demo data for headless snapshots, scripted runs, and UI tests.

use std::sync::atomic::Ordering;

use rune::Pixels;

use crate::app::AppState;
use crate::file_preview::{FilePreview, FilePreviewContent};
use crate::model::{
    AppEntry, Catalog, ClipEntry, CommandEntry, FileEntry, LaunchTarget, LocalPrefs, Modal,
    Quicklink, RowKind, Scope, SnippetEntry, SubView, WindowEntry,
};
use crate::plugins::artwork::artwork_cache_key;
use crate::plugins::ui_state::PluginViewState;
use crate::usage::Usage;
use runecall_plugin_proto::ui::{
    Accessory, Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, DetailContent,
    DetailView, FilterDropdown, FilterOption, FormField, FormFieldKind, FormView, GridAspect,
    GridItem, GridSection, GridView, IconRef, IconSource, ListItem, ListSection, ListView,
    MetadataItem, NavDirective, RenderFrame, Toast, ToastStyle, Tone, View,
};

mod demo;
mod plugin_scenes;
mod scenes_controls;
mod scenes_core;
mod scenes_dialogs;
mod scenes_weather;

pub use demo::*;
pub use plugin_scenes::*;
pub use scenes_controls::*;
pub use scenes_core::*;
pub use scenes_dialogs::*;
pub use scenes_weather::*;

pub type Scene = (&'static str, fn(&mut AppState));

pub const SCENES: &[Scene] = &[
    ("default", scene_default),
    ("search", scene_search),
    ("calc", scene_calc),
    ("almost-command", scene_almost_command),
    ("convert-unit", scene_convert_unit),
    ("convert-color", scene_convert_color),
    ("convert-timestamp", scene_convert_timestamp),
    ("convert-timezone", scene_convert_timezone),
    ("files", scene_files),
    ("preview-window", scene_preview_window),
    ("windows", scene_windows),
    ("windows-search", scene_windows_search),
    ("clipboard", scene_clipboard),
    ("clipboard-search", scene_clipboard_search),
    ("clipboard-preview", scene_clipboard_preview),
    ("clipboard-code", scene_clipboard_code),
    ("clipboard-color", scene_clipboard_color),
    ("clipboard-image", scene_clipboard_image),
    ("action-panel", scene_action_panel),
    ("context-menu", scene_context_menu),
    ("context-menu-paper", scene_context_menu_paper),
    ("settings", scene_settings),
    ("settings-applications", scene_settings_applications),
    ("settings-files", scene_settings_files),
    ("settings-hotkeys", scene_settings_hotkeys),
    ("settings-guide", scene_settings_guide),
    ("settings-appearance", scene_settings_appearance),
    ("settings-plugins", scene_settings_plugins),
    ("theme-paper", scene_theme_paper),
    ("theme-blush", scene_theme_blush),
    ("theme-aero", scene_theme_aero),
    ("aero-base", scene_aero_base),
    ("aero-backdrop", scene_aero_backdrop),
    ("theme-ocean", scene_theme_ocean),
    ("theme-violet", scene_theme_violet),
    ("theme-rose", scene_theme_rose),
    ("theme-forest", scene_theme_forest),
    ("theme-oled", scene_theme_oled),
    ("theme-paper-settings", scene_theme_paper_settings),
    ("theme-paper-confirm", scene_theme_paper_confirm),
    ("onboarding", scene_onboarding),
    ("onboarding-action-button", scene_onboarding_action_button),
    ("onboarding-plugins", scene_onboarding_plugins),
    ("onboarding-type", scene_onboarding_type),
    ("onboarding-views", scene_onboarding_views),
    ("onboarding-actions", scene_onboarding_actions),
    ("onboarding-emoji", scene_onboarding_emoji),
    ("onboarding-settings", scene_onboarding_settings),
    ("emoji", scene_emoji),
    ("emoji-18", scene_emoji_18),
    ("emoticons", scene_emoticons),
    ("emoticons-category-menu", scene_emoticons_category_menu),
    ("applications", scene_applications),
    ("hidden-pinned", scene_hidden_pinned),
    ("paused", scene_paused),
    ("empty", scene_empty),
    ("calc-error", scene_calc_error),
    ("issues", scene_issues),
    ("confirm", scene_confirm),
    ("kill-confirm", scene_kill_confirm),
    ("error-notice", scene_error_notice),
    ("timers", scene_timers),
    ("brightness", scene_brightness),
    ("brightness-unsupported", scene_brightness_unsupported),
    ("audio-volume", scene_audio_volume),
    ("audio-devices", scene_audio_devices),
    ("media", scene_media),
    ("media-none", scene_media_none),
    ("screen-ocr", scene_screen_ocr),
    ("screen-ocr-empty", scene_screen_ocr_empty),
    ("color-picker", scene_color_picker),
    ("picked-color", scene_picked_color),
    ("color-palette", scene_color_palette),
    ("weather-card", scene_weather_card),
    ("weather-view", scene_weather_view),
    ("weather-pins", scene_weather_pins),
    ("weather-roll", scene_weather_roll),
    ("weather-city-search", scene_weather_city_search),
    ("patch-notes", scene_patch_notes),
    ("dependencies", scene_dependencies),
    ("gen", scene_gen),
    ("commands", scene_commands),
    ("update", scene_update),
    ("alias", scene_alias),
    ("plugin-list", scene_plugin_list),
    ("plugin-context-menu", scene_plugin_context_menu),
    ("plugin-grid", scene_plugin_grid),
    ("plugin-detail", scene_plugin_detail),
    ("plugin-form", scene_plugin_form),
];
