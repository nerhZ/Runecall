use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

use runecall_plugin_proto::manifest::PermissionsSpec;
use url::Url;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermissionError(pub String);

impl fmt::Display for PermissionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for PermissionError {}

fn denied(message: impl Into<String>) -> PermissionError {
    PermissionError(message.into())
}

fn host_matches(allowed: &str, host: &str) -> bool {
    let allowed = allowed.to_ascii_lowercase();
    if let Some(domain) = allowed.strip_prefix("*.") {
        host != domain
            && host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1)
    } else {
        host == allowed
    }
}

pub fn check_network_url(perms: &PermissionsSpec, raw_url: &str) -> Result<Url, PermissionError> {
    let url = Url::parse(raw_url).map_err(|err| denied(format!("invalid URL: {err}")))?;
    if url.scheme() != "https" {
        return Err(denied("only https:// URLs are permitted"));
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(denied("URLs with embedded userinfo are not permitted"));
    }
    let Some(host) = url.host_str() else {
        return Err(denied("URL has no host"));
    };
    let host = host.to_ascii_lowercase();
    if perms
        .network
        .iter()
        .any(|allowed| host_matches(allowed, &host))
    {
        Ok(url)
    } else {
        Err(denied(format!(
            "host '{host}' is not allowed by permissions.network"
        )))
    }
}

pub fn check_open_uri(perms: &PermissionsSpec, uri: &str) -> Result<(), PermissionError> {
    if uri.is_empty() {
        return Err(denied("URI must not be empty"));
    }
    if uri.chars().any(char::is_control) {
        return Err(denied("URI contains control characters"));
    }
    let Some((scheme, _)) = uri.split_once(':') else {
        return Err(denied("URI has no scheme"));
    };
    if scheme.is_empty() || scheme != scheme.to_ascii_lowercase() {
        return Err(denied("URI scheme must be lowercase"));
    }
    if perms.open_uri.iter().any(|allowed| allowed == scheme) {
        Ok(())
    } else {
        Err(denied(format!(
            "URI scheme '{scheme}' is not allowed by permissions.open_uri"
        )))
    }
}

pub fn check_oauth_provider(
    perms: &PermissionsSpec,
    provider: &str,
) -> Result<(), PermissionError> {
    if perms.oauth.iter().any(|allowed| allowed == provider) {
        Ok(())
    } else {
        Err(denied(format!(
            "OAuth provider '{provider}' is not allowed by permissions.oauth"
        )))
    }
}

pub fn check_clipboard(perms: &PermissionsSpec) -> Result<(), PermissionError> {
    if perms.clipboard {
        Ok(())
    } else {
        Err(denied(
            "clipboard access is not allowed by permissions.clipboard",
        ))
    }
}

pub(crate) fn expand_vars(input: &str, vars: &HashMap<String, PathBuf>) -> Option<PathBuf> {
    if let Some(rest) = input.strip_prefix('$') {
        let end = rest.find(['/', '\\']).unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() {
            return None;
        }
        let base = vars.get(name)?;
        let suffix = rest[end..].trim_start_matches(['/', '\\']);
        if suffix.is_empty() {
            Some(base.clone())
        } else {
            Some(crate::plugins::join_relative_normalized(base, suffix))
        }
    } else {
        Some(PathBuf::from(input))
    }
}

fn expand_fs_roots(root: &str, vars: &HashMap<String, PathBuf>) -> Vec<PathBuf> {
    match root.trim() {
        "$STEAM_LIBRARIES" => steam_library_roots(vars),
        "$OBSIDIAN_VAULTS" => obsidian_vault_roots(vars),
        _ => expand_vars(root, vars).into_iter().collect(),
    }
}

fn steam_library_roots(vars: &HashMap<String, PathBuf>) -> Vec<PathBuf> {
    let Some(steam_dir) = vars.get("STEAM_DIR") else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(steam_dir.join("steamapps").join("libraryfolders.vdf"))
    else {
        return Vec::new();
    };
    parse_steam_library_paths(&text)
        .into_iter()
        .filter(|path| path.is_absolute())
        .collect()
}

/// Candidate locations of Obsidian's `obsidian.json` vault registry, in
/// priority order: Windows `%APPDATA%\Obsidian`, Linux `~/.config/obsidian`,
/// macOS `~/Library/Application Support/obsidian`.
fn obsidian_config_candidates(vars: &HashMap<String, PathBuf>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(appdata) = vars.get("APPDATA") {
        candidates.push(appdata.join("Obsidian").join("obsidian.json"));
    }
    if let Some(home) = vars.get("HOME") {
        candidates.push(home.join(".config").join("obsidian").join("obsidian.json"));
        candidates.push(
            home.join("Library")
                .join("Application Support")
                .join("obsidian")
                .join("obsidian.json"),
        );
    }
    candidates
}

/// Resolves the multi-root `$OBSIDIAN_VAULTS` variable to every vault
/// registered in Obsidian's own `obsidian.json`, so plugins can read vaults
/// without the user typing a path. Only absolute paths to directories that
/// contain a `.obsidian` folder qualify, so a hand-edited or corrupted
/// registry cannot widen access to arbitrary locations.
fn obsidian_vault_roots(vars: &HashMap<String, PathBuf>) -> Vec<PathBuf> {
    for candidate in obsidian_config_candidates(vars) {
        let Ok(text) = std::fs::read_to_string(&candidate) else {
            continue;
        };
        let paths = parse_obsidian_vault_paths(&text)
            .into_iter()
            .filter(|path| path.is_absolute() && path.join(".obsidian").is_dir())
            .collect::<Vec<_>>();
        if !paths.is_empty() {
            return paths;
        }
    }
    Vec::new()
}

/// Extracts the vault `path` strings from an Obsidian `obsidian.json`
/// registry of the shape `{"vaults": {"<id>": {"path": "...", ...}}}`.
/// Pure parsing only; existence and `.obsidian` marker checks happen in
/// [`obsidian_vault_roots`].
fn parse_obsidian_vault_paths(text: &str) -> Vec<PathBuf> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Vec::new();
    };
    let Some(vaults) = value.get("vaults").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = vaults
        .values()
        .filter_map(|entry| entry.get("path").and_then(|p| p.as_str()))
        .map(PathBuf::from)
        .collect();
    paths.sort();
    paths.dedup();
    paths
}

#[derive(Debug, PartialEq, Eq)]
enum VdfToken {
    Str(String),
    Open,
    Close,
}

fn vdf_tokens(text: &str) -> Vec<VdfToken> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => {
                let mut value = String::new();
                while let Some(next) = chars.next() {
                    match next {
                        '\\' => match chars.next() {
                            Some('\\') => value.push('\\'),
                            Some('"') => value.push('"'),
                            Some('n') => value.push('\n'),
                            Some('t') => value.push('\t'),
                            Some(other) => {
                                value.push('\\');
                                value.push(other);
                            }
                            None => break,
                        },
                        '"' => break,
                        other => value.push(other),
                    }
                }
                tokens.push(VdfToken::Str(value));
            }
            '{' => tokens.push(VdfToken::Open),
            '}' => tokens.push(VdfToken::Close),
            '/' if chars.peek() == Some(&'/') => {
                for next in chars.by_ref() {
                    if next == '\n' {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    tokens
}

fn parse_steam_library_paths(text: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut tokens = vdf_tokens(text).into_iter();
    while let Some(token) = tokens.next() {
        let VdfToken::Str(key) = token else {
            continue;
        };
        match tokens.next() {
            Some(VdfToken::Open) if key.eq_ignore_ascii_case("libraryfolders") => {
                collect_library_folder_entries(&mut tokens, &mut paths, true);
            }
            Some(VdfToken::Open) => skip_vdf_object(&mut tokens),
            Some(VdfToken::Str(_)) => {}
            Some(VdfToken::Close) | None => break,
        }
    }
    paths
}

fn skip_vdf_object(tokens: &mut std::vec::IntoIter<VdfToken>) {
    let mut depth = 1_usize;
    for token in tokens.by_ref() {
        match token {
            VdfToken::Open => depth += 1,
            VdfToken::Close => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    break;
                }
            }
            VdfToken::Str(_) => {}
        }
    }
}

fn collect_library_folder_entries(
    tokens: &mut std::vec::IntoIter<VdfToken>,
    paths: &mut Vec<PathBuf>,
    top_level: bool,
) {
    while let Some(token) = tokens.next() {
        let key = match token {
            VdfToken::Str(key) => key,
            VdfToken::Close => break,
            VdfToken::Open => continue,
        };
        match tokens.next() {
            Some(VdfToken::Open) => {
                collect_library_folder_entries(tokens, paths, false);
            }
            Some(VdfToken::Str(value)) => {
                let is_numeric = !key.is_empty() && key.chars().all(|ch| ch.is_ascii_digit());
                if key.eq_ignore_ascii_case("path") || (top_level && is_numeric) {
                    paths.push(PathBuf::from(value));
                }
            }
            Some(VdfToken::Close) | None => break,
        }
    }
}

pub fn check_fs_read_path(
    perms: &PermissionsSpec,
    target: &Path,
    vars: &HashMap<String, PathBuf>,
) -> Result<PathBuf, PermissionError> {
    let target_text = target
        .to_str()
        .ok_or_else(|| denied("target path is not valid UTF-8"))?;
    let expanded_target = expand_vars(target_text, vars)
        .ok_or_else(|| denied("target path references an unknown variable"))?;
    let canonical_target = std::fs::canonicalize(&expanded_target).map_err(|err| {
        denied(format!(
            "could not resolve target path {}: {err}",
            expanded_target.display()
        ))
    })?;
    let mut any_root = false;
    for root in &perms.fs_read {
        for expanded_root in expand_fs_roots(root, vars) {
            let Ok(canonical_root) = std::fs::canonicalize(&expanded_root) else {
                continue;
            };
            any_root = true;
            if canonical_target.starts_with(&canonical_root) {
                return Ok(canonical_target);
            }
        }
    }
    if any_root {
        Err(denied(format!(
            "path {} is outside permissions.fs_read roots",
            canonical_target.display()
        )))
    } else {
        Err(denied("no usable permissions.fs_read roots are configured"))
    }
}

fn normalize_registry_key(key: &str) -> Option<String> {
    let normalized = key.trim().replace('/', "\\");
    let trimmed = normalized.trim_end_matches('\\');
    if trimmed.is_empty() {
        return None;
    }
    let (hive, rest) = trimmed.split_once('\\')?;
    if rest.is_empty() {
        return None;
    }
    let hive = match hive.to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => "HKCU",
        "HKLM" | "HKEY_LOCAL_MACHINE" => "HKLM",
        _ => return None,
    };
    Some(format!("{hive}\\{rest}"))
}

pub fn check_registry_read(perms: &PermissionsSpec, key: &str) -> Result<String, PermissionError> {
    let normalized = normalize_registry_key(key)
        .ok_or_else(|| denied("registry key must start with HKCU\\ or HKLM\\"))?;
    let lower_key = normalized.to_ascii_lowercase();
    for allowed in &perms.registry_read {
        let Some(normalized_allowed) = normalize_registry_key(allowed) else {
            continue;
        };
        let lower_allowed = normalized_allowed.to_ascii_lowercase();
        if lower_key == lower_allowed
            || lower_key
                .strip_prefix(&lower_allowed)
                .is_some_and(|rest| rest.starts_with('\\'))
        {
            return Ok(normalized);
        }
    }
    Err(denied(format!(
        "registry key '{normalized}' is not allowed by permissions.registry_read"
    )))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn perms() -> PermissionsSpec {
        PermissionsSpec {
            network: vec!["api.spotify.com".into(), "*.spotify.com".into()],
            oauth: vec!["spotify".into()],
            fs_read: vec!["$ROOT".into()],
            open_uri: vec!["spotify".into(), "https".into()],
            clipboard: true,
            registry_read: vec!["HKCU\\Software\\Valve\\Steam".into()],
        }
    }

    #[test]
    fn network_enforces_https_hosts_wildcards_and_userinfo() {
        let p = perms();
        assert!(check_network_url(&p, "https://api.spotify.com/v1/me").is_ok());
        assert!(check_network_url(&p, "https://a.spotify.com/x").is_ok());
        assert!(check_network_url(&p, "https://a.b.spotify.com/x").is_ok());
        assert!(check_network_url(&p, "https://spotify.com/x").is_err());
        assert!(check_network_url(&p, "https://evilspotify.com/x").is_err());
        assert!(check_network_url(&p, "https://evil.example.com/x").is_err());
        assert!(check_network_url(&p, "http://api.spotify.com/x").is_err());
        assert!(check_network_url(&p, "https://user:pass@api.spotify.com/x").is_err());
        assert!(check_network_url(&p, "https://api.spotify.com@evil.com/x").is_err());
    }

    #[test]
    fn open_uri_and_oauth_and_clipboard() {
        let p = perms();
        assert!(check_open_uri(&p, "spotify:track:1").is_ok());
        assert!(check_open_uri(&p, "https://example.com").is_ok());
        assert!(check_open_uri(&p, "steam://run/1").is_err());
        assert!(check_open_uri(&p, "HTTPS://example.com").is_err());
        assert!(check_open_uri(&p, "").is_err());
        assert!(check_open_uri(&p, "spotify:bad\nuri").is_err());

        assert!(check_oauth_provider(&p, "spotify").is_ok());
        assert!(check_oauth_provider(&p, "github").is_err());
        assert!(check_clipboard(&p).is_ok());
        let mut denied = p;
        denied.clipboard = false;
        assert!(check_clipboard(&denied).is_err());
    }

    #[test]
    fn fs_read_expands_vars_and_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        let outside = dir.path().join("outside");
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(root.join("sub/file.txt"), "ok").unwrap();
        fs::write(outside.join("secret.txt"), "no").unwrap();
        let mut vars = HashMap::new();
        vars.insert("ROOT".to_owned(), root.clone());
        let p = perms();

        let target = check_fs_read_path(&p, Path::new("$ROOT/sub/file.txt"), &vars).unwrap();
        assert!(target.ends_with("file.txt"));
        assert!(check_fs_read_path(&p, &root.join("sub/../sub/file.txt"), &vars).is_ok());

        let escape = root.join("..").join("outside/secret.txt");
        assert!(check_fs_read_path(&p, &escape, &vars).is_err());
        assert!(check_fs_read_path(&p, Path::new("$UNKNOWN/file.txt"), &vars).is_err());

        let canonical_root = fs::canonicalize(&root).unwrap();
        vars.insert("ROOT".to_owned(), canonical_root);
        assert!(check_fs_read_path(&p, Path::new("$ROOT/sub/file.txt"), &vars).is_ok());
    }

    #[test]
    fn steam_library_vdf_parser_handles_modern_and_legacy_entries() {
        let modern = r#"
        "libraryfolders"
        {
            "0" { "path" "D:\\SteamLibrary" "apps" { "440" "1" } }
            "1" { "path" "E:\\Steam Library" }
        }
        "#;
        assert_eq!(
            parse_steam_library_paths(modern),
            vec![
                PathBuf::from(r"D:\SteamLibrary"),
                PathBuf::from(r"E:\Steam Library")
            ]
        );

        let legacy = r#"
        // legacy format
        "LibraryFolders"
        {
            "TimeNextStatsReport" "1670000000"
            "ContentStatsID" "-1"
            "1" "F:\\Legacy Library"
        }
        "#;
        assert_eq!(
            parse_steam_library_paths(legacy),
            vec![PathBuf::from(r"F:\Legacy Library")]
        );
        assert!(parse_steam_library_paths("not a vdf").is_empty());
    }

    #[test]
    fn obsidian_vault_json_parser_extracts_registered_paths() {
        let text = r#"{
            "vaults": {
                "abc123": { "path": "C:\\Users\\User\\Documents\\Vault One", "ts": 1790786580542, "open": true },
                "def456": { "path": "D:\\Vaults\\Two", "ts": 1790786580000, "open": false }
            },
            "disableGpu": true
        }"#;
        assert_eq!(
            parse_obsidian_vault_paths(text),
            vec![
                PathBuf::from(r"C:\Users\User\Documents\Vault One"),
                PathBuf::from(r"D:\Vaults\Two"),
            ]
        );

        // Duplicate paths collapse; entries without a string path are skipped.
        let duplicates = r#"{
            "vaults": {
                "a": { "path": "D:\\Vaults\\Two" },
                "b": { "path": "D:\\Vaults\\Two" },
                "c": { "ts": 1 },
                "d": { "path": 42 }
            }
        }"#;
        assert_eq!(
            parse_obsidian_vault_paths(duplicates),
            vec![PathBuf::from(r"D:\Vaults\Two")]
        );

        assert!(parse_obsidian_vault_paths("not json").is_empty());
        assert!(parse_obsidian_vault_paths(r#"{"disableGpu": true}"#).is_empty());
        assert!(parse_obsidian_vault_paths(r#"{"vaults": []}"#).is_empty());
    }

    #[test]
    fn obsidian_vaults_root_allows_registered_vaults_but_not_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let appdata = dir.path().join("AppData");
        let vault_a = dir.path().join("VaultA");
        let vault_b = dir.path().join("VaultB");
        let no_marker = dir.path().join("NoMarker");
        let outside = dir.path().join("Outside");
        fs::create_dir_all(appdata.join("Obsidian")).unwrap();
        fs::create_dir_all(vault_a.join(".obsidian")).unwrap();
        fs::create_dir_all(vault_b.join(".obsidian")).unwrap();
        fs::create_dir_all(&no_marker).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let note_a = vault_a.join("note.md");
        fs::write(&note_a, "# A").unwrap();
        let note_b = vault_b.join("sub").join("note.md");
        fs::create_dir_all(vault_b.join("sub")).unwrap();
        fs::write(&note_b, "# B").unwrap();
        let marker_free = no_marker.join("note.md");
        fs::write(&marker_free, "# no marker").unwrap();
        let secret = outside.join("secret.txt");
        fs::write(&secret, "no").unwrap();

        let escape = |path: &Path| path.display().to_string().replace('\\', "\\\\");
        let config = appdata.join("Obsidian").join("obsidian.json");
        fs::write(
            &config,
            format!(
                r#"{{"vaults": {{
                    "a": {{"path": "{}", "open": true}},
                    "b": {{"path": "{}"}},
                    "c": {{"path": "{}"}}
                }}}}"#,
                escape(&vault_a),
                escape(&vault_b),
                escape(&no_marker),
            ),
        )
        .unwrap();

        let mut vars = HashMap::new();
        vars.insert("APPDATA".to_owned(), appdata.clone());
        let mut p = perms();
        p.fs_read = vec!["$OBSIDIAN_VAULTS".to_owned()];
        assert!(check_fs_read_path(&p, &note_a, &vars).is_ok());
        assert!(check_fs_read_path(&p, &note_b, &vars).is_ok());
        // Registered but missing the .obsidian marker: not a vault, denied.
        assert!(check_fs_read_path(&p, &marker_free, &vars).is_err());
        assert!(check_fs_read_path(&p, &secret, &vars).is_err());

        // Without the registry file the root resolves to nothing.
        fs::remove_file(&config).unwrap();
        assert!(check_fs_read_path(&p, &note_a, &vars).is_err());
    }

    #[test]
    fn steam_libraries_root_allows_secondary_library_paths_but_not_outside_paths() {
        let dir = tempfile::tempdir().unwrap();
        let steam_dir = dir.path().join("Steam");
        let secondary = dir.path().join("SteamLibrary");
        let outside = dir.path().join("Outside");
        fs::create_dir_all(steam_dir.join("steamapps")).unwrap();
        fs::create_dir_all(secondary.join("steamapps")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let manifest = secondary.join("steamapps").join("appmanifest_440.acf");
        fs::write(&manifest, r#""AppState" {}"#).unwrap();
        let secret = outside.join("secret.txt");
        fs::write(&secret, "no").unwrap();

        let escape = |path: &Path| path.display().to_string().replace('\\', "\\\\");
        fs::write(
            steam_dir.join("steamapps").join("libraryfolders.vdf"),
            format!(
                r#"
                "libraryfolders"
                {{
                    "0" {{ "path" "{}" }}
                    "1" {{ "path" "{}" }}
                }}
                "#,
                escape(&steam_dir),
                escape(&secondary),
            ),
        )
        .unwrap();

        let mut vars = HashMap::new();
        vars.insert("STEAM_DIR".to_owned(), steam_dir.clone());
        let mut p = perms();
        p.fs_read = vec!["$STEAM_LIBRARIES".to_owned()];
        assert!(check_fs_read_path(&p, &manifest, &vars).is_ok());
        assert!(check_fs_read_path(&p, &secret, &vars).is_err());

        p.fs_read = vec!["$STEAM_DIR".to_owned()];
        assert!(check_fs_read_path(&p, &manifest, &vars).is_err());

        fs::remove_file(steam_dir.join("steamapps").join("libraryfolders.vdf")).unwrap();
        p.fs_read = vec!["$STEAM_LIBRARIES".to_owned()];
        assert!(check_fs_read_path(&p, &manifest, &vars).is_err());
    }

    #[test]
    fn registry_prefix_matches_only_at_boundary() {
        let p = perms();
        assert_eq!(
            check_registry_read(&p, "HKCU\\Software\\Valve\\Steam").unwrap(),
            "HKCU\\Software\\Valve\\Steam"
        );
        assert_eq!(
            check_registry_read(&p, "HKEY_CURRENT_USER\\Software\\Valve\\Steam\\Apps").unwrap(),
            "HKCU\\Software\\Valve\\Steam\\Apps"
        );
        assert!(check_registry_read(&p, "HKCU\\Software\\Valve\\SteamEvil").is_err());
        assert!(check_registry_read(&p, "HKLM\\Software\\Valve\\Steam").is_err());
        assert!(check_registry_read(&p, "HKCU\\Software\\Valve").is_err());
        assert!(check_registry_read(&p, "HKEY_CLASSES_ROOT\\test").is_err());
    }

    #[test]
    fn fs_read_preference_variable_root_allows_inside_and_denies_outside() {
        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        let sibling = dir.path().join("vault-sibling");
        let outside = dir.path().join("outside");
        fs::create_dir_all(vault.join("sub")).unwrap();
        fs::create_dir_all(&sibling).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(vault.join("sub/note.md"), "note").unwrap();
        fs::write(sibling.join("note.md"), "sibling").unwrap();
        fs::write(outside.join("secret.txt"), "no").unwrap();

        let mut vars = HashMap::new();
        vars.insert(
            "PREF_VAULT_PATH".to_owned(),
            fs::canonicalize(&vault).unwrap(),
        );
        let mut p = perms();
        p.fs_read = vec!["$PREF_VAULT_PATH".to_owned()];

        // Inside the selected directory, via the variable and via absolute path.
        assert!(check_fs_read_path(&p, Path::new("$PREF_VAULT_PATH/sub/note.md"), &vars).is_ok());
        assert!(check_fs_read_path(&p, &vault.join("sub/note.md"), &vars).is_ok());

        // Sibling sharing the name prefix is denied (containment is component-wise).
        assert!(check_fs_read_path(&p, &sibling.join("note.md"), &vars).is_err());
        // Outside the root is denied.
        assert!(check_fs_read_path(&p, &outside.join("secret.txt"), &vars).is_err());
        // Traversal escaping the root is denied.
        let escape = vault.join("..").join("outside/secret.txt");
        assert!(check_fs_read_path(&p, &escape, &vars).is_err());
        // Unknown variables still fail.
        assert!(check_fs_read_path(&p, Path::new("$PREF_MISSING/note.md"), &vars).is_err());

        // Undeclared roots grant nothing: the variable exists but fs_read omits it.
        let mut undeclared = perms();
        undeclared.fs_read = vec![];
        assert!(
            check_fs_read_path(
                &undeclared,
                Path::new("$PREF_VAULT_PATH/sub/note.md"),
                &vars
            )
            .is_err()
        );
        undeclared.fs_read = vec!["$OTHER_ROOT".to_owned()];
        assert!(
            check_fs_read_path(
                &undeclared,
                Path::new("$PREF_VAULT_PATH/sub/note.md"),
                &vars
            )
            .is_err()
        );

        // Non-canonical variable values are canonicalized at check time.
        let dot_root = vault.join(".").join("sub").join("..");
        vars.insert("PREF_VAULT_PATH".to_owned(), dot_root);
        assert!(check_fs_read_path(&p, Path::new("$PREF_VAULT_PATH/sub/note.md"), &vars).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn fs_read_preference_root_denies_symlink_escapes() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let vault = dir.path().join("vault");
        let outside = dir.path().join("outside");
        fs::create_dir_all(&vault).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("secret.txt"), "no").unwrap();
        symlink(&outside, vault.join("link")).unwrap();

        let mut vars = HashMap::new();
        vars.insert(
            "PREF_VAULT_PATH".to_owned(),
            fs::canonicalize(&vault).unwrap(),
        );
        let mut p = perms();
        p.fs_read = vec!["$PREF_VAULT_PATH".to_owned()];

        // A symlink inside the root pointing outside resolves outside after
        // canonicalization and is denied.
        assert!(check_fs_read_path(&p, &vault.join("link/secret.txt"), &vars).is_err());

        // A symlinked root canonicalizes to its real directory, so real children
        // remain readable through it.
        let real = dir.path().join("real");
        fs::create_dir_all(&real).unwrap();
        fs::write(real.join("note.md"), "ok").unwrap();
        let link_root = dir.path().join("link-root");
        symlink(&real, &link_root).unwrap();
        vars.insert("PREF_VAULT_PATH".to_owned(), link_root);
        assert!(check_fs_read_path(&p, Path::new("$PREF_VAULT_PATH/note.md"), &vars).is_ok());
    }
}
