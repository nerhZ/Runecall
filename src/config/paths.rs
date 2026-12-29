use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use directories::BaseDirs;

use super::templates::{DEFAULT_COMMANDS_TEMPLATE, DEFAULT_CONFIG_TEMPLATE};
use super::{APP_DIR_NAME, LEGACY_APP_DIR_NAMES, app_dir_name};
use crate::app::StatePaths;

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
    pub weather_cache: PathBuf,
    pub clipboard_images: PathBuf,
    pub file_index: PathBuf,
    pub timers: PathBuf,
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
            weather_cache: data_dir.join("weather_cache.json"),
            clipboard_images: data_dir.join("clipboard-images"),
            file_index: data_dir.join("file-index.json"),
            timers: data_dir.join("timers.json"),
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
            weather_cache: Some(self.weather_cache.clone()),
            clipboard_images: Some(self.clipboard_images.clone()),
            file_index: Some(self.file_index.clone()),
            timers: Some(self.timers.clone()),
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
pub(super) fn migrate_legacy_dir(dir: &Path, issues: &mut Vec<String>) -> bool {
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

pub(super) fn write_new_file(path: &Path, content: &str) -> io::Result<()> {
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
