//! Versioned JSON backup bundle for settings, `commands.toml`, and aliases.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::model::Settings;

pub const BACKUP_VERSION: u32 = 1;
pub const MAX_BACKUP_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupBundle {
    pub version: u32,
    pub settings: Settings,
    pub commands_toml: String,
    pub aliases: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ValidatedBackup {
    pub settings: Settings,
    pub commands_toml: String,
    pub aliases: BTreeMap<String, String>,
    pub command_count: usize,
    pub snippet_count: usize,
}

/// Build a normalized backup bundle from current settings, raw `commands.toml`, and aliases.
pub fn build_bundle(
    settings: &Settings,
    commands_toml: &str,
    aliases: &BTreeMap<String, String>,
) -> BackupBundle {
    BackupBundle {
        version: BACKUP_VERSION,
        settings: settings.clone(),
        commands_toml: commands_toml.to_owned(),
        aliases: normalize_aliases(aliases),
    }
}

pub fn serialize_bundle(bundle: &BackupBundle) -> Result<String, String> {
    serde_json::to_string_pretty(bundle).map_err(|err| format!("Could not encode backup: {err}"))
}

fn parse_backup_bundle(raw: &str) -> Result<BackupBundle, serde_json::Error> {
    let mut value: serde_json::Value = serde_json::from_str(raw)?;
    if let Some(settings) = value.get_mut("settings").and_then(|v| v.as_object_mut())
        && settings.contains_key("theme")
    {
        // Prefer the new key when both `theme` and the legacy `accent` alias are present.
        settings.remove("accent");
    }
    serde_json::from_value(value)
}

/// Parse and fully validate a backup JSON string before anything is applied.
pub fn validate_bundle_json(raw: &str) -> Result<ValidatedBackup, String> {
    if raw.len() > MAX_BACKUP_BYTES {
        return Err(format!(
            "Backup file is too large (limit {} MB)",
            MAX_BACKUP_BYTES / (1024 * 1024)
        ));
    }
    let bundle: BackupBundle =
        parse_backup_bundle(raw).map_err(|err| format!("Invalid backup file: {err}"))?;
    if bundle.version == 0 || bundle.version > BACKUP_VERSION {
        return Err(format!(
            "Unsupported backup version {} (this build supports up to v{BACKUP_VERSION})",
            bundle.version
        ));
    }
    let mut settings = bundle.settings;
    settings.hotkey = settings.hotkey.trim().to_owned();
    settings.clipboard_hotkey = settings.clipboard_hotkey.trim().to_owned();
    settings.theme = crate::theme::canonical_theme_key(&settings.theme)
        .ok_or_else(|| {
            format!(
                "Backup settings theme is invalid: `{}`",
                settings.theme.trim()
            )
        })?
        .to_owned();
    validate_settings(&settings)?;
    let parsed = crate::config::parse_commands(&bundle.commands_toml);
    if parsed.parse_failed {
        let detail = parsed
            .issues
            .first()
            .cloned()
            .unwrap_or_else(|| "syntax error".to_owned());
        return Err(format!("Backup commands.toml has syntax errors: {detail}"));
    }
    if let Some(issue) = parsed.issues.first() {
        return Err(format!("Backup commands.toml has errors: {issue}"));
    }
    Ok(ValidatedBackup {
        settings,
        commands_toml: bundle.commands_toml,
        aliases: normalize_aliases(&bundle.aliases),
        command_count: parsed.commands.len(),
        snippet_count: parsed.snippets.len(),
    })
}

fn validate_settings(settings: &Settings) -> Result<(), String> {
    let hotkey = settings.hotkey.trim();
    if hotkey.is_empty() {
        return Err("Backup settings hotkey is empty".to_owned());
    }
    let shortcut = hotkey
        .parse::<rune::Shortcut>()
        .map_err(|err| format!("Backup settings hotkey is invalid: {err}"))?;
    shortcut
        .require_modifier()
        .map_err(|err| format!("Backup settings hotkey is invalid: {err}"))?;
    let clipboard_hotkey = settings.clipboard_hotkey.trim();
    if !clipboard_hotkey.is_empty() {
        let shortcut = clipboard_hotkey
            .parse::<rune::Shortcut>()
            .map_err(|err| format!("Backup clipboard_hotkey is invalid: {err}"))?;
        shortcut
            .require_modifier()
            .map_err(|err| format!("Backup clipboard_hotkey is invalid: {err}"))?;
    }
    let registry = settings.plugin_registry_url.trim();
    if !registry.is_empty() {
        crate::plugins::marketplace::validate_marketplace_url(registry)
            .map_err(|err| format!("Backup settings plugin_registry_url is invalid: {err}"))?;
    }
    let rem = settings.evaluation.rem_base_px;
    if !rem.is_finite() || !(4.0..=128.0).contains(&rem) {
        return Err("Backup evaluation.rem_base_px must be between 4 and 128".to_owned());
    }
    if !(crate::theme::PANEL_OPACITY_MIN..=crate::theme::PANEL_OPACITY_MAX)
        .contains(&settings.panel_opacity)
    {
        return Err("Backup settings panel_opacity must be between 60 and 100".to_owned());
    }
    if !(crate::theme::FONT_SCALE_MIN..=crate::theme::FONT_SCALE_MAX).contains(&settings.font_scale)
    {
        return Err("Backup settings font_scale must be between 80 and 140".to_owned());
    }
    Ok(())
}

fn normalize_aliases(aliases: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut prefs = crate::model::LocalPrefs::default();
    for (id, alias) in aliases {
        if id.trim().is_empty() {
            continue;
        }
        prefs.set_alias(id.trim(), alias);
    }
    prefs.aliases
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_roundtrips_and_normalizes_aliases() {
        let settings = Settings {
            theme: "ocean".into(),
            panel_opacity: 80,
            font_scale: 110,
            acrylic_material: false,
            ..Settings::default()
        };
        let mut aliases = BTreeMap::new();
        aliases.insert("app:code".into(), " V ".into());
        aliases.insert("app:terminal".into(), "v".into());
        aliases.insert("app:empty".into(), "  ".into());
        let bundle = build_bundle(
            &settings,
            "[[commands]]\nname = \"Docs\"\naction = { type = \"url\", url = \"https://example.com\" }\n",
            &aliases,
        );
        assert_eq!(bundle.version, BACKUP_VERSION);
        assert_eq!(
            bundle.aliases.len(),
            1,
            "duplicate/blank aliases are dropped"
        );
        let json = serialize_bundle(&bundle).unwrap();
        let validated = validate_bundle_json(&json).unwrap();
        assert_eq!(validated.settings, settings);
        assert_eq!(validated.command_count, 1);
        assert_eq!(validated.snippet_count, 0);
        assert_eq!(
            validated.aliases.get("app:terminal").map(String::as_str),
            Some("v")
        );

        // Padded hotkeys, theme aliases, and whitespace-only clipboard hotkeys are normalized.
        let mut padded = bundle.clone();
        padded.settings.hotkey = " alt+space ".into();
        padded.settings.clipboard_hotkey = "   ".into();
        padded.settings.theme = " Blue ".into();
        let validated = validate_bundle_json(&serialize_bundle(&padded).unwrap()).unwrap();
        assert_eq!(validated.settings.hotkey, "alt+space");
        assert_eq!(validated.settings.clipboard_hotkey, "");
        assert_eq!(validated.settings.theme, "ocean");

        // Legacy backups that stored the field as `accent` still load.
        let legacy = serialize_bundle(&bundle)
            .unwrap()
            .replace("\"theme\"", "\"accent\"");
        let validated = validate_bundle_json(&legacy).unwrap();
        assert_eq!(validated.settings.theme, "ocean");

        // When both keys exist, `theme` wins instead of failing as a duplicate field.
        let both = serialize_bundle(&bundle).unwrap().replace(
            "\"theme\": \"ocean\",",
            "\"theme\": \"ocean\",\n    \"accent\": \"violet\",",
        );
        let validated = validate_bundle_json(&both).unwrap();
        assert_eq!(validated.settings.theme, "ocean");
    }

    #[test]
    fn validation_rejects_bad_versions_settings_and_commands() {
        let bundle = build_bundle(&Settings::default(), "", &BTreeMap::new());
        let json = serialize_bundle(&bundle).unwrap();
        assert!(validate_bundle_json(&json).is_ok());

        let mut wrong_version = bundle.clone();
        wrong_version.version = BACKUP_VERSION + 1;
        let err = validate_bundle_json(&serialize_bundle(&wrong_version).unwrap()).unwrap_err();
        assert!(err.contains("Unsupported backup version"));

        let mut bad_hotkey = bundle.clone();
        bad_hotkey.settings.hotkey = "k".into();
        let err = validate_bundle_json(&serialize_bundle(&bad_hotkey).unwrap()).unwrap_err();
        assert!(err.contains("hotkey is invalid"), "{err}");

        let mut bad_clip = bundle.clone();
        bad_clip.settings.clipboard_hotkey = "ctrl+".into();
        let err = validate_bundle_json(&serialize_bundle(&bad_clip).unwrap()).unwrap_err();
        assert!(err.contains("clipboard_hotkey is invalid"), "{err}");

        let mut bad_rem = bundle.clone();
        bad_rem.settings.evaluation.rem_base_px = 2.0;
        let err = validate_bundle_json(&serialize_bundle(&bad_rem).unwrap()).unwrap_err();
        assert!(err.contains("rem_base_px"), "{err}");

        let mut bad_theme = bundle.clone();
        bad_theme.settings.theme = "neon".into();
        let err = validate_bundle_json(&serialize_bundle(&bad_theme).unwrap()).unwrap_err();
        assert!(err.contains("theme is invalid"), "{err}");

        let mut bad_opacity = bundle.clone();
        bad_opacity.settings.panel_opacity = 10;
        let err = validate_bundle_json(&serialize_bundle(&bad_opacity).unwrap()).unwrap_err();
        assert!(err.contains("panel_opacity"), "{err}");

        let mut bad_font = bundle.clone();
        bad_font.settings.font_scale = 200;
        let err = validate_bundle_json(&serialize_bundle(&bad_font).unwrap()).unwrap_err();
        assert!(err.contains("font_scale"), "{err}");

        let mut bad_commands = bundle.clone();
        bad_commands.commands_toml =
            "[[commands]]\nname = \"Bad\"\naction = { type = \"url\", url = \"ftp://example.com\" }\n"
                .into();
        let err = validate_bundle_json(&serialize_bundle(&bad_commands).unwrap()).unwrap_err();
        assert!(err.contains("commands.toml has errors"), "{err}");

        let mut syntax = bundle;
        syntax.commands_toml = "[[commands]\nname = \"broken\"".into();
        let err = validate_bundle_json(&serialize_bundle(&syntax).unwrap()).unwrap_err();
        assert!(err.contains("syntax errors"), "{err}");
        assert!(validate_bundle_json("not json").is_err());
    }
}
