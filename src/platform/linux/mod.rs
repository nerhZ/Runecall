//! Linux platform backend (Wayland/Hyprland/Sway with X11 fallbacks).
//!
//! All modules in this directory are pure safe Rust (`#![deny(unsafe_code)]`) and shell out to
//! standard desktop utilities (`wl-clipboard`, `hyprctl`/`swaymsg`/`wmctrl`, `pactl`/`wpctl`,
//! `playerctl`, `brightnessctl`, `grim`/`slurp`/`hyprpicker`, `tesseract`, `wtype`/`ydotool`,
//! `systemd-inhibit`, `xdg-open`, `gio`/`trash-put`). GNOME/KDE Wayland capture and colour
//! picking use the XDG Desktop Portal over D-Bus.

pub mod audio;
pub mod brightness;
pub mod clipboard;
pub mod colors;
pub mod deps;
pub mod hotkeys;
pub mod icons;
pub mod input;
pub mod ipc;
pub mod media;
pub mod memory;
pub mod ocr;
pub mod portal;
pub mod region_select;
pub mod secret;
pub mod shell;
pub mod shortcut;
pub mod system;
pub mod uninstall;
#[allow(clippy::module_inception)]
pub mod windows;

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};

/// True when running under a Wayland session.
pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE")
            .ok()
            .is_some_and(|v| v.eq_ignore_ascii_case("wayland"))
}

/// True when running inside Hyprland.
pub fn is_hyprland() -> bool {
    std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
}

/// True when running inside Sway.
pub fn is_sway() -> bool {
    std::env::var_os("SWAYSOCK").is_some_and(|v| !v.is_empty())
}

pub fn is_native_x11() -> bool {
    is_x11() && !is_wayland()
}

/// True when running under an X11 display server (or XWayland fallback).
pub fn is_x11() -> bool {
    std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
}

/// Locate an executable in `PATH` without spawning a shell.
pub fn find_binary(name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() && is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// True when `name` is an executable binary available in `PATH`. Positive results are cached
/// for the process lifetime; misses re-probe `PATH` so installing a missing helper and retrying
/// in the same session works.
pub fn command_exists(name: &str) -> bool {
    static CACHE: OnceLock<Mutex<HashMap<String, bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(&true) = cache
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(name)
    {
        return true;
    }
    let found = find_binary(name).is_some();
    if found {
        cache
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .insert(name.to_owned(), true);
    }
    found
}

fn is_executable(path: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

/// Run a command capturing stdout with stdin closed and stderr silenced/captured.
pub fn run_output(program: &str, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("Could not run `{program}`: {err}"))
}

/// Path to the optional local `libhyprpicker_notransform.so` LD_PRELOAD shim if installed.
pub fn hyprpicker_preload_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    let path = PathBuf::from(home)
        .join(".local")
        .join("lib")
        .join("libhyprpicker_notransform.so");
    path.is_file().then_some(path)
}
