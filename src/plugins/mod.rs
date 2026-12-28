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
    SearchChangedParams, SelectionChangedParams,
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
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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
mod keyword_tests {
    use super::*;
    use runecall_plugin_proto::manifest::{ExecutableSpec, PermissionsSpec, PluginManifest};
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn command(id: &str, keyword: Option<&str>, mode: CommandMode) -> CommandSpec {
        CommandSpec {
            id: id.into(),
            title: format!("Command {id}"),
            subtitle: None,
            mode,
            keyword: keyword.map(str::to_owned),
            keywords: Vec::new(),
            placeholder: None,
            icon: None,
            default_hotkey: None,
        }
    }

    fn plugin(id: &str, commands: Vec<CommandSpec>) -> DiscoveredPlugin {
        DiscoveredPlugin {
            manifest: PluginManifest {
                id: id.into(),
                name: format!("Plugin {id}"),
                version: "0.1.0".into(),
                protocol: runecall_plugin_proto::PROTOCOL_VERSION,
                description: "test".into(),
                author: "test".into(),
                homepage: None,
                icon: None,
                executable: ExecutableSpec::Single("plugin.exe".into()),
                commands,
                preferences: Vec::new(),
                permissions: PermissionsSpec::default(),
            },
            plugin_dir: PathBuf::from(format!("C:/plugins/{id}")),
            executable_path: PathBuf::from(format!("C:/plugins/{id}/plugin.exe")),
            is_dev: false,
        }
    }

    #[test]
    fn effective_keyword_honors_defaults_overrides_and_disable() {
        let none = BTreeMap::new();
        let search = command("search", Some("sp"), CommandMode::View);
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &none).as_deref(),
            Some("sp")
        );
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("sync", Some("sync"), CommandMode::NoView),
                &none,
                &none
            ),
            None
        );
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("index", None, CommandMode::Index),
                &none,
                &none
            ),
            None
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("music:search".to_owned(), "ste".to_owned());
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &overrides).as_deref(),
            Some("ste")
        );
        overrides.insert("music:search".to_owned(), String::new());
        assert_eq!(
            effective_plugin_keyword("music", &search, &none, &overrides),
            None,
            "empty override disables the default keyword"
        );
        for invalid in ["SP", "sp-", "-sp", "this-keyword-is-too-long", "s p"] {
            overrides.insert("music:search".to_owned(), invalid.to_owned());
            assert_eq!(
                effective_plugin_keyword("music", &search, &none, &overrides),
                None,
                "invalid override {invalid:?} must be rejected"
            );
        }
    }

    #[test]
    fn effective_keyword_rejects_builtin_custom_and_reserved_collisions() {
        let none = BTreeMap::new();
        for keyword in ["cb", "f", "sys", "settings", "snip", "web", "g"] {
            let command = command("search", Some(keyword), CommandMode::View);
            assert_eq!(
                effective_plugin_keyword("music", &command, &none, &none),
                None,
                "keyword {keyword:?} collides with a view or reserved keyword"
            );
        }
        let custom = BTreeMap::from([("system".to_owned(), "s".to_owned())]);
        let custom_command = command("search", Some("s"), CommandMode::View);
        assert_eq!(
            effective_plugin_keyword("music", &custom_command, &custom, &none),
            None,
            "custom view keyword must win"
        );
        let mut overrides = BTreeMap::new();
        overrides.insert("music:search".to_owned(), "snip".to_owned());
        assert_eq!(
            effective_plugin_keyword(
                "music",
                &command("search", Some("sp"), CommandMode::View),
                &none,
                &overrides
            ),
            None
        );
    }

    #[test]
    fn route_plugin_prefix_matches_view_commands_in_plugin_order() {
        let none = BTreeMap::new();
        let first = plugin(
            "first",
            vec![
                command("search", Some("sp"), CommandMode::View),
                command("refresh", Some("pv"), CommandMode::NoView),
            ],
        );
        let second = plugin(
            "second",
            vec![command("search", Some("sp"), CommandMode::View)],
        );
        let plugins = vec![first, second];

        let (found_plugin, found_command, rest) =
            route_plugin_prefix("sp daft punk", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "first");
        assert_eq!(found_command.id, "search");
        assert_eq!(rest, "daft punk");

        let (found_plugin, _, rest) =
            route_plugin_prefix("  SP   daftpunk ", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "first");
        assert_eq!(rest, "daftpunk ");

        let (_, _, rest) = route_plugin_prefix("sp ", &plugins, &none, &none).unwrap();
        assert_eq!(rest, "");
        assert!(route_plugin_prefix("sp", &plugins, &none, &none).is_none());
        assert!(route_plugin_prefix("spring", &plugins, &none, &none).is_none());
        assert!(
            route_plugin_prefix("pv daft", &plugins, &none, &none).is_none(),
            "no-view commands must not auto-enter the plugin view"
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("first:search".to_owned(), "st".to_owned());
        let (fallback_plugin, _, rest) =
            route_plugin_prefix("sp daft", &plugins, &none, &overrides).unwrap();
        assert_eq!(
            fallback_plugin.manifest.id, "second",
            "renaming the first plugin keyword lets the next matching plugin win"
        );
        assert_eq!(rest, "daft");
        let (first_plugin, _, rest) =
            route_plugin_prefix("st daft", &plugins, &none, &overrides).unwrap();
        assert_eq!(first_plugin.manifest.id, "first");
        assert_eq!(rest, "daft");
        overrides.insert("first:search".to_owned(), String::new());
        assert!(route_plugin_prefix("st daft", &plugins, &none, &overrides).is_none());
        assert_eq!(
            route_plugin_prefix("sp daft", &plugins, &none, &overrides)
                .unwrap()
                .0
                .manifest
                .id,
            "second"
        );

        let colliding_plugin = plugin(
            "bad",
            vec![command("search", Some("cb"), CommandMode::View)],
        );
        let colliding = vec![colliding_plugin];
        assert!(route_plugin_prefix("cb music", &colliding, &none, &none).is_none());
    }

    #[test]
    fn exact_plugin_keyword_matches_bare_view_commands_with_overrides() {
        let none = BTreeMap::new();
        let plugins = vec![plugin(
            "steam",
            vec![
                command("library", Some("ste"), CommandMode::View),
                command("open-steam", Some("os"), CommandMode::NoView),
                command("sync-library", None, CommandMode::Index),
            ],
        )];

        let (found_plugin, found_command, keyword) =
            exact_plugin_keyword("  STE ", &plugins, &none, &none).unwrap();
        assert_eq!(found_plugin.manifest.id, "steam");
        assert_eq!(found_command.id, "library");
        assert_eq!(keyword, "ste");

        assert!(exact_plugin_keyword("ste foo", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("   ", &plugins, &none, &none).is_none());
        assert!(exact_plugin_keyword("os", &plugins, &none, &none).is_none());

        let mut overrides = BTreeMap::new();
        overrides.insert("steam:library".to_owned(), "gm".to_owned());
        assert!(exact_plugin_keyword("ste", &plugins, &none, &overrides).is_none());
        let (_, _, keyword) = exact_plugin_keyword("gm", &plugins, &none, &overrides).unwrap();
        assert_eq!(keyword, "gm");

        overrides.insert("steam:library".to_owned(), String::new());
        assert!(exact_plugin_keyword("gm", &plugins, &none, &overrides).is_none());
        assert!(exact_plugin_keyword("ste", &plugins, &none, &overrides).is_none());

        let colliding = vec![plugin(
            "bad",
            vec![command("search", Some("cb"), CommandMode::View)],
        )];
        assert!(exact_plugin_keyword("cb", &colliding, &none, &none).is_none());

        let custom_view = BTreeMap::from([("system".to_owned(), "ste".to_owned())]);
        assert!(exact_plugin_keyword("ste", &plugins, &custom_view, &none).is_none());
    }

    #[test]
    fn effective_plugin_hotkey_honors_default_override_and_clear() {
        let mut cmd = command("search", Some("sp"), CommandMode::View);
        cmd.default_hotkey = Some("Alt+S".into());
        let none = BTreeMap::new();
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &none).as_deref(),
            Some("Alt+S")
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("spotify:search".to_owned(), " Ctrl+Shift+S ".to_owned());
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &overrides).as_deref(),
            Some("Ctrl+Shift+S")
        );

        overrides.insert("spotify:search".to_owned(), String::new());
        assert_eq!(
            effective_plugin_hotkey("spotify", &cmd, &overrides),
            None,
            "an explicit empty override clears a manifest default"
        );
        overrides.insert("spotify:search".to_owned(), "   ".into());
        assert_eq!(effective_plugin_hotkey("spotify", &cmd, &overrides), None);

        cmd.default_hotkey = Some("   ".into());
        assert_eq!(effective_plugin_hotkey("spotify", &cmd, &none), None);
    }

    #[test]
    fn primary_shortcuts_follow_manifest_order_with_distinct_command_owners() {
        let mut toggle = command("toggle", None, CommandMode::NoView);
        toggle.default_hotkey = Some("Alt+P".into());
        let mut search = command("search", Some("sp"), CommandMode::View);
        search.default_hotkey = Some("Alt+S".into());
        let connect = command("connect", Some("con"), CommandMode::View);
        let discovered = plugin("demo", vec![toggle, search, connect]);
        let none = BTreeMap::new();

        let shortcuts = primary_plugin_shortcuts(&discovered, &none, &none, &none);
        assert_eq!(
            shortcuts.keyword,
            Some(("search".to_owned(), "sp".to_owned())),
            "the first view keyword wins even when an earlier command has a hotkey"
        );
        assert_eq!(
            shortcuts.hotkey,
            Some(("toggle".to_owned(), "Alt+P".to_owned())),
            "the first hotkey of any mode wins independently of the keyword owner"
        );
    }

    #[test]
    fn primary_shortcuts_use_overrides_and_skip_cleared_or_invalid_values() {
        let mut toggle = command("toggle", None, CommandMode::NoView);
        toggle.default_hotkey = Some("Alt+P".into());
        let mut search = command("search", Some("sp"), CommandMode::View);
        search.default_hotkey = Some("Alt+S".into());
        let mut connect = command("connect", Some("con"), CommandMode::View);
        connect.default_hotkey = Some("Ctrl+Shift+C".into());
        let discovered = plugin("demo", vec![toggle, search, connect]);
        let none = BTreeMap::new();
        let mut keywords = BTreeMap::new();
        let mut hotkeys = BTreeMap::new();
        keywords.insert("demo:search".to_owned(), "music".to_owned());
        hotkeys.insert("demo:toggle".to_owned(), "Ctrl+Alt+P".to_owned());

        let overridden = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
        assert_eq!(
            overridden.keyword,
            Some(("search".to_owned(), "music".to_owned()))
        );
        assert_eq!(
            overridden.hotkey,
            Some(("toggle".to_owned(), "Ctrl+Alt+P".to_owned()))
        );

        keywords.insert("demo:search".to_owned(), String::new());
        hotkeys.insert("demo:toggle".to_owned(), String::new());
        let skipped = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
        assert_eq!(
            skipped.keyword,
            Some(("connect".to_owned(), "con".to_owned())),
            "an empty keyword override skips to the next view command"
        );
        assert_eq!(
            skipped.hotkey,
            Some(("search".to_owned(), "Alt+S".to_owned())),
            "an empty hotkey override skips to the next command"
        );

        keywords.insert("demo:connect".to_owned(), "NOT VALID".to_owned());
        hotkeys.insert("demo:search".to_owned(), String::new());
        hotkeys.insert("demo:connect".to_owned(), String::new());
        let cleared = primary_plugin_shortcuts(&discovered, &none, &keywords, &hotkeys);
        assert_eq!(cleared.keyword, None, "invalid overrides do not fall back");
        assert_eq!(cleared.hotkey, None);

        assert_eq!(
            primary_plugin_shortcuts(&plugin("empty", Vec::new()), &none, &none, &none),
            PrimaryPluginShortcuts::default()
        );
        assert_eq!(
            primary_plugin_shortcuts(
                &plugin("plain", vec![command("run", None, CommandMode::NoView)]),
                &none,
                &none,
                &none
            ),
            PrimaryPluginShortcuts::default()
        );
    }

    #[test]
    fn primary_shortcuts_skip_hotkeys_that_registration_would_reject() {
        let mut first = command("first", Some("aa"), CommandMode::View);
        first.default_hotkey = Some("Alt+".into());
        let mut second = command("second", Some("bb"), CommandMode::View);
        second.default_hotkey = Some("Alt+S".into());
        let discovered = plugin("demo", vec![first, second]);
        let none = BTreeMap::new();

        let shortcuts = primary_plugin_shortcuts(&discovered, &none, &none, &none);
        assert_eq!(
            shortcuts.hotkey,
            Some(("second".to_owned(), "Alt+S".to_owned())),
            "an incomplete manifest chord must not become the primary badge"
        );

        let mut overrides = BTreeMap::new();
        overrides.insert("demo:first".to_owned(), "Alt+".to_owned());
        let overridden = primary_plugin_shortcuts(&discovered, &none, &none, &overrides);
        assert_eq!(
            overridden.hotkey,
            Some(("second".to_owned(), "Alt+S".to_owned())),
            "an invalid override must skip to the next registrable chord"
        );

        overrides.insert("demo:second".to_owned(), "not a chord".to_owned());
        assert_eq!(
            primary_plugin_shortcuts(&discovered, &none, &none, &overrides).hotkey,
            None,
            "no badge is shown when every effective chord is invalid"
        );
    }
}

#[cfg(test)]
mod preference_fs_var_tests {
    use super::*;
    use serde_json::json;

    fn pref(key: &str, kind: PreferenceKind, secret: bool) -> PreferenceSpec {
        PreferenceSpec {
            key: key.into(),
            title: format!("Title {key}"),
            description: None,
            kind,
            required: false,
            secret,
            default: None,
            options: Vec::new(),
        }
    }

    /// Grant bound to the preference's current schema: the state left behind by an
    /// explicit user selection in Settings.
    fn grant_for(preference: &PreferenceSpec, value: &str) -> StoredDirGrant {
        StoredDirGrant {
            kind: "directory".to_owned(),
            value: value.to_owned(),
            schema_hash: directory_preference_schema_hash(preference),
        }
    }

    /// Grant with an arbitrary schema hash: stale or legacy records.
    fn grant_with_hash(value: &str, schema_hash: &str) -> StoredDirGrant {
        StoredDirGrant {
            kind: "directory".to_owned(),
            value: value.to_owned(),
            schema_hash: schema_hash.to_owned(),
        }
    }

    fn test_paths(dir: &Path) -> PluginPaths {
        PluginPaths {
            plugins_dir: dir.join("plugins"),
            cache_dir: dir.join("plugin-cache"),
            secrets_dir: dir.join("plugin-secrets"),
            index_dir: dir.join("plugin-index"),
            prefs_dir: dir.join("plugin-prefs"),
        }
    }

    #[test]
    fn preference_fs_var_name_normalizes_deterministically() {
        assert_eq!(
            preference_fs_var_name("vault_path").as_deref(),
            Some("PREF_VAULT_PATH")
        );
        assert_eq!(
            preference_fs_var_name("vault-path").as_deref(),
            Some("PREF_VAULT_PATH")
        );
        assert_eq!(
            preference_fs_var_name("vault2").as_deref(),
            Some("PREF_VAULT2")
        );
        assert_eq!(
            preference_fs_var_name("Vault_Path").as_deref(),
            Some("PREF_VAULT_PATH")
        );
        assert_eq!(preference_fs_var_name(""), None);
        assert_eq!(preference_fs_var_name("   "), None);
        assert_eq!(preference_fs_var_name("___"), None);
        assert_eq!(preference_fs_var_name(&"a".repeat(65)), None);
    }

    #[test]
    fn preference_fs_vars_require_matching_user_selection_grant() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let canonical = std::fs::canonicalize(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);

        // Stored value without any grant: no variable (legacy records fail closed).
        assert!(preference_fs_vars(&preferences, &stored, &BTreeMap::new()).is_empty());
        // Grant recorded for a different kind: no variable.
        let wrong_kind = BTreeMap::from([(
            "vault_path".to_owned(),
            StoredDirGrant {
                kind: "text".to_owned(),
                value: vault_text.clone(),
                schema_hash: directory_preference_schema_hash(&preferences[0]),
            },
        )]);
        assert!(preference_fs_vars(&preferences, &stored, &wrong_kind).is_empty());
        // Grant for a different value (value changed outside Settings): no variable.
        let mismatched = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], "C:/elsewhere"),
        )]);
        assert!(preference_fs_vars(&preferences, &stored, &mismatched).is_empty());
        // Grant bound to a different manifest schema (kind/secret/default changed
        // since consent): no variable, even when the value still matches.
        let stale_schema = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_with_hash(&vault_text, "stale-schema-hash"),
        )]);
        assert!(
            preference_fs_vars(&preferences, &stored, &stale_schema).is_empty(),
            "a grant whose schema hash no longer matches must not define a variable"
        );
        // Legacy grant records predating schema binding (empty hash) fail closed.
        let legacy = BTreeMap::from([("vault_path".to_owned(), grant_with_hash(&vault_text, ""))]);
        assert!(
            preference_fs_vars(&preferences, &stored, &legacy).is_empty(),
            "grants without a schema hash must fail closed"
        );
        // Grant without a stored value: no variable.
        let grants = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], &vault_text),
        )]);
        assert!(
            preference_fs_vars(&preferences, &BTreeMap::new(), &grants).is_empty(),
            "a grant alone must not define a variable without a stored value"
        );
        // Matching grant + stored value: the variable is defined.
        let vars = preference_fs_vars(&preferences, &stored, &grants);
        assert_eq!(vars.get("PREF_VAULT_PATH"), Some(&canonical));
    }

    #[test]
    fn preference_fs_vars_injects_only_non_secret_directory_preferences() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let canonical = std::fs::canonicalize(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let preferences = vec![
            pref("vault_path", PreferenceKind::Directory, false),
            pref("vault_name", PreferenceKind::Text, false),
            pref("token", PreferenceKind::Password, false),
            pref("secret_dir", PreferenceKind::Directory, true),
            pref("enabled", PreferenceKind::Checkbox, false),
            pref("market", PreferenceKind::Dropdown, false),
            pref("icon_file", PreferenceKind::File, false),
        ];
        let stored = BTreeMap::from([
            ("vault_path".to_owned(), json!(vault_text.clone())),
            ("vault_name".to_owned(), json!(vault_text.clone())),
            ("token".to_owned(), json!(vault_text.clone())),
            ("secret_dir".to_owned(), json!(vault_text.clone())),
            ("enabled".to_owned(), json!(true)),
            ("market".to_owned(), json!("US")),
            ("icon_file".to_owned(), json!(vault_text.clone())),
        ]);
        // Grants exist for every key, but only the non-secret directory kind qualifies.
        let grants: BTreeMap<String, StoredDirGrant> = preferences
            .iter()
            .map(|preference| (preference.key.clone(), grant_for(preference, &vault_text)))
            .collect();
        let vars = preference_fs_vars(&preferences, &stored, &grants);
        assert_eq!(
            vars.len(),
            1,
            "only the directory preference becomes a root"
        );
        assert_eq!(vars.get("PREF_VAULT_PATH"), Some(&canonical));
        for absent in [
            "PREF_VAULT_NAME",
            "PREF_TOKEN",
            "PREF_SECRET_DIR",
            "PREF_ENABLED",
            "PREF_MARKET",
            "PREF_ICON_FILE",
        ] {
            assert!(!vars.contains_key(absent), "{absent} must not be defined");
        }
    }

    #[test]
    fn preference_fs_vars_fail_closed_on_unset_empty_and_invalid_values() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "x").unwrap();
        let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];

        // Unset preference (no stored value) must not define a variable, even with a grant.
        let grants = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], "C:/vault"),
        )]);
        assert!(preference_fs_vars(&preferences, &BTreeMap::new(), &grants).is_empty());

        let bad_values = [
            json!(""),
            json!("   "),
            json!("relative/path"),
            json!("./relative"),
            json!("../relative"),
            json!(dir.path().join("missing").display().to_string()),
            json!(file.display().to_string()),
            json!(42),
            json!(true),
            json!(null),
            json!(["list"]),
        ];
        for bad in bad_values {
            let text = bad.as_str().unwrap_or_default().to_owned();
            let stored = BTreeMap::from([("vault_path".to_owned(), bad.clone())]);
            let grants =
                BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &text))]);
            assert!(
                preference_fs_vars(&preferences, &stored, &grants).is_empty(),
                "value {bad} must not define a variable"
            );
        }

        let vault_text = vault.display().to_string();
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);
        let grants = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], &vault_text),
        )]);
        assert_eq!(preference_fs_vars(&preferences, &stored, &grants).len(), 1);
    }

    #[test]
    fn preference_fs_vars_skip_normalization_collisions() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a");
        let b = dir.path().join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let preferences = vec![
            pref("vault_path", PreferenceKind::Directory, false),
            pref("vault-path", PreferenceKind::Directory, false),
            pref("other", PreferenceKind::Directory, false),
        ];
        let a_text = a.display().to_string();
        let b_text = b.display().to_string();
        let stored = BTreeMap::from([
            ("vault_path".to_owned(), json!(a_text.clone())),
            ("vault-path".to_owned(), json!(b_text.clone())),
            ("other".to_owned(), json!(a_text.clone())),
        ]);
        let grants: BTreeMap<String, StoredDirGrant> = preferences
            .iter()
            .map(|preference| {
                let value = if preference.key == "vault-path" {
                    b_text.clone()
                } else {
                    a_text.clone()
                };
                (preference.key.clone(), grant_for(preference, &value))
            })
            .collect();
        let vars = preference_fs_vars(&preferences, &stored, &grants);
        assert!(
            !vars.contains_key("PREF_VAULT_PATH"),
            "colliding names must fail closed instead of overwriting one root"
        );
        assert_eq!(
            vars.get("PREF_OTHER"),
            Some(&std::fs::canonicalize(&a).unwrap())
        );

        // Collisions count candidate keys, not set values: one unset side still skips.
        let partial = BTreeMap::from([("vault_path".to_owned(), json!(a_text.clone()))]);
        let partial_grants =
            BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &a_text))]);
        assert!(
            preference_fs_vars(&preferences[..2], &partial, &partial_grants).is_empty(),
            "a colliding name is skipped even when only one side has a value"
        );
    }

    #[test]
    fn preference_fs_vars_bind_grants_to_the_manifest_schema() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);

        let v1 = pref("vault_path", PreferenceKind::Directory, false);
        let grants = BTreeMap::from([("vault_path".to_owned(), grant_for(&v1, &vault_text))]);
        assert_eq!(
            preference_fs_vars(std::slice::from_ref(&v1), &stored, &grants).len(),
            1,
            "grant bound to the current schema injects"
        );

        // Kind change (directory -> text): the kind filter already excludes it.
        let v2_text = pref("vault_path", PreferenceKind::Text, false);
        assert!(preference_fs_vars(&[v2_text], &stored, &grants).is_empty());

        // Secret-flag change while still a directory: hash mismatch fails closed.
        let v2_secret = pref("vault_path", PreferenceKind::Directory, true);
        assert!(
            preference_fs_vars(&[v2_secret], &stored, &grants).is_empty(),
            "a secret-flag change must invalidate the prior grant"
        );

        // Default change: hash mismatch fails closed.
        let mut v2_default = pref("vault_path", PreferenceKind::Directory, false);
        v2_default.default = Some(json!(vault_text.clone()));
        assert!(
            preference_fs_vars(&[v2_default], &stored, &grants).is_empty(),
            "a default change must invalidate the prior grant"
        );

        // Key rename: the grant is keyed by the old key and never applies.
        let v2_renamed = pref("vault_root", PreferenceKind::Directory, false);
        assert!(preference_fs_vars(&[v2_renamed], &stored, &grants).is_empty());

        // The schema hash is deterministic and sensitive to every security-relevant
        // field, so an identical schema re-derives the same hash.
        assert_eq!(
            directory_preference_schema_hash(&v1),
            directory_preference_schema_hash(&pref("vault_path", PreferenceKind::Directory, false))
        );
        assert_ne!(
            directory_preference_schema_hash(&v1),
            directory_preference_schema_hash(&pref("vault_path", PreferenceKind::Directory, true))
        );
    }

    #[test]
    fn merge_preference_fs_vars_reads_fresh_grants_and_replaces_pref_keys() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(dir.path()));
        let vault_a = dir.path().join("vault-a");
        let vault_b = dir.path().join("vault-b");
        std::fs::create_dir_all(&vault_a).unwrap();
        std::fs::create_dir_all(&vault_b).unwrap();
        let preferences = vec![pref("vault_path", PreferenceKind::Directory, false)];
        let schema_hash = directory_preference_schema_hash(&preferences[0]);
        let a_text = vault_a.display().to_string();
        let b_text = vault_b.display().to_string();

        // Stored value without a grant: nothing is injected.
        store
            .prefs_set("sample-plugin", "vault_path", json!(a_text.clone()))
            .unwrap();
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert!(vars.is_empty(), "no grant means no variable");

        // Explicit user selection (stored value + matching grant): injected.
        store
            .dir_grant_set("sample-plugin", "vault_path", &a_text, &schema_hash)
            .unwrap();
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert_eq!(
            vars.get("PREF_VAULT_PATH"),
            Some(&std::fs::canonicalize(&vault_a).unwrap())
        );

        // Preference edits apply to the next merge without any cache or restart.
        store
            .prefs_set("sample-plugin", "vault_path", json!(b_text.clone()))
            .unwrap();
        store
            .dir_grant_set("sample-plugin", "vault_path", &b_text, &schema_hash)
            .unwrap();
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert_eq!(
            vars.get("PREF_VAULT_PATH"),
            Some(&std::fs::canonicalize(&vault_b).unwrap())
        );

        // Stale PREF_* entries are replaced, never trusted; other keys are untouched.
        let sentinel = PathBuf::from("sentinel");
        let mut vars = HashMap::from([
            ("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale")),
            ("HOME".to_owned(), sentinel.clone()),
        ]);
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert_eq!(
            vars.get("PREF_VAULT_PATH"),
            Some(&std::fs::canonicalize(&vault_b).unwrap()),
            "stale preference roots must be replaced with the fresh resolution"
        );
        assert_eq!(vars.get("HOME"), Some(&sentinel));

        // Revoking the grant (clearing the field) fails closed again.
        store
            .dir_grant_delete("sample-plugin", "vault_path")
            .unwrap();
        let mut vars = HashMap::from([("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale"))]);
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert!(
            !vars.contains_key("PREF_VAULT_PATH"),
            "revoked grants must remove the variable, including stale entries"
        );

        // Store errors fail closed and leave no PREF_* variables behind.
        let mut vars = HashMap::from([("PREF_VAULT_PATH".to_owned(), PathBuf::from("stale"))]);
        merge_preference_fs_vars(&mut vars, &store, "../evil", &preferences);
        assert!(vars.is_empty());
    }

    #[test]
    fn merge_preference_fs_vars_defaults_and_untouched_saves_never_grant() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(dir.path()));
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let mut preference = pref("vault_path", PreferenceKind::Directory, false);
        preference.default = Some(json!(vault_text.clone()));
        let preferences = vec![preference];

        // Author default alone: no stored value, no grant, no variable.
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert!(
            vars.is_empty(),
            "a manifest default alone must not grant a root"
        );

        // Simulate an untouched Settings save: the host persists the draft-or-default
        // value for every key, but records no grant because the user never edited the
        // field. The laundered default must still not become a root.
        store
            .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
            .unwrap();
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert!(
            vars.is_empty(),
            "a default laundered into the stored prefs by an untouched save must not grant a root"
        );

        // Only an explicit edit + save (stored value + matching grant) grants the root.
        store
            .dir_grant_set(
                "sample-plugin",
                "vault_path",
                &vault_text,
                &directory_preference_schema_hash(&preferences[0]),
            )
            .unwrap();
        let mut vars = HashMap::new();
        merge_preference_fs_vars(&mut vars, &store, "sample-plugin", &preferences);
        assert_eq!(
            vars.get("PREF_VAULT_PATH"),
            Some(&std::fs::canonicalize(&vault).unwrap())
        );
    }

    #[test]
    fn merge_preference_fs_vars_fails_closed_in_memory_without_destroying_grants() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(dir.path()));
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let v1 = pref("vault_path", PreferenceKind::Directory, false);
        let v1_hash = directory_preference_schema_hash(&v1);
        store
            .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
            .unwrap();
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
            .unwrap();

        let merge = |preferences: &[PreferenceSpec]| {
            let mut vars = HashMap::new();
            merge_preference_fs_vars(&mut vars, &store, "sample-plugin", preferences);
            vars
        };
        assert_eq!(
            merge(std::slice::from_ref(&v1)).len(),
            1,
            "v1 grant injects"
        );

        // directory -> text: the check fails closed in memory, but the grant is NOT
        // destroyed: permission checks never write to the store, because the caller's
        // slice may be a stale snapshot (see the stale-snapshot regression below).
        let v2_text = pref("vault_path", PreferenceKind::Text, false);
        assert!(merge(std::slice::from_ref(&v2_text)).is_empty());
        assert_eq!(
            store.load_dir_grants("sample-plugin").unwrap().len(),
            1,
            "a check under a changed schema must not delete the grant"
        );

        // Persistent revocation happens only where the manifest is authoritative:
        // revoke_stale_dir_grants, called by AppState::reload_plugins with the
        // on-disk manifest at startup and after every install/update. Modeling that
        // reload under v2 revokes the grant...
        assert!(
            store
                .revoke_stale_dir_grants("sample-plugin", std::slice::from_ref(&v2_text))
                .unwrap()
        );
        assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());

        // ...so the directory -> text -> directory round trip stays closed even
        // though checks themselves never delete anything.
        assert!(
            merge(std::slice::from_ref(&v1)).is_empty(),
            "a directory -> text -> directory round trip across a reload must not reactivate the old grant"
        );

        // A fresh explicit selection under the restored schema grants again.
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
            .unwrap();
        assert_eq!(
            merge(std::slice::from_ref(&v1)).len(),
            1,
            "fresh selection re-grants"
        );

        // Secret-flag change: check fails closed in memory, grant survives the check,
        // and the reload path revokes it; flipping back does not reactivate.
        let v2_secret = pref("vault_path", PreferenceKind::Directory, true);
        assert!(merge(std::slice::from_ref(&v2_secret)).is_empty());
        assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
        assert!(
            store
                .revoke_stale_dir_grants("sample-plugin", &[v2_secret])
                .unwrap()
        );
        assert!(
            merge(std::slice::from_ref(&v1)).is_empty(),
            "a secret-flag round trip across a reload must not reactivate the old grant"
        );

        // Default change behaves the same way.
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
            .unwrap();
        let mut v2_default = v1.clone();
        v2_default.default = Some(json!("C:/author-default"));
        assert!(merge(std::slice::from_ref(&v2_default)).is_empty());
        assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
        assert!(
            store
                .revoke_stale_dir_grants("sample-plugin", &[v2_default])
                .unwrap()
        );
        assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());

        // Preference removed from the manifest: check fails closed, reload revokes
        // the orphaned grant.
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &v1_hash)
            .unwrap();
        assert!(merge(&[]).is_empty());
        assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);
        assert!(store.revoke_stale_dir_grants("sample-plugin", &[]).unwrap());
        assert!(
            store.load_dir_grants("sample-plugin").unwrap().is_empty(),
            "grants for preferences absent from the manifest must be revoked at reload"
        );
    }

    #[test]
    fn merge_preference_fs_vars_stale_snapshot_cannot_destroy_newer_grant() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(dir.path()));
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let vault_text = vault.display().to_string();
        store
            .prefs_set("sample-plugin", "vault_path", json!(vault_text.clone()))
            .unwrap();

        // M1: original manifest. M2: same preference with a changed default (an
        // approved update). The user re-consented under M2, so the on-disk grant is
        // bound to the M2 schema hash.
        let m1 = pref("vault_path", PreferenceKind::Directory, false);
        let mut m2 = m1.clone();
        m2.default = Some(json!("C:/new-author-default"));
        let m2_hash = directory_preference_schema_hash(&m2);
        assert_ne!(directory_preference_schema_hash(&m1), m2_hash);
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &m2_hash)
            .unwrap();

        let merge = |preferences: &[PreferenceSpec]| {
            let mut vars = HashMap::new();
            merge_preference_fs_vars(&mut vars, &store, "sample-plugin", preferences);
            vars
        };

        // An old queued request carrying the M1 snapshot executes after the M2
        // re-consent (the round-4 L-1 repro). The check fails closed in memory
        // (hash mismatch against M1) but must NOT delete the fresh M2-bound grant.
        assert!(
            merge(std::slice::from_ref(&m1)).is_empty(),
            "a stale M1 snapshot must not inject the M2-bound root"
        );
        let grants = store.load_dir_grants("sample-plugin").unwrap();
        assert_eq!(
            grants
                .get("vault_path")
                .map(|grant| grant.schema_hash.as_str()),
            Some(m2_hash.as_str()),
            "the fresh M2-bound grant must survive a stale-snapshot check"
        );

        // A request carrying the current M2 snapshot resolves the root normally.
        assert_eq!(merge(std::slice::from_ref(&m2)).len(), 1);

        // Concurrent re-consent case: a new grant recorded between two stale-slice
        // checks (modeling a Confirm access racing a check) is never removed, because
        // checks perform no store writes at all.
        let m3_hash = {
            let mut m3 = m2.clone();
            m3.default = Some(json!("C:/newer-author-default"));
            directory_preference_schema_hash(&m3)
        };
        store
            .dir_grant_set("sample-plugin", "vault_path", &vault_text, &m3_hash)
            .unwrap();
        assert!(merge(std::slice::from_ref(&m1)).is_empty());
        assert!(merge(std::slice::from_ref(&m2)).is_empty());
        let grants = store.load_dir_grants("sample-plugin").unwrap();
        assert_eq!(
            grants
                .get("vault_path")
                .map(|grant| grant.schema_hash.as_str()),
            Some(m3_hash.as_str()),
            "a re-consent recorded between checks must survive subsequent stale-slice checks"
        );
    }

    #[test]
    fn store_revoke_stale_dir_grants_only_removes_stale_records() {
        let dir = tempfile::tempdir().unwrap();
        let store = PluginStore::new(test_paths(dir.path()));
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let current = pref("vault_path", PreferenceKind::Directory, false);
        let other = pref("other_dir", PreferenceKind::Directory, false);
        store
            .dir_grant_set(
                "sample-plugin",
                "vault_path",
                &vault_text,
                &directory_preference_schema_hash(&current),
            )
            .unwrap();
        store
            .dir_grant_set("sample-plugin", "other_dir", &vault_text, "stale-hash")
            .unwrap();
        store
            .dir_grant_set("sample-plugin", "removed_key", &vault_text, "any-hash")
            .unwrap();

        // Revoking with the current schema keeps the matching grant and removes the
        // hash-mismatched and orphaned ones.
        let revoked = store
            .revoke_stale_dir_grants("sample-plugin", &[current.clone(), other.clone()])
            .unwrap();
        assert!(revoked);
        let grants = store.load_dir_grants("sample-plugin").unwrap();
        assert_eq!(grants.len(), 1);
        assert!(grants.contains_key("vault_path"));

        // A second pass is a no-op.
        let revoked = store
            .revoke_stale_dir_grants("sample-plugin", &[current.clone(), other.clone()])
            .unwrap();
        assert!(!revoked);
        assert_eq!(store.load_dir_grants("sample-plugin").unwrap().len(), 1);

        // A kind change revokes the previously matching grant.
        let as_text = pref("vault_path", PreferenceKind::Text, false);
        let revoked = store
            .revoke_stale_dir_grants("sample-plugin", &[as_text, other])
            .unwrap();
        assert!(revoked);
        assert!(store.load_dir_grants("sample-plugin").unwrap().is_empty());
    }

    #[test]
    fn preference_fs_root_statuses_report_every_state() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let canonical = std::fs::canonicalize(&vault).unwrap();
        let vault_text = vault.display().to_string();
        let file = dir.path().join("file.txt");
        std::fs::write(&file, "x").unwrap();

        let preferences = vec![
            pref("vault_path", PreferenceKind::Directory, false),
            pref("vault_name", PreferenceKind::Text, false),
            pref("dup_a", PreferenceKind::Directory, false),
            pref("dup-a", PreferenceKind::Directory, false),
        ];
        let fs_read = vec![
            "$PREF_VAULT_PATH".to_owned(),
            "$PREF_VAULT_NAME".to_owned(),
            "$PREF_MISSING".to_owned(),
            "$PREF_DUP_A".to_owned(),
            "$HOME".to_owned(),
        ];

        // Unset: no stored value.
        let statuses =
            preference_fs_root_statuses(&preferences, &fs_read, &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(statuses.len(), 4, "non-PREF roots are skipped");
        assert_eq!(statuses[0].variable, "PREF_VAULT_PATH");
        assert_eq!(statuses[0].status, PluginFsRootStatusKind::Unset);
        assert_eq!(
            statuses[1].status,
            PluginFsRootStatusKind::NotDirectoryPreference
        );
        assert_eq!(statuses[2].status, PluginFsRootStatusKind::UnknownVariable);
        assert_eq!(statuses[3].status, PluginFsRootStatusKind::Ambiguous);

        // Stored value without grant: awaiting confirmation.
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(vault_text.clone()))]);
        let statuses =
            preference_fs_root_statuses(&preferences, &fs_read, &stored, &BTreeMap::new());
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::AwaitingConfirmation
        );

        // Grant mismatch (value changed outside Settings): awaiting confirmation.
        let mismatched = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], "C:/other"),
        )]);
        let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &mismatched);
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::AwaitingConfirmation
        );

        // Grant bound to a stale schema (kind/secret/default changed since consent):
        // awaiting confirmation, so Settings offers re-consent instead of showing the
        // old grant as configured.
        let stale_schema = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_with_hash(&vault_text, "stale-schema-hash"),
        )]);
        let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &stale_schema);
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::AwaitingConfirmation,
            "a schema-stale grant must surface as awaiting confirmation"
        );

        // Matching grant with a valid directory: configured with the canonical path.
        let grants = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], &vault_text),
        )]);
        let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::Configured(canonical)
        );
        assert_eq!(statuses[0].preference_key.as_deref(), Some("vault_path"));

        // Invalid values are reported with a reason (paths chosen to behave the same
        // on Windows and Linux).
        let missing_text = dir.path().join("definitely-missing").display().to_string();
        for (value, expected) in [
            ("relative/path".to_owned(), "path is not absolute"),
            (missing_text, "path does not exist"),
        ] {
            let stored = BTreeMap::from([("vault_path".to_owned(), json!(value.clone()))]);
            let grants =
                BTreeMap::from([("vault_path".to_owned(), grant_for(&preferences[0], &value))]);
            let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
            assert_eq!(
                statuses[0].status,
                PluginFsRootStatusKind::Invalid(expected.to_owned()),
                "value {value}"
            );
        }
        let file_text = file.display().to_string();
        let stored = BTreeMap::from([("vault_path".to_owned(), json!(file_text.clone()))]);
        let grants = BTreeMap::from([(
            "vault_path".to_owned(),
            grant_for(&preferences[0], &file_text),
        )]);
        let statuses = preference_fs_root_statuses(&preferences, &fs_read, &stored, &grants);
        assert_eq!(
            statuses[0].status,
            PluginFsRootStatusKind::Invalid("not a directory".to_owned())
        );
    }
}
