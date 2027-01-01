pub mod artwork;
pub mod discovery;
pub mod host;
pub mod http;
pub mod marketplace;
pub mod oauth;
pub mod permissions;
pub mod store;
pub mod ui_state;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use runecall_plugin_proto::manifest::{
    CommandMode, CommandSpec, PluginManifest, PreferenceKind, PreferenceSpec,
};
use runecall_plugin_proto::rpc::{
    ActionInvokedParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    CommandOutcome, FormSubmittedParams, IndexEntry, LoadMoreParams, NavPoppedParams,
    ReopenedParams, SearchChangedParams, SelectionChangedParams,
};
use runecall_plugin_proto::ui::RenderFrame;
use serde_json::Value;

use self::store::{PluginStore, StoredDirGrant};

/// Placeholder returned for stored secret preferences instead of plaintext.
pub const SECRET_PREF_MASK: &str = "********";

#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub plugin_dir: PathBuf,
    pub executable_path: PathBuf,
    pub is_dev: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginIssue {
    pub path: PathBuf,
    pub plugin_id: Option<String>,
    pub message: String,
}

fn valid_plugin_keyword(raw: &str) -> Option<&str> {
    if raw.is_empty() || raw.len() > 16 || raw.starts_with('-') || raw.ends_with('-') {
        return None;
    }
    if !raw
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return None;
    }
    Some(raw)
}

/// Effective root keyword for a view-mode plugin command.
pub fn effective_plugin_keyword(
    plugin_id: &str,
    command: &CommandSpec,
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<String> {
    if command.mode != CommandMode::View {
        return None;
    }
    let key = format!("{plugin_id}:{}", command.id);
    let raw = match plugin_keywords.get(&key) {
        Some(value) => value.as_str(),
        None => command.keyword.as_deref()?,
    };
    if raw.is_empty() {
        return None;
    }
    let keyword = valid_plugin_keyword(raw)?;
    if crate::model::view_keyword_reserved_for_plugin(keyword, view_keywords) {
        return None;
    }
    Some(keyword.to_owned())
}

/// Effective global summon shortcut for a plugin command.
pub fn effective_plugin_hotkey(
    plugin_id: &str,
    command: &CommandSpec,
    overrides: &BTreeMap<String, String>,
) -> Option<String> {
    let key = format!("{plugin_id}:{}", command.id);
    if let Some(raw) = overrides.get(&key) {
        let trimmed = raw.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    command
        .default_hotkey
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Primary command-owned shortcut values shown on a collapsed Installed plugin card.
/// Each tuple contains the owning command ID and its effective display value.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrimaryPluginShortcuts {
    pub keyword: Option<(String, String)>,
    pub hotkey: Option<(String, String)>,
}

/// Resolve the first effective view keyword and first registrable hotkey in manifest order.
/// The two values may belong to different commands. Keyword values use the same resolver as
/// routing and editing. Hotkeys must also pass the registration chord validation, so an invalid
/// earlier command cannot hide a later valid badge or appear effective when it cannot register.
pub fn primary_plugin_shortcuts(
    plugin: &DiscoveredPlugin,
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
    plugin_hotkeys: &BTreeMap<String, String>,
) -> PrimaryPluginShortcuts {
    let plugin_id = plugin.manifest.id.as_str();
    let mut shortcuts = PrimaryPluginShortcuts::default();
    for command in &plugin.manifest.commands {
        if shortcuts.keyword.is_none() {
            shortcuts.keyword =
                effective_plugin_keyword(plugin_id, command, view_keywords, plugin_keywords)
                    .map(|keyword| (command.id.clone(), keyword));
        }
        if shortcuts.hotkey.is_none() {
            shortcuts.hotkey = effective_plugin_hotkey(plugin_id, command, plugin_hotkeys)
                .filter(|hotkey| crate::config::valid_hotkey_chord(hotkey))
                .map(|hotkey| (command.id.clone(), hotkey));
        }
        if shortcuts.keyword.is_some() && shortcuts.hotkey.is_some() {
            break;
        }
    }
    shortcuts
}

/// True when an installed plugin identifier is a safe lowercase slug.
pub fn valid_plugin_id(plugin_id: &str) -> bool {
    let bytes = plugin_id.as_bytes();
    if !(2..=64).contains(&bytes.len()) {
        return false;
    }
    if bytes.first() == Some(&b'-') || bytes.last() == Some(&b'-') {
        return false;
    }
    bytes
        .iter()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
}

/// Stable entry-hotkey ID for a plugin command.
pub fn plugin_entry_id(plugin_id: &str, command_id: &str) -> String {
    format!("plugin:{plugin_id}:{command_id}")
}

/// Stable entry-hotkey ID for a built-in Tool/View scope.
pub fn view_entry_id(scope: crate::model::Scope) -> String {
    format!("view:{}", scope.key())
}

/// True when a plugin ID is not present in the persisted disabled list.
pub fn plugin_enabled(plugin_id: &str, disabled_plugins: &[String]) -> bool {
    !disabled_plugins.iter().any(|id| id == plugin_id)
}

/// Resolve whether a plugin process should stay loaded while idle: explicit user override wins,
/// otherwise fall back to the manifest's `keep_loaded` default.
pub fn effective_plugin_keep_loaded(
    plugin_id: &str,
    manifest_default: bool,
    overrides: &std::collections::BTreeMap<String, bool>,
) -> bool {
    overrides
        .get(plugin_id)
        .copied()
        .unwrap_or(manifest_default)
}

/// Resolve whether a plugin should launch and preload when Runecall starts. Explicit user
/// overrides win over the manifest default, but keep_loaded must be effective for launch to
/// take effect.
pub fn effective_plugin_launch_on_startup(
    plugin_id: &str,
    manifest_default: bool,
    keep_loaded: bool,
    overrides: &std::collections::BTreeMap<String, bool>,
) -> bool {
    keep_loaded
        && overrides
            .get(plugin_id)
            .copied()
            .unwrap_or(manifest_default)
}

/// Validate and normalize a Settings keyword edit for a plugin view command.
/// Returns `Ok(None)` for an explicit clear, or the normalized keyword.
pub fn validate_plugin_keyword_edit(
    plugin_id: &str,
    command_id: &str,
    raw: &str,
    plugins: &[DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Result<Option<String>, String> {
    let keyword = raw.trim().to_ascii_lowercase();
    if keyword.is_empty() {
        return Ok(None);
    }
    if valid_plugin_keyword(&keyword).is_none() {
        return Err(
            "Use 1 to 16 lowercase letters, digits, or hyphens, without leading or trailing hyphens"
                .to_owned(),
        );
    }
    if crate::model::view_keyword_reserved_for_plugin(&keyword, view_keywords) {
        return Err(format!("`{keyword}` is reserved by a built-in view"));
    }
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            if plugin.manifest.id == plugin_id && command.id == command_id {
                continue;
            }
            let Some(existing) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if existing.eq_ignore_ascii_case(&keyword) {
                return Err(format!("`{keyword}` is already used by {}", command.title));
            }
        }
    }
    Ok(Some(keyword))
}

/// Match `<plugin keyword><whitespace><rest>` for the first view-mode command in plugin order.
pub fn route_plugin_prefix<'a>(
    text: &'a str,
    plugins: &'a [DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<(&'a DiscoveredPlugin, &'a CommandSpec, &'a str)> {
    let trimmed = text.trim_start();
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            let Some(keyword) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if trimmed.len() < keyword.len() || !trimmed.is_char_boundary(keyword.len()) {
                continue;
            }
            if !trimmed[..keyword.len()].eq_ignore_ascii_case(&keyword) {
                continue;
            }
            let rest = &trimmed[keyword.len()..];
            if rest.chars().next().is_some_and(char::is_whitespace) {
                return Some((plugin, command, rest.trim_start()));
            }
        }
    }
    None
}

/// Match an exact bare plugin keyword (trimmed, case-insensitive) for the first view-mode
/// command in plugin order. Returns `(plugin, command, effective_keyword)`.
pub fn exact_plugin_keyword<'a>(
    raw: &str,
    plugins: &'a [DiscoveredPlugin],
    view_keywords: &BTreeMap<String, String>,
    plugin_keywords: &BTreeMap<String, String>,
) -> Option<(&'a DiscoveredPlugin, &'a CommandSpec, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_whitespace) {
        return None;
    }
    for plugin in plugins {
        for command in &plugin.manifest.commands {
            let Some(keyword) = effective_plugin_keyword(
                &plugin.manifest.id,
                command,
                view_keywords,
                plugin_keywords,
            ) else {
                continue;
            };
            if trimmed.eq_ignore_ascii_case(&keyword) {
                return Some((plugin, command, keyword));
            }
        }
    }
    None
}

/// Join a slash-normalized relative path onto `base` component-by-component so Windows
/// `\\?\` verbatim prefixes never receive literal `/` separators.
pub(crate) fn join_relative_normalized(base: &Path, relative: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for segment in relative.split(['/', '\\']) {
        if !segment.is_empty() && segment != "." {
            out.push(segment);
        }
    }
    out
}

/// Strip the Windows `\\?\` verbatim prefix for display/spawn paths after canonicalization.
pub(crate) fn clean_display_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        crate::platform::windows::shortcut::strip_extended_prefix(path)
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// Resolve standard plugin filesystem permission variables (`$HOME`, `$STEAM_DIR`, etc.).
pub fn default_fs_vars(plugin_dir: Option<&Path>) -> HashMap<String, PathBuf> {
    let mut vars = HashMap::new();
    if let Some(dir) = plugin_dir {
        vars.insert("PLUGIN_DIR".to_owned(), dir.to_path_buf());
    }
    for key in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "STEAM_DIR",
    ] {
        if let Some(value) = std::env::var_os(key) {
            vars.insert(key.to_owned(), PathBuf::from(value));
        }
    }
    if !vars.contains_key("HOME")
        && let Some(profile) = vars.get("USERPROFILE").cloned()
    {
        vars.insert("HOME".to_owned(), profile);
    }
    if !vars.contains_key("STEAM_DIR") {
        #[cfg(windows)]
        {
            if let Ok(Some(path)) =
                crate::platform::read_registry_value(r"HKCU\Software\Valve\Steam", "SteamPath")
                && !path.trim().is_empty()
            {
                vars.insert("STEAM_DIR".to_owned(), PathBuf::from(path));
            } else {
                let fallback = PathBuf::from(r"C:\Program Files (x86)\Steam");
                if fallback.exists() {
                    vars.insert("STEAM_DIR".to_owned(), fallback);
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            if let Some(home) = vars.get("HOME").cloned() {
                let local_share = home.join(".local/share/Steam");
                let dot_steam = home.join(".steam/steam");
                if local_share.exists() {
                    vars.insert("STEAM_DIR".to_owned(), local_share);
                } else if dot_steam.exists() {
                    vars.insert("STEAM_DIR".to_owned(), dot_steam);
                }
            }
        }
    }
    vars
}

/// Normalize a preference key into its filesystem variable name
/// (`vault_path` -> `PREF_VAULT_PATH`). ASCII alphanumerics are uppercased and every
/// other character becomes `_`. Returns `None` for empty, over-long, or fully
/// non-alphanumeric keys. The `PREF_` prefix keeps these names disjoint from the
/// built-in variables produced by [`default_fs_vars`].
pub fn preference_fs_var_name(key: &str) -> Option<String> {
    let trimmed = key.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return None;
    }
    let mut name = String::with_capacity(trimmed.len() + "PREF_".len());
    name.push_str("PREF_");
    for ch in trimmed.chars() {
        if ch.is_ascii_alphanumeric() {
            name.push(ch.to_ascii_uppercase());
        } else {
            name.push('_');
        }
    }
    if name["PREF_".len()..].bytes().all(|byte| byte == b'_') {
        return None;
    }
    Some(name)
}

/// SHA-256 fingerprint of a preference's security-relevant schema (key, kind,
/// effective secret flag, default). User-selection grants are bound to this hash so
/// any kind/secret/default change - including directory -> text -> directory round
/// trips - invalidates the prior grant and requires fresh explicit selection.
pub fn directory_preference_schema_hash(preference: &PreferenceSpec) -> String {
    use sha2::{Digest, Sha256};
    let default_json = preference
        .default
        .as_ref()
        .map(|value| value.to_string())
        .unwrap_or_else(|| "null".to_owned());
    let canonical = format!(
        "{}\u{1}{:?}\u{1}{}\u{1}{}",
        preference.key,
        preference.kind,
        preference.is_effective_secret(),
        default_json
    );
    let digest = Sha256::digest(canonical.as_bytes());
    artwork::hex_encode(&digest)
}

/// Deterministic SHA-256 over a manifest's full preference list (JSON serialization
/// with stable struct field order and BTreeMap-backed values). Included in the plugin
/// reload signature (`AppState::reload_plugins`) so preference-only manifest edits -
/// default, kind, secret flag, options - send `PluginHostRequest::Reload` and replace
/// the worker session manifest. Without this, a worker keeping a stale manifest would
/// hash-mismatch freshly re-consented grants and deny reads that Settings shows as
/// confirmed (fail-closed availability bug for dev-folder/same-version edits).
pub fn preferences_reload_signature_hash(preferences: &[PreferenceSpec]) -> String {
    use sha2::{Digest, Sha256};
    let serialized = serde_json::to_string(preferences).unwrap_or_default();
    let digest = Sha256::digest(serialized.as_bytes());
    artwork::hex_encode(&digest)
}

/// Whether a stored grant no longer matches the given manifest schema: the
/// preference was removed, its kind is no longer `directory`, or its security-relevant
/// schema (kind, effective secret flag, default) changed since the grant was recorded.
/// Used only where the manifest slice is authoritative
/// (`PluginStore::revoke_stale_dir_grants`, called from `AppState::reload_plugins`
/// with the on-disk manifest), so stale grants are revoked and directory -> text ->
/// directory round trips and secret-flag changes require fresh explicit selection.
/// Permission checks must not call this with a possibly stale snapshot and then
/// delete (see `merge_preference_fs_vars`).
pub fn dir_grant_is_stale(grant: &StoredDirGrant, preference: Option<&PreferenceSpec>) -> bool {
    match preference {
        None => true,
        Some(preference) => {
            grant.kind != "directory"
                || grant.schema_hash != directory_preference_schema_hash(preference)
        }
    }
}

/// Build filesystem permission variables from a manifest's directory preferences.
///
/// Security semantics:
/// - Only preferences whose manifest kind is `Directory` and that are not effectively
///   secret (`secret = true` or `kind = Password`) are candidates; text, password,
///   checkbox, dropdown, file, and secret preferences never become path roots.
/// - The value must come from the **stored** preferences (manifest defaults are never
///   used) and must be backed by an explicit user-selection grant: `grants` must contain
///   the key with `kind == "directory"` and a `value` exactly matching the stored
///   string. Without that proof of user selection the variable is not defined, so
///   author defaults, untouched Settings saves, legacy records, and preference-kind
///   changes all fail closed until the user re-selects the folder in Settings.
/// - The granted value must be a non-empty string holding an absolute path that
///   canonicalizes to an existing directory. Empty, relative, nonexistent,
///   non-directory, or non-string values define no variable (fail closed; there is no
///   fallback to `$HOME`, a filesystem root, or any other broad directory).
/// - The stored variable value is the canonicalized directory, matching the
///   canonicalization `check_fs_read_path` applies to roots and targets.
/// - If two candidate keys normalize to the same variable name, the name is skipped
///   entirely so one root is never silently overwritten by another.
/// - A variable being defined grants nothing by itself: the manifest must still
///   declare the corresponding `$PREF_...` root in `permissions.fs_read`.
pub fn preference_fs_vars(
    preferences: &[PreferenceSpec],
    stored_values: &BTreeMap<String, Value>,
    grants: &BTreeMap<String, StoredDirGrant>,
) -> HashMap<String, PathBuf> {
    let mut candidates: BTreeMap<String, Vec<&PreferenceSpec>> = BTreeMap::new();
    for preference in preferences {
        if preference.kind != PreferenceKind::Directory || preference.is_effective_secret() {
            continue;
        }
        let Some(name) = preference_fs_var_name(&preference.key) else {
            continue;
        };
        candidates.entry(name).or_default().push(preference);
    }
    let mut vars = HashMap::new();
    for (name, matches) in candidates {
        let [preference] = matches.as_slice() else {
            // Normalization collision: define neither root.
            continue;
        };
        let Some(value) = stored_values.get(&preference.key).and_then(Value::as_str) else {
            continue;
        };
        // Explicit user selection required: the grant must match the stored value
        // exactly, be recorded for the directory kind, and be bound to the current
        // preference schema (any kind/secret/default change invalidates it).
        let Some(grant) = grants.get(&preference.key) else {
            continue;
        };
        if grant.kind != "directory"
            || grant.value != value
            || grant.schema_hash != directory_preference_schema_hash(preference)
        {
            continue;
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        let path = Path::new(trimmed);
        if !path.is_absolute() {
            continue;
        }
        let Ok(canonical) = std::fs::canonicalize(path) else {
            continue;
        };
        if !canonical.is_dir() {
            continue;
        }
        vars.insert(name, canonical);
    }
    vars
}

/// Merge directory-preference filesystem variables into `vars` at permission-check
/// time. Stored values and grants are re-read from the store on every call, so
/// preference edits apply to subsequent checks without a cache or plugin restart.
/// Existing `PREF_*` entries are dropped first and replaced with the freshly resolved
/// ones (base variables never use the `PREF_` prefix), which keeps execution-time
/// re-resolution fresh; load errors leave no `PREF_*` variables at all (fail closed).
///
/// This function never writes to the store. The caller-supplied `preferences` slice
/// may be a stale snapshot (for example an artwork request queued before an approved
/// update installed a newer manifest), so persistently revoking grants evaluated
/// against it could destroy a fresh re-consent bound to a newer schema, and a
/// load-then-delete sequence could race a concurrent Confirm access. Checks fail
/// closed in memory instead: `preference_fs_vars` only injects a variable when the
/// grant's schema hash matches the caller's slice. Persistent revocation happens only
/// where the manifest is authoritative: `PluginStore::revoke_stale_dir_grants` from
/// `AppState::reload_plugins` (startup and after every install/update, reading the
/// on-disk manifest), explicit field clearing in Settings, and uninstall.
pub fn merge_preference_fs_vars(
    vars: &mut HashMap<String, PathBuf>,
    store: &PluginStore,
    plugin_id: &str,
    preferences: &[PreferenceSpec],
) {
    vars.retain(|name, _| !name.starts_with("PREF_"));
    let (Ok(stored), Ok(grants)) = (
        store.load_stored_non_secret_preferences(plugin_id, preferences),
        store.load_dir_grants(plugin_id),
    ) else {
        return;
    };
    vars.extend(preference_fs_vars(preferences, &stored, &grants));
}

/// Resolution status of one `$PREF_...` filesystem root for Settings display.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginFsRootStatus {
    /// The variable name as declared in `permissions.fs_read` (without the `$`).
    pub variable: String,
    /// The preference key backing the variable, when one matches.
    pub preference_key: Option<String>,
    pub status: PluginFsRootStatusKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginFsRootStatusKind {
    /// Granted and valid: the canonical directory the host will allow reads under.
    Configured(PathBuf),
    /// No stored value yet.
    Unset,
    /// A stored value exists but no matching user-selection grant (never confirmed,
    /// legacy record, kind change, or the value changed outside Settings).
    AwaitingConfirmation,
    /// The granted value is not a usable directory.
    Invalid(String),
    /// A preference with this normalized name exists but is not a non-secret directory.
    NotDirectoryPreference,
    /// No preference normalizes to this variable name.
    UnknownVariable,
    /// Two directory preferences normalize to this name; neither is used.
    Ambiguous,
}

/// Compute the display status of every `$PREF_...` root declared in `fs_read`.
/// Pure function of the manifest, stored values, and grants; the host gathers those
/// inputs and Settings renders the result.
pub fn preference_fs_root_statuses(
    preferences: &[PreferenceSpec],
    fs_read: &[String],
    stored_values: &BTreeMap<String, Value>,
    grants: &BTreeMap<String, StoredDirGrant>,
) -> Vec<PluginFsRootStatus> {
    let mut statuses = Vec::new();
    for root in fs_read {
        let Some(rest) = root.strip_prefix("$PREF_") else {
            continue;
        };
        let end = rest.find(['/', '\\']).unwrap_or(rest.len());
        let variable = format!("PREF_{}", &rest[..end]);
        if rest[..end].is_empty() {
            continue;
        }
        // Candidate directory preferences normalizing to this variable name.
        let mut candidates: Vec<&PreferenceSpec> = preferences
            .iter()
            .filter(|preference| {
                preference.kind == PreferenceKind::Directory
                    && !preference.is_effective_secret()
                    && preference_fs_var_name(&preference.key).as_deref() == Some(variable.as_str())
            })
            .collect();
        let status = if candidates.len() > 1 {
            candidates.clear();
            PluginFsRootStatusKind::Ambiguous
        } else if let Some(preference) = candidates.first() {
            let key = preference.key.clone();
            let stored = stored_values.get(&key).and_then(Value::as_str);
            let grant = grants.get(&key);
            match (stored, grant) {
                (None, _) => PluginFsRootStatusKind::Unset,
                (Some(_), None) => PluginFsRootStatusKind::AwaitingConfirmation,
                (Some(value), Some(grant))
                    if grant.kind != "directory"
                        || grant.value != value
                        || grant.schema_hash != directory_preference_schema_hash(preference) =>
                {
                    PluginFsRootStatusKind::AwaitingConfirmation
                }
                (Some(value), Some(_)) => {
                    let trimmed = value.trim();
                    if trimmed.is_empty() {
                        PluginFsRootStatusKind::Unset
                    } else {
                        let path = Path::new(trimmed);
                        if !path.is_absolute() {
                            PluginFsRootStatusKind::Invalid("path is not absolute".to_owned())
                        } else {
                            match std::fs::canonicalize(path) {
                                Err(_) => PluginFsRootStatusKind::Invalid(
                                    "path does not exist".to_owned(),
                                ),
                                Ok(canonical) if !canonical.is_dir() => {
                                    PluginFsRootStatusKind::Invalid("not a directory".to_owned())
                                }
                                Ok(canonical) => PluginFsRootStatusKind::Configured(canonical),
                            }
                        }
                    }
                }
            }
        } else if preferences.iter().any(|preference| {
            preference_fs_var_name(&preference.key).as_deref() == Some(variable.as_str())
        }) {
            PluginFsRootStatusKind::NotDirectoryPreference
        } else {
            PluginFsRootStatusKind::UnknownVariable
        };
        let preference_key = candidates.first().map(|preference| preference.key.clone());
        statuses.push(PluginFsRootStatus {
            variable,
            preference_key,
            status,
        });
    }
    statuses
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginPaths {
    pub plugins_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub secrets_dir: PathBuf,
    pub index_dir: PathBuf,
    pub prefs_dir: PathBuf,
}

impl PluginPaths {
    #[allow(dead_code)]
    pub fn from_app_paths(paths: &crate::config::AppPaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone(),
            cache_dir: paths.plugin_cache_dir.clone(),
            secrets_dir: paths.plugin_secrets_dir.clone(),
            index_dir: paths.plugin_index_dir.clone(),
            prefs_dir: paths.plugin_prefs_dir.clone(),
        }
    }

    pub fn from_state_paths(paths: &crate::app::StatePaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone().unwrap_or_default(),
            cache_dir: paths.plugin_cache_dir.clone().unwrap_or_default(),
            secrets_dir: paths.plugin_secrets_dir.clone().unwrap_or_default(),
            index_dir: paths.plugin_index_dir.clone().unwrap_or_default(),
            prefs_dir: paths.plugin_prefs_dir.clone().unwrap_or_default(),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostRequest {
    Reload,
    RestartPlugin {
        plugin_id: String,
    },
    StopPlugin {
        plugin_id: String,
    },
    SetPluginKeepLoaded {
        plugin_id: String,
        keep_loaded: bool,
    },
    PreloadPlugin {
        plugin_id: String,
        command_id: Option<String>,
    },
    CommandOpen {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: CommandOpenParams,
    },
    CommandNoView {
        plugin_id: String,
        params: CommandNoViewParams,
    },
    CommandIndexSync {
        plugin_id: String,
        params: CommandIndexSyncParams,
    },
    EventSearchChanged {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        debounce: bool,
        params: SearchChangedParams,
    },
    EventLoadMore {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: LoadMoreParams,
    },
    EventSelectionChanged {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: SelectionChangedParams,
    },
    EventActionInvoked {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: ActionInvokedParams,
    },
    EventFormSubmitted {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: FormSubmittedParams,
    },
    EventNavPopped {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: NavPoppedParams,
    },
    EventReopened {
        plugin_id: String,
        session_id: u64,
        generation: u64,
        params: ReopenedParams,
    },
    ReapIdle,
    ShutdownAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostEvent {
    /// The plugin declared its capabilities during the handshake. Posted once
    /// per session spawn so the UI can adapt key handling (for example,
    /// plugins declaring `grid` keep Right arrow for navigation plugin-wide).
    Capabilities {
        plugin_id: String,
        capabilities: Vec<String>,
    },
    Frame {
        plugin_id: String,
        command_id: String,
        session_id: Option<u64>,
        generation: u64,
        frame: Box<RenderFrame>,
    },
    NoViewOutcome {
        plugin_id: String,
        command_id: String,
        outcome: CommandOutcome,
    },
    IndexReplaced {
        plugin_id: String,
        entries: Vec<IndexEntry>,
    },
    Error {
        plugin_id: String,
        session_id: Option<u64>,
        generation: u64,
        message: String,
    },
}

#[cfg(test)]
mod tests;
