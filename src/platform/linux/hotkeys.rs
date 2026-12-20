//! Dynamic Wayland compositor hotkey registration fallback for Linux.
//!
//! When `xdg-desktop-portal` `GlobalShortcuts` returns `PermissionDenied` or `Unsupported`
//! (common on Hyprland without pre-configured `global` binds and on Sway), Runecall falls back
//! to registering a compositor binding pointing at its CLI IPC socket (`runecall toggle` /
//! `runecall clipboard`). Runecall unbinds any bindings it created when rebinding or exiting.

use std::sync::Mutex;

use serde_json::Value;

use crate::model::HotkeyTarget;

/// Parsed canonical shortcut chord.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedChord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    pub super_key: bool,
    pub key: String,
}

impl ParsedChord {
    pub fn parse(raw: &str) -> Option<Self> {
        let mut ctrl = false;
        let mut alt = false;
        let mut shift = false;
        let mut super_key = false;
        let mut key: Option<String> = None;

        for token in raw.split('+').map(str::trim).filter(|t| !t.is_empty()) {
            match token.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => ctrl = true,
                "alt" | "option" => alt = true,
                "shift" => shift = true,
                "super" | "win" | "windows" | "meta" | "logo" | "cmd" | "command" => {
                    super_key = true
                }
                other => {
                    if key.is_some() {
                        return None;
                    }
                    key = Some(other.to_owned());
                }
            }
        }
        Some(Self {
            ctrl,
            alt,
            shift,
            super_key,
            key: key?,
        })
    }

    pub fn hyprland_modmask(&self) -> u32 {
        let mut mask = 0u32;
        if self.shift {
            mask |= 1;
        }
        if self.ctrl {
            mask |= 4;
        }
        if self.alt {
            mask |= 8;
        }
        if self.super_key {
            mask |= 64;
        }
        mask
    }

    pub fn hyprland_mods_str(&self) -> String {
        let mut mods = Vec::new();
        if self.super_key {
            mods.push("SUPER");
        }
        if self.ctrl {
            mods.push("CTRL");
        }
        if self.alt {
            mods.push("ALT");
        }
        if self.shift {
            mods.push("SHIFT");
        }
        mods.join(" ")
    }

    pub fn hyprland_key(&self) -> String {
        match self.key.as_str() {
            "space" => "SPACE".to_owned(),
            "enter" | "return" => "RETURN".to_owned(),
            "tab" => "TAB".to_owned(),
            "backspace" => "BACKSPACE".to_owned(),
            "delete" | "del" => "DELETE".to_owned(),
            "escape" | "esc" => "ESCAPE".to_owned(),
            "home" => "HOME".to_owned(),
            "end" => "END".to_owned(),
            "pageup" | "pgup" => "PAGE_UP".to_owned(),
            "pagedown" | "pgdn" => "PAGE_DOWN".to_owned(),
            "up" => "UP".to_owned(),
            "down" => "DOWN".to_owned(),
            "left" => "LEFT".to_owned(),
            "right" => "RIGHT".to_owned(),
            k if k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => {
                k.to_ascii_uppercase()
            }
            k => k.to_ascii_uppercase(),
        }
    }

    pub fn hyprland_lua_chord(&self) -> String {
        let mut parts = Vec::new();
        if self.super_key {
            parts.push("SUPER".to_owned());
        }
        if self.ctrl {
            parts.push("CTRL".to_owned());
        }
        if self.alt {
            parts.push("ALT".to_owned());
        }
        if self.shift {
            parts.push("SHIFT".to_owned());
        }
        parts.push(self.hyprland_key());
        parts.join(" + ")
    }

    pub fn sway_chord(&self) -> String {
        let mut parts = Vec::new();
        if self.super_key {
            parts.push("Mod4".to_owned());
        }
        if self.ctrl {
            parts.push("Control".to_owned());
        }
        if self.alt {
            parts.push("Mod1".to_owned());
        }
        if self.shift {
            parts.push("Shift".to_owned());
        }
        let key = match self.key.as_str() {
            "space" => "space".to_owned(),
            "enter" | "return" => "Return".to_owned(),
            "tab" => "Tab".to_owned(),
            "backspace" => "BackSpace".to_owned(),
            "delete" | "del" => "Delete".to_owned(),
            "escape" | "esc" => "Escape".to_owned(),
            "up" => "Up".to_owned(),
            "down" => "Down".to_owned(),
            "left" => "Left".to_owned(),
            "right" => "Right".to_owned(),
            "home" => "Home".to_owned(),
            "end" => "End".to_owned(),
            "pageup" | "pgup" => "Prior".to_owned(),
            "pagedown" | "pgdn" => "Next".to_owned(),
            k if k.starts_with('f') && k[1..].chars().all(|c| c.is_ascii_digit()) => {
                k.to_ascii_uppercase()
            }
            k => k.to_owned(),
        };
        parts.push(key);
        parts.join("+")
    }
}

#[derive(Clone, Debug)]
enum ActiveBinding {
    HyprlandLua { slot: &'static str },
    HyprlandLegacy { spec: String },
    Sway { chord: String },
}

#[derive(Default)]
struct ManagerState {
    main: Option<(String, ActiveBinding)>,
    clipboard: Option<(String, ActiveBinding)>,
}

/// Manages dynamic compositor hotkeys owned by this Runecall process.
#[derive(Default)]
pub struct HotkeyManager {
    state: Mutex<ManagerState>,
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        let state = self.state.get_mut().unwrap_or_else(|e| e.into_inner());
        if let Some((_, binding)) = state.main.take() {
            unbind_compositor(&binding);
        }
        if let Some((_, binding)) = state.clipboard.take() {
            unbind_compositor(&binding);
        }
    }
}

fn lua_escape(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn target_slot(target: HotkeyTarget) -> &'static str {
    match target {
        HotkeyTarget::Main => "_runecall_main_bind",
        HotkeyTarget::Clipboard => "_runecall_clip_bind",
    }
}

fn target_subcommand(target: HotkeyTarget) -> &'static str {
    match target {
        HotkeyTarget::Main => "toggle",
        HotkeyTarget::Clipboard => "clipboard",
    }
}

/// Returns `true` if `hyprctl binds -j` reports an existing bind with the same `(modmask, key)`.
pub fn hyprland_bind_exists(binds_json: &str, modmask: u32, key: &str) -> bool {
    let Ok(Value::Array(binds)) = serde_json::from_str::<Value>(binds_json) else {
        return false;
    };
    binds.iter().any(|entry| {
        let same_mask = entry.get("modmask").and_then(|v| v.as_u64()) == Some(u64::from(modmask));
        let same_key = entry
            .get("key")
            .and_then(|v| v.as_str())
            .is_some_and(|k| k.eq_ignore_ascii_case(key));
        let is_mouse = entry
            .get("mouse")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let is_runecall = entry
            .get("description")
            .and_then(|v| v.as_str())
            .is_some_and(|d| d.starts_with("runecall:"));
        same_mask && same_key && !is_mouse && !is_runecall
    })
}

fn unbind_compositor(binding: &ActiveBinding) {
    match binding {
        ActiveBinding::HyprlandLua { slot } => {
            let code = format!("if _G.{slot} then _G.{slot}:unbind() _G.{slot} = nil end");
            let _ = super::run_output("hyprctl", &["eval", &code]);
        }
        ActiveBinding::HyprlandLegacy { spec } => {
            let _ = super::run_output("hyprctl", &["keyword", "unbind", spec]);
        }
        ActiveBinding::Sway { chord } => {
            let cmd = format!("unbindsym {chord}");
            let _ = super::run_output("swaymsg", &[&cmd]);
        }
    }
}

impl HotkeyManager {
    pub fn clear(&self, target: HotkeyTarget) {
        let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let prev = match target {
            HotkeyTarget::Main => guard.main.take(),
            HotkeyTarget::Clipboard => guard.clipboard.take(),
        };
        if let Some((_, binding)) = prev {
            unbind_compositor(&binding);
        }
    }

    pub fn bind(&self, target: HotkeyTarget, chord: &str) -> Result<(), String> {
        let parsed =
            ParsedChord::parse(chord).ok_or_else(|| format!("Invalid shortcut `{chord}`"))?;
        let exe = std::env::current_exe()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|_| "runecall".to_owned());
        let subcmd = target_subcommand(target);
        let label = crate::config::hotkey_label(chord);

        if super::is_hyprland() {
            let modmask = parsed.hyprland_modmask();
            let hypr_key = parsed.hyprland_key();

            let slot = target_slot(target);
            // Clear any stale bind left in this Runecall slot (e.g. after a restart or crash)
            // before checking whether another Hyprland bind already owns the chord.
            let clear_code = format!("if _G.{slot} then _G.{slot}:unbind() _G.{slot} = nil end");
            let _ = super::run_output("hyprctl", &["eval", &clear_code]);

            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Ok(out) = super::run_output("hyprctl", &["binds", "-j"])
                && out.status.success()
                && hyprland_bind_exists(&String::from_utf8_lossy(&out.stdout), modmask, &hypr_key)
            {
                return Err(format!("{label} is already bound in Hyprland"));
            }

            let lua_chord = parsed.hyprland_lua_chord();
            let shell_cmd = format!("'{}' {subcmd}", exe.replace('\'', "'\\''"));
            let eval_code = format!(
                "_G.{slot} = hl.bind(\"{}\", hl.dsp.exec_cmd(\"{}\"))",
                lua_escape(&lua_chord),
                lua_escape(&shell_cmd),
            );
            let eval_out = super::run_output("hyprctl", &["eval", &eval_code]);
            let binding = if let Ok(out) = eval_out
                && out.status.success()
                && String::from_utf8_lossy(&out.stdout).trim() == "ok"
            {
                ActiveBinding::HyprlandLua { slot }
            } else {
                // Fallback for classic hyprland.conf (non-Lua) sessions.
                let spec = format!("{}, {hypr_key}", parsed.hyprland_mods_str());
                let bind_arg = format!("{spec}, exec, {shell_cmd}");
                let out = super::run_output("hyprctl", &["keyword", "bind", &bind_arg])?;
                let reply = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !out.status.success() || reply.to_ascii_lowercase().contains("unknown") {
                    return Err(format!("Could not register {label} in Hyprland ({reply})"));
                }
                ActiveBinding::HyprlandLegacy { spec }
            };

            let prev = match target {
                HotkeyTarget::Main => guard.main.replace((chord.to_owned(), binding)),
                HotkeyTarget::Clipboard => guard.clipboard.replace((chord.to_owned(), binding)),
            };
            if let Some((_, old)) = prev
                && !matches!(old, ActiveBinding::HyprlandLua { .. })
            {
                unbind_compositor(&old);
            }
            return Ok(());
        }

        if super::is_sway() {
            let sway_chord = parsed.sway_chord();
            let shell_cmd = format!("'{}' {subcmd}", exe.replace('\'', "'\\''"));
            let cmd = format!("bindsym {sway_chord} exec {shell_cmd}");
            let out = super::run_output("swaymsg", &[&cmd])?;
            if !out.status.success() {
                return Err(format!("Could not register {label} in Sway"));
            }
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let prev = match target {
                HotkeyTarget::Main => guard
                    .main
                    .replace((chord.to_owned(), ActiveBinding::Sway { chord: sway_chord })),
                HotkeyTarget::Clipboard => guard
                    .clipboard
                    .replace((chord.to_owned(), ActiveBinding::Sway { chord: sway_chord })),
            };
            if let Some((_, old)) = prev {
                unbind_compositor(&old);
            }
            return Ok(());
        }

        Err(format!(
            "Your Wayland compositor declined global shortcut `{label}`; bind `{exe} {subcmd}` in your desktop shortcut settings"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chords_and_formats_hyprland_and_sway() {
        let chord = ParsedChord::parse("super+shift+space").unwrap();
        assert_eq!(chord.hyprland_modmask(), 64 | 1);
        assert_eq!(chord.hyprland_lua_chord(), "SUPER + SHIFT + SPACE");
        assert_eq!(chord.sway_chord(), "Mod4+Shift+space");

        let ctrl_v = ParsedChord::parse("ctrl+alt+v").unwrap();
        assert_eq!(ctrl_v.hyprland_modmask(), 4 | 8);
        assert_eq!(ctrl_v.hyprland_lua_chord(), "CTRL + ALT + V");
        assert_eq!(ctrl_v.sway_chord(), "Control+Mod1+v");
    }

    #[test]
    fn detects_existing_hyprland_bind_conflicts() {
        let json = r#"[
            {"modmask": 64, "key": "SPACE", "mouse": false},
            {"modmask": 64, "key": "mouse:272", "mouse": true}
        ]"#;
        assert!(hyprland_bind_exists(json, 64, "space"));
        assert!(!hyprland_bind_exists(json, 64, "f19"));
        assert!(!hyprland_bind_exists(json, 64, "mouse:272"));
    }
}
