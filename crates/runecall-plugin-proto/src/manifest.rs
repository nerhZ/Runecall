use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::PROTOCOL_VERSION;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub protocol: u32,
    pub description: String,
    pub author: String,
    #[serde(default)]
    pub homepage: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    pub executable: ExecutableSpec,
    pub commands: Vec<CommandSpec>,
    #[serde(default)]
    pub preferences: Vec<PreferenceSpec>,
    #[serde(default)]
    pub permissions: PermissionsSpec,
    /// Hint asking the host to keep this plugin process warm across idle periods.
    /// Users can always override this default in Settings -> Plugins.
    #[serde(default)]
    pub keep_loaded: bool,
    /// Hint asking the host to launch and preload this plugin when Runecall starts.
    /// Requires `keep_loaded = true`; users can always override this default in
    /// Settings -> Plugins.
    #[serde(default)]
    pub launch_on_startup: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ExecutableSpec {
    Single(String),
    Platform {
        #[serde(default)]
        windows: Option<String>,
        #[serde(default)]
        linux: Option<String>,
    },
}

impl ExecutableSpec {
    pub fn for_platform(&self, platform: &str) -> Option<&str> {
        match self {
            Self::Single(path) => Some(path.as_str()),
            Self::Platform { windows, linux } => match platform {
                "windows" => windows.as_deref(),
                "linux" => linux.as_deref(),
                _ => None,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandSpec {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    pub mode: CommandMode,
    #[serde(default)]
    pub keyword: Option<String>,
    #[serde(default)]
    pub keywords: Vec<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub default_hotkey: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CommandMode {
    #[default]
    View,
    NoView,
    Index,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PreferenceSpec {
    pub key: String,
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    pub kind: PreferenceKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default)]
    pub default: Option<serde_json::Value>,
    #[serde(default)]
    pub options: Vec<PreferenceOption>,
}

impl PreferenceSpec {
    pub fn is_effective_secret(&self) -> bool {
        self.secret || self.kind == PreferenceKind::Password
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreferenceKind {
    Text,
    Password,
    Checkbox,
    Dropdown,
    File,
    Directory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreferenceOption {
    pub value: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PermissionsSpec {
    pub network: Vec<String>,
    pub oauth: Vec<String>,
    pub fs_read: Vec<String>,
    pub open_uri: Vec<String>,
    pub clipboard: bool,
    pub registry_read: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManifestError {
    pub field: String,
    pub message: String,
}

impl ManifestError {
    fn new(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for ManifestError {}

impl PluginManifest {
    pub fn validate(&self) -> Result<(), Vec<ManifestError>> {
        let mut errors = Vec::new();

        if !is_slug(&self.id, 2, 64) {
            errors.push(ManifestError::new(
                "id",
                "id must be a lowercase ASCII slug of 2..=64 chars using [a-z0-9-] and must not start or end with '-'",
            ));
        }
        if self.name.trim().is_empty() {
            errors.push(ManifestError::new("name", "name must not be empty"));
        }
        if !is_semver_like(&self.version) {
            errors.push(ManifestError::new(
                "version",
                "version must be a semver-like major.minor.patch string with optional -pre or +build suffix",
            ));
        }
        if self.protocol != PROTOCOL_VERSION {
            errors.push(ManifestError::new(
                "protocol",
                format!("protocol must equal {PROTOCOL_VERSION}"),
            ));
        }
        if self.description.trim().is_empty() {
            errors.push(ManifestError::new(
                "description",
                "description must not be empty",
            ));
        }
        if self.author.trim().is_empty() {
            errors.push(ManifestError::new("author", "author must not be empty"));
        }
        if self.launch_on_startup && !self.keep_loaded {
            errors.push(ManifestError::new(
                "launch_on_startup",
                "launch_on_startup requires keep_loaded = true",
            ));
        }
        if let Some(homepage) = &self.homepage
            && !is_valid_homepage(homepage)
        {
            errors.push(ManifestError::new(
                "homepage",
                "homepage must start with http:// or https://",
            ));
        }
        if let Some(icon) = &self.icon
            && !is_safe_relative_path(icon)
        {
            errors.push(ManifestError::new(
                "icon",
                "icon must be a non-empty relative path without '..' traversal",
            ));
        }

        match &self.executable {
            ExecutableSpec::Single(path) => {
                if !is_safe_relative_path(path) {
                    errors.push(ManifestError::new(
                        "executable",
                        "executable must be a non-empty relative path without '..' traversal",
                    ));
                }
            }
            ExecutableSpec::Platform { windows, linux } => {
                if windows.is_none() && linux.is_none() {
                    errors.push(ManifestError::new(
                        "executable",
                        "at least one platform executable path is required",
                    ));
                }
                if let Some(path) = windows
                    && !is_safe_relative_path(path)
                {
                    errors.push(ManifestError::new(
                        "executable.windows",
                        "windows executable must be a non-empty relative path without '..' traversal",
                    ));
                }
                if let Some(path) = linux
                    && !is_safe_relative_path(path)
                {
                    errors.push(ManifestError::new(
                        "executable.linux",
                        "linux executable must be a non-empty relative path without '..' traversal",
                    ));
                }
            }
        }

        if self.commands.is_empty() {
            errors.push(ManifestError::new(
                "commands",
                "at least one command is required",
            ));
        } else {
            let mut seen_ids = HashSet::new();
            for (index, command) in self.commands.iter().enumerate() {
                let prefix = format!("commands[{index}]");
                if !is_slug(&command.id, 2, 64) {
                    errors.push(ManifestError::new(
                        format!("{prefix}.id"),
                        "command id must be a lowercase ASCII slug of 2..=64 chars using [a-z0-9-] and must not start or end with '-'",
                    ));
                } else if !seen_ids.insert(command.id.as_str()) {
                    errors.push(ManifestError::new(
                        format!("{prefix}.id"),
                        format!("duplicate command id '{}'", command.id),
                    ));
                }
                if command.title.trim().is_empty() {
                    errors.push(ManifestError::new(
                        format!("{prefix}.title"),
                        "command title must not be empty",
                    ));
                }
                if let Some(keyword) = &command.keyword
                    && !is_slug(keyword, 1, 16)
                {
                    errors.push(ManifestError::new(
                        format!("{prefix}.keyword"),
                        "command keyword must be a lowercase ASCII slug of 1..=16 chars using [a-z0-9-] and must not start or end with '-'",
                    ));
                }
                if let Some(icon) = &command.icon
                    && !is_safe_relative_path(icon)
                {
                    errors.push(ManifestError::new(
                        format!("{prefix}.icon"),
                        "command icon must be a non-empty relative path without '..' traversal",
                    ));
                }
                if let Some(hotkey) = &command.default_hotkey {
                    let trimmed = hotkey.trim();
                    if trimmed.is_empty()
                        || trimmed.len() > 40
                        || !trimmed.is_ascii()
                        || trimmed != hotkey
                    {
                        errors.push(ManifestError::new(
                            format!("{prefix}.default_hotkey"),
                            "default_hotkey must be non-empty trimmed ASCII text of at most 40 chars",
                        ));
                    }
                }
            }
        }

        let mut seen_preference_keys = HashSet::new();
        for (index, preference) in self.preferences.iter().enumerate() {
            let prefix = format!("preferences[{index}]");
            if !is_preference_key(&preference.key) {
                errors.push(ManifestError::new(
                    format!("{prefix}.key"),
                    "preference key must be 1..=64 chars using [a-z0-9_-] and start with an alphanumeric character",
                ));
            } else if !seen_preference_keys.insert(preference.key.as_str()) {
                errors.push(ManifestError::new(
                    format!("{prefix}.key"),
                    format!("duplicate preference key '{}'", preference.key),
                ));
            }
            if preference.title.trim().is_empty() {
                errors.push(ManifestError::new(
                    format!("{prefix}.title"),
                    "preference title must not be empty",
                ));
            }
            match preference.kind {
                PreferenceKind::Dropdown => {
                    if preference.options.is_empty() {
                        errors.push(ManifestError::new(
                            format!("{prefix}.options"),
                            "dropdown preferences require at least one option",
                        ));
                    }
                    let mut seen_values = HashSet::new();
                    for (option_index, option) in preference.options.iter().enumerate() {
                        let option_prefix = format!("{prefix}.options[{option_index}]");
                        if option.value.trim().is_empty() {
                            errors.push(ManifestError::new(
                                format!("{option_prefix}.value"),
                                "dropdown option value must not be empty",
                            ));
                        } else if !seen_values.insert(option.value.as_str()) {
                            errors.push(ManifestError::new(
                                format!("{option_prefix}.value"),
                                format!("duplicate dropdown option value '{}'", option.value),
                            ));
                        }
                        if option.label.trim().is_empty() {
                            errors.push(ManifestError::new(
                                format!("{option_prefix}.label"),
                                "dropdown option label must not be empty",
                            ));
                        }
                    }
                }
                _ => {
                    if !preference.options.is_empty() {
                        errors.push(ManifestError::new(
                            format!("{prefix}.options"),
                            "options are only allowed for dropdown preferences",
                        ));
                    }
                }
            }
        }

        for (index, host) in self.permissions.network.iter().enumerate() {
            if !is_valid_host_pattern(host) {
                errors.push(ManifestError::new(
                    format!("permissions.network[{index}]"),
                    "network entry must be a lowercase ASCII hostname or '*.domain.tld' wildcard without scheme, path, whitespace, or port",
                ));
            }
        }
        for (index, provider) in self.permissions.oauth.iter().enumerate() {
            if provider.trim().is_empty() {
                errors.push(ManifestError::new(
                    format!("permissions.oauth[{index}]"),
                    "oauth provider identifier must not be empty",
                ));
            }
        }
        for (index, root) in self.permissions.fs_read.iter().enumerate() {
            if root.trim().is_empty() {
                errors.push(ManifestError::new(
                    format!("permissions.fs_read[{index}]"),
                    "fs_read root must not be empty",
                ));
            }
        }
        for (index, scheme) in self.permissions.open_uri.iter().enumerate() {
            if !is_valid_uri_scheme(scheme) {
                errors.push(ManifestError::new(
                    format!("permissions.open_uri[{index}]"),
                    "open_uri entry must be a lowercase URI scheme matching [a-z][a-z0-9+.-]* without ':' or '://'",
                ));
            }
        }
        for (index, prefix) in self.permissions.registry_read.iter().enumerate() {
            if prefix.trim().is_empty() {
                errors.push(ManifestError::new(
                    format!("permissions.registry_read[{index}]"),
                    "registry_read prefix must not be empty",
                ));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

fn is_slug(value: &str, min_len: usize, max_len: usize) -> bool {
    let len = value.len();
    if len < min_len || len > max_len {
        return false;
    }
    let bytes = value.as_bytes();
    if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn is_preference_key(value: &str) -> bool {
    let len = value.len();
    if !(1..=64).contains(&len) {
        return false;
    }
    let bytes = value.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !(first.is_ascii_lowercase() || first.is_ascii_digit()) {
        return false;
    }
    bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'_' || *byte == b'-'
    })
}

fn is_semver_like(version: &str) -> bool {
    if version.is_empty() {
        return false;
    }
    let (without_build, build) = match version.split_once('+') {
        Some((main, build)) => (main, Some(build)),
        None => (version, None),
    };
    if let Some(build) = build
        && !is_semver_suffix(build)
    {
        return false;
    }
    let core = match without_build.split_once('-') {
        Some((core, prerelease)) => {
            if !is_semver_suffix(prerelease) {
                return false;
            }
            core
        }
        None => without_build,
    };
    let mut parts = core.split('.');
    let (Some(major), Some(minor), Some(patch), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    [major, minor, patch]
        .iter()
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

fn is_semver_suffix(suffix: &str) -> bool {
    !suffix.is_empty()
        && suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.')
}

fn is_safe_relative_path(path: &str) -> bool {
    if path.is_empty() || path.trim().is_empty() || path.contains('\0') {
        return false;
    }
    if path.ends_with('/') || path.ends_with('\\') {
        return false;
    }
    let bytes = path.as_bytes();
    if bytes[0] == b'/' || bytes[0] == b'\\' {
        return false;
    }
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        return false;
    }
    let mut has_normal_segment = false;
    for segment in path.split(['/', '\\']) {
        if segment == ".." {
            return false;
        }
        if !segment.is_empty() && segment != "." {
            has_normal_segment = true;
        }
    }
    has_normal_segment
}

fn is_valid_homepage(url: &str) -> bool {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(rest) => !rest.is_empty() && !rest.chars().any(char::is_whitespace),
        None => false,
    }
}

fn is_valid_host_pattern(host: &str) -> bool {
    if host.is_empty() || host.len() > 253 {
        return false;
    }
    let domain = if let Some(rest) = host.strip_prefix("*.") {
        if rest.contains('*') || !rest.contains('.') {
            return false;
        }
        rest
    } else {
        if host.contains('*') {
            return false;
        }
        host
    };
    !domain.is_empty() && domain.split('.').all(is_valid_host_label)
}

fn is_valid_host_label(label: &str) -> bool {
    if label.is_empty() || label.len() > 63 {
        return false;
    }
    let bytes = label.as_bytes();
    if bytes[0] == b'-' || bytes[bytes.len() - 1] == b'-' {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

fn is_valid_uri_scheme(scheme: &str) -> bool {
    let bytes = scheme.as_bytes();
    let Some(first) = bytes.first() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    bytes.iter().all(|byte| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(*byte, b'+' | b'.' | b'-')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_manifest() -> PluginManifest {
        PluginManifest {
            id: "spotify".into(),
            name: "Spotify".into(),
            version: "0.1.0".into(),
            protocol: PROTOCOL_VERSION,
            description: "Search tracks, browse albums, and control Spotify playback.".into(),
            author: "Runecall".into(),
            homepage: Some("https://github.com/example/runecall-spotify".into()),
            icon: Some("assets/icon.png".into()),
            executable: ExecutableSpec::Platform {
                windows: Some("bin/spotify.exe".into()),
                linux: Some("bin/spotify".into()),
            },
            commands: vec![
                CommandSpec {
                    id: "search".into(),
                    title: "Spotify".into(),
                    subtitle: Some("Search tracks, albums, artists, and playlists".into()),
                    mode: CommandMode::View,
                    keyword: Some("sp".into()),
                    keywords: vec!["music".into(), "audio".into()],
                    placeholder: Some("Search Spotify...".into()),
                    icon: Some("assets/icon.png".into()),
                    default_hotkey: Some("Alt+S".into()),
                },
                CommandSpec {
                    id: "play-pause".into(),
                    title: "Spotify: Play / Pause".into(),
                    subtitle: Some("Toggle current Spotify playback".into()),
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: vec!["music".into(), "pause".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "sync-library".into(),
                    title: "Sync Spotify Playlists".into(),
                    subtitle: None,
                    mode: CommandMode::Index,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: vec![
                PreferenceSpec {
                    key: "client_id".into(),
                    title: "Spotify Client ID".into(),
                    description: Some("Optional custom Spotify app client ID".into()),
                    kind: PreferenceKind::Text,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String(String::new())),
                    options: Vec::new(),
                },
                PreferenceSpec {
                    key: "default_market".into(),
                    title: "Default Market".into(),
                    description: None,
                    kind: PreferenceKind::Dropdown,
                    required: false,
                    secret: false,
                    default: Some(serde_json::Value::String("US".into())),
                    options: vec![
                        PreferenceOption {
                            value: "US".into(),
                            label: "United States".into(),
                        },
                        PreferenceOption {
                            value: "GB".into(),
                            label: "United Kingdom".into(),
                        },
                    ],
                },
            ],
            permissions: PermissionsSpec {
                network: vec!["api.spotify.com".into(), "*.spotify.com".into()],
                oauth: vec!["spotify".into()],
                fs_read: vec!["$HOME".into()],
                open_uri: vec!["spotify".into(), "https".into()],
                clipboard: true,
                registry_read: Vec::new(),
            },
            keep_loaded: false,
            launch_on_startup: false,
        }
    }

    fn validation_errors(manifest: &PluginManifest) -> Vec<ManifestError> {
        manifest.validate().expect_err("manifest should be invalid")
    }

    fn has_error(errors: &[ManifestError], field: &str) -> bool {
        errors.iter().any(|error| error.field == field)
    }

    #[test]
    fn valid_full_manifest_passes() {
        assert_eq!(sample_manifest().validate(), Ok(()));
    }

    #[test]
    fn command_mode_serde_matches_spec() {
        assert_eq!(
            serde_json::to_string(&CommandMode::View).unwrap(),
            "\"view\""
        );
        assert_eq!(
            serde_json::to_string(&CommandMode::NoView).unwrap(),
            "\"no-view\""
        );
        assert_eq!(
            serde_json::to_string(&CommandMode::Index).unwrap(),
            "\"index\""
        );
        let mode: CommandMode = serde_json::from_str("\"no-view\"").unwrap();
        assert_eq!(mode, CommandMode::NoView);
    }

    #[test]
    fn command_default_hotkey_serde_round_trip_and_default() {
        let command = sample_manifest().commands[0].clone();
        let json = serde_json::to_string(&command).unwrap();
        assert!(json.contains("\"default_hotkey\":\"Alt+S\""));
        let decoded: CommandSpec = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, command);

        let without_hotkey: CommandSpec =
            serde_json::from_str(r#"{"id":"open","title":"Open","mode":"view"}"#).unwrap();
        assert_eq!(without_hotkey.default_hotkey, None);
    }

    #[test]
    fn rejects_invalid_default_hotkey() {
        for bad_hotkey in ["", "   ", " Alt+S ", "Alt+\u{00e9}", &"A".repeat(41)] {
            let mut manifest = sample_manifest();
            manifest.commands[0].default_hotkey = Some(bad_hotkey.into());
            let errors = validation_errors(&manifest);
            assert!(
                has_error(&errors, "commands[0].default_hotkey"),
                "expected default_hotkey error for {bad_hotkey:?}, got {errors:?}"
            );
        }
    }

    #[test]
    fn executable_single_and_platform_round_trip() {
        let single: ExecutableSpec = serde_json::from_str("\"my-plugin.exe\"").unwrap();
        assert_eq!(single, ExecutableSpec::Single("my-plugin.exe".into()));
        assert_eq!(single.for_platform("windows"), Some("my-plugin.exe"));
        assert_eq!(single.for_platform("linux"), Some("my-plugin.exe"));

        let platform: ExecutableSpec =
            serde_json::from_str(r#"{"windows":"bin/plugin.exe","linux":"bin/plugin"}"#).unwrap();
        assert_eq!(platform.for_platform("windows"), Some("bin/plugin.exe"));
        assert_eq!(platform.for_platform("linux"), Some("bin/plugin"));
        assert_eq!(platform.for_platform("macos"), None);

        let json = serde_json::to_string(&ExecutableSpec::Single("plugin".into())).unwrap();
        assert_eq!(json, "\"plugin\"");
    }

    #[test]
    fn preference_secret_is_effective_for_password_kind() {
        let mut preference = sample_manifest().preferences[0].clone();
        assert!(!preference.is_effective_secret());

        preference.secret = true;
        assert!(preference.is_effective_secret());

        preference.secret = false;
        preference.kind = PreferenceKind::Password;
        assert!(preference.is_effective_secret());
    }

    #[test]
    fn preference_file_and_directory_kinds_serde_and_options_validation() {
        for (kind, expected) in [
            (PreferenceKind::File, "\"file\""),
            (PreferenceKind::Directory, "\"directory\""),
        ] {
            assert_eq!(serde_json::to_string(&kind).unwrap(), expected);
            let decoded: PreferenceKind = serde_json::from_str(expected).unwrap();
            assert_eq!(decoded, kind);

            let mut manifest = sample_manifest();
            manifest.preferences[0].kind = kind;
            manifest.preferences[0].options.clear();
            assert_eq!(manifest.validate(), Ok(()));

            let mut with_options = sample_manifest();
            with_options.preferences[0].kind = kind;
            with_options.preferences[0].options = vec![PreferenceOption {
                value: "x".into(),
                label: "X".into(),
            }];
            let errors = validation_errors(&with_options);
            assert!(has_error(&errors, "preferences[0].options"));
        }
    }

    #[test]
    fn rejects_invalid_id_slugs() {
        for bad_id in ["a", "Steam", "-steam", "steam-", "steam_plugin", ""] {
            let mut manifest = sample_manifest();
            manifest.id = bad_id.into();
            let errors = validation_errors(&manifest);
            assert!(
                has_error(&errors, "id"),
                "expected id error for {bad_id:?}, got {errors:?}"
            );
        }
    }

    #[test]
    fn rejects_wrong_protocol_version() {
        let mut manifest = sample_manifest();
        manifest.protocol = PROTOCOL_VERSION + 1;
        let errors = validation_errors(&manifest);
        assert!(has_error(&errors, "protocol"));
    }

    #[test]
    fn rejects_duplicate_command_ids() {
        let mut manifest = sample_manifest();
        manifest.commands[1].id = manifest.commands[0].id.clone();
        let errors = validation_errors(&manifest);
        assert!(has_error(&errors, "commands[1].id"));
    }

    #[test]
    fn rejects_invalid_keyword() {
        for bad_keyword in ["My-Music", "this-keyword-is-far-too-long", "-sp", "sp-"] {
            let mut manifest = sample_manifest();
            manifest.commands[0].keyword = Some(bad_keyword.into());
            let errors = validation_errors(&manifest);
            assert!(
                has_error(&errors, "commands[0].keyword"),
                "expected keyword error for {bad_keyword:?}, got {errors:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_dropdown_preferences() {
        let mut empty_options = sample_manifest();
        empty_options.preferences[1].options.clear();
        let errors = validation_errors(&empty_options);
        assert!(has_error(&errors, "preferences[1].options"));

        let mut duplicate_values = sample_manifest();
        duplicate_values.preferences[1].options[1].value = "US".into();
        let errors = validation_errors(&duplicate_values);
        assert!(has_error(&errors, "preferences[1].options[1].value"));

        let mut empty_label = sample_manifest();
        empty_label.preferences[1].options[0].label = " ".into();
        let errors = validation_errors(&empty_label);
        assert!(has_error(&errors, "preferences[1].options[0].label"));

        let mut options_on_text = sample_manifest();
        options_on_text.preferences[0].options = vec![PreferenceOption {
            value: "x".into(),
            label: "X".into(),
        }];
        let errors = validation_errors(&options_on_text);
        assert!(has_error(&errors, "preferences[0].options"));

        let mut duplicate_key = sample_manifest();
        duplicate_key.preferences[1].key = "client_id".into();
        let errors = validation_errors(&duplicate_key);
        assert!(has_error(&errors, "preferences[1].key"));
    }

    #[test]
    fn rejects_path_traversal_and_absolute_paths() {
        for bad_path in [
            "../foo",
            "assets/../../foo",
            "/abs/path",
            "C:\\abs",
            "C:/abs",
            "",
            ".",
            "./",
            ".\\",
            "./.",
            "foo/",
            "foo\\",
        ] {
            let mut icon_manifest = sample_manifest();
            icon_manifest.icon = Some(bad_path.into());
            let errors = validation_errors(&icon_manifest);
            assert!(
                has_error(&errors, "icon"),
                "expected icon error for {bad_path:?}, got {errors:?}"
            );

            let mut command_manifest = sample_manifest();
            command_manifest.commands[0].icon = Some(bad_path.into());
            let errors = validation_errors(&command_manifest);
            assert!(
                has_error(&errors, "commands[0].icon"),
                "expected command icon error for {bad_path:?}, got {errors:?}"
            );

            let mut executable_manifest = sample_manifest();
            executable_manifest.executable = ExecutableSpec::Single(bad_path.into());
            let errors = validation_errors(&executable_manifest);
            assert!(
                has_error(&errors, "executable"),
                "expected executable error for {bad_path:?}, got {errors:?}"
            );
        }

        let mut platform_manifest = sample_manifest();
        platform_manifest.executable = ExecutableSpec::Platform {
            windows: Some("../escape.exe".into()),
            linux: None,
        };
        let errors = validation_errors(&platform_manifest);
        assert!(has_error(&errors, "executable.windows"));

        let mut no_executable = sample_manifest();
        no_executable.executable = ExecutableSpec::Platform {
            windows: None,
            linux: None,
        };
        let errors = validation_errors(&no_executable);
        assert!(has_error(&errors, "executable"));

        let mut dot_prefixed = sample_manifest();
        dot_prefixed.icon = Some("./assets/icon.png".into());
        assert_eq!(dot_prefixed.validate(), Ok(()));
    }

    #[test]
    fn safe_relative_path_accepts_normal_paths_and_rejects_empty_segments() {
        for good in ["bin/plugin.exe", "assets/icon.png", "plugin.exe"] {
            assert!(is_safe_relative_path(good), "{good:?} should be accepted");
        }
        for bad in [
            ".", "./", ".\\", "foo/", "foo\\", "../foo", "/abs", "C:\\abs",
        ] {
            assert!(!is_safe_relative_path(bad), "{bad:?} should be rejected");
        }
    }

    #[test]
    fn rejects_invalid_network_hostnames() {
        for bad_host in [
            "https://api.spotify.com",
            "api.spotify.com/path",
            "api.spotify.com:443",
            "API.spotify.com",
            "api spotify.com",
            "*.spotify",
            "api.*.spotify.com",
            "",
        ] {
            let mut manifest = sample_manifest();
            manifest.permissions.network = vec![bad_host.into()];
            let errors = validation_errors(&manifest);
            assert!(
                has_error(&errors, "permissions.network[0]"),
                "expected network error for {bad_host:?}, got {errors:?}"
            );
        }
    }

    #[test]
    fn rejects_invalid_uri_schemes() {
        for bad_scheme in ["steam://", "HTTP", "http:", ":foo", "1foo", "", "ht tp"] {
            let mut manifest = sample_manifest();
            manifest.permissions.open_uri = vec![bad_scheme.into()];
            let errors = validation_errors(&manifest);
            assert!(
                has_error(&errors, "permissions.open_uri[0]"),
                "expected open_uri error for {bad_scheme:?}, got {errors:?}"
            );
        }
    }

    #[test]
    fn rejects_other_manifest_rules() {
        let mut manifest = sample_manifest();
        manifest.version = "1.2".into();
        manifest.homepage = Some("ftp://example.com".into());
        manifest.description.clear();
        manifest.author.clear();
        manifest.commands.clear();
        manifest.permissions.oauth = vec![String::new()];
        let errors = validation_errors(&manifest);
        for field in [
            "version",
            "homepage",
            "description",
            "author",
            "commands",
            "permissions.oauth[0]",
        ] {
            assert!(
                has_error(&errors, field),
                "expected error for {field}, got {errors:?}"
            );
        }

        let mut valid_versions = sample_manifest();
        for version in [
            "1.2.3",
            "1.2.3-alpha.1",
            "1.2.3+build.5",
            "10.0.0-rc.1+meta",
        ] {
            valid_versions.version = version.into();
            assert_eq!(
                valid_versions.validate(),
                Ok(()),
                "version {version} should be valid"
            );
        }
    }

    #[test]
    fn keep_loaded_and_launch_on_startup_default_false_and_parse_true() {
        let mut value = serde_json::to_value(sample_manifest()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("keep_loaded");
        obj.remove("launch_on_startup");
        let parsed: PluginManifest =
            serde_json::from_value(serde_json::Value::Object(obj.clone())).unwrap();
        assert!(!parsed.keep_loaded);
        assert!(!parsed.launch_on_startup);

        obj.insert("keep_loaded".into(), serde_json::Value::Bool(true));
        obj.insert("launch_on_startup".into(), serde_json::Value::Bool(true));
        let parsed: PluginManifest = serde_json::from_value(value).unwrap();
        assert!(parsed.keep_loaded);
        assert!(parsed.launch_on_startup);
    }

    #[test]
    fn launch_on_startup_requires_keep_loaded() {
        let mut manifest = sample_manifest();
        manifest.keep_loaded = false;
        manifest.launch_on_startup = true;
        let errors = validation_errors(&manifest);
        assert!(has_error(&errors, "launch_on_startup"));

        manifest.keep_loaded = true;
        assert_eq!(manifest.validate(), Ok(()));
    }
}
