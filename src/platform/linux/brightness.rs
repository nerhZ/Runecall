//! Linux display brightness via `/sys/class/backlight`, `brightnessctl`, and optional `ddcutil`.

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::brightness::BrightnessInfo;

fn read_sysfs_backlight() -> Option<BrightnessInfo> {
    let base = Path::new("/sys/class/backlight");
    let entries = fs::read_dir(base).ok()?;
    for entry in entries.flatten() {
        let dir = entry.path();
        let cur = fs::read_to_string(dir.join("brightness"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        let max = fs::read_to_string(dir.join("max_brightness"))
            .ok()?
            .trim()
            .parse::<u32>()
            .ok()?;
        if max == 0 {
            continue;
        }
        let percent = ((u64::from(cur) * 100 + u64::from(max) / 2) / u64::from(max)).min(100) as u8;
        return Some(BrightnessInfo {
            percent,
            min: 0,
            max: 100,
        });
    }
    None
}

fn read_brightnessctl() -> Option<BrightnessInfo> {
    if !super::command_exists("brightnessctl") {
        return None;
    }
    let out = super::run_output("brightnessctl", &["-m", "info"]).ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Format: device,class,current,percent%,max
    let line = text.lines().next()?;
    let pct_str = line.split(',').nth(3)?.trim().strip_suffix('%')?;
    let percent = pct_str.parse::<u8>().ok()?.min(100);
    Some(BrightnessInfo {
        percent,
        min: 0,
        max: 100,
    })
}

fn read_ddcutil() -> Option<BrightnessInfo> {
    if !super::command_exists("ddcutil") {
        return None;
    }
    let out = super::run_output("ddcutil", &["getvcp", "10", "--terse"]).ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    // Format: VCP 10 C <current> <max>
    let mut parts = text.split_whitespace();
    if parts.next()? != "VCP" {
        return None;
    }
    let _code = parts.next()?;
    let _kind = parts.next()?;
    let cur = parts.next()?.parse::<u32>().ok()?;
    let max = parts.next()?.parse::<u32>().ok()?.max(1);
    let percent = ((u64::from(cur) * 100 + u64::from(max) / 2) / u64::from(max)).min(100) as u8;
    Some(BrightnessInfo {
        percent,
        min: 0,
        max: 100,
    })
}

pub fn read() -> Result<BrightnessInfo, String> {
    if let Some(info) = read_sysfs_backlight() {
        return Ok(info);
    }
    if let Some(info) = read_brightnessctl() {
        return Ok(info);
    }
    if let Some(info) = read_ddcutil() {
        return Ok(info);
    }
    Err("No controllable backlight or DDC/CI display found".to_owned())
}

pub fn set(percent: u8) -> Result<BrightnessInfo, String> {
    let clamped = percent.min(100);
    if read_sysfs_backlight().is_some() && super::command_exists("brightnessctl") {
        let arg = format!("{clamped}%");
        let status = Command::new("brightnessctl")
            .args(["-q", "set", &arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("brightnessctl failed: {err}"))?;
        if status.success() {
            return read();
        }
    }
    if super::command_exists("ddcutil") {
        let status = Command::new("ddcutil")
            .args(["setvcp", "10", &clamped.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("ddcutil failed: {err}"))?;
        if status.success() {
            return read();
        }
    }
    Err("Brightness control requires a backlight device (`brightnessctl`) or `ddcutil`".to_owned())
}
