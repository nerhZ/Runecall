//! Local UI preferences: pinned and hidden item IDs.
//!
//! Kept in `%LOCALAPPDATA%\rune-command\state.json` so config edits and pin changes never
//! overwrite each other.

use std::fs;
use std::io;
use std::path::Path;

use crate::model::LocalPrefs;

pub fn load_file(path: &Path) -> Result<LocalPrefs, String> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(LocalPrefs::default()),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    let mut prefs: LocalPrefs = serde_json::from_str(&raw)
        .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
    if prefs.version > 1 {
        return Err(format!(
            "{} was written by a newer version (file v{})",
            path.display(),
            prefs.version
        ));
    }
    prefs.version = 1;
    prefs.pinned.sort();
    prefs.pinned.dedup();
    prefs.hidden.sort();
    prefs.hidden.dedup();
    // A hidden item cannot also be pinned.
    prefs.pinned.retain(|id| !prefs.hidden.contains(id));
    Ok(prefs)
}

pub fn save_file(path: &Path, prefs: &LocalPrefs) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    let mut clean = prefs.clone();
    clean.version = 1;
    clean.pinned.retain(|id| !clean.hidden.contains(id));
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|err| format!("Could not encode local state: {err}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("state.json");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, json).map_err(|err| format!("Could not write {}: {err}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not replace {}: {err}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_roundtrip_and_missing_file_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        assert_eq!(load_file(&path).unwrap(), LocalPrefs::default());
        let mut prefs = LocalPrefs::default();
        prefs.toggle_pin("app:terminal");
        prefs.toggle_hidden("clip-1");
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert!(loaded.is_pinned("app:terminal"));
        assert!(loaded.is_hidden("clip-1"));
    }

    #[test]
    fn hidden_wins_over_pin_and_corrupt_json_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let prefs = LocalPrefs {
            version: 1,
            pinned: vec!["a".into(), "b".into(), "b".into()],
            hidden: vec!["b".into()],
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert!(loaded.is_pinned("a"));
        assert!(!loaded.is_pinned("b"));
        assert_eq!(loaded.pinned.len(), 1);
        fs::write(&path, "not json").unwrap();
        assert!(load_file(&path).unwrap_err().contains("Could not parse"));
    }
}
