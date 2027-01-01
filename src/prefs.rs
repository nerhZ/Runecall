//! Local UI preferences: pinned and hidden item IDs.
//!
//! Kept in `%LOCALAPPDATA%\runecall\state.json` so config edits and pin changes never
//! overwrite each other.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;

use crate::model::LocalPrefs;

pub fn load_file(path: &Path) -> Result<LocalPrefs, String> {
    let raw = match crate::secure_store::read_json_to_string(path)? {
        Some(raw) => raw,
        None => return Ok(LocalPrefs::default()),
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
    let hidden_set: HashSet<&str> = prefs.hidden.iter().map(String::as_str).collect();
    prefs.pinned.retain(|id| !hidden_set.contains(id.as_str()));
    prefs.aliases.retain(|_, v| !v.trim().is_empty());
    prefs.app_hotkeys.retain(|id, chord| {
        let chord = chord.trim();
        !id.trim().is_empty() && !chord.is_empty()
    });
    for chord in prefs.app_hotkeys.values_mut() {
        *chord = chord.trim().to_owned();
    }
    prefs.patch_notes_seen_version =
        crate::patch_notes::normalize_version(&prefs.patch_notes_seen_version);
    prefs.emoji_skin_tone = prefs.emoji_skin_tone.min(5);
    prefs.emoji_category = prefs.emoji_category.min(8);
    normalize_view_keywords(&mut prefs.view_keywords);
    normalize_disabled_plugins(&mut prefs.disabled_plugins);
    normalize_plugin_bool_overrides(&mut prefs.plugin_keep_loaded);
    normalize_plugin_bool_overrides(&mut prefs.plugin_launch_on_startup);
    normalize_plugin_hotkeys(&mut prefs.plugin_hotkeys);
    normalize_tool_hotkeys(&mut prefs.tool_hotkeys);
    normalize_paste_stack(&mut prefs.paste_stack);
    Ok(prefs)
}

fn normalize_disabled_plugins(disabled: &mut Vec<String>) {
    for id in disabled.iter_mut() {
        *id = id.trim().to_owned();
    }
    disabled.retain(|id| !id.is_empty());
    disabled.sort();
    disabled.dedup();
}

fn normalize_plugin_bool_overrides(overrides: &mut BTreeMap<String, bool>) {
    let input = std::mem::take(overrides);
    let mut clean = BTreeMap::new();
    for (id, value) in input {
        let id = id.trim();
        if id.is_empty() {
            continue;
        }
        clean.insert(id.to_owned(), value);
    }
    *overrides = clean;
}

fn normalize_plugin_hotkeys(hotkeys: &mut BTreeMap<String, String>) {
    let input = std::mem::take(hotkeys);
    let mut clean = BTreeMap::new();
    for (key, value) in input {
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        clean.insert(key.to_owned(), value.trim().to_owned());
    }
    *hotkeys = clean;
}

fn normalize_tool_hotkeys(hotkeys: &mut BTreeMap<String, String>) {
    let input = std::mem::take(hotkeys);
    let mut clean = BTreeMap::new();
    for scope in crate::model::TOOL_HOTKEY_SCOPES {
        let Some(raw) = input.get(scope.key()) else {
            continue;
        };
        let chord = raw.trim();
        if !chord.is_empty() {
            clean.insert(scope.key().to_owned(), chord.to_owned());
        }
    }
    *hotkeys = clean;
}

fn normalize_view_keywords(keywords: &mut std::collections::BTreeMap<String, String>) {
    let input = std::mem::take(keywords);
    let mut clean = std::collections::BTreeMap::new();
    for scope in crate::model::VIEW_SCOPES {
        let Some(raw) = input.get(scope.key()) else {
            continue;
        };
        let Ok(keyword) = crate::model::clean_view_keyword(raw) else {
            continue;
        };
        if keyword == scope.view_keyword()
            || crate::model::view_keyword_conflict(scope, &keyword, &clean).is_some()
        {
            continue;
        }
        clean.insert(scope.key().to_owned(), keyword);
    }
    *keywords = clean;
}

fn normalize_paste_stack(stack: &mut Vec<String>) {
    let mut clean: Vec<String> = Vec::new();
    for item in stack.drain(..) {
        let text: String = item
            .chars()
            .take(crate::paste_stack::MAX_PASTE_STACK_CHARS)
            .collect();
        if text.trim().is_empty() || clean.iter().any(|existing| existing == &text) {
            continue;
        }
        if clean.len() >= crate::paste_stack::MAX_PASTE_STACK_ITEMS {
            break;
        }
        clean.push(text);
    }
    *stack = clean;
}

pub fn save_file(path: &Path, prefs: &LocalPrefs) -> Result<(), String> {
    let mut clean = prefs.clone();
    clean.version = 1;
    clean.emoji_skin_tone = clean.emoji_skin_tone.min(5);
    clean.emoji_category = clean.emoji_category.min(8);
    normalize_view_keywords(&mut clean.view_keywords);
    normalize_disabled_plugins(&mut clean.disabled_plugins);
    normalize_plugin_bool_overrides(&mut clean.plugin_keep_loaded);
    normalize_plugin_bool_overrides(&mut clean.plugin_launch_on_startup);
    normalize_plugin_hotkeys(&mut clean.plugin_hotkeys);
    normalize_tool_hotkeys(&mut clean.tool_hotkeys);
    let hidden_set: HashSet<&str> = clean.hidden.iter().map(String::as_str).collect();
    clean.pinned.retain(|id| !hidden_set.contains(id.as_str()));
    clean.app_hotkeys.retain(|id, chord| {
        let chord = chord.trim();
        !id.trim().is_empty() && !chord.is_empty()
    });
    for chord in clean.app_hotkeys.values_mut() {
        *chord = chord.trim().to_owned();
    }
    normalize_paste_stack(&mut clean.paste_stack);
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|err| format!("Could not encode local state: {err}"))?;
    crate::secure_store::write_encrypted(path, json.as_bytes())
}

/// Ensure every user (new, legacy, or upgrading from an older onboarding version) sees the
/// current onboarding tour once until dismissed. Once dismissed, both `onboarding_complete`
/// and `onboarding_version` are stored so subsequent launches skip it.
pub fn initialize_onboarding_seen(
    local: &mut LocalPrefs,
    _fresh_install: bool,
    path: Option<&Path>,
    writable: bool,
) -> Result<(), String> {
    if local.onboarding_version >= crate::onboarding::CURRENT_ONBOARDING_VERSION
        && local.onboarding_complete.is_some()
    {
        return Ok(());
    }
    local.onboarding_complete = Some(false);
    if writable && let Some(path) = path {
        save_file(path, local)?;
    }
    Ok(())
}

/// On a fresh install, silently mark the current patch notes as seen so the update popup only
/// appears for users upgrading from an older version.
pub fn initialize_patch_notes_seen(
    local: &mut LocalPrefs,
    fresh_install: bool,
    path: Option<&Path>,
    writable: bool,
) -> Result<(), String> {
    if fresh_install && local.patch_notes_seen_version.trim().is_empty() {
        local.patch_notes_seen_version = crate::model::APP_VERSION.to_owned();
        if writable && let Some(path) = path {
            save_file(path, local)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn prefs_roundtrip_and_missing_file_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        assert_eq!(load_file(&path).unwrap(), LocalPrefs::default());
        let mut prefs = LocalPrefs::default();
        prefs.toggle_pin("app:terminal");
        prefs.toggle_hidden("clip-1");
        save_file(&path, &prefs).unwrap();
        let raw = fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&raw));
        assert!(
            crate::secure_store::read_to_string(&path)
                .unwrap()
                .is_some()
        );
        let loaded = load_file(&path).unwrap();
        assert!(loaded.is_pinned("app:terminal"));
        assert!(loaded.is_hidden("clip-1"));
    }

    #[test]
    fn app_hotkeys_roundtrip_and_normalize_without_breaking_legacy_state() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut prefs = LocalPrefs::default();
        prefs
            .app_hotkeys
            .insert("app:visual-studio-code".into(), " ctrl+shift+v ".into());
        prefs.app_hotkeys.insert("app:empty".into(), "   ".into());
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(
            loaded.app_hotkeys.get("app:visual-studio-code"),
            Some(&"ctrl+shift+v".to_owned())
        );
        assert!(!loaded.app_hotkeys.contains_key("app:empty"));

        crate::secure_store::write_encrypted(
            &path,
            br#"{"version":1,"pinned":[],"hidden":[],"aliases":{}}"#,
        )
        .unwrap();
        assert!(load_file(&path).unwrap().app_hotkeys.is_empty());
    }

    #[test]
    fn plugin_disable_and_hotkey_maps_normalize_on_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut prefs = LocalPrefs {
            disabled_plugins: vec![" b ".into(), "a".into(), "a".into(), " ".into()],
            plugin_keep_loaded: BTreeMap::from([(" spotify ".into(), true), ("".into(), false)]),
            plugin_launch_on_startup: BTreeMap::from([
                (" spotify ".into(), true),
                ("".into(), false),
            ]),
            ..LocalPrefs::default()
        };
        prefs
            .plugin_hotkeys
            .insert("spotify:search".into(), " Alt+S ".into());
        prefs
            .plugin_hotkeys
            .insert("spotify:clear".into(), "   ".into());
        prefs.tool_hotkeys.insert("files".into(), " Ctrl+F ".into());
        prefs.tool_hotkeys.insert("windows".into(), "  ".into());
        prefs.tool_hotkeys.insert("unknown".into(), "Alt+X".into());
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.disabled_plugins, vec!["a", "b"]);
        assert_eq!(
            loaded.plugin_keep_loaded,
            BTreeMap::from([("spotify".to_owned(), true)])
        );
        assert_eq!(
            loaded.plugin_launch_on_startup,
            BTreeMap::from([("spotify".to_owned(), true)])
        );
        assert_eq!(
            loaded
                .plugin_hotkeys
                .get("spotify:search")
                .map(String::as_str),
            Some("Alt+S")
        );
        assert_eq!(
            loaded
                .plugin_hotkeys
                .get("spotify:clear")
                .map(String::as_str),
            Some(""),
            "explicit clears survive restart"
        );
        assert_eq!(
            loaded.tool_hotkeys.get("files").map(String::as_str),
            Some("Ctrl+F")
        );
        assert_eq!(loaded.tool_hotkeys.len(), 1);
    }

    #[test]
    fn hidden_wins_over_pin_and_corrupt_json_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let prefs = LocalPrefs {
            version: 1,
            pinned: vec!["a".into(), "b".into(), "b".into()],
            hidden: vec!["b".into()],
            aliases: Default::default(),
            app_hotkeys: Default::default(),
            patch_notes_seen_version: "0.4.0".into(),
            paste_stack: Vec::new(),
            onboarding_complete: None,
            onboarding_version: 0,
            settings_window_placement: None,
            emoji_skin_tone: 0,
            emoji_category: 0,
            view_keywords: Default::default(),
            plugin_keywords: Default::default(),
            disabled_plugins: Vec::new(),
            plugin_keep_loaded: BTreeMap::new(),
            plugin_launch_on_startup: BTreeMap::new(),
            plugin_hotkeys: Default::default(),
            tool_hotkeys: Default::default(),
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert!(loaded.is_pinned("a"));
        assert!(!loaded.is_pinned("b"));
        assert_eq!(loaded.pinned.len(), 1);
        fs::write(&path, "not json").unwrap();
        assert!(load_file(&path).unwrap_err().contains("Could not parse"));
    }

    #[test]
    fn emoji_preferences_clamp_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let prefs = LocalPrefs {
            emoji_skin_tone: 9,
            emoji_category: 99,
            ..LocalPrefs::default()
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.emoji_skin_tone, 5);
        assert_eq!(loaded.emoji_category, 8);

        let valid = LocalPrefs {
            emoji_skin_tone: 3,
            emoji_category: 4,
            ..LocalPrefs::default()
        };
        save_file(&path, &valid).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.emoji_skin_tone, 3);
        assert_eq!(loaded.emoji_category, 4);

        crate::secure_store::write_encrypted(
            &path,
            br#"{"version":1,"pinned":[],"hidden":[],"aliases":{}}"#,
        )
        .unwrap();
        let legacy = load_file(&path).unwrap();
        assert_eq!(legacy.emoji_skin_tone, 0);
        assert_eq!(legacy.emoji_category, 0);
    }

    #[test]
    fn view_keywords_normalize_on_load_and_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let mut keywords = std::collections::BTreeMap::new();
        keywords.insert("system".into(), " S ".into());
        keywords.insert("commands".into(), "s".into());
        keywords.insert("emoji".into(), "snip".into());
        keywords.insert("unknown".into(), "x".into());
        let prefs = LocalPrefs {
            view_keywords: keywords,
            ..LocalPrefs::default()
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(
            loaded.view_keywords.get("system").map(String::as_str),
            Some("s")
        );
        assert!(
            !loaded.view_keywords.contains_key("commands"),
            "conflicting duplicate keywords are dropped"
        );
        assert!(
            !loaded.view_keywords.contains_key("emoji"),
            "reserved keywords are dropped"
        );
        assert!(
            !loaded.view_keywords.contains_key("unknown"),
            "unknown scopes are dropped"
        );
    }

    #[test]
    fn legacy_notes_scope_keys_in_state_json_load_without_error() {
        // Backwards compatibility: state.json files written while the built-in Notes
        // feature existed may carry "notes" entries in the scope-keyed maps. They must
        // still parse; normalization silently drops the dead keys.
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        fs::write(
            &path,
            r#"{
                "version": 1,
                "view_keywords": { "notes": "n", "system": "s" },
                "tool_hotkeys": { "notes": "Ctrl+Shift+N", "files": "Ctrl+F" }
            }"#,
        )
        .unwrap();
        let loaded = load_file(&path).unwrap();
        assert!(!loaded.view_keywords.contains_key("notes"));
        assert!(!loaded.tool_hotkeys.contains_key("notes"));
        assert_eq!(
            loaded.view_keywords.get("system").map(String::as_str),
            Some("s")
        );
        assert_eq!(
            loaded.tool_hotkeys.get("files").map(String::as_str),
            Some("Ctrl+F")
        );
    }

    #[test]
    fn paste_stack_roundtrips_and_normalizes_on_save_and_load() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let prefs = LocalPrefs {
            paste_stack: vec!["one".into(), "two".into(), "one".into(), "  ".into()],
            ..LocalPrefs::default()
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.paste_stack, vec!["one", "two"]);

        let mut many: Vec<String> = (0..30).map(|i| format!("item {i}")).collect();
        many.push("x".repeat(crate::paste_stack::MAX_PASTE_STACK_CHARS + 50));
        crate::secure_store::write_encrypted(
            &path,
            serde_json::to_string(&LocalPrefs {
                paste_stack: many,
                ..LocalPrefs::default()
            })
            .unwrap()
            .as_bytes(),
        )
        .unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(
            loaded.paste_stack.len(),
            crate::paste_stack::MAX_PASTE_STACK_ITEMS
        );
        assert!(
            loaded
                .paste_stack
                .iter()
                .all(|item| item.chars().count() <= crate::paste_stack::MAX_PASTE_STACK_CHARS)
        );
    }

    #[test]
    fn onboarding_seen_requires_current_version_for_all_users() {
        let dir = tempfile::tempdir().unwrap();
        let existing_path = dir.path().join("existing.json");
        let mut existing = LocalPrefs::default();
        assert_eq!(existing.onboarding_complete, None);
        initialize_onboarding_seen(&mut existing, false, Some(&existing_path), true).unwrap();
        assert_eq!(existing.onboarding_complete, Some(false));
        assert_eq!(
            load_file(&existing_path).unwrap().onboarding_complete,
            Some(false)
        );

        let fresh_path = dir.path().join("fresh.json");
        let mut fresh = LocalPrefs::default();
        initialize_onboarding_seen(&mut fresh, true, Some(&fresh_path), true).unwrap();
        assert_eq!(fresh.onboarding_complete, Some(false));
        assert_eq!(
            load_file(&fresh_path).unwrap().onboarding_complete,
            Some(false)
        );

        // Restarting before dismissal keeps onboarding pending.
        let mut restarted = load_file(&fresh_path).unwrap();
        initialize_onboarding_seen(&mut restarted, false, Some(&fresh_path), true).unwrap();
        assert_eq!(restarted.onboarding_complete, Some(false));
        assert_eq!(
            load_file(&fresh_path).unwrap().onboarding_complete,
            Some(false)
        );

        // Users who completed an older onboarding version must see the new tour once.
        let old_ver_path = dir.path().join("old-ver.json");
        let mut old_ver = LocalPrefs {
            onboarding_complete: Some(true),
            onboarding_version: 0,
            ..LocalPrefs::default()
        };
        initialize_onboarding_seen(&mut old_ver, false, Some(&old_ver_path), true).unwrap();
        assert_eq!(old_ver.onboarding_complete, Some(false));
        assert_eq!(
            load_file(&old_ver_path).unwrap().onboarding_complete,
            Some(false)
        );

        // Once dismissed at the current version, subsequent launches keep it complete.
        let done_path = dir.path().join("done.json");
        let mut done = LocalPrefs {
            onboarding_complete: Some(true),
            onboarding_version: crate::onboarding::CURRENT_ONBOARDING_VERSION,
            ..LocalPrefs::default()
        };
        initialize_onboarding_seen(&mut done, false, Some(&done_path), true).unwrap();
        assert_eq!(done.onboarding_complete, Some(true));

        // Legacy state without the field reads as None / version 0 and shows onboarding once.
        let legacy_path = dir.path().join("legacy.json");
        crate::secure_store::write_encrypted(
            &legacy_path,
            br#"{"version":1,"pinned":[],"hidden":[],"aliases":{}}"#,
        )
        .unwrap();
        let mut legacy = load_file(&legacy_path).unwrap();
        assert_eq!(legacy.onboarding_complete, None);
        assert_eq!(legacy.onboarding_version, 0);
        initialize_onboarding_seen(&mut legacy, false, Some(&legacy_path), true).unwrap();
        assert_eq!(
            load_file(&legacy_path).unwrap().onboarding_complete,
            Some(false)
        );
    }

    #[test]
    fn patch_notes_seen_version_roundtrips_and_legacy_state_defaults_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        let prefs = LocalPrefs {
            patch_notes_seen_version: "v0.5.0".into(),
            ..LocalPrefs::default()
        };
        save_file(&path, &prefs).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.patch_notes_seen_version, "0.5.0");

        // Older state.json without the new field remains readable.
        crate::secure_store::write_encrypted(
            &path,
            br#"{"version":1,"pinned":[],"hidden":[],"aliases":{}}"#,
        )
        .unwrap();
        let legacy = load_file(&path).unwrap();
        assert!(legacy.patch_notes_seen_version.is_empty());

        let mut fresh = LocalPrefs::default();
        initialize_patch_notes_seen(&mut fresh, true, Some(&path), true).unwrap();
        assert_eq!(fresh.patch_notes_seen_version, crate::model::APP_VERSION);
        assert_eq!(
            load_file(&path).unwrap().patch_notes_seen_version,
            crate::model::APP_VERSION
        );

        let mut existing = LocalPrefs::default();
        initialize_patch_notes_seen(&mut existing, false, Some(&path), true).unwrap();
        assert!(existing.patch_notes_seen_version.is_empty());
    }
}
