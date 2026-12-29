//! Configuration files, `commands.toml` loading, and user-facing default templates.
//!
//! - Settings and launcher definitions live under `%APPDATA%\runecall\` (or `runecall-dev` for
//!   debug builds).
//! - The files are user-owned: missing files are created from templates, invalid files are never
//!   overwritten, and problems are surfaced as non-fatal banner issues.

/// Config/data directory basename for release builds.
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

mod atomic;
mod commands;
mod paths;
mod settings;
mod templates;

pub use atomic::{commit_atomic_bytes, prepare_atomic_bytes, write_atomic_bytes};
pub use commands::{
    build_quicklink, build_snippet_entry, hotkey_label, load_commands_from_paths, parse_commands,
    reload_commands_if_changed, save_commands_file, valid_hotkey_chord,
    validate_local_quicklink_component,
};
pub use paths::{AppPaths, ensure_default_files, has_existing_install};
pub use settings::{load_settings, save_settings};

#[cfg(test)]
mod tests;
