//! Linux screen colour picker using `hyprpicker` (with optional transform preload shim)
//! and `grim` + `slurp -p` fallback.

use std::process::{Command, Stdio};

/// Normalise `slurp -p` output (`"x,y"` or `"x,y wxh"`) into valid `grim -g` geometry.
pub fn normalize_slurp_point(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains(char::is_whitespace) {
        return Some(trimmed.to_owned());
    }
    let (x, y) = trimmed.split_once(',')?;
    let _x: i32 = x.trim().parse().ok()?;
    let _y: i32 = y.trim().parse().ok()?;
    Some(format!("{trimmed} 1x1"))
}

pub fn pick_color() -> Result<Option<String>, String> {
    if super::is_wayland() && !(super::is_hyprland() || super::is_sway()) {
        return Err(
            "Colour picker on Wayland requires Hyprland or Sway; GNOME/KDE Wayland is not supported"
                .to_owned(),
        );
    }
    if super::is_hyprland() && super::command_exists("hyprpicker") {
        let mut cmd = Command::new("hyprpicker");
        cmd.args(["-n", "-f", "hex"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(shim) = super::hyprpicker_preload_path() {
            cmd.env("LD_PRELOAD", shim);
        }
        let out = cmd
            .output()
            .map_err(|err| format!("hyprpicker failed: {err}"))?;
        if !out.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if text.starts_with('#') && text.len() == 7 {
            return Ok(Some(text.to_ascii_lowercase()));
        }
        return Ok(None);
    }

    if super::is_wayland() && super::command_exists("grim") && super::command_exists("slurp") {
        let slurp = super::run_output("slurp", &["-p"])?;
        if !slurp.status.success() {
            return Ok(None);
        }
        let Some(geom) = normalize_slurp_point(&String::from_utf8_lossy(&slurp.stdout)) else {
            return Ok(None);
        };
        let grim = super::run_output("grim", &["-g", &geom, "-t", "png", "-"])?;
        if !grim.status.success() {
            return Err("Could not sample pixel with grim".to_owned());
        }
        let (w, h, rgba) = crate::platform::png_util::decode_png(&grim.stdout)?;
        if w > 0 && h > 0 && rgba.len() >= 4 {
            return Ok(Some(format!(
                "#{:02x}{:02x}{:02x}",
                rgba[0], rgba[1], rgba[2]
            )));
        }
        return Ok(None);
    }

    if super::is_native_x11() {
        if super::command_exists("xcolor")
            && let Ok(out) = super::run_output("xcolor", &["--format", "hex"])
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            if text.starts_with('#') && text.len() == 7 {
                return Ok(Some(text.to_ascii_lowercase()));
            }
            return Ok(None);
        }
        if super::command_exists("grabc")
            && let Ok(out) = super::run_output("grabc", &[])
            && out.status.success()
        {
            let text = String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_owned();
            if text.starts_with('#') && text.len() == 7 {
                return Ok(Some(text.to_ascii_lowercase()));
            }
            return Ok(None);
        }
    }

    Err("Colour picker requires `hyprpicker`, `grim` + `slurp` (Wayland), or `xcolor`/`grabc` (X11)".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_slurp_point_for_grim() {
        assert_eq!(
            normalize_slurp_point("420,180"),
            Some("420,180 1x1".to_owned())
        );
        assert_eq!(
            normalize_slurp_point("420,180 2x2"),
            Some("420,180 2x2".to_owned())
        );
        assert_eq!(normalize_slurp_point(""), None);
        assert_eq!(normalize_slurp_point("invalid"), None);
    }
}
