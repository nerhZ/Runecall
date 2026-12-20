//! Linux `.desktop` shortcut validation and path canonicalisation.

use std::fs;
use std::path::Path;

pub fn target_path_missing(target: &Path) -> bool {
    !target.exists()
}

pub fn shortcut_target_missing(path: &Path) -> bool {
    if !path.is_file() {
        return true;
    }
    if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
        return false;
    }
    let Ok(content) = fs::read_to_string(path) else {
        return true;
    };
    let mut in_entry = false;
    let mut try_exec: Option<String> = None;
    let mut exec_bin: Option<String> = None;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_entry = trimmed == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            match k.trim() {
                "TryExec" if !v.trim().is_empty() => try_exec = Some(v.trim().to_owned()),
                "Exec" if !v.trim().is_empty() => {
                    exec_bin = super::shell::parse_desktop_exec(v.trim())
                        .into_iter()
                        .next();
                }
                _ => {}
            }
        }
    }
    let check = try_exec.or(exec_bin);
    match check {
        Some(bin) => {
            if bin.contains('/') {
                !Path::new(&bin).exists()
            } else {
                !super::command_exists(&bin)
            }
        }
        None => true,
    }
}

#[allow(dead_code)]
pub fn canonical_path_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
