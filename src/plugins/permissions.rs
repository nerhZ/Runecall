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

fn expand_vars(input: &str, vars: &HashMap<String, PathBuf>) -> Option<PathBuf> {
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
            Some(base.join(suffix))
        }
    } else {
        Some(PathBuf::from(input))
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
        let Some(expanded_root) = expand_vars(root, vars) else {
            continue;
        };
        let Ok(canonical_root) = std::fs::canonicalize(&expanded_root) else {
            continue;
        };
        any_root = true;
        if canonical_target.starts_with(&canonical_root) {
            return Ok(canonical_target);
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
}
