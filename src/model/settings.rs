use serde::{Deserialize, Serialize};

pub const DEFAULT_PLUGIN_REGISTRY_URL: &str =
    "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json";

pub fn default_plugin_registry_url() -> String {
    DEFAULT_PLUGIN_REGISTRY_URL.to_owned()
}

pub(super) fn default_true() -> bool {
    true
}

/// Keyboard availability and record controls in one small serialisable struct.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub hotkey: String,
    /// Optional global shortcut that opens directly into Clipboard History (empty disables it).
    pub clipboard_hotkey: String,
    pub clipboard_history: bool,
    /// Process names whose clipboard writes are never recorded (case-insensitive, with or without `.exe`).
    pub clipboard_denylist: Vec<String>,
    /// Include noise shortcuts (Help, Uninstall, ReadMe, Manual, URL-only junk) even in default results.
    pub include_start_menu_noise: bool,
    /// Background file search. Enabled by default.
    pub file_search: bool,
    /// Fixed-drive roots explicitly turned off in Settings -> Files when `file_search_index_drives` is enabled.
    pub file_search_disabled_drives: Vec<String>,
    /// Index whole local drives in addition to user/custom folders. Off by default.
    pub file_search_index_drives: bool,
    /// Index the built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) plus `file_search_roots`.
    pub file_search_specific_folders: bool,
    /// Additional folders for specific-folder indexing.
    pub file_search_roots: Vec<String>,
    /// Include OS, app, dependency, game library, and cache folders in file search.
    pub file_search_include_system: bool,
    /// Folder paths excluded from file search scanning and watching.
    pub file_search_excludes: Vec<String>,
    /// Extract searchable text from copied images locally. Enabled by default.
    pub ocr_images: bool,
    /// Offer a web-search fallback when local matches are weak.
    pub web_fallback: bool,
    /// Offer a "run command" fallback. Off by default so keystrokes never execute implicitly.
    pub run_command_fallback: bool,
    /// Hide the overlay automatically when another window takes focus.
    /// Defaults to `false` on Linux (focus-follows-mouse compositors) and `true` on Windows.
    pub close_on_focus_loss: bool,
    /// Disable typing, list, and panel animations when true (animations are enabled by default).
    pub reduced_motion: bool,
    /// Check GitHub Releases on startup and install updates automatically.
    pub auto_update: bool,
    /// Check the Plugin Marketplace registry on startup and auto-update verified plugins
    /// that do not request new permissions.
    #[serde(default = "default_true")]
    pub auto_update_plugins: bool,
    /// Theme key (`warm`, `paper`, `blush`, `aero`, `ocean`, `violet`, `rose`, `forest`, `oled`). Legacy configs may use `accent`.
    #[serde(alias = "accent")]
    pub theme: String,
    /// Panel background opacity percentage (60 to 100).
    pub panel_opacity: u8,
    /// Global font scale percentage (80 to 140).
    pub font_scale: u8,
    /// Use the Windows Acrylic popover material behind the panel and HUD.
    pub acrylic_material: bool,
    /// Unified evaluation engine settings (`[evaluation]`).
    pub evaluation: crate::eval::EngineConfig,
    /// Optional local plugin directories sideloaded for development.
    pub plugin_dev_paths: Vec<String>,
    /// HTTPS registry index used by Settings -> Plugins -> Marketplace.
    #[serde(default = "default_plugin_registry_url")]
    pub plugin_registry_url: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: "alt+space".to_owned(),
            clipboard_hotkey: String::new(),
            clipboard_history: true,
            clipboard_denylist: Vec::new(),
            include_start_menu_noise: false,
            file_search: true,
            file_search_disabled_drives: Vec::new(),
            file_search_index_drives: false,
            file_search_specific_folders: true,
            file_search_roots: Vec::new(),
            file_search_include_system: false,
            file_search_excludes: Vec::new(),
            ocr_images: true,
            web_fallback: true,
            run_command_fallback: false,
            close_on_focus_loss: !cfg!(target_os = "linux"),
            reduced_motion: false,
            auto_update: true,
            auto_update_plugins: true,
            theme: "warm".to_owned(),
            panel_opacity: crate::theme::DEFAULT_PANEL_OPACITY,
            font_scale: crate::theme::DEFAULT_FONT_SCALE,
            acrylic_material: true,
            evaluation: crate::eval::EngineConfig::default(),
            plugin_dev_paths: Vec::new(),
            plugin_registry_url: default_plugin_registry_url(),
        }
    }
}
