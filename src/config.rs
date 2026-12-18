//! Configuration files and `commands.toml` loading.
//!
//! Catalog loading is filled in with the launcher stage; settings persistence already lives here
//! because the clipboard toggle writes it.

use std::fs;
use std::path::Path;

use crate::app::AppState;
use crate::model::{CommandEntry, Settings};

#[derive(Clone, Debug, Default)]
pub struct LoadedCommands {
    pub commands: Vec<CommandEntry>,
    pub issues: Vec<String>,
    pub mtime: Option<std::time::SystemTime>,
}

/// Persist `config.toml` atomically. Comments are not preserved; values and hotkey survive.
pub fn save_settings(path: &Path, settings: &Settings) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    let body = format!(
        "# Rune Command settings.\n# hotkey is read at startup; restart after changing it.\nhotkey = {:?}\nclipboard_history = {}\n",
        settings.hotkey, settings.clipboard_history
    );
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("config.toml");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, body).map_err(|err| format!("Could not write {}: {err}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not replace {}: {err}", path.display()));
    }
    Ok(())
}

/// Placeholder replaced by the full loader in the catalogs stage.
pub fn reload_commands_if_changed(state: &mut AppState) {
    let loaded = load_commands_from_paths(&state.paths);
    state.catalog.commands = loaded.commands;
    state.catalog.issues = loaded.issues;
    if let Some(issue) = &state.config_issue {
        state.catalog.issues.push(issue.clone());
    }
    state.commands_mtime = loaded.mtime;
}

/// Placeholder replaced by the TOML loader in the catalogs stage.
pub fn load_commands_from_paths(_paths: &crate::app::StatePaths) -> LoadedCommands {
    LoadedCommands::default()
}
