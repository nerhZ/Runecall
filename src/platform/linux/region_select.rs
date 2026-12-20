//! Linux screen region selector for Text from Screen (OCR).
//!
//! Uses `hyprpicker -r -z` (with optional `libhyprpicker_notransform.so` LD_PRELOAD shim) +
//! `slurp` + `grim` on Wayland, with `maim` fallback on X11.

use std::process::{Child, Command, Stdio};

use crate::platform::png_util::decode_png;

struct FreezeGuard(Option<Child>);

impl Drop for FreezeGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn parse_slurp_dims(geom: &str) -> Option<(u32, u32)> {
    // Format: "X,Y WxH"
    let size = geom.split_whitespace().nth(1)?;
    let (w, h) = size.split_once('x')?;
    Some((w.parse().ok()?, h.parse().ok()?))
}

pub fn select_screen_region() -> Result<Option<(u32, u32, Vec<u8>)>, String> {
    if super::is_wayland() && !(super::is_hyprland() || super::is_sway()) {
        return Err(format!(
            "Text from Screen on Wayland requires a wlroots compositor such as Hyprland or Sway with `grim` and `slurp`; on GNOME/KDE Wayland use clipboard-image OCR instead. Text recognition also requires {}.",
            super::ocr::TESSERACT_INSTALL_HINT
        ));
    }
    if super::is_wayland() && super::command_exists("slurp") && super::command_exists("grim") {
        let mut freeze = FreezeGuard(None);
        if super::command_exists("hyprpicker") {
            let mut cmd = Command::new("hyprpicker");
            cmd.args(["-r", "-z"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if let Some(shim) = super::hyprpicker_preload_path() {
                cmd.env("LD_PRELOAD", shim);
            }
            if let Ok(child) = cmd.spawn() {
                freeze.0 = Some(child);
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        }
        let slurp = super::run_output("slurp", &["-b", "#00000080", "-c", "#888888ff", "-w", "1"])?;
        if !slurp.status.success() {
            return Ok(None);
        }
        let region = String::from_utf8_lossy(&slurp.stdout).trim().to_owned();
        if region.is_empty() {
            return Ok(None);
        }
        if let Some((w, h)) = parse_slurp_dims(&region)
            && (w < 4 || h < 4)
        {
            return Ok(None);
        }
        let grim = super::run_output("grim", &["-g", &region, "-t", "png", "-"])?;
        drop(freeze);
        if !grim.status.success() {
            return Err("Could not capture selected region with grim".to_owned());
        }
        let decoded = decode_png(&grim.stdout)?;
        return Ok(Some(decoded));
    }

    if super::is_native_x11() && super::command_exists("maim") {
        let out = super::run_output("maim", &["-s", "-f", "png"])?;
        if !out.status.success() {
            return Ok(None);
        }
        let decoded = decode_png(&out.stdout)?;
        if decoded.0 < 4 || decoded.1 < 4 {
            return Ok(None);
        }
        return Ok(Some(decoded));
    }

    if super::is_wayland() {
        let missing: Vec<&str> = ["grim", "slurp"]
            .into_iter()
            .filter(|tool| !super::command_exists(tool))
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "Text from Screen on Wayland requires `grim` and `slurp` (missing: {}). Text recognition also requires {}.",
                missing
                    .iter()
                    .map(|tool| format!("`{tool}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                super::ocr::TESSERACT_INSTALL_HINT
            ));
        }
        return Err(format!(
            "Text from Screen on Wayland requires a wlroots compositor such as Hyprland or Sway with `grim` and `slurp`; on GNOME/KDE Wayland use clipboard-image OCR instead. Text recognition also requires {}.",
            super::ocr::TESSERACT_INSTALL_HINT
        ));
    }
    if super::is_native_x11() {
        return Err(format!(
            "Text from Screen on X11 requires `maim` for region capture. Text recognition also requires {}.",
            super::ocr::TESSERACT_INSTALL_HINT
        ));
    }
    Err(format!(
        "Text from Screen requires `grim` + `slurp` (Wayland) or `maim` (X11) for region capture. Text recognition also requires {}.",
        super::ocr::TESSERACT_INSTALL_HINT
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_slurp_dimensions() {
        assert_eq!(parse_slurp_dims("100,200 640x480"), Some((640, 480)));
        assert_eq!(parse_slurp_dims("invalid"), None);
    }
}
