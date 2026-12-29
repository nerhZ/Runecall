use std::fs;
use std::io;
use std::path::Path;

use super::atomic::write_atomic_bytes;
use super::commands::{file_label, one_line};
use super::paths::write_new_file;
use super::templates::DEFAULT_CONFIG_TEMPLATE;
use crate::model::Settings;

pub(super) fn parse_settings_toml(raw: &str) -> Result<Settings, toml::de::Error> {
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
        "# Runecall settings.\nhotkey = {}\nclipboard_hotkey = {}\nclipboard_history = {}\nclipboard_denylist = [{}]\ninclude_start_menu_noise = {}\nfile_search = {}\nfile_search_index_drives = {}\nfile_search_disabled_drives = [{}]\nfile_search_specific_folders = {}\nfile_search_roots = [{}]\nfile_search_include_system = {}\nfile_search_excludes = [{}]\nocr_images = {}\nweb_fallback = {}\nrun_command_fallback = {}\nclose_on_focus_loss = {}\nreduced_motion = {}\nauto_update = {}\nauto_update_plugins = {}\ntheme = {}\npanel_opacity = {}\nfont_scale = {}\nacrylic_material = {}\nplugin_dev_paths = [{}]\nplugin_registry_url = {}\n\n[evaluation]\nsyntax_highlighting = {}\nenable_color_conversion = {}\nenable_weather = {}\nenable_travel_time = {}\nenable_public_ip = {}\nenable_sun = {}\nenable_air_quality = {}\nenable_holidays = {}\nenable_dns = {}\nrem_base_px = {}\nlocale = {}\ndefault_currency = {}\ndefault_time_zone = {}\ndefault_location = {}\nweather_unit = {}\nctrl_enter_action = {}\n",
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
        toml_string(eval.weather_unit.as_key()),
        toml_string(ctrl_enter),
    );
    write_atomic_bytes(path, body.as_bytes())
}
