//! Linux screen colour picker using `hyprpicker` (with optional transform preload shim)
//! and `grim` + `slurp -p` fallback.

use std::process::{Command, Stdio};

pub fn pick_color() -> Result<Option<String>, String> {
    if super::is_wayland() && super::command_exists("hyprpicker") {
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
        let geom = String::from_utf8_lossy(&slurp.stdout).trim().to_owned();
        if geom.is_empty() {
            return Ok(None);
        }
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

    Err("Colour picker requires `hyprpicker` or `grim` + `slurp`".to_owned())
}
