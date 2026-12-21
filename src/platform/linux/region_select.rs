//! Linux screen region selector for Text from Screen (OCR).
//!
//! Uses `hyprpicker -r -z` (with optional `libhyprpicker_notransform.so` LD_PRELOAD shim) +
//! `slurp` + `grim` on Hyprland/Sway, the XDG Desktop Portal's interactive screenshot dialog on
//! other Wayland desktops (GNOME/KDE), and `maim` on X11.

use std::process::{Child, Command, Stdio};

use crate::platform::png_util::{decode_png, png_dimensions};
use crate::platform::{CaptureCancel, RegionCapture};

const PORTAL_MAX_DIM: u32 = 16_384;
const PORTAL_MAX_PIXELS: u64 = 40_000_000;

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

fn validate_portal_dimensions(width: u32, height: u32) -> Result<(), String> {
    if width > PORTAL_MAX_DIM
        || height > PORTAL_MAX_DIM
        || u64::from(width).saturating_mul(u64::from(height)) > PORTAL_MAX_PIXELS
    {
        return Err(format!(
            "Captured screenshot is too large ({width}x{height}); the limit is 16,384 px per side and 40,000,000 pixels"
        ));
    }
    Ok(())
}

pub fn select_screen_region(
    cancel: &CaptureCancel,
    epoch: u64,
) -> Result<Option<RegionCapture>, String> {
    if super::is_wayland() && !(super::is_hyprland() || super::is_sway()) {
        let Some(bytes) = super::portal::take_screenshot(true, cancel, epoch)
            .map_err(|err| format!("Text from Screen portal capture failed: {err}"))?
        else {
            return Ok(None);
        };
        let (width, height) = png_dimensions(&bytes)?;
        validate_portal_dimensions(width, height)?;
        if width < 4 || height < 4 {
            return Ok(None);
        }
        return Ok(Some(RegionCapture::Png(bytes)));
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
        let (width, height, rgba) = decode_png(&grim.stdout)?;
        return Ok(Some(RegionCapture::Rgba {
            width,
            height,
            rgba,
        }));
    }

    if super::is_native_x11() && super::command_exists("maim") {
        let out = super::run_output("maim", &["-s", "-f", "png"])?;
        if !out.status.success() {
            return Ok(None);
        }
        let (width, height, rgba) = decode_png(&out.stdout)?;
        if width < 4 || height < 4 {
            return Ok(None);
        }
        return Ok(Some(RegionCapture::Rgba {
            width,
            height,
            rgba,
        }));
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
            "Text from Screen on Wayland requires `grim` and `slurp` on Hyprland/Sway. Text recognition also requires {}.",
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
        "Text from Screen requires `grim` + `slurp` (Hyprland/Sway) or `maim` (X11) for region capture. Text recognition also requires {}.",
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

    #[test]
    fn validates_portal_capture_dimensions() {
        assert!(validate_portal_dimensions(7680, 2160).is_ok());
        assert!(validate_portal_dimensions(16_384, 2441).is_ok());
        assert!(validate_portal_dimensions(16_385, 100).is_err());
        assert!(validate_portal_dimensions(10_000, 5_000).is_err());
    }
}
