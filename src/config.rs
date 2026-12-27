//! Configuration files, `commands.toml` loading, and user-facing default templates.
//!
//! - Settings and launcher definitions live under `%APPDATA%\runecall\` (or `runecall-dev` for
//!   debug builds).
//! - The files are user-owned: missing files are created from templates, invalid files are never
//!   overwritten, and problems are surfaced as non-fatal banner issues.

pub const APP_DIR_NAME: &str = "runecall";
const LEGACY_APP_DIR_NAMES: &[&str] = &["runekeeper", "runekey", "rune-command"];

/// Default config/data directory name. Debug builds use a separate directory so `cargo run` can
/// coexist with an installed release instance without sharing or clobbering its state.
pub fn app_dir_name() -> &'static str {
    if cfg!(debug_assertions) {
        "runecall-dev"
    } else {
        APP_DIR_NAME
    }
}

use std::collections::HashSet;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use directories::BaseDirs;
use serde::Deserialize;
use url::Url;

use crate::app::{AppState, StatePaths};
use crate::catalog::slugify;
use crate::model::{CommandEntry, LaunchTarget, Settings};

#[cfg(not(target_os = "linux"))]
pub const DEFAULT_CONFIG_TEMPLATE: &str = r#"# Runecall settings.
# hotkey uses Rune shortcut syntax, for example:
#   "alt+space", "ctrl+alt+space", "ctrl+shift+k", "win+alt+k"
# Restart Runecall after changing either hotkey.
hotkey = "alt+space"

# Optional global hotkey that opens directly into Clipboard History (e.g. "ctrl+shift+v").
# Leave empty to disable.
clipboard_hotkey = ""

# Set to false to pause clipboard history recording. The built-in
# "Pause clipboard history" command and the tray toggle update this value.
clipboard_history = true

# Process names whose clipboard copies are never recorded (case-insensitive).
# clipboard_denylist = ["keepass", "1password", "bitwarden"]

# Start Menu noise (Help, Uninstall, ReadMe, Manual, URL-only bookmarks) stays out of
# default results unless explicitly searched. Set true to always include it.
include_start_menu_noise = false

# Background file search. Set to false to turn file search off.
# file_search = true

# Whole-drive indexing is off by default; set true to scan every enabled local drive.
# file_search_index_drives = false

# Drive roots turned off when whole-drive indexing is enabled.
# file_search_disabled_drives = ["D:/"]

# Index built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) and the folders below.
# file_search_specific_folders = true

# Optional folders used when specific-folder indexing is enabled.
# file_search_roots = ["C:/Users/you/projects"]

# Include OS, app, dependency, game library, and cache folders in file search.
# file_search_include_system = false

# Folder paths excluded from file search scanning and watching.
# file_search_excludes = ["C:/flutter", "C:/Users/you/curseforge"]

# Read searchable text from copied images locally (Windows text recognition).
# ocr_images = true

# Offer a web search row when local matches are weak.
web_fallback = true

# Offer a "run command" fallback row. Off by default so typing never executes implicitly.
run_command_fallback = false

# Hide Runecall automatically when another window takes focus.
# Defaults to false on Linux (focus-follows-mouse compositors) and true on Windows.
# close_on_focus_loss = true

# Set to true to turn off typing, list, and panel animations (animations are enabled by default).
reduced_motion = false

# Check GitHub Releases on startup and install newer releases automatically.
auto_update = true
# Automatically update verified Marketplace plugins on launch unless new permissions are requested.
# auto_update_plugins = true

# Theme: "warm" (Warm Carbon default), "paper" (light), "blush" (light pink), "aero" (Frutiger Aero animated water), "ocean", "violet", "rose", "forest", or "oled".
# theme = "warm"
# Panel background opacity percentage (60 to 100).
# panel_opacity = 92
# Global font scale percentage (80 to 140).
# font_scale = 100
# Use the Windows Acrylic popover material behind the panel and HUD (dark themes).
# acrylic_material = true
# Plugin Marketplace registry index URL (HTTPS).
# plugin_registry_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json"
"#;

#[cfg(target_os = "linux")]
pub const DEFAULT_CONFIG_TEMPLATE: &str = r#"# Runecall settings.
# hotkey uses Rune shortcut syntax, for example:
#   "super+space", "alt+space", "ctrl+alt+space", "ctrl+shift+k"
# On Hyprland and Sway, Runecall binds via compositor IPC; on other Wayland desktops
# you can also bind `runecall toggle` and `runecall clipboard` in your desktop settings.
hotkey = "alt+space"

# Optional global hotkey that opens directly into Clipboard History (e.g. "ctrl+shift+v").
# Leave empty to disable.
clipboard_hotkey = ""

# Set to false to pause clipboard history recording. The built-in
# "Pause clipboard history" command and the tray toggle update this value.
clipboard_history = true

# Window classes whose clipboard copies are never recorded (case-insensitive).
# clipboard_denylist = ["keepassxc", "1password", "bitwarden"]

# Hide noisy app entries (Help, Uninstall, docs) from default results unless searched.
include_start_menu_noise = false

# Background file search. Set to false to turn file search off.
# file_search = true

# Whole-drive indexing is off by default; set true to scan every enabled mounted root.
# file_search_index_drives = false

# Roots turned off when whole-drive indexing is enabled.
# file_search_disabled_drives = ["/mnt/data"]

# Index built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) and the folders below.
# file_search_specific_folders = true

# Optional folders used when specific-folder indexing is enabled.
# file_search_roots = ["/home/you/Projects"]

# Include OS, app, dependency, game library, and cache folders in file search.
# file_search_include_system = false

# Folder paths excluded from file search scanning and watching.
# file_search_excludes = ["/home/you/.cache"]

# Read searchable text from copied images locally (requires tesseract).
# ocr_images = true

# Offer a web search row when local matches are weak.
web_fallback = true

# Offer a "run command" fallback row. Off by default so typing never executes implicitly.
run_command_fallback = false

# Hide Runecall automatically when another window takes focus.
# Defaults to false on Linux (focus-follows-mouse compositors) and true on Windows.
# close_on_focus_loss = false

# Set to true to turn off typing, list, and panel animations (animations are enabled by default).
reduced_motion = false

# Check GitHub Releases on startup and install newer versions automatically.
auto_update = true

# Theme: "warm" (Warm Carbon default), "paper" (light), "blush" (light pink), "aero" (Frutiger Aero animated water), "ocean", "violet", "rose", "forest", or "oled".
# theme = "warm"
# Panel background opacity percentage (60 to 100).
# panel_opacity = 92
# Global font scale percentage (80 to 140).
# font_scale = 100
# Use the Windows Acrylic popover material behind the panel and HUD (dark themes).
# acrylic_material = true
# Plugin Marketplace registry index URL (HTTPS).
# plugin_registry_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json"
"#;

#[cfg(not(target_os = "linux"))]
pub const DEFAULT_COMMANDS_TEMPLATE: &str = r#"# Runecall custom launchers.
# Save this file, then choose "Reload commands & apps" (or reopen the overlay).
# Each command needs a unique-feeling `name` and one `action`; optional `hotkey = "ctrl+alt+g"`
# binds a global shortcut to any command, quicklink, or snippet (also editable in Settings -> Hotkeys).
#   { type = "url", url = "https://example.com" }
#   { type = "app", path = "C:/Windows/System32/notepad.exe", args = [] }
#   { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "C:/scripts/build.ps1"], cwd = "C:/dev/project" }
#
# Script actions can capture output with `output = "toast"` (HUD summary) or `output = "panel"`
# (scrollable in-app output view), and accept inline arguments with `pattern`:
#   { type = "script", program = "pwsh", args = ["-File", "deploy.ps1", "{env}"], pattern = "deploy {env}", output = "panel" }
#
# Examples (uncomment to use):
#
# [[commands]]
# name = "Open GitHub"
# subtitle = "Repositories and pull requests"
# keywords = ["git", "web"]
# action = { type = "url", url = "https://github.com" }
#
# [[commands]]
# name = "Deploy blog"
# subtitle = "Publish and purge cache"
# keywords = ["ship", "release"]
# action = { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "C:/scripts/deploy.ps1"], cwd = "C:/dev/blog" }
#
# [[commands]]
# name = "Calculator"
# keywords = ["maths"]
# action = { type = "app", path = "C:/Windows/System32/calc.exe" }
#
# [[commands]]
# name = "GitHub Search"
# keywords = ["gh"]
# action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }
#
# Multi-argument quicklinks use named placeholders; Tab/Shift+Tab cycles arguments:
# action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }
#
# [[snippets]]
# name = "Today's date"
# keyword = ";date"
# text = "{date}"
#
# [[snippets]]
# name = "Email sign-off"
# keyword = ";sig"
# text = "Best,\nAlex{cursor}"
"#;

#[cfg(target_os = "linux")]
pub const DEFAULT_COMMANDS_TEMPLATE: &str = r#"# Runecall custom launchers.
# Save this file, then choose "Reload commands & apps" (or reopen the overlay).
# Each command needs a unique-feeling `name` and one `action`; optional `hotkey = "ctrl+alt+g"`
# binds a global shortcut to any command, quicklink, or snippet (also editable in Settings -> Hotkeys).
#   { type = "url", url = "https://example.com" }
#   { type = "app", path = "/usr/bin/kitty", args = [] }
#   { type = "script", program = "sh", args = ["/home/you/scripts/build.sh"], cwd = "/home/you/Projects/app" }
#
# Script actions can capture output with `output = "toast"` (HUD summary) or `output = "panel"`
# (scrollable in-app output view), and accept inline arguments with `pattern`:
#   { type = "script", program = "sh", args = ["deploy.sh", "{env}"], pattern = "deploy {env}", output = "panel" }
#
# Examples (uncomment to use):
#
# [[commands]]
# name = "Open GitHub"
# subtitle = "Repositories and pull requests"
# keywords = ["git", "web"]
# action = { type = "url", url = "https://github.com" }
#
# [[commands]]
# name = "Deploy blog"
# subtitle = "Publish and purge cache"
# keywords = ["ship", "release"]
# action = { type = "script", program = "sh", args = ["/home/you/scripts/deploy.sh"], cwd = "/home/you/blog" }
#
# [[commands]]
# name = "Calculator"
# keywords = ["maths"]
# action = { type = "app", path = "/usr/bin/gnome-calculator" }
#
# [[commands]]
# name = "GitHub Search"
# keywords = ["gh"]
# action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }
#
# Multi-argument quicklinks use named placeholders; Tab/Shift+Tab cycles arguments:
# action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }
#
# [[snippets]]
# name = "Today's date"
# keyword = ";date"
# text = "{date}"
#
# [[snippets]]
# name = "Email sign-off"
# keyword = ";sig"
# text = "Best,\nAlex{cursor}"
"#;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub settings: PathBuf,
    pub commands: PathBuf,
    pub usage: PathBuf,
    pub clipboard: PathBuf,
    pub state: PathBuf,
    pub eval_history: PathBuf,
    pub clipboard_images: PathBuf,
    pub file_index: PathBuf,
    pub timers: PathBuf,
    pub notes: PathBuf,
    pub notes_dir: PathBuf,
    pub pending_update: PathBuf,
    pub plugins_dir: PathBuf,
    pub plugin_cache_dir: PathBuf,
    pub plugin_secrets_dir: PathBuf,
    pub plugin_index_dir: PathBuf,
    pub plugin_prefs_dir: PathBuf,
}

impl AppPaths {
    pub fn discover() -> Self {
        let bases = BaseDirs::new();
        let config_override = std::env::var_os("RUNECALL_CONFIG_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let data_override = std::env::var_os("RUNECALL_DATA_DIR")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let config_root = config_override.unwrap_or_else(|| {
            bases
                .as_ref()
                .map(|b| b.config_dir().to_path_buf())
                .unwrap_or_else(std::env::temp_dir)
        });
        let data_root = data_override.unwrap_or_else(|| {
            bases
                .as_ref()
                .map(|b| b.data_local_dir().to_path_buf())
                .unwrap_or_else(|| config_root.clone())
        });
        Self::from_roots(
            config_root.join(app_dir_name()),
            data_root.join(app_dir_name()),
        )
    }

    pub fn from_roots(config_dir: impl Into<PathBuf>, data_dir: impl Into<PathBuf>) -> Self {
        let config_dir = config_dir.into();
        let data_dir = data_dir.into();
        Self {
            settings: config_dir.join("config.toml"),
            commands: config_dir.join("commands.toml"),
            usage: data_dir.join("usage.json"),
            clipboard: data_dir.join("clipboard.json"),
            state: data_dir.join("state.json"),
            eval_history: data_dir.join("eval_history.json"),
            clipboard_images: data_dir.join("clipboard-images"),
            file_index: data_dir.join("file-index.json"),
            timers: data_dir.join("timers.json"),
            notes: data_dir.join("notes.json"),
            notes_dir: data_dir.join("notes"),
            pending_update: data_dir.join("pending-update.txt"),
            plugins_dir: data_dir.join("plugins"),
            plugin_cache_dir: data_dir.join("plugin-cache"),
            plugin_secrets_dir: data_dir.join("plugin-secrets"),
            plugin_index_dir: data_dir.join("plugin-index"),
            plugin_prefs_dir: data_dir.join("plugin-prefs"),
            config_dir,
            data_dir,
        }
    }

    pub fn state_paths(&self) -> StatePaths {
        StatePaths {
            settings: Some(self.settings.clone()),
            commands: Some(self.commands.clone()),
            config_dir: Some(self.config_dir.clone()),
            usage: Some(self.usage.clone()),
            clipboard: Some(self.clipboard.clone()),
            state: Some(self.state.clone()),
            eval_history: Some(self.eval_history.clone()),
            clipboard_images: Some(self.clipboard_images.clone()),
            file_index: Some(self.file_index.clone()),
            timers: Some(self.timers.clone()),
            notes: Some(self.notes.clone()),
            notes_dir: Some(self.notes_dir.clone()),
            pending_update: Some(self.pending_update.clone()),
            plugins_dir: Some(self.plugins_dir.clone()),
            plugin_cache_dir: Some(self.plugin_cache_dir.clone()),
            plugin_secrets_dir: Some(self.plugin_secrets_dir.clone()),
            plugin_index_dir: Some(self.plugin_index_dir.clone()),
            plugin_prefs_dir: Some(self.plugin_prefs_dir.clone()),
        }
    }
}

/// Move a pre-rename config/data folder (`runekeeper`, `runekey`, or `rune-command`) to
/// `runecall` on first launch.
/// Returns `false` if a legacy folder exists and renaming it failed, so callers leave the target
/// absent and retry on the next launch instead of stranding legacy data.
fn migrate_legacy_dir(dir: &Path, issues: &mut Vec<String>) -> bool {
    let name = dir.file_name().and_then(|n| n.to_str());
    if !matches!(name, Some(n) if n == app_dir_name() || n == APP_DIR_NAME) || dir.exists() {
        return true;
    }
    // Debug builds' own default directory starts clean; explicit APP_DIR_NAME paths (tests or
    // custom roots) still exercise legacy migration.
    if cfg!(debug_assertions) && name == Some(app_dir_name()) {
        return true;
    }
    let Some(parent) = dir.parent() else {
        return true;
    };
    let Some(legacy) = LEGACY_APP_DIR_NAMES
        .iter()
        .map(|name| parent.join(name))
        .find(|p| p.is_dir())
    else {
        return true;
    };
    if let Err(err) = fs::rename(&legacy, dir) {
        issues.push(format!(
            "Could not migrate {} to {}: {err}",
            legacy.display(),
            dir.display()
        ));
        return false;
    }
    true
}

/// True when a previous Runecall install has config, local state, or legacy folders.
pub fn has_existing_install(paths: &AppPaths) -> bool {
    if paths.settings.exists()
        || paths.state.exists()
        || paths.clipboard.exists()
        || paths.usage.exists()
    {
        return true;
    }
    for dir in [&paths.config_dir, &paths.data_dir] {
        let Some(parent) = dir.parent() else {
            continue;
        };
        if LEGACY_APP_DIR_NAMES
            .iter()
            .any(|name| parent.join(name).is_dir())
        {
            return true;
        }
    }
    false
}

/// Create missing config/data folders and template files. Existing files are left untouched.
pub fn ensure_default_files(paths: &AppPaths) -> Vec<String> {
    let mut issues = Vec::new();
    let config_ready = migrate_legacy_dir(&paths.config_dir, &mut issues);
    if config_ready && let Err(err) = fs::create_dir_all(&paths.config_dir) {
        issues.push(format!(
            "Could not create {}: {err}",
            paths.config_dir.display()
        ));
    }
    let data_ready = migrate_legacy_dir(&paths.data_dir, &mut issues);
    if data_ready && let Err(err) = fs::create_dir_all(&paths.data_dir) {
        issues.push(format!(
            "Could not create {}: {err}",
            paths.data_dir.display()
        ));
    }
    if config_ready
        && !paths.settings.exists()
        && let Err(err) = write_new_file(&paths.settings, DEFAULT_CONFIG_TEMPLATE)
    {
        issues.push(format!(
            "Could not create {}: {err}",
            paths.settings.display()
        ));
    }
    if config_ready
        && !paths.commands.exists()
        && let Err(err) = write_new_file(&paths.commands, DEFAULT_COMMANDS_TEMPLATE)
    {
        issues.push(format!(
            "Could not create {}: {err}",
            paths.commands.display()
        ));
    }
    issues
}

fn write_new_file(path: &Path, content: &str) -> io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    match fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => file.write_all(content.as_bytes()),
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(err) => Err(err),
    }
}

/// Load `config.toml`, falling back to defaults with a readable issue when it is invalid.
fn parse_settings_toml(raw: &str) -> Result<Settings, toml::de::Error> {
    let mut value: toml::Value = toml::from_str(raw)?;
    let mut has_specific_folders_key = false;
    let mut has_index_drives_key = false;
    if let Some(table) = value.as_table_mut() {
        if table.contains_key("theme") {
            // Prefer the new key when a user has both `theme` and the legacy `accent` alias.
            table.remove("accent");
        }
        has_specific_folders_key = table.contains_key("file_search_specific_folders");
        has_index_drives_key = table.contains_key("file_search_index_drives");
        if let Some(entire) = table.remove("file_search_entire_system")
            && entire.as_bool() == Some(false)
            && !table.contains_key("file_search_disabled_drives")
        {
            let disabled = crate::platform::system_index_roots()
                .into_iter()
                .map(|root| toml::Value::String(root.to_string_lossy().into_owned()))
                .collect();
            table.insert(
                "file_search_disabled_drives".to_owned(),
                toml::Value::Array(disabled),
            );
        }
    }
    let mut settings: Settings = value.try_into()?;
    if !has_index_drives_key {
        // Pre-upgrade configs predate `file_search_index_drives`; move everyone onto the clean
        // user-folder scope once. Once saved, `file_search_index_drives` is present and explicit
        // user preferences are honored on subsequent loads.
        settings.file_search_index_drives = false;
        settings.file_search_specific_folders = true;
    } else if !has_specific_folders_key && !settings.file_search_roots.is_empty() {
        settings.file_search_specific_folders = true;
    }
    Ok(settings)
}

pub fn load_settings(path: &Path, issues: &mut Vec<String>) -> Settings {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            // Only recreate the template if the config directory exists (avoids interfering with
            // a deferred legacy-folder migration).
            if path
                .parent()
                .is_none_or(|p| p.as_os_str().is_empty() || p.exists())
                && let Err(write_err) = write_new_file(path, DEFAULT_CONFIG_TEMPLATE)
            {
                issues.push(format!("Could not create {}: {write_err}", path.display()));
            }
            return Settings::default();
        }
        Err(err) => {
            issues.push(format!("Could not read {}: {err}", path.display()));
            return Settings::default();
        }
    };
    match parse_settings_toml(&raw) {
        Ok(mut settings) => {
            settings.hotkey = settings.hotkey.trim().to_owned();
            let fallback = Settings::default().hotkey;
            let invalid = if settings.hotkey.is_empty() {
                Some("hotkey is empty".to_owned())
            } else {
                match settings.hotkey.parse::<rune::Shortcut>() {
                    Ok(shortcut) => shortcut
                        .require_modifier()
                        .err()
                        .map(|err| format!("invalid hotkey `{}`: {err}", settings.hotkey)),
                    Err(err) => Some(format!("invalid hotkey `{}`: {err}", settings.hotkey)),
                }
            };
            if let Some(reason) = invalid {
                issues.push(format!(
                    "{}: {reason}; using {fallback}",
                    file_label(path, "config.toml")
                ));
                settings.hotkey = fallback;
            }
            if !settings.evaluation.rem_base_px.is_finite()
                || !(4.0..=128.0).contains(&settings.evaluation.rem_base_px)
            {
                issues.push(format!(
                    "{}: evaluation.rem_base_px must be between 4 and 128; using 16",
                    file_label(path, "config.toml")
                ));
                settings.evaluation.rem_base_px = crate::eval::EngineConfig::default().rem_base_px;
            }
            settings.clipboard_hotkey = settings.clipboard_hotkey.trim().to_owned();
            let theme_raw = settings.theme.trim().to_ascii_lowercase();
            settings.theme = match crate::theme::canonical_theme_key(&theme_raw) {
                Some(key) => key.to_owned(),
                None => {
                    issues.push(format!(
                        "{}: unknown theme `{theme_raw}`; using warm",
                        file_label(path, "config.toml")
                    ));
                    "warm".to_owned()
                }
            };
            if !(crate::theme::PANEL_OPACITY_MIN..=crate::theme::PANEL_OPACITY_MAX)
                .contains(&settings.panel_opacity)
            {
                issues.push(format!(
                    "{}: panel_opacity must be between 60 and 100; using 92",
                    file_label(path, "config.toml")
                ));
                settings.panel_opacity = crate::theme::DEFAULT_PANEL_OPACITY;
            }
            if !(crate::theme::FONT_SCALE_MIN..=crate::theme::FONT_SCALE_MAX)
                .contains(&settings.font_scale)
            {
                issues.push(format!(
                    "{}: font_scale must be between 80 and 140; using 100",
                    file_label(path, "config.toml")
                ));
                settings.font_scale = crate::theme::DEFAULT_FONT_SCALE;
            }
            let trimmed_registry = settings.plugin_registry_url.trim();
            if trimmed_registry.is_empty() {
                settings.plugin_registry_url = crate::model::default_plugin_registry_url();
            } else if let Err(err) =
                crate::plugins::marketplace::validate_marketplace_url(trimmed_registry)
            {
                issues.push(format!(
                    "{}: invalid plugin_registry_url: {err}; using default",
                    file_label(path, "config.toml")
                ));
                settings.plugin_registry_url = crate::model::default_plugin_registry_url();
            } else if trimmed_registry.len() != settings.plugin_registry_url.len() {
                settings.plugin_registry_url = trimmed_registry.to_owned();
            }
            if !settings.clipboard_hotkey.is_empty() {
                let clip_invalid = match settings.clipboard_hotkey.parse::<rune::Shortcut>() {
                    Ok(shortcut) => shortcut.require_modifier().err().map(|err| {
                        format!(
                            "invalid clipboard_hotkey `{}`: {err}",
                            settings.clipboard_hotkey
                        )
                    }),
                    Err(err) => Some(format!(
                        "invalid clipboard_hotkey `{}`: {err}",
                        settings.clipboard_hotkey
                    )),
                };
                if let Some(reason) = clip_invalid {
                    issues.push(format!(
                        "{}: {reason}; disabling clipboard_hotkey",
                        file_label(path, "config.toml")
                    ));
                    settings.clipboard_hotkey.clear();
                }
            }
            settings
        }
        Err(err) => {
            issues.push(format!(
                "{}: {} (using defaults)",
                file_label(path, "config.toml"),
                one_line(&err.to_string())
            ));
            Settings::default()
        }
    }
}

/// Persist `config.toml` atomically. Existing values survive a clipboard toggle.
pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    let toml_string = |value: &str| toml::Value::String(value.to_owned()).to_string();
    let list = |items: &[String]| -> String {
        items
            .iter()
            .map(|item| toml_string(item))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let eval = &settings.evaluation;
    let rem_base_px = if eval.rem_base_px.is_finite() && (4.0..=128.0).contains(&eval.rem_base_px) {
        eval.rem_base_px
    } else {
        crate::eval::EngineConfig::default().rem_base_px
    };
    let ctrl_enter = match eval.ctrl_enter_action {
        crate::eval::EvalCtrlEnter::Paste => "paste",
        crate::eval::EvalCtrlEnter::PutInSearchBar => "put_in_search_bar",
    };
    let body = format!(
        "# Runecall settings.\nhotkey = {}\nclipboard_hotkey = {}\nclipboard_history = {}\nclipboard_denylist = [{}]\ninclude_start_menu_noise = {}\nfile_search = {}\nfile_search_index_drives = {}\nfile_search_disabled_drives = [{}]\nfile_search_specific_folders = {}\nfile_search_roots = [{}]\nfile_search_include_system = {}\nfile_search_excludes = [{}]\nocr_images = {}\nweb_fallback = {}\nrun_command_fallback = {}\nclose_on_focus_loss = {}\nreduced_motion = {}\nauto_update = {}\nauto_update_plugins = {}\ntheme = {}\npanel_opacity = {}\nfont_scale = {}\nacrylic_material = {}\nplugin_dev_paths = [{}]\nplugin_registry_url = {}\n\n[evaluation]\nsyntax_highlighting = {}\nenable_color_conversion = {}\nenable_weather = {}\nenable_travel_time = {}\nenable_public_ip = {}\nenable_sun = {}\nenable_air_quality = {}\nenable_holidays = {}\nenable_dns = {}\nrem_base_px = {}\nlocale = {}\ndefault_currency = {}\ndefault_time_zone = {}\ndefault_location = {}\nctrl_enter_action = {}\n",
        toml_string(&settings.hotkey),
        toml_string(&settings.clipboard_hotkey),
        settings.clipboard_history,
        list(&settings.clipboard_denylist),
        settings.include_start_menu_noise,
        settings.file_search,
        settings.file_search_index_drives,
        list(&settings.file_search_disabled_drives),
        settings.file_search_specific_folders,
        list(&settings.file_search_roots),
        settings.file_search_include_system,
        list(&settings.file_search_excludes),
        settings.ocr_images,
        settings.web_fallback,
        settings.run_command_fallback,
        settings.close_on_focus_loss,
        settings.reduced_motion,
        settings.auto_update,
        settings.auto_update_plugins,
        toml_string(&settings.theme),
        settings.panel_opacity,
        settings.font_scale,
        settings.acrylic_material,
        list(&settings.plugin_dev_paths),
        toml_string(&settings.plugin_registry_url),
        eval.syntax_highlighting,
        eval.enable_color_conversion,
        eval.enable_weather,
        eval.enable_travel_time,
        eval.enable_public_ip,
        eval.enable_sun,
        eval.enable_air_quality,
        eval.enable_holidays,
        eval.enable_dns,
        rem_base_px,
        toml_string(&eval.locale),
        toml_string(&eval.default_currency),
        toml_string(&eval.default_time_zone),
        toml_string(&eval.default_location),
        toml_string(ctrl_enter),
    );
    write_atomic_bytes(path, body.as_bytes())
}

static TMP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Save custom commands, quicklinks, and snippets to `commands.toml` atomically.
pub fn save_commands_file(
    path: &Path,
    commands: &[CommandEntry],
    snippets: &[crate::model::SnippetEntry],
) -> Result<(), String> {
    let ts = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let list =
        |items: &[String]| -> String { items.iter().map(|s| ts(s)).collect::<Vec<_>>().join(", ") };
    let mut out = String::from("# Runecall custom commands, quicklinks, and snippets.\n");
    for cmd in commands {
        out.push_str("\n[[commands]]\n");
        out.push_str(&format!("name = {}\n", ts(&cmd.name)));
        if !cmd.subtitle.is_empty() {
            out.push_str(&format!("subtitle = {}\n", ts(&cmd.subtitle)));
        }
        if !cmd.keywords.is_empty() {
            out.push_str(&format!("keywords = [{}]\n", list(&cmd.keywords)));
        }
        if !cmd.hotkey.is_empty() {
            out.push_str(&format!("hotkey = {}\n", ts(&cmd.hotkey)));
        }
        if let Some(ql) = &cmd.quicklink {
            out.push_str(&format!(
                "action = {{ type = \"quicklink\", pattern = {}, url = {} }}\n",
                ts(&ql.pattern),
                ts(&ql.url_template)
            ));
        } else {
            match &cmd.target {
                LaunchTarget::Url(url) => {
                    out.push_str(&format!(
                        "action = {{ type = \"url\", url = {} }}\n",
                        ts(url)
                    ));
                }
                LaunchTarget::App { path, args } => {
                    out.push_str(&format!(
                        "action = {{ type = \"app\", path = {}, args = [{}] }}\n",
                        ts(&path.to_string_lossy()),
                        list(args)
                    ));
                }
                LaunchTarget::Script {
                    program,
                    args,
                    cwd,
                    output,
                    pattern,
                } => {
                    let mut fields = vec![
                        "type = \"script\"".to_owned(),
                        format!("program = {}", ts(program)),
                        format!("args = [{}]", list(args)),
                    ];
                    if let Some(cwd) = cwd {
                        fields.push(format!("cwd = {}", ts(&cwd.to_string_lossy())));
                    }
                    if let Some(pattern) = pattern {
                        fields.push(format!("pattern = {}", ts(pattern)));
                    }
                    if *output != crate::model::ScriptOutputMode::Silent {
                        fields.push(format!("output = {}", ts(output.config_name())));
                    }
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
                LaunchTarget::Workflow(workflow) => {
                    let mut fields = vec!["type = \"workflow\"".to_owned()];
                    if workflow.on_error != crate::model::WorkflowOnError::Stop {
                        fields.push(format!(
                            "on_error = {}",
                            ts(workflow.on_error.config_name())
                        ));
                    }
                    let steps = workflow
                        .steps
                        .iter()
                        .map(workflow_step_toml)
                        .collect::<Result<Vec<_>, _>>()?
                        .join(", ");
                    fields.push(format!("steps = [{steps}]"));
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
                LaunchTarget::Shortcut(path) => {
                    out.push_str(&format!(
                        "action = {{ type = \"shortcut\", path = {} }}\n",
                        ts(&path.to_string_lossy())
                    ));
                }
                LaunchTarget::PackagedApp {
                    app_id,
                    name,
                    icon_key,
                } => {
                    let mut fields = vec![
                        "type = \"packaged_app\"".to_owned(),
                        format!("app_id = {}", ts(app_id)),
                        format!("name = {}", ts(name)),
                    ];
                    if let Some(icon_key) = icon_key {
                        fields.push(format!("icon_key = {}", ts(icon_key)));
                    }
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
            }
        }
    }
    for sn in snippets {
        out.push_str("\n[[snippets]]\n");
        out.push_str(&format!("name = {}\n", ts(&sn.name)));
        if let Some(pattern) = &sn.pattern {
            out.push_str(&format!("pattern = {}\n", ts(pattern)));
        } else if let Some(kw) = &sn.keyword {
            out.push_str(&format!("keyword = {}\n", ts(kw)));
        }
        if !sn.hotkey.is_empty() {
            out.push_str(&format!("hotkey = {}\n", ts(&sn.hotkey)));
        }
        out.push_str(&format!("text = {}\n", ts(&sn.text)));
    }
    write_atomic_bytes(path, out.as_bytes())
}

/// Write bytes atomically with a unique temp file, `sync_all`, and Windows sharing-violation retry.
/// Write and fsync bytes into a temporary file beside `path` without replacing `path` yet.
pub fn prepare_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<PathBuf, String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let seq = TMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));
    let write_res = (|| -> io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        #[cfg(unix)]
        if let Ok(metadata) = fs::metadata(path) {
            fs::set_permissions(&tmp, metadata.permissions())?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not write {}: {err}", tmp.display()));
    }
    Ok(tmp)
}

/// Atomically rename a prepared temporary file over `path`.
pub fn commit_atomic_bytes(tmp: &Path, path: &Path) -> Result<(), String> {
    let mut last_err = None;
    for attempt in 0..5 {
        match fs::rename(tmp, path) {
            Ok(()) => return Ok(()),
            Err(err) => {
                let retryable = err.kind() == io::ErrorKind::PermissionDenied
                    || matches!(err.raw_os_error(), Some(5 | 32));
                last_err = Some(err);
                if retryable && attempt < 4 {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                break;
            }
        }
    }
    let _ = fs::remove_file(tmp);
    let err = last_err.unwrap();
    Err(format!("Could not replace {}: {err}", path.display()))
}

pub fn write_atomic_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = prepare_atomic_bytes(path, bytes)?;
    commit_atomic_bytes(&tmp, path)
}

#[derive(Clone, Debug, Default)]
pub struct LoadedCommands {
    pub commands: Vec<CommandEntry>,
    pub snippets: Vec<crate::model::SnippetEntry>,
    pub issues: Vec<String>,
    pub mtime: Option<SystemTime>,
    pub parse_failed: bool,
}

/// Reload `commands.toml` only when its modification time changed since the last load.
/// Keeps the last-good catalogue on a TOML syntax error and refreshes icons when entries change.
pub fn reload_commands_if_changed(state: &mut AppState) {
    let Some(path) = state.paths.commands.clone() else {
        return;
    };
    let mtime = fs::metadata(&path)
        .ok()
        .and_then(|meta| meta.modified().ok());
    if mtime.is_some() && state.commands_mtime == mtime {
        return;
    }
    let loaded = load_commands_from_paths(&state.paths);
    let keep_last_good = loaded.parse_failed
        && (!state.catalog.commands.is_empty() || !state.catalog.snippets.is_empty());
    let mut changed = false;
    if !keep_last_good {
        changed =
            state.catalog.commands != loaded.commands || state.catalog.snippets != loaded.snippets;
        state.catalog.commands = loaded.commands;
        state.catalog.snippets = loaded.snippets;
    }
    state.catalog.issues = loaded.issues;
    state.commands_mtime = loaded.mtime;
    if state.shortcuts_ready {
        state.sync_entry_hotkeys();
    }
    state.invalidate_snapshot();
    if changed {
        state.sync_visible_icons();
    }
}

/// Parse `commands.toml`. A missing file is recreated from the commented template.
pub fn load_commands_from_paths(paths: &StatePaths) -> LoadedCommands {
    let Some(path) = paths.commands.clone() else {
        return LoadedCommands::default();
    };
    if !path.exists() {
        if let Some(parent) = path.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            return LoadedCommands {
                issues: vec![format!("Could not create {}: {err}", parent.display())],
                ..Default::default()
            };
        }
        if let Err(err) = write_new_file(&path, DEFAULT_COMMANDS_TEMPLATE) {
            return LoadedCommands {
                issues: vec![format!("Could not create {}: {err}", path.display())],
                ..Default::default()
            };
        }
    }
    let mtime = fs::metadata(&path)
        .ok()
        .and_then(|meta| meta.modified().ok());
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => {
            return LoadedCommands {
                issues: vec![format!("Could not read commands.toml: {err}")],
                mtime,
                ..Default::default()
            };
        }
    };
    let mut loaded = parse_commands(&raw);
    loaded.mtime = mtime;
    loaded
}

/// Parse the contents of a `commands.toml` file, collecting per-command errors without dropping
/// valid neighbours. Supports `[[commands]]` and `[[snippets]]`.
pub fn parse_commands(raw: &str) -> LoadedCommands {
    let mut loaded = LoadedCommands::default();
    let root: toml::Table = match toml::from_str(raw) {
        Ok(table) => table,
        Err(err) => {
            loaded.parse_failed = true;
            loaded
                .issues
                .push(format!("commands.toml: {}", one_line(&err.to_string())));
            return loaded;
        }
    };
    for key in root.keys() {
        if key != "commands" && key != "snippets" {
            loaded.issues.push(format!(
                "commands.toml: unknown top-level key `{key}` (expected `commands` or `snippets`)"
            ));
        }
    }
    let mut ids: HashSet<String> = HashSet::new();
    let mut snippet_ids: HashSet<String> = HashSet::new();

    if let Some(value) = root.get("commands") {
        if let Some(items) = value.as_array() {
            for (index, item) in items.iter().enumerate() {
                let position = index + 1;
                let name_hint = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("unnamed");
                let raw_command: RawCommand = match item.clone().try_into() {
                    Ok(command) => command,
                    Err(err) => {
                        loaded.issues.push(format!(
                            "commands.toml: command #{position} (\"{name_hint}\"): {}",
                            one_line(&err.to_string())
                        ));
                        continue;
                    }
                };
                match validate_command(raw_command) {
                    Ok(mut candidate) => {
                        candidate.id = unique_command_id(&candidate.id, &mut ids);
                        loaded.commands.push(candidate);
                    }
                    Err(message) => loaded.issues.push(format!(
                        "commands.toml: command #{position} (\"{name_hint}\"): {message}"
                    )),
                }
            }
        } else {
            loaded.parse_failed = true;
            loaded.issues.push(
                "commands.toml: `commands` must be an array of [[commands]] tables".to_owned(),
            );
        }
    }

    if let Some(value) = root.get("snippets") {
        if let Some(items) = value.as_array() {
            for (index, item) in items.iter().enumerate() {
                let position = index + 1;
                let name_hint = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("unnamed");
                let raw_snippet: RawSnippet = match item.clone().try_into() {
                    Ok(snippet) => snippet,
                    Err(err) => {
                        loaded.issues.push(format!(
                            "commands.toml: snippet #{position} (\"{name_hint}\"): {}",
                            one_line(&err.to_string())
                        ));
                        continue;
                    }
                };
                match validate_snippet(raw_snippet) {
                    Ok(mut snippet) => {
                        snippet.id = unique_id(&snippet.id, &mut snippet_ids);
                        loaded.snippets.push(snippet);
                    }
                    Err(message) => loaded.issues.push(format!(
                        "commands.toml: snippet #{position} (\"{name_hint}\"): {message}"
                    )),
                }
            }
        } else {
            loaded.parse_failed = true;
            loaded.issues.push(
                "commands.toml: `snippets` must be an array of [[snippets]] tables".to_owned(),
            );
        }
    }

    loaded
}

fn unique_id(base: &str, ids: &mut HashSet<String>) -> String {
    if ids.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}-{suffix}");
        if ids.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn unique_command_id(base: &str, ids: &mut HashSet<String>) -> String {
    unique_id(base, ids)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSnippet {
    name: String,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    hotkey: Option<String>,
    text: String,
}

/// Whether a chord can be registered as a global shortcut.
///
/// Keep this in sync with entry-hotkey registration: parsing alone accepts incomplete chords,
/// and a modifier is required so ordinary typing never becomes a global accelerator.
pub fn valid_hotkey_chord(chord: &str) -> bool {
    chord
        .parse::<rune::Shortcut>()
        .ok()
        .is_some_and(|shortcut| shortcut.require_modifier().is_ok())
}

fn validate_entry_hotkey(raw: Option<String>) -> Result<String, String> {
    let trimmed = raw.unwrap_or_default().trim().to_owned();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let shortcut = trimmed
        .parse::<rune::Shortcut>()
        .map_err(|err| format!("invalid hotkey `{trimmed}`: {err}"))?;
    shortcut
        .require_modifier()
        .map_err(|err| format!("invalid hotkey `{trimmed}`: {err}"))?;
    Ok(trimmed)
}

fn validate_snippet(raw: RawSnippet) -> Result<crate::model::SnippetEntry, String> {
    build_snippet_entry(
        &raw.name,
        raw.keyword.as_deref(),
        raw.pattern.as_deref(),
        &raw.text,
        raw.hotkey.as_deref().unwrap_or(""),
    )
}

const RESERVED_SNIPPET_PLACEHOLDERS: &[&str] = &[
    "date",
    "time",
    "clipboard",
    "cursor",
    "uuid",
    "random",
    "datetime",
];

/// Validate and build a snippet entry shared by `commands.toml` loading and the Library form.
pub fn build_snippet_entry(
    name: &str,
    keyword: Option<&str>,
    pattern: Option<&str>,
    text: &str,
    hotkey: &str,
) -> Result<crate::model::SnippetEntry, String> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err("name cannot be empty".to_owned());
    }
    if text.trim().is_empty() {
        return Err("text cannot be empty".to_owned());
    }
    if text.chars().count() > 64_000 {
        return Err("text is too long (64,000 characters max)".to_owned());
    }
    let mut keyword = keyword
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty());
    let pattern = pattern
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let mut normalized_pattern = None;
    if let Some(raw_pattern) = pattern {
        let parsed = crate::quicklink::parse_pattern(&raw_pattern)
            .map_err(|err| err.replace("quicklink pattern", "snippet pattern"))?;
        if !parsed.has_arguments() {
            return Err(
                "snippet.pattern must include at least one placeholder like `{query}`".to_owned(),
            );
        }
        for placeholder in &parsed.placeholders {
            if RESERVED_SNIPPET_PLACEHOLDERS
                .iter()
                .any(|reserved| reserved.eq_ignore_ascii_case(placeholder))
            {
                return Err(format!(
                    "snippet.pattern cannot use reserved placeholder `{{{placeholder}}}`"
                ));
            }
        }
        if let Some(existing) = &keyword
            && !existing.eq_ignore_ascii_case(&parsed.keyword)
        {
            return Err(format!(
                "snippet keyword `{existing}` must match the first word of pattern (`{}`)",
                parsed.keyword
            ));
        }
        let used = crate::snippets::placeholder_names(text);
        for placeholder in &parsed.placeholders {
            if !used.iter().any(|name| name == placeholder) {
                return Err(format!(
                    "snippet text must use {{{placeholder}}} when it is in the pattern"
                ));
            }
        }
        normalized_pattern = Some(format!(
            "{} {}",
            parsed.keyword,
            parsed
                .placeholders
                .iter()
                .map(|name| format!("{{{name}}}"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        keyword = Some(parsed.keyword);
    }
    let hotkey = validate_entry_hotkey((!hotkey.trim().is_empty()).then(|| hotkey.to_owned()))?;
    Ok(crate::model::SnippetEntry {
        id: format!("snippet:{}", slugify(&name)),
        name,
        keyword,
        pattern: normalized_pattern,
        text: text.to_owned(),
        hotkey,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawCommand {
    name: String,
    #[serde(default)]
    subtitle: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    hotkey: Option<String>,
    action: RawAction,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAction {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    steps: Option<Vec<RawWorkflowStep>>,
    #[serde(default)]
    on_error: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawWorkflowStep {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    ms: Option<u64>,
}

fn is_local_quicklink_template(template: &str) -> bool {
    let bytes = template.as_bytes();
    let drive_absolute = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive_absolute
        || crate::path_browse::has_device_namespace_prefix(template)
        || crate::path_browse::has_unc_prefix(template)
}

fn validate_local_quicklink_template(template: &str) -> Result<(), String> {
    let bytes = template.as_bytes();
    let drive_absolute = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if drive_absolute {
        let rest = &template[3..];
        for part in rest.split(['\\', '/']) {
            if part == ".."
                || part.contains([':', '*', '?', '"', '<', '>', '|'])
                || part.chars().any(char::is_control)
            {
                return Err("local quicklink paths cannot contain `..`, drive/ADS colons, wildcards, or control characters".to_owned());
            }
        }
        return Ok(());
    }
    if crate::path_browse::has_device_namespace_prefix(template) {
        return Err("local quicklink paths cannot use device namespaces".to_owned());
    }
    if !crate::path_browse::has_unc_prefix(template) {
        return Err(
            "quicklink target must be an http(s):// URL or an absolute local file/folder path"
                .to_owned(),
        );
    }
    let parts: Vec<&str> = template[2..]
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err("local UNC quicklinks need a server and share name".to_owned());
    }
    for part in parts {
        if part == ".."
            || part == "."
            || part.contains([':', '*', '?', '"', '<', '>', '|'])
            || part.chars().any(char::is_control)
        {
            return Err(
                "local quicklink paths cannot contain `.`/`..`, colons, wildcards, or control characters"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

/// Validate a substituted local quicklink argument as a single safe path component.
pub fn validate_local_quicklink_component(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err("local quicklink arguments cannot be empty".to_owned());
    }
    let clean = crate::path_browse::validate_entry_name(value)
        .map_err(|err| format!("invalid local quicklink argument: {err}"))?;
    if clean != value {
        return Err(
            "local quicklink arguments cannot have leading or trailing whitespace".to_owned(),
        );
    }
    Ok(())
}

/// Parse and validate a quicklink pattern/template pair for config loading, Settings Library, and
/// quicklink row construction.
pub fn build_quicklink(
    raw_pattern: &str,
    raw_template: &str,
) -> Result<crate::model::Quicklink, String> {
    let raw_pattern = raw_pattern.trim();
    if raw_pattern.is_empty() {
        return Err("pattern is required (for example \"gh {query}\")".to_owned());
    }
    let parsed_pattern = crate::quicklink::parse_pattern(raw_pattern)?;
    let template = raw_template.trim();
    if template.is_empty() {
        return Err("url is required".to_owned());
    }
    let template_placeholders = crate::quicklink::template_placeholders(template)
        .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
    for name in &template_placeholders {
        if name != "clipboard" && !parsed_pattern.placeholders.contains(name) {
            return Err(format!(
                "quicklink url placeholder {{{name}}} must appear in the pattern"
            ));
        }
    }
    for name in &parsed_pattern.placeholders {
        if !template_placeholders.contains(name) {
            return Err(format!(
                "quicklink url must contain {{{name}}} when the pattern takes arguments"
            ));
        }
    }
    let has_scheme = template.contains("://");
    if has_scheme {
        let probe = crate::quicklink::expand_template(template, |_| Some("probe".to_owned()))
            .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
        let parsed = Url::parse(&probe)
            .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err("quicklink url must be an http:// or https:// URL with a host".to_owned());
        }
    } else if is_local_quicklink_template(template) {
        validate_local_quicklink_template(template)?;
    } else {
        return Err(
            "quicklink target must be an http(s):// URL or a local file/folder path".to_owned(),
        );
    }
    let normalized_pattern = if parsed_pattern.placeholders.is_empty() {
        parsed_pattern.keyword.clone()
    } else {
        format!(
            "{} {}",
            parsed_pattern.keyword,
            parsed_pattern
                .placeholders
                .iter()
                .map(|name| format!("{{{name}}}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    Ok(crate::model::Quicklink {
        pattern: normalized_pattern,
        url_template: template.to_owned(),
    })
}

fn validate_workflow(
    steps: Option<Vec<RawWorkflowStep>>,
    on_error: Option<&str>,
) -> Result<crate::model::Workflow, String> {
    use crate::model::{Workflow, WorkflowOnError};
    let on_error = match on_error {
        None => WorkflowOnError::Stop,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "workflow.on_error must be \"stop\" or \"continue\" (got empty value)"
                        .to_owned(),
                );
            }
            WorkflowOnError::parse(trimmed).ok_or_else(|| {
                format!("workflow.on_error must be \"stop\" or \"continue\" (got `{trimmed}`)")
            })?
        }
    };
    let raw_steps = steps.unwrap_or_default();
    if raw_steps.is_empty() {
        return Err("workflow.steps must include at least one step".to_owned());
    }
    if raw_steps.len() > 32 {
        return Err("workflow.steps is limited to 32 steps".to_owned());
    }
    let mut parsed = Vec::with_capacity(raw_steps.len());
    for (index, step) in raw_steps.into_iter().enumerate() {
        let position = index + 1;
        parsed.push(
            validate_workflow_step(step)
                .map_err(|err| format!("workflow step #{position}: {err}"))?,
        );
    }
    let total_wait: u64 = parsed
        .iter()
        .map(|step| match step {
            crate::model::WorkflowStep::Wait { ms } => *ms,
            _ => 0,
        })
        .sum();
    if total_wait > 5_000 {
        return Err("workflow total wait is limited to 5000 ms".to_owned());
    }
    Ok(Workflow {
        steps: parsed,
        on_error,
    })
}

fn validate_workflow_step(step: RawWorkflowStep) -> Result<crate::model::WorkflowStep, String> {
    use crate::model::{ScriptOutputMode, SystemAction, WorkflowStep};
    let RawWorkflowStep {
        kind,
        path,
        args,
        url,
        program,
        cwd,
        output,
        action,
        duration,
        label,
        ms,
    } = step;
    let kind = kind.trim().to_ascii_lowercase();
    let allowed: &[&str] = match kind.as_str() {
        "app" => &["path", "args"],
        "url" => &["url"],
        "script" => &["program", "args", "cwd", "output"],
        "snap" => &["action"],
        "timer" => &["duration", "label"],
        "wait" => &["ms"],
        other => {
            return Err(format!(
                "unknown step type `{other}` (expected `app`, `url`, `script`, `snap`, `timer`, or `wait`)"
            ));
        }
    };
    let mut present = Vec::new();
    if path.is_some() {
        present.push("path");
    }
    if !args.is_empty() {
        present.push("args");
    }
    if url.is_some() {
        present.push("url");
    }
    if program.is_some() {
        present.push("program");
    }
    if cwd.is_some() {
        present.push("cwd");
    }
    if output.is_some() {
        present.push("output");
    }
    if action.is_some() {
        present.push("action");
    }
    if duration.is_some() {
        present.push("duration");
    }
    if label.is_some() {
        present.push("label");
    }
    if ms.is_some() {
        present.push("ms");
    }
    let extra: Vec<&str> = present
        .into_iter()
        .filter(|field| !allowed.contains(field))
        .collect();
    if !extra.is_empty() {
        return Err(format!(
            "`{kind}` steps do not accept {}",
            extra
                .iter()
                .map(|f| format!("`{f}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    match kind.as_str() {
        "app" => {
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            let path = PathBuf::from(&raw_path);
            if raw_path.contains(['/', '\\']) && !path.exists() {
                return Err(format!("app path does not exist: {raw_path}"));
            }
            Ok(WorkflowStep::App { path, args })
        }
        "url" => {
            let raw_url = url.unwrap_or_default().trim().to_owned();
            if raw_url.is_empty() {
                return Err("url is required".to_owned());
            }
            let parsed =
                Url::parse(&raw_url).map_err(|err| format!("invalid url `{raw_url}`: {err}"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(format!(
                    "url must start with http:// or https:// (got `{}`)",
                    parsed.scheme()
                ));
            }
            if parsed.host_str().is_none() {
                return Err(format!("url `{raw_url}` has no host"));
            }
            Ok(WorkflowStep::Url(parsed.to_string()))
        }
        "script" => {
            let program = program.unwrap_or_default().trim().to_owned();
            if program.is_empty() {
                return Err("program is required".to_owned());
            }
            let cwd_raw = cwd.unwrap_or_default().trim().to_owned();
            let cwd = if cwd_raw.is_empty() {
                None
            } else {
                let dir = PathBuf::from(&cwd_raw);
                if !dir.is_dir() {
                    return Err(format!("script.cwd is not a directory: {cwd_raw}"));
                }
                Some(dir)
            };
            let output_raw = output.unwrap_or_default();
            let mode = ScriptOutputMode::parse(&output_raw).ok_or_else(|| {
                format!(
                    "script.output must be \"silent\", \"toast\", or \"panel\" (got `{}`)",
                    output_raw.trim()
                )
            })?;
            if mode != ScriptOutputMode::Silent {
                return Err("workflow script steps run silently (output = \"silent\")".to_owned());
            }
            Ok(WorkflowStep::Script { program, args, cwd })
        }
        "snap" => {
            let raw_action = action.unwrap_or_default().trim().to_owned();
            if raw_action.is_empty() {
                return Err("action is required (for example \"left\" or \"top right\")".to_owned());
            }
            let parsed = SystemAction::from_workflow_name(&raw_action).ok_or_else(|| {
                format!(
                    "unknown snap action `{raw_action}` (try left, right, top, bottom, top left, left third, center, maximize, always on top)"
                )
            })?;
            Ok(WorkflowStep::Snap(parsed))
        }
        "timer" => {
            let duration = duration.unwrap_or_default().trim().to_owned();
            if duration.is_empty() {
                return Err("duration is required (for example \"15m\")".to_owned());
            }
            let duration_secs = crate::timers::parse_duration(&duration).ok_or_else(|| {
                format!("invalid timer duration `{duration}` (use 15m, 1h30m, or 90s; max 24h)")
            })?;
            let label = label.unwrap_or_default().trim().to_owned();
            if label.chars().count() > 80 {
                return Err("timer label is limited to 80 characters".to_owned());
            }
            Ok(WorkflowStep::Timer {
                duration_secs,
                label,
            })
        }
        "wait" => {
            let ms = ms.ok_or_else(|| "ms is required (0 to 5000)".to_owned())?;
            if ms > 5_000 {
                return Err("wait is limited to 5000 ms".to_owned());
            }
            Ok(WorkflowStep::Wait { ms })
        }
        _ => unreachable!("workflow step kind validated above"),
    }
}

fn workflow_step_toml(step: &crate::model::WorkflowStep) -> Result<String, String> {
    use crate::model::WorkflowStep;
    let q = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let list =
        |items: &[String]| -> String { items.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ") };
    let out = match step {
        WorkflowStep::App { path, args } => format!(
            "{{ type = \"app\", path = {}, args = [{}] }}",
            q(&path.to_string_lossy()),
            list(args)
        ),
        WorkflowStep::Url(url) => format!("{{ type = \"url\", url = {} }}", q(url)),
        WorkflowStep::Script { program, args, cwd } => {
            let mut fields = vec![
                "type = \"script\"".to_owned(),
                format!("program = {}", q(program)),
                format!("args = [{}]", list(args)),
            ];
            if let Some(cwd) = cwd {
                fields.push(format!("cwd = {}", q(&cwd.to_string_lossy())));
            }
            format!("{{ {} }}", fields.join(", "))
        }
        WorkflowStep::Snap(action) => {
            let name = action.workflow_name().ok_or_else(|| {
                format!(
                    "workflow step `{}` cannot be saved as a workflow snap action",
                    action.title()
                )
            })?;
            format!("{{ type = \"snap\", action = {} }}", q(name))
        }
        WorkflowStep::Timer {
            duration_secs,
            label,
        } => {
            let mut fields = vec![
                "type = \"timer\"".to_owned(),
                format!("duration = {}", q(&workflow_duration(*duration_secs))),
            ];
            if !label.is_empty() {
                fields.push(format!("label = {}", q(label)));
            }
            format!("{{ {} }}", fields.join(", "))
        }
        WorkflowStep::Wait { ms } => format!("{{ type = \"wait\", ms = {ms} }}"),
    };
    Ok(out)
}

fn workflow_duration(secs: u64) -> String {
    if secs > 0 && secs.is_multiple_of(3600) {
        format!("{}h", secs / 3600)
    } else if secs > 0 && secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

fn validate_command(raw: RawCommand) -> Result<CommandEntry, String> {
    let RawCommand {
        name: raw_name,
        subtitle,
        keywords,
        hotkey,
        action,
    } = raw;
    let hotkey = validate_entry_hotkey(hotkey)?;
    let RawAction {
        kind,
        url,
        path,
        program,
        args,
        cwd,
        pattern,
        output,
        steps,
        on_error,
        app_id,
        name: action_name,
        icon_key,
    } = action;
    let name = raw_name.trim().to_owned();
    if name.is_empty() {
        return Err("name cannot be empty".to_owned());
    }
    let subtitle = subtitle.unwrap_or_default().trim().to_owned();
    let mut keywords: Vec<String> = keywords
        .into_iter()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .collect();
    let kind = kind.trim().to_ascii_lowercase();
    let reject_extra = |extra: Vec<&'static str>, kind: &str| -> Result<(), String> {
        if extra.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "`{kind}` actions do not accept {}",
                extra
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    };
    let mut quicklink = None;
    let target = match kind.as_str() {
        "quicklink" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["url", "pattern"],
                ),
                "quicklink",
            )?;
            let raw_pattern = pattern.unwrap_or_default();
            let raw_template = url.unwrap_or_default();
            let parsed_quicklink = build_quicklink(&raw_pattern, &raw_template)?;
            let template = parsed_quicklink.url_template.clone();
            let target = if template.contains("://") {
                LaunchTarget::Url(template)
            } else {
                LaunchTarget::App {
                    path: PathBuf::from(&template),
                    args: Vec::new(),
                }
            };
            quicklink = Some(parsed_quicklink);
            target
        }
        "url" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["url"],
                ),
                "url",
            )?;
            let raw_url = url.unwrap_or_default().trim().to_owned();
            if raw_url.is_empty() {
                return Err("url is required".to_owned());
            }
            let parsed =
                Url::parse(&raw_url).map_err(|err| format!("invalid url `{raw_url}`: {err}"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(format!(
                    "url must start with http:// or https:// (got `{}`)",
                    parsed.scheme()
                ));
            }
            if parsed.host_str().is_none() {
                return Err(format!("url `{raw_url}` has no host"));
            }
            LaunchTarget::Url(parsed.to_string())
        }
        "shortcut" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["path"],
                ),
                "shortcut",
            )?;
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            LaunchTarget::Shortcut(PathBuf::from(raw_path))
        }
        "packaged_app" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["app_id", "name", "icon_key"],
                ),
                "packaged_app",
            )?;
            let app_id = app_id.unwrap_or_default().trim().to_owned();
            if app_id.is_empty() {
                return Err("app_id is required".to_owned());
            }
            let name = action_name
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| app_id.clone());
            let icon_key = icon_key
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty());
            LaunchTarget::PackagedApp {
                app_id,
                name,
                icon_key,
            }
        }
        "app" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["path", "args"],
                ),
                "app",
            )?;
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            if let Some(app_id) = raw_path.strip_prefix("shell:AppsFolder\\") {
                if app_id.is_empty() {
                    return Err("app path is missing an AppsFolder app id".to_owned());
                }
                if !args.is_empty() {
                    return Err(
                        "AppsFolder app actions do not accept args; use type = \"packaged_app\""
                            .to_owned(),
                    );
                }
                LaunchTarget::PackagedApp {
                    app_id: app_id.to_owned(),
                    name: raw_path.clone(),
                    icon_key: None,
                }
            } else {
                let path = PathBuf::from(&raw_path);
                let has_separator = raw_path.contains(['/', '\\']);
                if has_separator && !path.exists() {
                    return Err(format!("app path does not exist: {raw_path}"));
                }
                LaunchTarget::App { path, args }
            }
        }
        "script" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["program", "args", "cwd", "pattern", "output"],
                ),
                "script",
            )?;
            let program = program.unwrap_or_default().trim().to_owned();
            if program.is_empty() {
                return Err("program is required".to_owned());
            }
            let cwd_raw = cwd.unwrap_or_default().trim().to_owned();
            let cwd = if cwd_raw.is_empty() {
                None
            } else {
                let dir = PathBuf::from(&cwd_raw);
                if !dir.is_dir() {
                    return Err(format!("script.cwd is not a directory: {cwd_raw}"));
                }
                Some(dir)
            };
            let output_raw = output.unwrap_or_default();
            let output = crate::model::ScriptOutputMode::parse(&output_raw).ok_or_else(|| {
                format!(
                    "script.output must be \"silent\", \"toast\", or \"panel\" (got `{}`)",
                    output_raw.trim()
                )
            })?;
            let pattern = if let Some(raw) = pattern
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
            {
                let parsed = crate::quicklink::parse_pattern(&raw)
                    .map_err(|err| err.replace("quicklink pattern", "script pattern"))?;
                if !parsed.has_arguments() {
                    return Err(
                        "script.pattern must include at least one placeholder like `{query}`"
                            .to_owned(),
                    );
                }
                let mut used = HashSet::new();
                for arg in &args {
                    let placeholders =
                        crate::quicklink::template_placeholders(arg).map_err(|err| {
                            format!("invalid script argument template `{arg}`: {err}")
                        })?;
                    for name in placeholders {
                        if !parsed.placeholders.contains(&name) {
                            return Err(format!(
                                "script args placeholder {{{name}}} must appear in the pattern"
                            ));
                        }
                        used.insert(name);
                    }
                }
                for name in &parsed.placeholders {
                    if !used.contains(name) {
                        return Err(format!(
                            "script args must use {{{name}}} when it is in the pattern"
                        ));
                    }
                }
                Some(format!(
                    "{} {}",
                    parsed.keyword,
                    parsed
                        .placeholders
                        .iter()
                        .map(|name| format!("{{{name}}}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ))
            } else {
                None
            };
            LaunchTarget::Script {
                program,
                args,
                cwd,
                output,
                pattern,
            }
        }
        "workflow" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["steps", "on_error"],
                ),
                "workflow",
            )?;
            let workflow = validate_workflow(steps, on_error.as_deref())?;
            LaunchTarget::Workflow(workflow)
        }
        other => {
            return Err(format!(
                "unknown action.type `{other}` (expected `app`, `shortcut`, `packaged_app`, `url`, `script`, `quicklink`, or `workflow`)"
            ));
        }
    };

    keywords.sort();
    keywords.dedup();
    Ok(CommandEntry {
        id: format!("cmd:{}", slugify(&name)),
        name,
        subtitle,
        keywords,
        target,
        quicklink,
        hotkey,
    })
}

struct ActionFieldValues<'a> {
    url: Option<&'a str>,
    path: Option<&'a str>,
    program: Option<&'a str>,
    args: &'a [String],
    cwd: Option<&'a str>,
    pattern: Option<&'a str>,
    output: Option<&'a str>,
    has_steps: bool,
    on_error: Option<&'a str>,
    app_id: Option<&'a str>,
    name: Option<&'a str>,
    icon_key: Option<&'a str>,
}

fn extra_action_fields(fields: ActionFieldValues<'_>, allowed: &[&str]) -> Vec<&'static str> {
    let mut extra = Vec::new();
    if fields.url.is_some() && !allowed.contains(&"url") {
        extra.push("url");
    }
    if fields.path.is_some() && !allowed.contains(&"path") {
        extra.push("path");
    }
    if fields.program.is_some() && !allowed.contains(&"program") {
        extra.push("program");
    }
    if !fields.args.is_empty() && !allowed.contains(&"args") {
        extra.push("args");
    }
    if fields.cwd.is_some() && !allowed.contains(&"cwd") {
        extra.push("cwd");
    }
    if fields.pattern.is_some() && !allowed.contains(&"pattern") {
        extra.push("pattern");
    }
    if fields.output.is_some() && !allowed.contains(&"output") {
        extra.push("output");
    }
    if fields.has_steps && !allowed.contains(&"steps") {
        extra.push("steps");
    }
    if fields.on_error.is_some() && !allowed.contains(&"on_error") {
        extra.push("on_error");
    }
    if fields.app_id.is_some() && !allowed.contains(&"app_id") {
        extra.push("app_id");
    }
    if fields.name.is_some() && !allowed.contains(&"name") {
        extra.push("name");
    }
    if fields.icon_key.is_some() && !allowed.contains(&"icon_key") {
        extra.push("icon_key");
    }
    extra
}

fn file_label(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback)
        .to_owned()
}

fn one_line(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 240 {
        let mut short: String = collapsed.chars().take(239).collect();
        short.push('…');
        short
    } else {
        collapsed
    }
}

/// Friendly label for a Rune accelerator string, e.g. `alt+space` -> `Alt+Space`.
pub fn hotkey_label(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_owned(),
            "alt" | "option" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "cmd" | "command" | "super" | "win" | "windows" | "logo" | "meta" => {
                if cfg!(target_os = "linux") {
                    "Super".to_owned()
                } else {
                    "Win".to_owned()
                }
            }
            _ => {
                let lower = part.to_ascii_lowercase();
                let mut chars = lower.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(dir: &tempfile::TempDir) -> AppPaths {
        AppPaths::from_roots(dir.path().join("config"), dir.path().join("data"))
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_atomic_write_preserves_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secret");
        std::fs::write(&path, b"old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        write_atomic_bytes(&path, b"new").unwrap();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    #[test]
    fn detects_existing_install_from_config_or_legacy_folder() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        assert!(!has_existing_install(&paths));
        ensure_default_files(&paths);
        assert!(has_existing_install(&paths));

        let legacy_root = dir.path().join("legacy");
        let legacy_config = legacy_root.join("config").join("rune-command");
        fs::create_dir_all(&legacy_config).unwrap();
        let legacy_paths = AppPaths::from_roots(
            legacy_root.join("config").join("runecall"),
            legacy_root.join("data").join("runecall"),
        );
        assert!(has_existing_install(&legacy_paths));
    }

    #[test]
    fn templates_are_created_once_and_parse_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        let issues = ensure_default_files(&paths);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(paths.settings.is_file());
        assert!(paths.commands.is_file());
        let raw = fs::read_to_string(&paths.commands).unwrap();
        assert!(raw.contains("Deploy blog"));
        let parsed = parse_commands(&raw);
        assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
        assert!(
            parsed.commands.is_empty(),
            "template examples are commented out"
        );

        // User edits survive a second ensure pass.
        fs::write(&paths.settings, "hotkey = \"ctrl+alt+space\"\n").unwrap();
        assert!(ensure_default_files(&paths).is_empty());
        assert!(
            fs::read_to_string(&paths.settings)
                .unwrap()
                .contains("ctrl+alt+space")
        );
    }

    #[test]
    fn legacy_rune_command_folders_migrate_on_first_run() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let legacy_config = root.join("config").join("rune-command");
        let legacy_data = root.join("data").join("rune-command");
        fs::create_dir_all(&legacy_config).unwrap();
        fs::create_dir_all(legacy_data.join("clipboard-images")).unwrap();
        fs::write(
            legacy_config.join("config.toml"),
            "hotkey = \"ctrl+shift+k\"\n",
        )
        .unwrap();
        fs::write(legacy_config.join("commands.toml"), "# custom\n").unwrap();
        fs::write(legacy_data.join("clipboard.json"), "{\"entries\":[]}").unwrap();
        fs::write(legacy_data.join("clipboard-images").join("a.png"), b"png").unwrap();

        let new_config = root.join("config").join(APP_DIR_NAME);
        let new_data = root.join("data").join(APP_DIR_NAME);
        let paths = AppPaths::from_roots(new_config.clone(), new_data.clone());
        let issues = ensure_default_files(&paths);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(!legacy_config.exists());
        assert!(!legacy_data.exists());
        assert_eq!(
            fs::read_to_string(&paths.settings).unwrap(),
            "hotkey = \"ctrl+shift+k\"\n"
        );
        assert_eq!(fs::read_to_string(&paths.commands).unwrap(), "# custom\n");
        assert_eq!(
            fs::read_to_string(&paths.clipboard).unwrap(),
            "{\"entries\":[]}"
        );
        assert_eq!(
            fs::read(paths.clipboard_images.join("a.png")).unwrap(),
            b"png"
        );
    }

    #[test]
    fn migration_keeps_existing_new_folder_and_legacy_backup() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let legacy_config = root.join("config").join("rune-command");
        let new_config = root.join("config").join(APP_DIR_NAME);
        let legacy_data = root.join("data").join("rune-command");
        let new_data = root.join("data").join(APP_DIR_NAME);
        fs::create_dir_all(&legacy_config).unwrap();
        fs::create_dir_all(&new_config).unwrap();
        fs::create_dir_all(&legacy_data).unwrap();
        fs::create_dir_all(&new_data).unwrap();
        fs::write(legacy_config.join("config.toml"), "old\n").unwrap();
        fs::write(new_config.join("config.toml"), "new\n").unwrap();
        fs::write(legacy_data.join("usage.json"), "old\n").unwrap();
        fs::write(new_data.join("usage.json"), "new\n").unwrap();

        let paths = AppPaths::from_roots(new_config.clone(), new_data.clone());
        let issues = ensure_default_files(&paths);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(fs::read_to_string(&paths.settings).unwrap(), "new\n");
        assert_eq!(fs::read_to_string(&paths.usage).unwrap(), "new\n");
        assert!(legacy_config.join("config.toml").is_file());
        assert!(legacy_data.join("usage.json").is_file());
    }

    #[test]
    fn fresh_installs_default_auto_update_on() {
        assert!(Settings::default().auto_update);
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        ensure_default_files(&paths);
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(
            settings.auto_update,
            "fresh installs should check for updates by default"
        );

        // Older config files that predate the setting also inherit the on-by-default value.
        fs::write(&paths.settings, "hotkey = \"alt+space\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(
            settings.auto_update,
            "missing auto_update should default to on"
        );
    }

    #[test]
    fn config_load_and_save_preserve_values() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        ensure_default_files(&paths);
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty());
        assert_eq!(settings, Settings::default());

        let changed = Settings {
            hotkey: "ctrl+alt+space".into(),
            clipboard_hotkey: "ctrl+shift+v".into(),
            clipboard_history: false,
            clipboard_denylist: vec!["keepass".into()],
            include_start_menu_noise: true,
            file_search: false,
            file_search_index_drives: true,
            file_search_disabled_drives: Vec::new(),
            file_search_specific_folders: false,
            file_search_roots: vec!["C:/dev".into()],
            file_search_include_system: true,
            file_search_excludes: vec!["C:/flutter".into()],
            ocr_images: false,
            web_fallback: false,
            run_command_fallback: true,
            close_on_focus_loss: true,
            reduced_motion: true,
            auto_update: false,
            auto_update_plugins: false,
            theme: "ocean".into(),
            panel_opacity: 80,
            font_scale: 120,
            acrylic_material: false,
            evaluation: crate::eval::EngineConfig::default(),
            plugin_dev_paths: vec!["C:/dev/my-plugin".into()],
            plugin_registry_url: "https://example.com/plugins/index.json".into(),
        };
        save_settings(&paths.settings, &changed).unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty());
        assert_eq!(loaded, changed);
        let raw = fs::read_to_string(&paths.settings).unwrap();
        assert!(raw.contains("ctrl+alt+space"));
        assert!(raw.contains("clipboard_history = false"));
        assert!(raw.contains("file_search_index_drives = true"));
        assert!(raw.contains("file_search_include_system = true"));
        assert!(raw.contains("file_search_excludes = [\"C:/flutter\"]"));
        assert!(raw.contains("theme = \"ocean\""));
    }

    #[test]
    fn file_search_exclude_and_system_fields_default_when_omitted() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(&paths.settings, "hotkey = \"alt+space\"\n").unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(!loaded.file_search_index_drives);
        assert!(loaded.file_search_specific_folders);
        assert!(!loaded.file_search_include_system);
        assert!(loaded.file_search_excludes.is_empty());
    }

    #[test]
    fn legacy_custom_file_roots_enable_specific_folder_mode() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        fs::create_dir_all(&paths.config_dir).unwrap();
        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search = true\nfile_search_roots = [\"C:/dev\"]\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(loaded.file_search_disabled_drives.is_empty());
        assert!(
            loaded.file_search_specific_folders,
            "legacy configured folders stay active"
        );
        assert_eq!(loaded.file_search_roots, vec!["C:/dev"]);

        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_specific_folders = false\nfile_search_roots = [\"C:/dev\"]\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(
            loaded.file_search_specific_folders,
            "pre-upgrade configs without file_search_index_drives migrate to specific folders"
        );
        assert!(!loaded.file_search_index_drives);

        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_index_drives = true\nfile_search_specific_folders = false\nfile_search_roots = [\"C:/dev\"]\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(!loaded.file_search_specific_folders);
        assert!(loaded.file_search_index_drives);

        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_entire_system = false\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(
            loaded.file_search_disabled_drives.len(),
            crate::platform::system_index_roots().len(),
            "legacy entire-system off maps to every current drive disabled"
        );
        assert!(
            loaded.file_search_specific_folders,
            "legacy entire-system off keeps the default user folders indexed"
        );
        assert!(!loaded.file_search_index_drives);

        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_entire_system = true\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(
            !loaded.file_search_index_drives,
            "pre-upgrade entire-system on migrates to the user-folder default"
        );
        assert!(loaded.file_search_specific_folders);
    }

    #[test]
    fn invalid_config_falls_back_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        fs::create_dir_all(&paths.config_dir).unwrap();
        let original = "hotkey = [not valid\n";
        fs::write(&paths.settings, original).unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert_eq!(settings, Settings::default());
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("config.toml"));
        assert!(!issues[0].contains('\n'));
        assert_eq!(
            fs::read_to_string(&paths.settings).unwrap(),
            original,
            "invalid file is left for the user to fix"
        );

        fs::write(
            &paths.settings,
            "hotkey = \"  \"\nclipboard_history = false\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert_eq!(settings.hotkey, "alt+space");
        assert!(!settings.clipboard_history);
        assert_eq!(issues.len(), 1);
    }

    #[test]
    fn invalid_hotkeys_and_unknown_settings_fall_back_with_an_issue() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        fs::create_dir_all(&paths.config_dir).unwrap();

        fs::write(
            &paths.settings,
            "hotkey = \"ctrl+alt+\"\nclipboard_history = false\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert_eq!(settings.hotkey, "alt+space");
        assert!(!settings.clipboard_history);
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("invalid hotkey"), "issue: {}", issues[0]);
        assert!(!issues[0].contains('\n'));

        fs::write(&paths.settings, "hotkey = \"k\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert_eq!(
            settings.hotkey, "alt+space",
            "a bare printable key is not a legal global hotkey"
        );
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("invalid hotkey"), "issue: {}", issues[0]);

        fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nclipboard_histroy = true\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&paths.settings, &mut issues);
        assert_eq!(settings, Settings::default());
        assert_eq!(issues.len(), 1);
        assert!(issues[0].contains("config.toml"), "issue: {}", issues[0]);
    }

    #[test]
    fn commands_parse_all_action_types_and_keep_keywords() {
        let dir = tempfile::tempdir().unwrap();
        let workdir = dir.path().join("project");
        fs::create_dir_all(&workdir).unwrap();
        let notepad = dir.path().join("tool.exe");
        fs::write(&notepad, "").unwrap();
        let raw = format!(
            r#"
[[commands]]
name = "Open GitHub"
subtitle = "  Repositories  "
keywords = [" git ", "web", "git"]
action = {{ type = "url", url = "https://github.com" }}

[[commands]]
name = "Run tool"
action = {{ type = "app", path = "{notepad}", args = ["--flag", "value with spaces"] }}

[[commands]]
name = "Deploy blog"
keywords = ["ship"]
action = {{ type = "script", program = "pwsh", args = ["-NoProfile", "-File", "deploy.ps1"], cwd = "{cwd}" }}
"#,
            notepad = notepad.display().to_string().replace('\\', "/"),
            cwd = workdir.display().to_string().replace('\\', "/"),
        );
        let parsed = parse_commands(&raw);
        assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
        assert_eq!(parsed.commands.len(), 3);
        let github = &parsed.commands[0];
        assert_eq!(github.id, "cmd:open-github");
        assert_eq!(github.name, "Open GitHub");
        assert_eq!(github.subtitle, "Repositories");
        assert_eq!(github.keywords, vec!["git", "web"]);
        assert_eq!(
            github.target,
            LaunchTarget::Url("https://github.com/".into())
        );
        assert!(
            matches!(&parsed.commands[1].target, LaunchTarget::App { args, .. } if args.len() == 2)
        );
        assert!(
            matches!(&parsed.commands[2].target, LaunchTarget::Script { program, cwd: Some(cwd), .. } if program == "pwsh" && cwd == &workdir)
        );
    }

    #[test]
    fn invalid_commands_are_skipped_with_precise_issues() {
        let dir = tempfile::tempdir().unwrap();
        let raw = r#"
[[commands]]
name = "Bad scheme"
action = { type = "url", url = "ftp://example.com/file" }

[[commands]]
name = "Missing host"
action = { type = "url", url = "https://" }

[[commands]]
name = "No url"
action = { type = "url" }

[[commands]]
name = "URL with args"
action = { type = "url", url = "https://example.com", args = ["x"] }

[[commands]]
name = "Missing app"
action = { type = "app", path = "C:/definitely/not/here/app.exe" }

[[commands]]
name = "Missing cwd"
action = { type = "script", program = "pwsh", cwd = "C:/definitely/not/here" }

[[commands]]
name = "Typo field"
action = { type = "script", program = "pwsh", programm = "oops" }

[[commands]]
name = "Unknown type"
action = { type = "magic" }

[[commands]]
name = "   "
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Good"
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Good"
action = { type = "url", url = "https://example.org" }
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.commands.len(), 2, "two valid entries survive");
        assert_eq!(parsed.commands[0].id, "cmd:good");
        assert_eq!(parsed.commands[1].id, "cmd:good-2");
        assert_eq!(parsed.issues.len(), 9, "{:#?}", parsed.issues);
        let joined = parsed.issues.join("\n");
        assert!(joined.contains("command #1 (\"Bad scheme\")"));
        assert!(joined.contains("http:// or https://"));
        assert!(joined.contains("invalid url `https://`") || joined.contains("has no host"));
        assert!(joined.contains("url is required"));
        assert!(joined.contains("do not accept `args`"));
        assert!(joined.contains("app path does not exist"));
        assert!(joined.contains("script.cwd is not a directory"));
        assert!(joined.contains("unknown field `programm`"));
        assert!(joined.contains("unknown action.type `magic`"));
        assert!(joined.contains("name cannot be empty"));
        assert!(parsed.issues.iter().all(|issue| !issue.contains('\n')));
        let _ = dir;
    }

    #[test]
    fn syntax_error_and_bad_root_are_reported_without_panicking() {
        let parsed = parse_commands("[[commands]\nname = \"broken\"");
        assert!(parsed.commands.is_empty());
        assert_eq!(parsed.issues.len(), 1);
        assert!(parsed.issues[0].contains("commands.toml"));
        assert!(!parsed.issues[0].contains('\n'));

        let parsed = parse_commands("commands = \"nope\"");
        assert!(parsed.commands.is_empty());
        assert!(parsed.issues[0].contains("array"));

        let parsed = parse_commands("");
        assert!(parsed.commands.is_empty());
        assert!(parsed.issues.is_empty());
    }

    #[test]
    fn missing_commands_file_is_created_from_template() {
        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        let state_paths = paths.state_paths();
        let loaded = load_commands_from_paths(&state_paths);
        assert!(loaded.commands.is_empty());
        assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
        assert!(loaded.mtime.is_some());
        assert!(paths.commands.is_file());
        let raw = fs::read_to_string(&paths.commands).unwrap();
        assert!(raw.contains("# [[commands]]"));
    }

    #[test]
    fn reload_commands_if_changed_tracks_mtime_and_updates_catalog() {
        use crate::app::{AppState, StateInit};
        use crate::platform::fake::FakeHost;
        use crate::usage::Usage;
        use std::sync::Arc;
        use std::sync::atomic::AtomicBool;

        let dir = tempfile::tempdir().unwrap();
        let paths = paths(&dir);
        ensure_default_files(&paths);
        let state_paths = paths.state_paths();
        let mut state = AppState::new(StateInit {
            host: Box::new(FakeHost::new()),
            clipboard: Arc::new(crate::clipboard::ClipboardStore::new(Vec::new())),
            paused_signal: Arc::new(AtomicBool::new(false)),
            visible_signal: Arc::new(AtomicBool::new(false)),
            catalog: crate::model::Catalog::default(),
            usage: Usage::default(),
            paths: state_paths,
            paused: false,
            startup_warning: None,
            config_issues: Vec::new(),
            settings: crate::model::Settings::default(),
            local: crate::model::LocalPrefs::default(),
            search_service: None,
            live_eval_service: None,
            icons: std::collections::HashMap::new(),
            notes: crate::notes::NoteStore::default(),
            timers: crate::timers::TimerState::default(),
            timer_service: None,
            settings_window: None,
        });
        reload_commands_if_changed(&mut state);
        assert!(state.catalog.commands.is_empty());
        assert!(state.commands_mtime.is_some());

        fs::write(
            &paths.commands,
            "[[commands]]\nname = \"Docs\"\naction = { type = \"url\", url = \"https://doc.rust-lang.org\" }\n",
        )
        .unwrap();
        // Force the comparison even on filesystems with coarse timestamps.
        state.commands_mtime = Some(std::time::UNIX_EPOCH);
        reload_commands_if_changed(&mut state);
        assert_eq!(state.catalog.commands.len(), 1);
        assert_eq!(state.catalog.commands[0].name, "Docs");
        assert!(state.catalog.issues.is_empty());

        fs::write(&paths.commands, "commands = 7").unwrap();
        state.commands_mtime = Some(std::time::UNIX_EPOCH);
        reload_commands_if_changed(&mut state);
        assert_eq!(
            state.catalog.commands.len(),
            1,
            "broken commands.toml keeps last-good commands"
        );
        assert_eq!(state.catalog.issues.len(), 1);

        // Save/load roundtrip preserves Unicode format chars without Debug `\u{...}` syntax.
        let tricky = Settings {
            hotkey: "alt+space".into(),
            file_search_roots: vec!["\u{202a}C:/dev".into()],
            ..Settings::default()
        };
        save_settings(&paths.settings, &tricky).unwrap();
        let mut issues = Vec::new();
        let reloaded = load_settings(&paths.settings, &mut issues);
        assert!(issues.is_empty(), "issues: {issues:?}");
        assert_eq!(reloaded.file_search_roots, vec!["\u{202a}C:/dev"]);

        let typo = parse_commands("[[command]]\nname = \"Oops\"\n");
        assert!(
            typo.issues
                .iter()
                .any(|i| i.contains("unknown top-level key"))
        );
    }

    #[test]
    fn quicklinks_and_snippets_parse_with_validation() {
        let raw = r#"
[[commands]]
name = "GitHub Search"
keywords = ["gh"]
action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }

[[commands]]
name = "Bad quicklink"
action = { type = "quicklink", pattern = "gq {query}", url = "ftp://example.com/?q={query}" }

[[commands]]
name = "Bad pattern"
action = { type = "quicklink", pattern = "gp {query} extra", url = "https://example.com/?q={query}" }

[[snippets]]
name = "Today's date"
keyword = ";date"
text = "{date}"

[[snippets]]
name = "Email sign-off"
keyword = "  ;sig  "
text = "Best,\nAlex{cursor}"

[[snippets]]
name = "No text"
text = "   "
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
        let link = parsed.commands[0]
            .quicklink
            .as_ref()
            .expect("quicklink field populated");
        assert_eq!(link.pattern, "gh {query}");
        assert_eq!(link.url_template, "https://github.com/search?q={query}");
        assert_eq!(parsed.snippets.len(), 2, "issues: {:?}", parsed.issues);
        assert_eq!(parsed.snippets[0].id, "snippet:today-s-date");
        assert_eq!(parsed.snippets[0].keyword.as_deref(), Some(";date"));
        assert_eq!(parsed.snippets[1].keyword.as_deref(), Some(";sig"));
        assert!(parsed.snippets[1].text.contains("{cursor}"));
        assert_eq!(parsed.issues.len(), 3, "{:#?}", parsed.issues);
        let joined = parsed.issues.join("\n");
        assert!(joined.contains("quicklink url") || joined.contains("http:// or https://"));
        assert!(joined.contains("quicklink pattern"));
        assert!(joined.contains("snippet #3") && joined.contains("text cannot be empty"));
    }

    #[test]
    fn snippet_patterns_and_placeholders_validate_and_roundtrip() {
        let raw = r#"
[[snippets]]
name = "Intro"
pattern = ";intro {name} {role}"
text = "Hi {name}, the {role}! {uuid} {random:8} {datetime:iso}"

[[snippets]]
name = "Unused arg"
pattern = ";unused {name}"
text = "No placeholder here"

[[snippets]]
name = "Reserved arg"
pattern = ";res {date}"
text = "{date}"

[[snippets]]
name = "Keyword mismatch"
keyword = ";other"
pattern = ";mismatch {name}"
text = "{name}"

[[snippets]]
name = "No args"
pattern = ";plain"
text = "plain"

[[snippets]]
name = "Missing placeholder"
pattern = ";miss {name} {role}"
text = "{name}"
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.snippets.len(), 1, "issues: {:?}", parsed.issues);
        let snippet = &parsed.snippets[0];
        assert_eq!(snippet.keyword.as_deref(), Some(";intro"));
        assert_eq!(snippet.pattern.as_deref(), Some(";intro {name} {role}"));
        let joined = parsed.issues.join("\n");
        assert!(joined.contains("must use {name}"), "{joined}");
        assert!(joined.contains("reserved placeholder `{date}`"), "{joined}");
        assert!(joined.contains("must match the first word"), "{joined}");
        assert!(
            joined.contains("must include at least one placeholder"),
            "{joined}"
        );
        assert!(joined.contains("must use {role}"), "{joined}");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("pattern = \";intro {name} {role}\""));
        assert!(!saved.contains("keyword = "));
        let reloaded = parse_commands(&saved);
        assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
        assert_eq!(reloaded.snippets, parsed.snippets);
    }

    #[test]
    fn workflow_commands_validate_and_roundtrip() {
        let raw = r#"
[[commands]]
name = "Morning setup"
subtitle = "Open docs, snap, and start a timer"
action = { type = "workflow", on_error = "continue", steps = [
    { type = "url", url = "https://example.com" },
    { type = "app", path = "notepad.exe", args = ["--new"] },
    { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "setup.ps1"], cwd = "." },
    { type = "snap", action = "top right" },
    { type = "snap", action = "left third" },
    { type = "timer", duration = "15m", label = "tea" },
    { type = "wait", ms = 250 }
] }

[[commands]]
name = "Empty workflow"
action = { type = "workflow", steps = [] }

[[commands]]
name = "Bad on_error"
action = { type = "workflow", on_error = "explode", steps = [{ type = "url", url = "https://example.com" }] }

[[commands]]
name = "Bad step type"
action = { type = "workflow", steps = [{ type = "shell", program = "pwsh" }] }

[[commands]]
name = "Bad snap"
action = { type = "workflow", steps = [{ type = "snap", action = "diagonal" }] }

[[commands]]
name = "Too long wait"
action = { type = "workflow", steps = [{ type = "wait", ms = 9000 }] }

[[commands]]
name = "Captured script"
action = { type = "workflow", steps = [{ type = "script", program = "pwsh", output = "panel" }] }

[[commands]]
name = "Bad timer"
action = { type = "workflow", steps = [{ type = "timer", duration = "99h" }] }

[[commands]]
name = "Extra step field"
action = { type = "workflow", steps = [{ type = "url", url = "https://example.com", path = "x" }] }

[[commands]]
name = "Extra action field"
action = { type = "workflow", url = "https://example.com", steps = [{ type = "wait", ms = 1 }] }

[[commands]]
name = "Too many steps"
action = { type = "workflow", steps = [
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 }
] }
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
        let crate::model::LaunchTarget::Workflow(workflow) = &parsed.commands[0].target else {
            panic!("expected workflow target");
        };
        assert_eq!(workflow.on_error, crate::model::WorkflowOnError::Continue);
        assert_eq!(workflow.steps.len(), 7);
        assert!(matches!(
            &workflow.steps[3],
            crate::model::WorkflowStep::Snap(crate::model::SystemAction::SnapTopRight)
        ));
        assert!(matches!(
            &workflow.steps[4],
            crate::model::WorkflowStep::Snap(crate::model::SystemAction::SnapLeftThird)
        ));
        assert!(matches!(
            &workflow.steps[5],
            crate::model::WorkflowStep::Timer { duration_secs: 900, label } if label == "tea"
        ));
        let joined = parsed.issues.join("\n");
        assert!(
            joined.contains("must include at least one step"),
            "{joined}"
        );
        assert!(joined.contains("on_error must be"), "{joined}");
        assert!(joined.contains("unknown step type `shell`"), "{joined}");
        assert!(
            joined.contains("unknown snap action `diagonal`"),
            "{joined}"
        );
        assert!(joined.contains("limited to 5000 ms"), "{joined}");
        assert!(joined.contains("run silently"), "{joined}");
        assert!(joined.contains("invalid timer duration `99h`"), "{joined}");
        assert!(
            joined.contains("`url` steps do not accept `path`"),
            "{joined}"
        );
        assert!(
            joined.contains("`workflow` actions do not accept `url`"),
            "{joined}"
        );
        assert!(joined.contains("limited to 32 steps"), "{joined}");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        let reloaded = parse_commands(&saved);
        assert!(reloaded.issues.is_empty(), "{:?}\n{saved}", reloaded.issues);
        assert_eq!(reloaded.commands, parsed.commands);
    }

    #[test]
    fn multi_placeholder_quicklinks_validate_and_roundtrip() {
        let raw = r#"
[[commands]]
name = "Repo Search"
action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }

[[commands]]
name = "Unknown placeholder"
action = { type = "quicklink", pattern = "x {query}", url = "https://example.com/?q={query}&p={page}" }

[[commands]]
name = "Duplicate placeholder"
action = { type = "quicklink", pattern = "dup {a} {a}", url = "https://example.com/{a}" }

[[commands]]
name = "Unused pattern arg"
action = { type = "quicklink", pattern = "unused {a}", url = "https://example.com" }
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
        let link = parsed.commands[0]
            .quicklink
            .as_ref()
            .expect("quicklink field populated");
        assert_eq!(link.pattern, "ghrepo {owner} {repo} {query}");
        assert_eq!(
            link.url_template,
            "https://github.com/{owner}/{repo}/search?q={query}"
        );
        let joined = parsed.issues.join("\n");
        assert!(joined.contains("must appear in the pattern"));
        assert!(joined.contains("duplicate placeholder"));
        assert!(joined.contains("must contain {a}"));

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let reloaded = parse_commands(&fs::read_to_string(&path).unwrap());
        assert_eq!(reloaded.commands.len(), 1, "issues: {:?}", reloaded.issues);
        let reloaded_link = reloaded.commands[0].quicklink.as_ref().unwrap();
        assert_eq!(reloaded_link.pattern, "ghrepo {owner} {repo} {query}");
        assert_eq!(
            reloaded_link.url_template,
            "https://github.com/{owner}/{repo}/search?q={query}"
        );
    }

    #[test]
    fn script_commands_parse_pattern_and_output_modes() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().join("work");
        fs::create_dir_all(&cwd).unwrap();
        let raw = format!(
            r#"
[[commands]]
name = "Silent script"
action = {{ type = "script", program = "pwsh", args = ["-File", "build.ps1"] }}

[[commands]]
name = "Deploy service"
action = {{ type = "script", program = "pwsh", args = ["-File", "deploy.ps1", "{{env}}", "{{query}}"], cwd = "{}", pattern = "deploy {{env}} {{query}}", output = "toast" }}

[[commands]]
name = "Panel script"
action = {{ type = "script", program = "cmd.exe", args = ["/C", "echo {{name}}"], pattern = "hello {{name}}", output = "panel" }}

[[commands]]
name = "Bad output"
action = {{ type = "script", program = "cmd.exe", args = [], output = "loud" }}

[[commands]]
name = "Unused pattern placeholder"
action = {{ type = "script", program = "cmd.exe", args = ["{{a}}"], pattern = "unused {{a}} {{b}}" }}

[[commands]]
name = "Unknown arg placeholder"
action = {{ type = "script", program = "cmd.exe", args = ["{{b}}"], pattern = "unknown {{a}}" }}

[[commands]]
name = "Empty pattern"
action = {{ type = "script", program = "cmd.exe", args = [], pattern = "empty" }}

[[commands]]
name = "Output on url"
action = {{ type = "url", url = "https://example.com", output = "toast" }}
"#,
            cwd.to_string_lossy().replace('\\', "/")
        );
        let parsed = parse_commands(&raw);
        assert_eq!(parsed.commands.len(), 3, "issues: {:?}", parsed.issues);
        assert!(matches!(
            &parsed.commands[0].target,
            LaunchTarget::Script {
                output: crate::model::ScriptOutputMode::Silent,
                pattern: None,
                ..
            }
        ));
        match &parsed.commands[1].target {
            LaunchTarget::Script {
                program,
                args,
                cwd: Some(parsed_cwd),
                output,
                pattern,
            } => {
                assert_eq!(program, "pwsh");
                assert_eq!(args, &["-File", "deploy.ps1", "{env}", "{query}"]);
                assert_eq!(parsed_cwd, &cwd);
                assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
                assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
            }
            other => panic!("unexpected target: {other:?}"),
        }
        assert!(matches!(
            &parsed.commands[2].target,
            LaunchTarget::Script {
                output: crate::model::ScriptOutputMode::Panel,
                pattern: Some(pattern),
                ..
            } if pattern == "hello {name}"
        ));
        let joined = parsed.issues.join("\n");
        assert!(joined.contains("script.output must be"), "{joined}");
        assert!(joined.contains("script args must use {b}"), "{joined}");
        assert!(
            joined.contains("script args placeholder {b} must appear in the pattern"),
            "{joined}"
        );
        assert!(joined.contains("script.pattern must include"), "{joined}");
        assert!(joined.contains("do not accept `output`"), "{joined}");

        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        let reloaded = parse_commands(&saved);
        assert_eq!(reloaded.commands.len(), 3, "issues: {:?}", reloaded.issues);
        match &reloaded.commands[1].target {
            LaunchTarget::Script {
                output,
                pattern,
                args,
                ..
            } => {
                assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
                assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
                assert_eq!(args, &["-File", "deploy.ps1", "{env}", "{query}"]);
            }
            other => panic!("unexpected target: {other:?}"),
        }
        assert!(matches!(
            &reloaded.commands[2].target,
            LaunchTarget::Script {
                output: crate::model::ScriptOutputMode::Panel,
                ..
            }
        ));
    }

    #[test]
    fn settings_roundtrip_preserves_new_optional_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let settings = Settings {
            hotkey: "alt+space".into(),
            clipboard_hotkey: "ctrl+shift+v".into(),
            clipboard_history: true,
            clipboard_denylist: vec!["KeePassXC".into(), "1Password".into()],
            include_start_menu_noise: true,
            file_search: false,
            file_search_index_drives: true,
            file_search_disabled_drives: Vec::new(),
            file_search_specific_folders: false,
            file_search_roots: vec!["C:/dev".into()],
            file_search_include_system: true,
            file_search_excludes: vec!["C:/flutter".into(), "D:/Games".into()],
            ocr_images: false,
            web_fallback: false,
            run_command_fallback: true,
            close_on_focus_loss: false,
            reduced_motion: true,
            auto_update: false,
            auto_update_plugins: true,
            theme: "violet".into(),
            panel_opacity: 88,
            font_scale: 110,
            acrylic_material: false,
            evaluation: crate::eval::EngineConfig {
                enable_sun: false,
                enable_air_quality: false,
                enable_holidays: false,
                enable_dns: false,
                ..Default::default()
            },
            plugin_dev_paths: vec!["C:/dev/plugins/one".into(), "C:/dev/plugins/two".into()],
            plugin_registry_url: crate::model::default_plugin_registry_url(),
        };
        save_settings(&path, &settings).unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(loaded, settings);
        assert_eq!(
            loaded.plugin_dev_paths,
            vec![
                "C:/dev/plugins/one".to_string(),
                "C:/dev/plugins/two".to_string()
            ]
        );
        assert!(!loaded.evaluation.enable_sun);
        assert!(!loaded.evaluation.enable_air_quality);
        assert!(!loaded.evaluation.enable_holidays);
        assert!(!loaded.evaluation.enable_dns);
    }

    #[test]
    fn legacy_config_without_plugin_dev_paths_uses_empty_vec() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "hotkey = \"alt+space\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert!(settings.auto_update_plugins);
        assert!(settings.plugin_dev_paths.is_empty());
        assert_eq!(
            settings.plugin_registry_url,
            crate::model::DEFAULT_PLUGIN_REGISTRY_URL
        );

        std::fs::write(&path, "plugin_registry_url = \"   \"\n").unwrap();
        let settings = load_settings(&path, &mut issues);
        assert_eq!(
            settings.plugin_registry_url,
            crate::model::DEFAULT_PLUGIN_REGISTRY_URL
        );

        let mut bad_issues = Vec::new();
        std::fs::write(
            &path,
            "plugin_registry_url = \"http://example.com/index.json\"\n",
        )
        .unwrap();
        let settings = load_settings(&path, &mut bad_issues);
        assert!(!bad_issues.is_empty());
        assert_eq!(
            settings.plugin_registry_url,
            crate::model::DEFAULT_PLUGIN_REGISTRY_URL
        );
    }

    #[test]
    fn invalid_appearance_values_fall_back_with_issues() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "accent = \"neon\"\npanel_opacity = 10\nfont_scale = 200\nacrylic_material = false\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert_eq!(settings.theme, "warm");
        assert_eq!(settings.panel_opacity, 92);
        assert_eq!(settings.font_scale, 100);
        assert!(!settings.acrylic_material);
        assert_eq!(issues.len(), 3, "{issues:?}");
        assert!(issues.iter().any(|issue| issue.contains("unknown theme")));
        assert!(issues.iter().any(|issue| issue.contains("panel_opacity")));
        assert!(issues.iter().any(|issue| issue.contains("font_scale")));

        // Missing appearance keys inherit defaults for older config files.
        fs::write(&path, "hotkey = \"alt+space\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty());
        assert_eq!(settings.theme, "warm");
        assert_eq!(settings.panel_opacity, 92);
        assert_eq!(settings.font_scale, 100);
        assert!(settings.acrylic_material);

        // Legacy `accent` values map to full themes, and `theme` wins when written back.
        fs::write(&path, "accent = \"blue\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(settings.theme, "ocean");
        save_settings(&path, &settings).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(raw.contains("theme = \"ocean\""), "{raw}");
        assert!(!raw.contains("accent ="), "{raw}");

        fs::write(&path, "theme = \"paper\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(settings.theme, "paper");

        // When both the new and legacy keys exist, `theme` wins without a duplicate-field error.
        fs::write(&path, "accent = \"ocean\"\ntheme = \"paper\"\n").unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(settings.theme, "paper");

        // Frutiger Aero canonical key and aliases load cleanly without issues.
        for raw_theme in ["aero", "frutiger aero", "frutiger", "aqua", "water"] {
            fs::write(&path, format!("theme = \"{raw_theme}\"\n")).unwrap();
            let mut issues = Vec::new();
            let settings = load_settings(&path, &mut issues);
            assert!(issues.is_empty(), "{raw_theme}: {issues:?}");
            assert_eq!(settings.theme, "aero", "{raw_theme}");
        }
    }

    #[test]
    fn hotkey_labels_are_friendly() {
        assert_eq!(hotkey_label("alt+space"), "Alt+Space");
        assert_eq!(hotkey_label("ctrl+alt+space"), "Ctrl+Alt+Space");
        assert_eq!(
            hotkey_label("win+shift+k"),
            if cfg!(target_os = "linux") {
                "Super+Shift+K"
            } else {
                "Win+Shift+K"
            }
        );
        assert_eq!(hotkey_label("f13"), "F13");
        assert_eq!(hotkey_label(""), "");
    }

    #[test]
    fn quicklink_validation_blocks_local_traversal_and_bad_paths() {
        let url = build_quicklink("gh {query}", "https://github.com/search?q={query}").unwrap();
        assert_eq!(url.pattern, "gh {query}");
        let local = build_quicklink("open {name}", r"C:\safe\{name}.txt").unwrap();
        assert_eq!(local.url_template, r"C:\safe\{name}.txt");
        assert!(build_quicklink("go {name}", r"C:\safe\..\evil\{name}").is_err());
        assert!(build_quicklink("go {name}", "1:foo/{name}").is_err());
        assert!(build_quicklink("go {name}", r"\\.\pipe\{name}").is_err());
        assert!(build_quicklink("go {name}", r"\\./PhysicalDrive0\{name}").is_err());
        assert!(build_quicklink("go {name}", r"\\?/GlobalRoot\{name}").is_err());
        assert!(build_quicklink("go {name}", r"\\server\share\*.txt").is_err());
        assert!(build_quicklink("go {name}", r"\\server").is_err());
        assert!(build_quicklink("go {name}", "//server/share/{name}").is_ok());
        assert!(build_quicklink("go {query}", "file:///{query}").is_err());

        assert!(validate_local_quicklink_component("..").is_err());
        assert!(validate_local_quicklink_component(r"..\evil.exe").is_err());
        assert!(validate_local_quicklink_component("C:\\evil").is_err());
        assert!(validate_local_quicklink_component("sub/file.txt").is_err());
        assert!(validate_local_quicklink_component("CON").is_err());
        assert!(validate_local_quicklink_component("ok file.txt").is_ok());

        let parsed = parse_commands(
            r#"
[[commands]]
name = "Bad local"
action = { type = "quicklink", pattern = "go {name}", url = "C:/safe/../{name}" }
"#,
        );
        assert!(parsed.commands.is_empty());
        assert!(parsed.issues[0].contains("cannot contain `..`"));
    }

    #[test]
    fn invalid_rem_base_is_sanitised_and_never_serialised_out_of_range() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(
            &path,
            "hotkey = \"alt+space\"\n[evaluation]\nrem_base_px = 0.0\n",
        )
        .unwrap();
        let mut issues = Vec::new();
        let loaded = load_settings(&path, &mut issues);
        assert_eq!(loaded.evaluation.rem_base_px, 16.0);
        assert!(issues.iter().any(|issue| issue.contains("rem_base_px")));

        let mut settings = Settings::default();
        settings.evaluation.rem_base_px = f64::NAN;
        save_settings(&path, &settings).unwrap();
        let mut issues = Vec::new();
        let reloaded = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(reloaded.evaluation.rem_base_px, 16.0);
    }

    #[test]
    fn command_and_snippet_hotkeys_validate_and_roundtrip() {
        let raw = r#"
[[commands]]
name = "Deploy"
hotkey = "ctrl+alt+d"
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Bad hotkey"
hotkey = "ctrl+alt+"
action = { type = "url", url = "https://example.com" }

[[snippets]]
name = "Sign off"
keyword = ";sig"
hotkey = "ctrl+alt+s"
text = "Best"

[[snippets]]
name = "Bare key"
hotkey = "k"
text = "nope"
"#;
        let parsed = parse_commands(raw);
        assert_eq!(parsed.commands.len(), 1, "{:?}", parsed.issues);
        assert_eq!(parsed.commands[0].hotkey, "ctrl+alt+d");
        assert_eq!(parsed.snippets.len(), 1, "{:?}", parsed.issues);
        assert_eq!(parsed.snippets[0].hotkey, "ctrl+alt+s");
        assert!(
            parsed
                .issues
                .iter()
                .any(|issue| issue.contains("Bad hotkey") && issue.contains("invalid hotkey"))
        );
        assert!(
            parsed
                .issues
                .iter()
                .any(|issue| issue.contains("Bare key") && issue.contains("invalid hotkey"))
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        assert!(saved.contains("hotkey = \"ctrl+alt+d\""));
        assert!(saved.contains("hotkey = \"ctrl+alt+s\""));
        let reloaded = parse_commands(&saved);
        assert_eq!(reloaded.commands[0].hotkey, "ctrl+alt+d");
        assert_eq!(reloaded.snippets[0].hotkey, "ctrl+alt+s");
        assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
    }

    #[test]
    fn regression_shortcut_and_packaged_targets_roundtrip() {
        let raw = r#"
[[commands]]
name = "Shortcut"
action = { type = "shortcut", path = "C:/not/required/to/exist.lnk" }

[[commands]]
name = "Packaged"
action = { type = "packaged_app", app_id = "Vendor.App_123!App", name = "Packaged App", icon_key = "icon-key" }
"#;
        let parsed = parse_commands(raw);
        assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.toml");
        save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
        let saved = fs::read_to_string(&path).unwrap();
        let reloaded = parse_commands(&saved);
        assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
        assert_eq!(reloaded.commands[0].target, parsed.commands[0].target);
        assert_eq!(reloaded.commands[1].target, parsed.commands[1].target);
        assert_eq!(
            reloaded.commands[0].target,
            LaunchTarget::Shortcut(PathBuf::from("C:/not/required/to/exist.lnk"))
        );
        assert_eq!(
            reloaded.commands[1].target,
            LaunchTarget::PackagedApp {
                app_id: "Vendor.App_123!App".into(),
                name: "Packaged App".into(),
                icon_key: Some("icon-key".into()),
            }
        );
    }
}
