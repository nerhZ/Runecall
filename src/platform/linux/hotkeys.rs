//! Dynamic compositor hotkey registration for Hyprland and Sway.
//!
//! Registers compositor bindings pointing at Runecall's CLI IPC socket (`runecall toggle` /
//! `runecall clipboard`) instead of blocking on the Wayland GlobalShortcuts portal. Runecall
//! unbinds any bindings it created when rebinding or exiting. Other Wayland desktops use the
//! portal through the tracked background worker in `platform::real`.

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
            "printscreen" | "print" | "prtsc" => "Print".to_owned(),
            "," | "comma" => "comma".to_owned(),
            "." | "period" => "period".to_owned(),
            "/" | "slash" => "slash".to_owned(),
            "\\" | "backslash" => "backslash".to_owned(),
            ";" | "semicolon" => "semicolon".to_owned(),
            "'" | "apostrophe" | "quote" => "apostrophe".to_owned(),
            "[" | "bracketleft" => "bracketleft".to_owned(),
            "]" | "bracketright" => "bracketright".to_owned(),
            "-" | "minus" => "minus".to_owned(),
            "=" | "equal" | "+" | "plus" => "equal".to_owned(),
            "`" | "grave" | "backquote" => "grave".to_owned(),
            k if k.len() > 1
                && k.starts_with('f')
                && k[1..].chars().all(|c| c.is_ascii_digit()) =>
            {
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
            "printscreen" | "print" | "prtsc" => "Print".to_owned(),
            "," | "comma" => "comma".to_owned(),
            "." | "period" => "period".to_owned(),
            "/" | "slash" => "slash".to_owned(),
            "\\" | "backslash" => "backslash".to_owned(),
            ";" | "semicolon" => "semicolon".to_owned(),
            "'" | "apostrophe" | "quote" => "apostrophe".to_owned(),
            "[" | "bracketleft" => "bracketleft".to_owned(),
            "]" | "bracketright" => "bracketright".to_owned(),
            "-" | "minus" => "minus".to_owned(),
            "=" | "equal" | "+" | "plus" => "equal".to_owned(),
            "`" | "grave" | "backquote" => "grave".to_owned(),
            k if k.len() > 1
                && k.starts_with('f')
                && k[1..].chars().all(|c| c.is_ascii_digit()) =>
            {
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

fn same_physical_chord(raw: &str, parsed: &ParsedChord) -> bool {
    ParsedChord::parse(raw).is_some_and(|other| {
        other.hyprland_modmask() == parsed.hyprland_modmask()
            && other
                .hyprland_key()
                .eq_ignore_ascii_case(&parsed.hyprland_key())
    })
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

fn is_runecall_owned_bind(entry: &Value) -> bool {
    if entry
        .get("description")
        .and_then(|v| v.as_str())
        .is_some_and(|d| d.starts_with("runecall:"))
    {
        return true;
    }
    let arg = entry.get("arg").and_then(|v| v.as_str()).unwrap_or("");
    let lower = arg.to_ascii_lowercase();
    lower.contains("runecall") && (lower.contains(" toggle") || lower.contains(" clipboard"))
}

fn matches_hyprland_chord(entry: &Value, modmask: u32, key: &str) -> bool {
    let same_mask = entry.get("modmask").and_then(|v| v.as_u64()) == Some(u64::from(modmask));
    let same_key = entry
        .get("key")
        .and_then(|v| v.as_str())
        .is_some_and(|k| k.eq_ignore_ascii_case(key));
    let is_mouse = entry
        .get("mouse")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    same_mask && same_key && !is_mouse
}

/// Returns `true` if `hyprctl binds -j` reports a non-Runecall bind with the same `(modmask, key)`.
pub fn hyprland_bind_exists(binds_json: &str, modmask: u32, key: &str) -> bool {
    let Ok(Value::Array(binds)) = serde_json::from_str::<Value>(binds_json) else {
        return false;
    };
    binds
        .iter()
        .any(|entry| matches_hyprland_chord(entry, modmask, key) && !is_runecall_owned_bind(entry))
}

/// Returns `true` if `hyprctl binds -j` already has a Runecall-owned bind for this chord.
fn hyprland_owned_bind_exists(binds_json: &str, modmask: u32, key: &str) -> bool {
    let Ok(Value::Array(binds)) = serde_json::from_str::<Value>(binds_json) else {
        return false;
    };
    binds
        .iter()
        .any(|entry| matches_hyprland_chord(entry, modmask, key) && is_runecall_owned_bind(entry))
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
            let mut guard = self.state.lock().unwrap_or_else(|e| e.into_inner());
            let current_chord = match target {
                HotkeyTarget::Main => guard.main.as_ref().map(|(c, _)| c.clone()),
                HotkeyTarget::Clipboard => guard.clipboard.as_ref().map(|(c, _)| c.clone()),
            };
            if current_chord
                .as_deref()
                .is_some_and(|current| same_physical_chord(current, &parsed))
            {
                return Ok(());
            }
            let other_chord = match target {
                HotkeyTarget::Main => guard.clipboard.as_ref().map(|(c, _)| c.as_str()),
                HotkeyTarget::Clipboard => guard.main.as_ref().map(|(c, _)| c.as_str()),
            };
            if other_chord.is_some_and(|other| same_physical_chord(other, &parsed)) {
                return Err(format!(
                    "{label} is already bound to Runecall's other hotkey"
                ));
            }

            let binds_json = super::run_output("hyprctl", &["binds", "-j"])
                .ok()
                .filter(|out| out.status.success())
                .map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
            if let Some(json) = binds_json.as_deref()
                && hyprland_bind_exists(json, modmask, &hypr_key)
            {
                return Err(format!("{label} is already bound in Hyprland"));
            }

            let lua_chord = parsed.hyprland_lua_chord();
            let shell_cmd = format!("'{}' {subcmd}", exe.replace('\'', "'\\''"));
            // Rebind atomically in Lua: keep the old binding if the new one fails, and unbind the
            // old one only after the new bind succeeds.
            let eval_code = format!(
                "local _old = _G.{slot}; local _new = hl.bind(\"{}\", hl.dsp.exec_cmd(\"{}\")); if not _new then error(\"runecall bind failed\") end; if _old then _old:unbind() end; _G.{slot} = _new",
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
                // Remove a stale Runecall bind (for example from a crashed process) before adding
                // the replacement; non-Runecall conflicts were rejected above.
                if binds_json
                    .as_deref()
                    .is_some_and(|json| hyprland_owned_bind_exists(json, modmask, &hypr_key))
                {
                    let _ = super::run_output("hyprctl", &["keyword", "unbind", &spec]);
                }
                let bind_arg = format!("{spec}, exec, {shell_cmd}");
                let out = super::run_output("hyprctl", &["keyword", "bind", &bind_arg])?;
                let reply = String::from_utf8_lossy(&out.stdout).trim().to_owned();
                if !out.status.success() || reply.to_ascii_lowercase().contains("unknown") {
                    return Err(format!("Could not register {label} in Hyprland ({reply})"));
                }
                ActiveBinding::HyprlandLegacy { spec }
            };

            let new_is_lua = matches!(&binding, ActiveBinding::HyprlandLua { .. });
            let prev = match target {
                HotkeyTarget::Main => guard.main.replace((chord.to_owned(), binding)),
                HotkeyTarget::Clipboard => guard.clipboard.replace((chord.to_owned(), binding)),
            };
            if let Some((_, old)) = prev {
                // A replaced Lua binding was already unbound inside the Lua script above;
                // unbinding its slot name again would remove the new binding.
                if !(new_is_lua && matches!(&old, ActiveBinding::HyprlandLua { .. })) {
                    unbind_compositor(&old);
                }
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

        let comma = ParsedChord::parse("ctrl+,").unwrap();
        assert_eq!(comma.hyprland_key(), "comma");
        assert_eq!(comma.sway_chord(), "Control+comma");
        let letter_f = ParsedChord::parse("alt+f").unwrap();
        assert_eq!(letter_f.hyprland_key(), "F");
        assert_eq!(letter_f.sway_chord(), "Mod1+f");
        let quote = ParsedChord::parse("ctrl+quote").unwrap();
        assert_eq!(quote.hyprland_key(), "apostrophe");
        assert_eq!(quote.sway_chord(), "Control+apostrophe");
        let plus = ParsedChord::parse("ctrl+plus").unwrap();
        assert_eq!(plus.hyprland_key(), "equal");
        assert_eq!(plus.sway_chord(), "Control+equal");
    }

    #[test]
    fn detects_existing_hyprland_bind_conflicts() {
        let json = r#"[
            {"modmask": 64, "key": "SPACE", "mouse": false},
            {"modmask": 64, "key": "mouse:272", "mouse": true},
            {"modmask": 64, "key": "K", "mouse": false, "arg": "'/usr/bin/runecall' toggle"},
            {"modmask": 64, "key": "J", "mouse": false, "description": "runecall:main"}
        ]"#;
        assert!(hyprland_bind_exists(json, 64, "space"));
        assert!(!hyprland_bind_exists(json, 64, "f19"));
        assert!(!hyprland_bind_exists(json, 64, "mouse:272"));
        assert!(!hyprland_bind_exists(json, 64, "k"));
        assert!(!hyprland_bind_exists(json, 64, "j"));
        assert!(hyprland_owned_bind_exists(json, 64, "k"));
        assert!(hyprland_owned_bind_exists(json, 64, "j"));
        assert!(!hyprland_owned_bind_exists(json, 64, "space"));
    }
}
