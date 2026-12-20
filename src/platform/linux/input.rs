//! Linux input synthesis for pasting into the previously focused window.

use std::process::{Command, Stdio};
use std::time::Duration;

pub fn paste_after_restore(previous: isize, cursor_left: usize) -> Result<(), String> {
    let cursor_left = cursor_left.min(200);
    if previous != 0 {
        super::windows::focus_window(previous).map_err(|err| {
            format!("Copied to clipboard, but could not restore the previous window: {err}")
        })?;
        std::thread::sleep(Duration::from_millis(100));
    } else {
        // No tracked previous window (for example GNOME/KDE Wayland): give the hide a moment to
        // settle so Ctrl+V is not delivered to Runecall's own window.
        std::thread::sleep(Duration::from_millis(100));
    }
    if super::is_wayland() {
        if super::command_exists("wtype") {
            let mut cmd = Command::new("wtype");
            cmd.args(["-M", "ctrl", "-k", "v", "-m", "ctrl"]);
            for _ in 0..cursor_left {
                cmd.args(["-k", "Left"]);
            }
            let status = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("wtype failed: {err}"))?;
            if status.success() {
                return Ok(());
            }
        }
        if super::command_exists("ydotool") {
            // Linux input event codes: 29 = KEY_LEFTCTRL, 47 = KEY_V, 105 = KEY_LEFT.
            let mut cmd = Command::new("ydotool");
            cmd.args(["key", "29:1", "47:1", "47:0", "29:0"]);
            for _ in 0..cursor_left {
                cmd.args(["105:1", "105:0"]);
            }
            let status = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("ydotool failed: {err}"))?;
            if status.success() {
                return Ok(());
            }
        }
        if super::is_hyprland() && previous != 0 {
            let target = format!("address:0x{:x}", previous as usize);
            let spec = format!("CTRL, V, {target}");
            let status = Command::new("hyprctl")
                .args(["dispatch", "sendshortcut", &spec])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("hyprctl sendshortcut failed: {err}"))?;
            if status.success() {
                for _ in 0..cursor_left {
                    let left = format!(", Left, {target}");
                    let _ = Command::new("hyprctl")
                        .args(["dispatch", "sendshortcut", &left])
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
                return Ok(());
            }
        }
        return Err(
            "Copied to clipboard; install `wtype` or `ydotool` for automatic paste on Wayland"
                .to_owned(),
        );
    }
    if super::command_exists("xdotool") {
        let status = Command::new("xdotool")
            .args(["key", "--clearmodifiers", "ctrl+v"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|err| format!("xdotool failed: {err}"))?;
        if status.success() {
            for _ in 0..cursor_left {
                let _ = Command::new("xdotool")
                    .args(["key", "--clearmodifiers", "Left"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status();
            }
            return Ok(());
        }
    }
    Err(
        "Copied to clipboard; install `xdotool` (X11) or `wtype` (Wayland) for auto-paste"
            .to_owned(),
    )
}
