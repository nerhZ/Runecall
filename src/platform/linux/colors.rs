//! Linux screen colour picker using `hyprpicker` (with optional transform preload shim),
//! `grim` + `slurp -p` fallback on Hyprland/Sway, and the XDG Desktop Portal on GNOME/KDE.

use std::process::{Command, Stdio};

use crate::platform::CaptureCancel;

/// Format 8-bit RGB channels as a lowercase `#rrggbb` hex colour.
pub fn rgb_to_hex(red: u8, green: u8, blue: u8) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Normalise `slurp -p` output (`"x,y"` or `"x,y wxh"`) into valid `grim -g` geometry.
fn parse_slurp_point(raw: &str) -> Option<(i32, i32)> {
    let (x, y) = raw.split_once(',')?;
    if y.contains(',') {
        return None;
    }
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn parse_slurp_size(raw: &str) -> Option<(u32, u32)> {
    let (width, height) = raw.split_once('x')?;
    if height.contains('x') {
        return None;
    }
    let width: u32 = width.parse().ok()?;
    let height: u32 = height.parse().ok()?;
    (width > 0 && height > 0).then_some((width, height))
}

pub fn normalize_slurp_point(raw: &str) -> Option<String> {
    let mut parts = raw.split_whitespace();
    let (x, y) = parse_slurp_point(parts.next()?)?;
    let size = parts.next();
    if parts.next().is_some() {
        return None;
    }
    if let Some(size) = size {
        let (width, height) = parse_slurp_size(size)?;
        Some(format!("{x},{y} {width}x{height}"))
    } else {
        Some(format!("{x},{y} 1x1"))
    }
}

pub fn pick_color(cancel: &CaptureCancel, epoch: u64) -> Result<Option<String>, String> {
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

    if super::is_wayland()
        && (super::is_hyprland() || super::is_sway())
        && super::command_exists("grim")
        && super::command_exists("slurp")
    {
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
            return Ok(Some(rgb_to_hex(rgba[0], rgba[1], rgba[2])));
        }
        return Ok(None);
    }

    if super::is_wayland() && !(super::is_hyprland() || super::is_sway()) {
        return super::portal::pick_color(cancel, epoch)
            .map(|picked| picked.map(|(red, green, blue)| rgb_to_hex(red, green, blue)))
            .map_err(|err| format!("Colour picker portal failed: {err}"));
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

    Err(
        "Colour picker requires `hyprpicker`, `grim` + `slurp` (Hyprland/Sway), or `xcolor`/`grabc` (X11)"
            .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_linux_rejects_malformed_slurp_geometry() {
        assert_eq!(normalize_slurp_point("not a point"), None);
        assert_eq!(normalize_slurp_point("420,180 garbage"), None);
        assert_eq!(normalize_slurp_point("420,180 0x2"), None);
    }

    #[test]
    fn formats_rgb_as_lowercase_hex() {
        assert_eq!(rgb_to_hex(0, 0, 0), "#000000");
        assert_eq!(rgb_to_hex(255, 128, 16), "#ff8010");
    }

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
