use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use runecall_plugin_proto::manifest::PluginManifest;

use super::{DiscoveredPlugin, PluginIssue};

fn issue(path: &Path, plugin_id: Option<String>, message: impl Into<String>) -> PluginIssue {
    PluginIssue {
        path: path.to_path_buf(),
        plugin_id,
        message: message.into(),
    }
}

fn parse_plugin_dir(
    dir: &Path,
    platform: &str,
    is_dev: bool,
) -> Result<DiscoveredPlugin, PluginIssue> {
    let canonical_dir = fs::canonicalize(dir).map_err(|err| {
        issue(
            dir,
            None,
            format!(
                "could not resolve plugin directory {}: {err}",
                dir.display()
            ),
        )
    })?;
    if !canonical_dir.is_dir() {
        return Err(issue(
            dir,
            None,
            format!("plugin path is not a directory: {}", dir.display()),
        ));
    }
    let manifest_path = canonical_dir.join("plugin.toml");
    let raw = fs::read_to_string(&manifest_path).map_err(|err| {
        issue(
            &manifest_path,
            None,
            format!("could not read {}: {err}", manifest_path.display()),
        )
    })?;
    let manifest: PluginManifest = toml::from_str(&raw).map_err(|err| {
        issue(
            &manifest_path,
            None,
            format!("could not parse {}: {err}", manifest_path.display()),
        )
    })?;
    let plugin_id = (!manifest.id.is_empty()).then(|| manifest.id.clone());
    if let Err(errors) = manifest.validate() {
        let joined = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        return Err(issue(
            &manifest_path,
            plugin_id,
            format!("invalid plugin manifest: {joined}"),
        ));
    }
    let Some(relative_exe) = manifest.executable.for_platform(platform) else {
        return Err(issue(
            &manifest_path,
            plugin_id,
            format!("no executable declared for platform '{platform}'"),
        ));
    };
    let candidate = crate::plugins::join_relative_normalized(&canonical_dir, relative_exe);
    let canonical_exe = fs::canonicalize(&candidate).map_err(|err| {
        issue(
            &manifest_path,
            plugin_id.clone(),
            format!(
                "could not resolve executable {}: {err}",
                candidate.display()
            ),
        )
    })?;
    if !canonical_exe.starts_with(&canonical_dir) {
        return Err(issue(
            &manifest_path,
            plugin_id,
            format!(
                "executable escapes plugin directory: {}",
                canonical_exe.display()
            ),
        ));
    }
    if !canonical_exe.is_file() {
        return Err(issue(
            &manifest_path,
            plugin_id,
            format!(
                "executable is not a regular file: {}",
                canonical_exe.display()
            ),
        ));
    }
    #[cfg(target_os = "linux")]
    if platform == "linux" {
        use std::process::{Command, Stdio};
        let executable = Command::new("test")
            .arg("-x")
            .arg(&canonical_exe)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|status| status.success())
            .unwrap_or(false);
        if !executable {
            return Err(issue(
                &manifest_path,
                plugin_id,
                format!(
                    "executable lacks execute permission: {}",
                    canonical_exe.display()
                ),
            ));
        }
    }
    Ok(DiscoveredPlugin {
        manifest,
        plugin_dir: crate::plugins::clean_display_path(&canonical_dir),
        executable_path: crate::plugins::clean_display_path(&canonical_exe),
        is_dev,
    })
}

fn immediate_subdirs(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut dirs = Vec::new();
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(dirs),
        Err(err) => return Err(format!("could not read {}: {err}", dir.display())),
    };
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("could not read entry in {}: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".staging-") || name.starts_with(".backup-") {
                continue;
            }
            dirs.push(path);
        }
    }
    dirs.sort_by(|a, b| {
        a.file_name()
            .unwrap_or_default()
            .cmp(b.file_name().unwrap_or_default())
    });
    Ok(dirs)
}

pub fn discover_plugins(
    plugins_dir: &Path,
    dev_paths: &[PathBuf],
    platform: &str,
) -> (Vec<DiscoveredPlugin>, Vec<PluginIssue>) {
    let mut issues = Vec::new();
    let mut installed = Vec::new();
    let mut installed_ids = HashSet::new();

    match immediate_subdirs(plugins_dir) {
        Ok(dirs) => {
            for dir in dirs {
                match parse_plugin_dir(&dir, platform, false) {
                    Ok(plugin) => {
                        if installed_ids.insert(plugin.manifest.id.clone()) {
                            installed.push(plugin);
                        } else {
                            issues.push(issue(
                                &dir,
                                Some(plugin.manifest.id),
                                format!(
                                    "duplicate plugin id in installed plugins; keeping earlier directory {}",
                                    dir.display()
                                ),
                            ));
                        }
                    }
                    Err(problem) => issues.push(problem),
                }
            }
        }
        Err(err) => issues.push(issue(plugins_dir, None, err)),
    }

    let mut dev = Vec::new();
    let mut dev_ids = HashSet::new();
    for dir in dev_paths {
        if !dir.exists() {
            issues.push(issue(dir, None, "dev plugin path does not exist"));
            continue;
        }
        match parse_plugin_dir(dir, platform, true) {
            Ok(plugin) => {
                if dev_ids.insert(plugin.manifest.id.clone()) {
                    dev.push(plugin);
                } else {
                    issues.push(issue(
                        dir,
                        Some(plugin.manifest.id),
                        "duplicate plugin id in dev paths; keeping earlier directory",
                    ));
                }
            }
            Err(problem) => issues.push(problem),
        }
    }

    let overridden: HashSet<&str> = dev
        .iter()
        .map(|plugin| plugin.manifest.id.as_str())
        .collect();
    let mut result: Vec<DiscoveredPlugin> = installed
        .into_iter()
        .filter(|plugin| !overridden.contains(plugin.manifest.id.as_str()))
        .collect();
    result.extend(dev);
    (result, issues)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_plugin_at(dir: &Path, id: &str, exe: &str, manifest_extra: &str) -> PathBuf {
        fs::create_dir_all(dir).unwrap();
        let manifest = format!(
            "id = \"{id}\"\nname = \"{id}\"\nversion = \"0.1.0\"\nprotocol = 1\ndescription = \"test\"\nauthor = \"tester\"\nexecutable = \"{exe}\"\n{manifest_extra}\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\nmode = \"view\"\n"
        );
        fs::write(dir.join("plugin.toml"), manifest).unwrap();
        fs::write(dir.join(exe), b"fake executable").unwrap();
        dir.to_path_buf()
    }

    fn write_plugin(root: &Path, id: &str, exe: &str, manifest_extra: &str) -> PathBuf {
        write_plugin_at(&root.join(id), id, exe, manifest_extra)
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_rejects_nonexecutable_plugin() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("plugin");
        fs::create_dir_all(&plugin_dir).unwrap();
        let manifest_text = r#"id = "demo"
name = "Demo"
version = "0.1.0"
protocol = 1
description = "test"
author = "tester"
[executable]
linux = "demo"
[[commands]]
id = "run"
title = "Run"
mode = "view"
"#;
        let manifest: PluginManifest = toml::from_str(manifest_text).unwrap();
        assert!(manifest.validate().is_ok());
        fs::write(plugin_dir.join("plugin.toml"), manifest_text).unwrap();
        fs::write(plugin_dir.join("demo"), b"fake executable").unwrap();
        fs::set_permissions(plugin_dir.join("demo"), fs::Permissions::from_mode(0o644)).unwrap();
        assert!(parse_plugin_dir(&plugin_dir, "linux", true).is_err());
        let is_root = std::process::Command::new("id")
            .arg("-u")
            .output()
            .map(|output| String::from_utf8_lossy(&output.stdout).trim() == "0")
            .unwrap_or(false);
        if !is_root {
            // Owner permissions take precedence over group/other bits on Unix.
            fs::set_permissions(plugin_dir.join("demo"), fs::Permissions::from_mode(0o001))
                .unwrap();
            assert!(parse_plugin_dir(&plugin_dir, "linux", true).is_err());
        }
        fs::set_permissions(plugin_dir.join("demo"), fs::Permissions::from_mode(0o755)).unwrap();
        assert!(parse_plugin_dir(&plugin_dir, "linux", true).is_ok());
    }

    #[test]
    fn discovers_installed_and_dev_override_deterministically() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        let dev_a = dir.path().join("dev-a");
        let dev_b = dir.path().join("dev-b");
        fs::create_dir_all(&plugins_dir).unwrap();
        write_plugin(&plugins_dir, "alpha", "alpha.exe", "");
        write_plugin(&plugins_dir, "beta", "beta.exe", "");
        write_plugin_at(&dev_a, "beta", "beta.exe", "");
        write_plugin_at(&dev_b, "gamma", "gamma.exe", "");

        let (plugins, issues) =
            discover_plugins(&plugins_dir, &[dev_a.clone(), dev_b.clone()], "windows");
        assert!(issues.is_empty(), "{issues:?}");
        let ids: Vec<&str> = plugins
            .iter()
            .map(|plugin| plugin.manifest.id.as_str())
            .collect();
        assert_eq!(ids, vec!["alpha", "beta", "gamma"]);
        assert!(!plugins[0].is_dev);
        assert!(plugins[1].is_dev);
        assert_eq!(
            plugins[1].plugin_dir,
            crate::plugins::clean_display_path(&fs::canonicalize(&dev_a).unwrap())
        );
        assert!(plugins[2].is_dev);
    }

    #[test]
    fn missing_plugins_dir_is_not_an_issue() {
        let dir = tempfile::tempdir().unwrap();
        let (plugins, issues) = discover_plugins(&dir.path().join("missing"), &[], "windows");
        assert!(plugins.is_empty());
        assert!(issues.is_empty());
    }

    #[test]
    fn corrupt_invalid_and_missing_files_produce_non_fatal_issues() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        fs::create_dir_all(&plugins_dir).unwrap();

        let corrupt = plugins_dir.join("corrupt");
        fs::create_dir_all(&corrupt).unwrap();
        fs::write(corrupt.join("plugin.toml"), "not toml = [").unwrap();

        let invalid = plugins_dir.join("invalid");
        fs::create_dir_all(&invalid).unwrap();
        fs::write(
            invalid.join("plugin.toml"),
            "id = \"Bad\"\nname = \"Bad\"\nversion = \"1\"\nprotocol = 2\ndescription = \"\"\nauthor = \"\"\nexecutable = \"bad.exe\"\ncommands = []\n",
        )
        .unwrap();

        let missing_exe = write_plugin(&plugins_dir, "missing-exe", "gone.exe", "");
        fs::remove_file(missing_exe.join("gone.exe")).unwrap();

        write_plugin(&plugins_dir, "good-one", "good.exe", "");

        let (plugins, issues) =
            discover_plugins(&plugins_dir, &[dir.path().join("missing-dev")], "windows");
        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].manifest.id, "good-one");
        assert_eq!(issues.len(), 4, "{issues:?}");
        assert!(issues.iter().any(|issue| issue.message.contains("parse")));
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("invalid plugin manifest"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("could not resolve executable"))
        );
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("does not exist"))
        );
    }

    #[test]
    fn duplicate_ids_keep_first_and_report_issue() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        fs::create_dir_all(&plugins_dir).unwrap();
        write_plugin_at(&plugins_dir.join("a-first"), "dup", "a.exe", "");
        write_plugin_at(&plugins_dir.join("b-second"), "dup", "b.exe", "");
        write_plugin_at(&plugins_dir.join("c-other"), "other", "c.exe", "");
        let (plugins, issues) = discover_plugins(&plugins_dir, &[], "windows");
        assert_eq!(plugins.len(), 2);
        let ids: Vec<&str> = plugins
            .iter()
            .map(|plugin| plugin.manifest.id.as_str())
            .collect();
        assert_eq!(ids, vec!["dup", "other"]);
        assert!(plugins[0].plugin_dir.ends_with("a-first"));
        assert_eq!(issues.len(), 1);
        assert!(issues[0].message.contains("duplicate plugin id"));
    }

    #[test]
    fn rejects_symlink_escaping_executable() {
        let dir = tempfile::tempdir().unwrap();
        let plugins_dir = dir.path().join("plugins");
        fs::create_dir_all(&plugins_dir).unwrap();
        let outside = dir.path().join("outside.exe");
        fs::write(&outside, b"outside").unwrap();
        let plugin_dir = plugins_dir.join("escape");
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(
            plugin_dir.join("plugin.toml"),
            "id = \"escape\"\nname = \"Escape\"\nversion = \"0.1.0\"\nprotocol = 1\ndescription = \"test\"\nauthor = \"tester\"\nexecutable = \"link.exe\"\n[[commands]]\nid = \"run\"\ntitle = \"Run\"\nmode = \"view\"\n",
        )
        .unwrap();
        #[cfg(windows)]
        let linked =
            std::os::windows::fs::symlink_file(&outside, plugin_dir.join("link.exe")).is_ok();
        #[cfg(unix)]
        let linked = { std::os::unix::fs::symlink(&outside, plugin_dir.join("link.exe")).is_ok() };
        if !linked {
            return;
        }
        let (plugins, issues) = discover_plugins(&plugins_dir, &[], "windows");
        assert!(plugins.is_empty());
        assert!(
            issues
                .iter()
                .any(|issue| issue.message.contains("escapes plugin directory")),
            "{issues:?}"
        );
    }

    #[test]
    fn discovers_nested_forward_slash_executable_and_directory_preference() {
        let dir = tempfile::tempdir().unwrap();
        let plugin_dir = dir.path().join("steam-dev");
        let exe_dir = plugin_dir.join("target").join("release");
        fs::create_dir_all(&exe_dir).unwrap();
        fs::write(exe_dir.join("demo.exe"), b"exe").unwrap();
        fs::write(exe_dir.join("demo"), b"exe").unwrap();
        fs::write(
            plugin_dir.join("plugin.toml"),
            r#"
id = "steam"
name = "Steam"
version = "0.1.0"
protocol = 1
description = "Steam test"
author = "Tester"

[executable]
windows = "target/release/demo.exe"
linux = "target/release/demo"

[[commands]]
id = "library"
title = "Steam Library"
mode = "view"
keyword = "ste"

[[preferences]]
key = "steam_path"
title = "Steam Folder Override"
kind = "directory"
required = false
default = ""
"#,
        )
        .unwrap();

        let (plugins, issues) = discover_plugins(
            &dir.path().join("empty"),
            std::slice::from_ref(&plugin_dir),
            "windows",
        );
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(plugins.len(), 1);
        assert!(plugins[0].executable_path.is_file());
        #[cfg(windows)]
        assert!(!plugins[0].plugin_dir.to_string_lossy().starts_with(r"\\?\"));
        #[cfg(windows)]
        assert!(
            !plugins[0]
                .executable_path
                .to_string_lossy()
                .starts_with(r"\\?\")
        );
    }
}
