//! Linux application removal helpers (Flatpak + read-only package-manager hints).

use std::path::{Path, PathBuf};

pub struct PreparedUninstall {
    pub target: PathBuf,
    pub hint: String,
}

pub fn package_family_name(app_id: &str) -> Result<String, String> {
    if let Some(id) = app_id.strip_prefix("flatpak:")
        && !id.is_empty()
    {
        return Ok(id.to_owned());
    }
    Err(format!("Unsupported packaged app ID: {app_id}"))
}

pub fn remove_packaged_app(app_id: &str) -> Result<(), String> {
    let flatpak_id = package_family_name(app_id)?;
    let out = super::run_output("flatpak", &["uninstall", "-y", &flatpak_id])?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not uninstall Flatpak app `{flatpak_id}`: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

pub fn prepare_uninstall_for_app(name: &str, path: &Path) -> Result<PreparedUninstall, String> {
    let hint = if super::command_exists("pacman")
        && let Ok(out) = super::run_output("pacman", &["-Qo", &path.to_string_lossy()])
        && out.status.success()
    {
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    } else if super::command_exists("dpkg")
        && let Ok(out) = super::run_output("dpkg", &["-S", &path.to_string_lossy()])
        && out.status.success()
    {
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    } else if super::command_exists("rpm")
        && let Ok(out) = super::run_output("rpm", &["-qf", &path.to_string_lossy()])
        && out.status.success()
    {
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    } else {
        format!(
            "Remove `{name}` using your package manager or remove {}",
            path.display()
        )
    };
    Ok(PreparedUninstall {
        target: path.to_path_buf(),
        hint,
    })
}

pub fn launch_prepared_uninstaller(
    _name: &str,
    prepared: &PreparedUninstall,
) -> Result<(), String> {
    Err(prepared.hint.clone())
}
