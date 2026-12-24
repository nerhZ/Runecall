//! Linux window enumeration, focus restoration, process metadata, and window snapping.
//!
//! Backends:
//! - Hyprland (`hyprctl`)
//! - Sway (`swaymsg`)
//! - X11 (`wmctrl` / `xdotool`)

use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::model::{SystemAction, WindowEntry};

/// Friendly display name derived from a Linux window class or binary stem.
pub fn friendly_process_name(stem: &str) -> String {
    let clean = stem.trim();
    if clean.is_empty() {
        return String::new();
    }
    let tail = clean.rsplit(['.', '/', '\\']).next().unwrap_or(clean);
    let mut chars = tail.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// Parse `hyprctl clients -j` JSON into switchable windows, excluding `own_pid`.
pub fn parse_hyprland_clients(json: &str, own_pid: u32) -> Vec<WindowEntry> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        let mapped = item.get("mapped").and_then(|v| v.as_bool()).unwrap_or(true);
        if !mapped {
            continue;
        }
        let pid = item.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        if pid == 0 || pid == own_pid {
            continue;
        }
        let Some(addr_str) = item.get("address").and_then(|v| v.as_str()) else {
            continue;
        };
        let Some(hwnd) = parse_hex_address(addr_str) else {
            continue;
        };
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        if title.is_empty() {
            continue;
        }
        let class = item
            .get("class")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        let app = if class.is_empty() {
            process_image_path(pid)
                .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .map(|stem| friendly_process_name(&stem))
                .unwrap_or_default()
        } else {
            friendly_process_name(&class)
        };
        let minimized = item
            .get("hidden")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let icon_key = if class.is_empty() {
            None
        } else {
            Some(class.to_ascii_lowercase())
        };
        out.push(WindowEntry {
            hwnd,
            pid,
            title,
            app,
            minimized,
            icon_key,
        });
    }
    out
}

/// Parse `hyprctl activewindow -j` JSON into `(address, pid, class)`.
pub fn parse_hyprland_active(json: &str) -> Option<(isize, u32, String)> {
    let value: Value = serde_json::from_str(json).ok()?;
    let addr = parse_hex_address(value.get("address")?.as_str()?)?;
    let pid = value.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let class = value
        .get("class")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    Some((addr, pid, class))
}

fn parse_hex_address(raw: &str) -> Option<isize> {
    let trimmed = raw.trim();
    let hex = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    let unsigned = usize::from_str_radix(hex, 16).ok()?;
    (unsigned != 0).then_some(unsigned as isize)
}

fn collect_sway_windows(node: &Value, own_pid: u32, out: &mut Vec<WindowEntry>) {
    let node_type = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    let is_window = matches!(node_type, "con" | "floating_con")
        && node.get("pid").and_then(|v| v.as_u64()).is_some();
    if is_window {
        let pid = node.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        let id = node.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
        let title = node
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
        if id != 0 && pid != 0 && pid != own_pid && !title.is_empty() {
            let app_id = node
                .get("app_id")
                .and_then(|v| v.as_str())
                .or_else(|| {
                    node.get("window_properties")
                        .and_then(|p| p.get("class"))
                        .and_then(|v| v.as_str())
                })
                .unwrap_or("")
                .trim();
            out.push(WindowEntry {
                hwnd: id,
                pid,
                title,
                app: friendly_process_name(app_id),
                minimized: false,
                icon_key: (!app_id.is_empty()).then(|| app_id.to_ascii_lowercase()),
            });
        }
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(|v| v.as_array()) {
            for child in children {
                collect_sway_windows(child, own_pid, out);
            }
        }
    }
}

fn find_sway_focused(node: &Value) -> Option<(isize, u32, String)> {
    if node.get("focused").and_then(|v| v.as_bool()) == Some(true)
        && let Some(pid) = node.get("pid").and_then(|v| v.as_u64())
    {
        let id = node.get("id").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
        let class = node
            .get("app_id")
            .and_then(|v| v.as_str())
            .or_else(|| {
                node.get("window_properties")
                    .and_then(|p| p.get("class"))
                    .and_then(|v| v.as_str())
            })
            .unwrap_or("")
            .to_owned();
        if id != 0 {
            return Some((id, pid as u32, class));
        }
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(children) = node.get(key).and_then(|v| v.as_array()) {
            for child in children {
                if let Some(found) = find_sway_focused(child) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Parse `wmctrl -lpx` (or fallback `wmctrl -lp`) lines into switchable windows, excluding `own_pid`.
pub fn parse_wmctrl_lines(output: &str, own_pid: u32) -> Vec<WindowEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(id_str) = parts.next() else {
            continue;
        };
        let Some(_desktop) = parts.next() else {
            continue;
        };
        let Some(pid_str) = parts.next() else {
            continue;
        };
        let Ok(pid) = pid_str.parse::<u32>() else {
            continue;
        };
        if pid == 0 || pid == own_pid {
            continue;
        }
        let Some(hwnd) = parse_hex_address(id_str) else {
            continue;
        };
        let Some(col4) = parts.next() else {
            continue;
        };
        // `-lpx` puts `instance.Class` before host; `-lp` puts host directly.
        let (icon_key, app, title) = if col4.contains('.') {
            let class = col4.rsplit('.').next().unwrap_or(col4).trim();
            let _host = parts.next();
            let title = parts.collect::<Vec<&str>>().join(" ");
            (
                (!class.is_empty()).then(|| class.to_ascii_lowercase()),
                friendly_process_name(class),
                title,
            )
        } else {
            let title = parts.collect::<Vec<&str>>().join(" ");
            let app = process_image_path(pid)
                .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                .map(|stem| friendly_process_name(&stem))
                .unwrap_or_default();
            (None, app, title)
        };
        if title.is_empty() {
            continue;
        }
        out.push(WindowEntry {
            hwnd,
            pid,
            title,
            app,
            minimized: false,
            icon_key,
        });
    }
    out
}

pub fn list_windows(own_pid: u32) -> Vec<WindowEntry> {
    if super::is_hyprland()
        && let Ok(out) = super::run_output("hyprctl", &["clients", "-j"])
        && out.status.success()
    {
        return parse_hyprland_clients(&String::from_utf8_lossy(&out.stdout), own_pid);
    }
    if super::is_sway()
        && let Ok(out) = super::run_output("swaymsg", &["-t", "get_tree"])
        && out.status.success()
        && let Ok(tree) = serde_json::from_slice::<Value>(&out.stdout)
    {
        let mut windows = Vec::new();
        collect_sway_windows(&tree, own_pid, &mut windows);
        return windows;
    }
    if super::is_native_x11() && super::command_exists("wmctrl") {
        if let Ok(out) = super::run_output("wmctrl", &["-lpx"])
            && out.status.success()
        {
            return parse_wmctrl_lines(&String::from_utf8_lossy(&out.stdout), own_pid);
        }
        if let Ok(out) = super::run_output("wmctrl", &["-lp"])
            && out.status.success()
        {
            return parse_wmctrl_lines(&String::from_utf8_lossy(&out.stdout), own_pid);
        }
    }
    Vec::new()
}

pub fn active_window_class() -> Option<String> {
    if super::is_hyprland()
        && let Ok(out) = super::run_output("hyprctl", &["activewindow", "-j"])
        && out.status.success()
        && let Some((_, _, class)) = parse_hyprland_active(&String::from_utf8_lossy(&out.stdout))
        && !class.is_empty()
    {
        return Some(class);
    }
    if super::is_sway()
        && let Ok(out) = super::run_output("swaymsg", &["-t", "get_tree"])
        && out.status.success()
        && let Ok(tree) = serde_json::from_slice::<Value>(&out.stdout)
        && let Some((_, _, class)) = find_sway_focused(&tree)
        && !class.is_empty()
    {
        return Some(class);
    }
    if super::is_native_x11()
        && super::command_exists("xdotool")
        && let Ok(out) = super::run_output("xdotool", &["getactivewindow", "getwindowclassname"])
        && out.status.success()
    {
        let class = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        if !class.is_empty() {
            return Some(class);
        }
    }
    None
}

pub fn foreground_window() -> isize {
    if super::is_hyprland()
        && let Ok(out) = super::run_output("hyprctl", &["activewindow", "-j"])
        && out.status.success()
        && let Some((addr, _, _)) = parse_hyprland_active(&String::from_utf8_lossy(&out.stdout))
    {
        return addr;
    }
    if super::is_sway()
        && let Ok(out) = super::run_output("swaymsg", &["-t", "get_tree"])
        && out.status.success()
        && let Ok(tree) = serde_json::from_slice::<Value>(&out.stdout)
        && let Some((id, _, _)) = find_sway_focused(&tree)
    {
        return id;
    }
    if super::is_native_x11()
        && super::command_exists("xdotool")
        && let Ok(out) = super::run_output("xdotool", &["getactivewindow"])
        && out.status.success()
        && let Ok(id) = String::from_utf8_lossy(&out.stdout).trim().parse::<isize>()
    {
        return id;
    }
    0
}

pub fn window_pid(hwnd: isize) -> u32 {
    if hwnd == 0 {
        return 0;
    }
    for win in list_windows(0) {
        if win.hwnd == hwnd {
            return win.pid;
        }
    }
    if super::is_native_x11()
        && super::command_exists("xdotool")
        && let Ok(out) = super::run_output("xdotool", &["getwindowpid", &hwnd.to_string()])
        && out.status.success()
        && let Ok(pid) = String::from_utf8_lossy(&out.stdout).trim().parse::<u32>()
    {
        return pid;
    }
    0
}

pub fn is_shell_window(hwnd: isize) -> bool {
    if hwnd == 0 {
        return false;
    }
    if let Some(class) = active_window_class() {
        let lower = class.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "waybar" | "quickshell" | "swaync" | "mako" | "rofi" | "vicinae" | "runecall"
        ) {
            return true;
        }
    }
    false
}

pub fn focus_window(hwnd: isize) -> Result<(), String> {
    if hwnd == 0 {
        return Ok(());
    }
    if super::is_hyprland() {
        let addr = format!("address:0x{:x}", hwnd as usize);
        let status = Command::new("hyprctl")
            .args(["dispatch", "focuswindow", &addr])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|err| format!("hyprctl failed: {err}"))?;
        if status.status.success() {
            return Ok(());
        }
        return Err(format!(
            "Could not focus window: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    if super::is_sway() {
        let arg = format!("[con_id={hwnd}] focus");
        let status = Command::new("swaymsg")
            .arg(&arg)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|err| format!("swaymsg failed: {err}"))?;
        if status.status.success() {
            return Ok(());
        }
        return Err(format!(
            "Could not focus window: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ));
    }
    if super::is_native_x11() {
        if super::command_exists("wmctrl") {
            let id = format!("0x{:x}", hwnd as usize);
            let status = Command::new("wmctrl")
                .args(["-ia", &id])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("wmctrl failed: {err}"))?;
            if status.success() {
                return Ok(());
            }
        }
        if super::command_exists("xdotool") {
            let status = Command::new("xdotool")
                .args(["windowactivate", &hwnd.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|err| format!("xdotool failed: {err}"))?;
            if status.success() {
                return Ok(());
            }
        }
    }
    Err("No supported window manager tool found to focus windows".to_owned())
}

pub fn process_image_path(pid: u32) -> Option<PathBuf> {
    if pid == 0 {
        return None;
    }
    std::fs::read_link(format!("/proc/{pid}/exe")).ok()
}

pub fn kill_process(pid: u32) -> Result<(), String> {
    if pid == 0 || pid == std::process::id() {
        return Err("Refusing to terminate invalid process ID".to_owned());
    }
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|err| format!("kill failed: {err}"))?;
    if status.status.success() {
        Ok(())
    } else {
        Err(format!(
            "Could not close PID {pid}: {}",
            String::from_utf8_lossy(&status.stderr).trim()
        ))
    }
}

/// Parse Hyprland `monitors -j` into usable logical work area `(x, y, w, h)` accounting for
/// scale, rotation transform, and reserved bar/panel insets.
pub fn parse_hyprland_workarea(json: &str) -> Option<(i32, i32, i32, i32)> {
    let Value::Array(monitors) = serde_json::from_str::<Value>(json).ok()? else {
        return None;
    };
    let mon = monitors
        .iter()
        .find(|m| m.get("focused").and_then(|v| v.as_bool()) == Some(true))
        .or_else(|| monitors.first())?;
    let x = mon.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let y = mon.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
    let raw_w = mon.get("width").and_then(|v| v.as_i64()).unwrap_or(1920) as i32;
    let raw_h = mon.get("height").and_then(|v| v.as_i64()).unwrap_or(1080) as i32;
    let transform = mon.get("transform").and_then(|v| v.as_i64()).unwrap_or(0);
    let (rot_w, rot_h) = if matches!(transform, 1 | 3 | 5 | 7) {
        (raw_h, raw_w)
    } else {
        (raw_w, raw_h)
    };
    let scale = mon
        .get("scale")
        .and_then(|v| v.as_f64())
        .unwrap_or(1.0)
        .max(0.5);
    let logical_w = (rot_w as f64 / scale).round() as i32;
    let logical_h = (rot_h as f64 / scale).round() as i32;
    let (res_l, res_t, res_r, res_b) = mon
        .get("reserved")
        .and_then(|v| v.as_array())
        .filter(|a| a.len() == 4)
        .map(|a| {
            (
                a[0].as_i64().unwrap_or(0) as i32,
                a[1].as_i64().unwrap_or(0) as i32,
                a[2].as_i64().unwrap_or(0) as i32,
                a[3].as_i64().unwrap_or(0) as i32,
            )
        })
        .unwrap_or((0, 0, 0, 0));
    let usable_w = (logical_w - res_l - res_r).max(200);
    let usable_h = (logical_h - res_t - res_b).max(200);
    Some((x + res_l, y + res_t, usable_w, usable_h))
}

/// Parse `wmctrl -d` work area (`WA: X,Y WxH`) from the active desktop line.
pub fn parse_wmctrl_workarea(output: &str) -> Option<(i32, i32, i32, i32)> {
    let line = output
        .lines()
        .find(|l| l.split_whitespace().nth(1) == Some("*"))
        .or_else(|| output.lines().next())?;
    let idx = line.find("WA:")?;
    let rest = line[idx + 3..].trim();
    let mut parts = rest.split_whitespace();
    let (xs, ys) = parts.next()?.split_once(',')?;
    let (ws, hs) = parts.next()?.split_once('x')?;
    Some((
        xs.parse().ok()?,
        ys.parse().ok()?,
        ws.parse().ok()?,
        hs.parse().ok()?,
    ))
}

/// Parse primary or first connected monitor geometry from `xrandr --current`.
pub fn parse_xrandr_geometry(output: &str) -> Option<(i32, i32, i32, i32)> {
    let mut fallback: Option<(i32, i32, i32, i32)> = None;
    for line in output.lines() {
        if !line.contains(" connected ") {
            continue;
        }
        let geom = line.split_whitespace().find(|tok| {
            let mut it = tok.split(['x', '+']);
            let Some(w) = it.next() else { return false };
            let Some(h) = it.next() else { return false };
            let Some(x) = it.next() else { return false };
            let Some(y) = it.next() else { return false };
            [w, h, x, y]
                .iter()
                .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        });
        if let Some(tok) = geom {
            let nums: Vec<i32> = tok
                .split(['x', '+'])
                .filter_map(|p| p.parse().ok())
                .collect();
            if nums.len() == 4 {
                let rect = (nums[2], nums[3], nums[0], nums[1]);
                if line.contains(" primary ") {
                    return Some(rect);
                }
                if fallback.is_none() {
                    fallback = Some(rect);
                }
            }
        }
    }
    fallback
}

/// Compute the target `(x, y, width, height)` rectangle for a snap action within a work area.
pub fn compute_snap_rect(
    workarea: (i32, i32, i32, i32),
    action: SystemAction,
) -> Option<(i32, i32, i32, i32)> {
    let (wx, wy, ww, wh) = workarea;
    let hw = (ww / 2).max(200);
    let hh = (wh / 2).max(200);
    match action {
        SystemAction::SnapLeft => Some((wx, wy, hw, wh)),
        SystemAction::SnapRight => Some((wx + hw, wy, ww - hw, wh)),
        SystemAction::SnapTop => Some((wx, wy, ww, hh)),
        SystemAction::SnapBottom => Some((wx, wy + hh, ww, wh - hh)),
        SystemAction::SnapTopLeft => Some((wx, wy, hw, hh)),
        SystemAction::SnapTopRight => Some((wx + hw, wy, ww - hw, hh)),
        SystemAction::SnapBottomLeft => Some((wx, wy + hh, hw, wh - hh)),
        SystemAction::SnapBottomRight => Some((wx + hw, wy + hh, ww - hw, wh - hh)),
        SystemAction::SnapLeftThird => {
            let tw = (ww / 3).max(1);
            Some((wx, wy, tw, wh))
        }
        SystemAction::SnapCenterThird => {
            let tw = (ww / 3).max(1);
            Some((wx + tw, wy, tw, wh))
        }
        SystemAction::SnapRightThird => {
            let tw = (ww / 3).max(1);
            Some((wx + 2 * tw, wy, (ww - 2 * tw).max(0), wh))
        }
        SystemAction::CenterWindow => {
            let cw = (ww * 2 / 3).max(400).min(ww);
            let ch = (wh * 2 / 3).max(300).min(wh);
            Some((wx + (ww - cw) / 2, wy + (wh - ch) / 2, cw, ch))
        }
        _ => None,
    }
}

/// Active monitor usable work area `(x, y, w, h)` (falls back to `0,0,1920,1080`).
fn active_monitor_geometry() -> (i32, i32, i32, i32) {
    if super::is_hyprland()
        && let Ok(out) = super::run_output("hyprctl", &["monitors", "-j"])
        && out.status.success()
        && let Some(rect) = parse_hyprland_workarea(&String::from_utf8_lossy(&out.stdout))
    {
        return rect;
    }
    if super::is_sway()
        && let Ok(out) = super::run_output("swaymsg", &["-t", "get_outputs"])
        && out.status.success()
        && let Ok(Value::Array(outputs)) = serde_json::from_slice::<Value>(&out.stdout)
    {
        let out_obj = outputs
            .iter()
            .find(|o| o.get("focused").and_then(|v| v.as_bool()) == Some(true))
            .or_else(|| outputs.first());
        if let Some(rect) = out_obj.and_then(|o| o.get("rect")) {
            let x = rect.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let y = rect.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
            let w = rect.get("width").and_then(|v| v.as_i64()).unwrap_or(1920) as i32;
            let h = rect.get("height").and_then(|v| v.as_i64()).unwrap_or(1080) as i32;
            return (x, y, w, h);
        }
    }
    if super::is_native_x11() {
        if super::command_exists("wmctrl")
            && let Ok(out) = super::run_output("wmctrl", &["-d"])
            && out.status.success()
            && let Some(rect) = parse_wmctrl_workarea(&String::from_utf8_lossy(&out.stdout))
        {
            return rect;
        }
        if super::command_exists("xrandr")
            && let Ok(out) = super::run_output("xrandr", &["--current"])
            && out.status.success()
            && let Some(rect) = parse_xrandr_geometry(&String::from_utf8_lossy(&out.stdout))
        {
            return rect;
        }
    }
    (0, 0, 1920, 1080)
}

pub fn active_monitor() -> crate::platform::LauncherMonitor {
    let (x, y, width, height) = active_monitor_geometry();
    crate::platform::LauncherMonitor {
        work_area: ((x, y), (width.max(1) as u32, height.max(1) as u32)),
        scale: 1.0,
        logical_coordinates: true,
    }
}

pub fn top_anchor_margin(
    window_height: f32,
    monitor: Option<crate::platform::LauncherMonitor>,
) -> f32 {
    let screen_h = match monitor {
        Some(monitor) if monitor.work_area.1.1 > 0 => monitor.work_area.1.1 as i32,
        _ => active_monitor_geometry().3,
    };
    let usable = (screen_h as f32 - window_height).max(0.0);
    (usable * 0.24).clamp(48.0, 240.0)
}

pub fn snap_window(hwnd_raw: isize, action: SystemAction) -> Result<String, String> {
    if hwnd_raw == 0 {
        return Err("No active window to snap".to_owned());
    }
    focus_window(hwnd_raw)?;
    if super::is_hyprland() {
        let addr = format!("address:0x{:x}", hwnd_raw as usize);
        let workarea = active_monitor_geometry();
        let dispatch = |args: &[&str]| -> Result<(), String> {
            let out = Command::new("hyprctl")
                .arg("dispatch")
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .output()
                .map_err(|err| format!("hyprctl failed: {err}"))?;
            if out.status.success() {
                Ok(())
            } else {
                Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
            }
        };
        if let Some((tx, ty, tw, th)) = compute_snap_rect(workarea, action) {
            dispatch(&["setfloating", &addr])?;
            let resize_arg = format!("exact {tw} {th},{addr}");
            let move_arg = format!("exact {tx} {ty},{addr}");
            dispatch(&["resizewindowpixel", &resize_arg])?;
            dispatch(&["movewindowpixel", &move_arg])?;
            return Ok(action.title().to_owned());
        }
        return match action {
            SystemAction::MaximizeWindow => {
                dispatch(&["fullscreen", "1"])?;
                Ok("Maximised Window".to_owned())
            }
            SystemAction::NextDisplay => {
                dispatch(&["movewindow", "mon:+1"])?;
                Ok("Moved to Next Display".to_owned())
            }
            SystemAction::PreviousDisplay => {
                dispatch(&["movewindow", "mon:-1"])?;
                Ok("Moved to Previous Display".to_owned())
            }
            SystemAction::ToggleAlwaysOnTop => {
                Err("Always on Top is not supported on Hyprland".to_owned())
            }
            _ => Err("Not a window snap action".to_owned()),
        };
    }
    if super::is_sway() {
        let workarea = active_monitor_geometry();
        let cmd = if let Some((tx, ty, tw, th)) = compute_snap_rect(workarea, action) {
            format!(
                "[con_id={hwnd_raw}] floating enable, resize set {tw} px {th} px, move position {tx} px {ty} px"
            )
        } else {
            match action {
                SystemAction::MaximizeWindow => format!("[con_id={hwnd_raw}] fullscreen toggle"),
                SystemAction::NextDisplay => {
                    format!("[con_id={hwnd_raw}] move container to output right")
                }
                SystemAction::PreviousDisplay => {
                    format!("[con_id={hwnd_raw}] move container to output left")
                }
                SystemAction::ToggleAlwaysOnTop => {
                    return Err("Always on Top is not supported on Sway".to_owned());
                }
                _ => return Err("Not a window snap action".to_owned()),
            }
        };
        let status = Command::new("swaymsg")
            .arg(&cmd)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("swaymsg failed: {err}"))?;
        if status.success() {
            return Ok(action.title().to_owned());
        }
        return Err("swaymsg window snap failed".to_owned());
    }
    if super::is_native_x11() && super::command_exists("wmctrl") {
        let workarea = active_monitor_geometry();
        let id = format!("0x{:x}", hwnd_raw as usize);
        if action == SystemAction::ToggleAlwaysOnTop {
            let out = Command::new("wmctrl")
                .args(["-ir", &id, "-b", "toggle,above"])
                .stdin(Stdio::null())
                .output()
                .map_err(|err| format!("wmctrl failed: {err}"))?;
            if out.status.success() {
                return Ok("Toggled Always on Top".to_owned());
            }
            return Err("wmctrl could not toggle Always on Top".to_owned());
        }
        if let Some((tx, ty, tw, th)) = compute_snap_rect(workarea, action) {
            let mvarg = format!("0,{tx},{ty},{tw},{th}");
            let status = Command::new("wmctrl")
                .args(["-ir", &id, "-e", &mvarg])
                .status()
                .map_err(|err| format!("wmctrl failed: {err}"))?;
            if status.success() {
                return Ok(action.title().to_owned());
            }
            return Err("wmctrl window snap failed".to_owned());
        }
        if action == SystemAction::MaximizeWindow {
            let status = Command::new("wmctrl")
                .args(["-ir", &id, "-b", "toggle,maximized_vert,maximized_horz"])
                .status()
                .map_err(|err| format!("wmctrl failed: {err}"))?;
            if status.success() {
                return Ok("Maximised Window".to_owned());
            }
            return Err("wmctrl maximise failed".to_owned());
        }
        return Err("Multi-display move requires Hyprland or Sway".to_owned());
    }
    Err("Window snapping requires Hyprland, Sway, or wmctrl".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hyprland_clients_and_filters_own_pid() {
        let json = r#"[
            {"address":"0x55a1b2","mapped":true,"pid":100,"class":"kitty","title":"Terminal"},
            {"address":"0x55a1b3","mapped":true,"pid":999,"class":"runecall","title":"Runecall"},
            {"address":"0x55a1b4","mapped":false,"pid":101,"class":"zen","title":"Hidden"}
        ]"#;
        let wins = parse_hyprland_clients(json, 999);
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].hwnd, 0x55a1b2);
        assert_eq!(wins[0].pid, 100);
        assert_eq!(wins[0].app, "Kitty");
        assert_eq!(wins[0].title, "Terminal");
    }

    #[test]
    fn parses_wmctrl_lines() {
        let output = "\
0x03200007  0 4242 firefox.Firefox hostname Firefox - Home\n\
0x03200008  0 9999 runecall.Runecall hostname Runecall\n";
        let wins = parse_wmctrl_lines(output, 9999);
        assert_eq!(wins.len(), 1);
        assert_eq!(wins[0].hwnd, 0x03200007);
        assert_eq!(wins[0].pid, 4242);
        assert_eq!(wins[0].title, "Firefox - Home");
        assert_eq!(wins[0].app, "Firefox");
        assert_eq!(wins[0].icon_key.as_deref(), Some("firefox"));
    }

    #[test]
    fn parses_workareas_and_computes_snap_rects() {
        let hypr = r#"[{"x":-3440,"y":900,"width":3440,"height":1440,"scale":1,"transform":0,"reserved":[0,42,0,0],"focused":true}]"#;
        let wa = parse_hyprland_workarea(hypr).unwrap();
        assert_eq!(wa, (-3440, 942, 3440, 1398));
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapLeft),
            Some((-3440, 942, 1720, 1398))
        );
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapRight),
            Some((-1720, 942, 1720, 1398))
        );
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapTopLeft),
            Some((-3440, 942, 1720, 699))
        );
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapTopRight),
            Some((-1720, 942, 1720, 699))
        );
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapBottomLeft),
            Some((-3440, 1641, 1720, 699))
        );
        assert_eq!(
            compute_snap_rect(wa, SystemAction::SnapBottomRight),
            Some((-1720, 1641, 1720, 699))
        );
        assert_eq!(
            compute_snap_rect((0, 0, 1921, 1080), SystemAction::SnapLeftThird),
            Some((0, 0, 640, 1080))
        );
        assert_eq!(
            compute_snap_rect((0, 0, 1921, 1080), SystemAction::SnapCenterThird),
            Some((640, 0, 640, 1080))
        );
        assert_eq!(
            compute_snap_rect((0, 0, 1921, 1080), SystemAction::SnapRightThird),
            Some((1280, 0, 641, 1080))
        );

        let wmctrl = "0  * DG: 3440x1440  VP: 0,0  WA: 0,32 3440x1408  Workspace 1\n";
        assert_eq!(parse_wmctrl_workarea(wmctrl), Some((0, 32, 3440, 1408)));

        let xrandr = "Screen 0: minimum 320 x 200\nDP-1 connected primary 2560x1440+0+0 (normal)\n";
        assert_eq!(parse_xrandr_geometry(xrandr), Some((0, 0, 2560, 1440)));
    }

    #[test]
    fn friendly_process_name_handles_reverse_dns_class() {
        assert_eq!(friendly_process_name("org.mozilla.firefox"), "Firefox");
        assert_eq!(friendly_process_name("kitty"), "Kitty");
    }
}
