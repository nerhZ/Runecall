//! Linux system actions, Keep Awake inhibitor, autostart `.desktop`, notification sound,
//! and POSIX locale detection.

use std::fs;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::model::SystemAction;

pub struct KeepAwakeGuard(Option<Child>);

impl Drop for KeepAwakeGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

pub fn start_keep_awake() -> Result<KeepAwakeGuard, String> {
    if super::command_exists("systemd-inhibit") {
        let child = Command::new("systemd-inhibit")
            .args([
                "--what=idle:sleep",
                "--who=Runecall",
                "--why=Keep Awake enabled by user",
                "sleep",
                "infinity",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| format!("Could not start systemd-inhibit: {err}"))?;
        return Ok(KeepAwakeGuard(Some(child)));
    }
    Err("Keep Awake requires `systemd-inhibit`".to_owned())
}

fn spawn_bg(program: &str, args: &[&str]) -> Result<(), String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Could not run `{program}`: {err}"))
}

fn local_ip_address() -> Result<String, String> {
    if let Ok(out) = super::run_output("ip", &["-4", "route", "get", "1.1.1.1"])
        && out.status.success()
    {
        let text = String::from_utf8_lossy(&out.stdout);
        let tokens: Vec<&str> = text.split_whitespace().collect();
        if let Some(pos) = tokens.iter().position(|t| *t == "src")
            && let Some(ip) = tokens.get(pos + 1)
        {
            return Ok((*ip).to_owned());
        }
    }
    if let Ok(out) = super::run_output("hostname", &["-I"])
        && out.status.success()
        && let Some(ip) = String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .next()
    {
        return Ok(ip.to_owned());
    }
    Err("Could not determine local IP address".to_owned())
}

/// Read a bounded snapshot of battery, local drives, memory, uptime, and local IP.
pub fn read_system_status() -> crate::system_status::SystemStatusInfo {
    use crate::system_status::{Field, SystemStatusInfo};

    let battery = read_battery();
    let disks = read_disks();
    let memory = std::fs::read_to_string("/proc/meminfo")
        .ok()
        .and_then(|raw| parse_meminfo(&raw))
        .map_or_else(
            || Field::Unavailable("Could not read /proc/meminfo".to_owned()),
            Field::Ready,
        );
    let uptime_secs = std::fs::read_to_string("/proc/uptime")
        .ok()
        .and_then(|raw| raw.split_whitespace().next()?.parse::<f64>().ok())
        .filter(|secs| secs.is_finite() && *secs >= 0.0)
        .map(|secs| secs as u64)
        .map_or_else(
            || Field::Unavailable("Could not read /proc/uptime".to_owned()),
            Field::Ready,
        );
    let local_ip = match local_ip_address() {
        Ok(ip) => Field::Ready(ip),
        Err(err) => Field::Unavailable(err),
    };
    SystemStatusInfo {
        battery,
        disks,
        memory,
        uptime_secs,
        local_ip,
    }
}

/// Parse `MemTotal` and `MemAvailable` (kB) from `/proc/meminfo`.
fn parse_meminfo(output: &str) -> Option<crate::system_status::MemoryInfo> {
    let mut total_kib = None;
    let mut available_kib = None;
    let mut free_kib = None;
    for line in output.lines() {
        let mut parts = line.split_whitespace();
        let Some(key) = parts.next() else { continue };
        let Some(value) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        match key {
            "MemTotal:" => total_kib = Some(value),
            "MemAvailable:" => available_kib = Some(value),
            "MemFree:" => free_kib = Some(value),
            _ => {}
        }
    }
    let total_kib = total_kib.filter(|&v| v > 0)?;
    let available_kib = available_kib.or(free_kib).unwrap_or(0).min(total_kib);
    Some(crate::system_status::MemoryInfo {
        total_bytes: total_kib.saturating_mul(1024),
        available_bytes: available_kib.saturating_mul(1024),
    })
}

fn read_battery() -> crate::system_status::Field<Option<crate::system_status::BatteryInfo>> {
    use crate::system_status::{BatteryInfo, BatteryState, Field};
    let Ok(entries) = std::fs::read_dir("/sys/class/power_supply") else {
        return Field::Ready(None);
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let is_battery = std::fs::read_to_string(path.join("type"))
            .map(|kind| kind.trim().eq_ignore_ascii_case("Battery"))
            .unwrap_or(false)
            || entry
                .file_name()
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("BAT");
        if !is_battery {
            continue;
        }
        let percent = std::fs::read_to_string(path.join("capacity"))
            .ok()
            .and_then(|raw| raw.trim().parse::<u8>().ok())
            .map(|value| value.min(100));
        let status = std::fs::read_to_string(path.join("status")).unwrap_or_default();
        let state = match status.trim().to_ascii_lowercase().as_str() {
            "charging" => BatteryState::Charging,
            "discharging" => BatteryState::Discharging,
            "full" => BatteryState::Full,
            "not charging" => BatteryState::NotCharging,
            _ => BatteryState::Unknown,
        };
        let minutes_remaining = battery_minutes(&path, state);
        return Field::Ready(Some(BatteryInfo {
            percent,
            state,
            minutes_remaining,
        }));
    }
    Field::Ready(None)
}

fn battery_minutes(
    path: &std::path::Path,
    state: crate::system_status::BatteryState,
) -> Option<u32> {
    use crate::system_status::BatteryState;
    if !matches!(state, BatteryState::Charging | BatteryState::Discharging) {
        return None;
    }
    let read = |name: &str| -> Option<f64> {
        std::fs::read_to_string(path.join(name))
            .ok()?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && *v > 0.0)
    };
    let (now, rate, full) = if let (Some(now), Some(rate)) = (read("energy_now"), read("power_now"))
    {
        let full = read("energy_full");
        if state == BatteryState::Charging
            && full.is_none()
            && let (Some(charge_now), Some(charge_rate)) = (read("charge_now"), read("current_now"))
        {
            (charge_now, charge_rate, read("charge_full"))
        } else {
            (now, rate, full)
        }
    } else if let (Some(now), Some(rate)) = (read("charge_now"), read("current_now")) {
        (now, rate, read("charge_full"))
    } else {
        return None;
    };
    let minutes = if state == BatteryState::Charging {
        let full = full?;
        if full <= now {
            return None;
        }
        ((full - now) / rate) * 60.0
    } else {
        (now / rate) * 60.0
    };
    let minutes = minutes.round();
    (minutes > 0.0).then_some((minutes as u32).min(60 * 24 * 30))
}

fn read_disks() -> crate::system_status::Field<Vec<crate::system_status::DiskInfo>> {
    use crate::system_status::Field;
    let Ok(output) = super::run_output("df", &["-PkT"]) else {
        return Field::Unavailable("Could not run df to list local drives".to_owned());
    };
    if !output.status.success() {
        return Field::Unavailable("Could not list local drives".to_owned());
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let disks = parse_df_output(&text);
    if disks.is_empty() {
        Field::Unavailable("No readable local drives were found".to_owned())
    } else {
        Field::Ready(disks)
    }
}

fn parse_df_output(output: &str) -> Vec<crate::system_status::DiskInfo> {
    use crate::system_status::DiskInfo;
    const REAL_FS: &[&str] = &[
        "ext2", "ext3", "ext4", "btrfs", "xfs", "vfat", "exfat", "ntfs", "ntfs3", "f2fs", "zfs",
        "jfs", "reiserfs", "fuseblk", "hfsplus", "apfs", "ufs",
    ];
    let mut disks = Vec::new();
    for line in output.lines().skip(1) {
        let mut parts = line.split_whitespace();
        let Some(filesystem) = parts.next() else {
            continue;
        };
        let Some(fstype) = parts.next() else {
            continue;
        };
        if !REAL_FS.contains(&fstype) {
            continue;
        }
        let Some(blocks) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        let Some(_used) = parts.next() else { continue };
        let Some(avail) = parts.next().and_then(|v| v.parse::<u64>().ok()) else {
            continue;
        };
        let Some(_capacity) = parts.next() else {
            continue;
        };
        let rest: Vec<&str> = parts.collect();
        if rest.is_empty() {
            continue;
        }
        let mount = rest.join(" ");
        let total_bytes = blocks.saturating_mul(1024);
        let free_bytes = avail.saturating_mul(1024);
        if total_bytes == 0 {
            continue;
        }
        let name = filesystem
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty() && *s != filesystem)
            .unwrap_or("")
            .to_owned();
        disks.push(DiskInfo {
            name,
            mount,
            total_bytes,
            free_bytes,
        });
        if disks.len() >= 16 {
            break;
        }
    }
    disks
}

fn empty_trash() -> Result<String, String> {
    if super::command_exists("gio") {
        let out = super::run_output("gio", &["trash", "--empty"])?;
        if out.status.success() {
            return Ok("Bin emptied".to_owned());
        }
    }
    let trash = if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        PathBuf::from(xdg).join("Trash")
    } else {
        PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share/Trash")
    };
    for sub in ["files", "info"] {
        let dir = trash.join(sub);
        if dir.is_dir() {
            let _ = fs::remove_dir_all(&dir);
            let _ = fs::create_dir_all(&dir);
        }
    }
    Ok("Bin emptied".to_owned())
}

fn toggle_dark_mode() -> Result<String, String> {
    if super::command_exists("gsettings") {
        let current = super::run_output(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "color-scheme"],
        )?;
        let is_dark = String::from_utf8_lossy(&current.stdout).contains("prefer-dark");
        let next = if is_dark { "default" } else { "prefer-dark" };
        let out = super::run_output(
            "gsettings",
            &["set", "org.gnome.desktop.interface", "color-scheme", next],
        )?;
        if out.status.success() {
            return Ok(if is_dark {
                "Light mode enabled".to_owned()
            } else {
                "Dark mode enabled".to_owned()
            });
        }
    }
    Err("Toggling colour scheme requires `gsettings`".to_owned())
}

fn open_first_available(candidates: &[(&str, &[&str])], label: &str) -> Result<String, String> {
    for (bin, args) in candidates {
        if super::command_exists(bin) {
            spawn_bg(bin, args)?;
            return Ok(format!("Opened {label}"));
        }
    }
    Err(format!("No {label} utility found"))
}

pub fn run(action: SystemAction) -> Result<String, String> {
    match action {
        SystemAction::LockScreen => {
            if super::command_exists("loginctl") {
                let _ = super::run_output("loginctl", &["lock-session"]);
                return Ok("Screen locked".to_owned());
            }
            if super::command_exists("hyprlock") {
                spawn_bg("hyprlock", &[])?;
                return Ok("Screen locked".to_owned());
            }
            if super::command_exists("swaylock") {
                spawn_bg("swaylock", &[])?;
                return Ok("Screen locked".to_owned());
            }
            Err("No screen locker found (loginctl, hyprlock, or swaylock)".to_owned())
        }
        SystemAction::Sleep => {
            let out = super::run_output("systemctl", &["suspend"])?;
            if out.status.success() {
                Ok("Sleeping".to_owned())
            } else {
                Err("Suspend failed".to_owned())
            }
        }
        SystemAction::Hibernate => {
            let out = super::run_output("systemctl", &["hibernate"])?;
            if out.status.success() {
                Ok("Hibernating".to_owned())
            } else {
                Err("Hibernate failed".to_owned())
            }
        }
        SystemAction::Restart => {
            let out = super::run_output("systemctl", &["reboot"])?;
            if out.status.success() {
                Ok("Restarting".to_owned())
            } else {
                Err("Reboot failed".to_owned())
            }
        }
        SystemAction::ShutDown => {
            let out = super::run_output("systemctl", &["poweroff"])?;
            if out.status.success() {
                Ok("Shutting down".to_owned())
            } else {
                Err("Power off failed".to_owned())
            }
        }
        SystemAction::SignOut => {
            if super::is_hyprland() {
                let _ = super::run_output("hyprctl", &["dispatch", "exit"]);
                return Ok("Signing out".to_owned());
            }
            if super::is_sway() {
                let _ = super::run_output("swaymsg", &["exit"]);
                return Ok("Signing out".to_owned());
            }
            if let Ok(session) = std::env::var("XDG_SESSION_ID")
                && !session.is_empty()
                && super::command_exists("loginctl")
            {
                let _ = super::run_output("loginctl", &["terminate-session", &session]);
                return Ok("Signing out".to_owned());
            }
            Err("Could not sign out of the current session".to_owned())
        }
        SystemAction::EmptyRecycleBin => empty_trash(),
        SystemAction::ToggleDarkMode => toggle_dark_mode(),
        SystemAction::ToggleMute => {
            if super::command_exists("pactl") {
                let _ = super::run_output("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]);
                return Ok("Toggled mute".to_owned());
            }
            if super::command_exists("wpctl") {
                let _ = super::run_output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"]);
                return Ok("Toggled mute".to_owned());
            }
            Err("Mute toggle requires `pactl` or `wpctl`".to_owned())
        }
        SystemAction::FlushDns => {
            if super::command_exists("resolvectl") {
                let out = super::run_output("resolvectl", &["flush-caches"])?;
                if out.status.success() {
                    return Ok("DNS cache flushed".to_owned());
                }
            }
            Err("Flushing DNS cache requires `resolvectl` (systemd-resolved)".to_owned())
        }
        SystemAction::CopyLocalIp => local_ip_address(),
        SystemAction::DisplaySettings => open_first_available(
            &[
                ("nwg-displays", &[]),
                ("wdisplays", &[]),
                ("gnome-control-center", &["display"]),
                ("systemsettings", &["kcm_kscreen"]),
                ("arandr", &[]),
            ],
            "Display Settings",
        ),
        SystemAction::SoundSettings => open_first_available(
            &[
                ("pavucontrol", &[]),
                ("gnome-control-center", &["sound"]),
                ("systemsettings", &["kcm_pulseaudio"]),
            ],
            "Sound Settings",
        ),
        SystemAction::NetworkSettings => open_first_available(
            &[
                ("nm-connection-editor", &[]),
                ("gnome-control-center", &["network"]),
                ("systemsettings", &["kcm_networkmanagement"]),
            ],
            "Network Settings",
        ),
        SystemAction::BluetoothSettings => open_first_available(
            &[
                ("blueman-manager", &[]),
                ("gnome-control-center", &["bluetooth"]),
                ("systemsettings", &["kcm_bluetooth"]),
            ],
            "Bluetooth Settings",
        ),
        SystemAction::WindowsUpdate => open_first_available(
            &[
                ("gnome-software", &["--mode=updates"]),
                ("plasma-discover", &["--mode", "update"]),
            ],
            "System Updates",
        ),
        SystemAction::ToggleKeepAwake
        | SystemAction::SnapLeft
        | SystemAction::SnapRight
        | SystemAction::SnapTop
        | SystemAction::SnapBottom
        | SystemAction::SnapTopLeft
        | SystemAction::SnapTopRight
        | SystemAction::SnapBottomLeft
        | SystemAction::SnapBottomRight
        | SystemAction::SnapLeftThird
        | SystemAction::SnapCenterThird
        | SystemAction::SnapRightThird
        | SystemAction::MaximizeWindow
        | SystemAction::CenterWindow
        | SystemAction::ToggleAlwaysOnTop
        | SystemAction::NextDisplay
        | SystemAction::PreviousDisplay => Err("Handled directly by host".to_owned()),
    }
}

pub fn notification_beep() {
    let sound = "/usr/share/sounds/freedesktop/stereo/complete.oga";
    if std::path::Path::new(sound).is_file() {
        if super::command_exists("paplay") {
            let _ = spawn_bg("paplay", &[sound]);
        } else if super::command_exists("pw-play") {
            let _ = spawn_bg("pw-play", &[sound]);
        }
    }
}

fn autostart_file_path() -> Option<PathBuf> {
    let file_name = format!("{}.desktop", crate::config::app_dir_name());
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("autostart").join(&file_name));
    }
    let home = std::env::var_os("HOME").filter(|v| !v.is_empty())?;
    Some(
        PathBuf::from(home)
            .join(".config")
            .join("autostart")
            .join(file_name),
    )
}

pub(crate) fn validate_desktop_exec_path(value: &str) -> Result<(), String> {
    if value.contains('=') {
        Err(
            "Runecall's install path contains '=' which cannot be represented in a desktop entry Exec= line"
                .to_owned(),
        )
    } else {
        Ok(())
    }
}

pub(crate) fn quote_desktop_exec_arg(value: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`', '%',
    ];
    let escaped_percent = value.replace('%', "%%");
    if !escaped_percent.is_empty() && !escaped_percent.chars().any(|c| RESERVED.contains(&c)) {
        return escaped_percent;
    }
    let mut exec_layer = String::with_capacity(escaped_percent.len() + 2);
    exec_layer.push('"');
    for ch in escaped_percent.chars() {
        if matches!(ch, '"' | '`' | '$' | '\\') {
            exec_layer.push('\\');
        }
        exec_layer.push(ch);
    }
    exec_layer.push('"');
    // Desktop entry key-file strings process backslash escapes before Exec quoting, so every
    // Exec-layer backslash must be doubled for the file value.
    exec_layer.replace('\\', "\\\\")
}

pub fn startup_enabled() -> Result<bool, String> {
    Ok(autostart_file_path().is_some_and(|p| p.is_file()))
}

pub fn set_startup_enabled(enabled: bool) -> Result<(), String> {
    let path = autostart_file_path()
        .ok_or_else(|| "Could not determine XDG autostart directory".to_owned())?;
    if !enabled {
        if path.exists() {
            fs::remove_file(&path)
                .map_err(|err| format!("Could not remove autostart entry: {err}"))?;
        }
        return Ok(());
    }
    let exe = std::env::current_exe()
        .map_err(|err| format!("Could not determine Runecall binary path: {err}"))?;
    validate_desktop_exec_path(&exe.to_string_lossy())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create autostart directory: {err}"))?;
    }
    let exe_arg = quote_desktop_exec_arg(&exe.to_string_lossy());
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=Runecall\nExec={exe_arg}\nX-GNOME-Autostart-enabled=true\nNoDisplay=true\n"
    );
    fs::write(&path, content).map_err(|err| format!("Could not write autostart entry: {err}"))
}

/// Parse a POSIX locale string (e.g. `en_GB.UTF-8`) into `(bcp47, decimal, group, currency, country)`.
pub fn parse_posix_locale(raw: &str) -> (String, String, String, String, String) {
    let base = raw
        .split('.')
        .next()
        .unwrap_or(raw)
        .split('@')
        .next()
        .unwrap_or(raw)
        .trim();
    if base.is_empty() || base.eq_ignore_ascii_case("c") || base.eq_ignore_ascii_case("posix") {
        return (
            "en-US".to_owned(),
            ".".to_owned(),
            ",".to_owned(),
            "USD".to_owned(),
            "US".to_owned(),
        );
    }
    let tag = base.replace('_', "-");
    let country = tag
        .split('-')
        .nth(1)
        .map(|s| s.to_ascii_uppercase())
        .unwrap_or_default();
    let lower = tag.to_ascii_lowercase();
    let (decimal, group) = if lower.starts_with("de-ch") || lower.starts_with("fr-ch") {
        (".", "'")
    } else if lower.starts_with("de")
        || lower.starts_with("es")
        || lower.starts_with("it")
        || lower.starts_with("nl")
        || lower.starts_with("pt-br")
        || lower.starts_with("da")
        || lower.starts_with("tr")
    {
        (",", ".")
    } else if lower.starts_with("fr")
        || lower.starts_with("sv")
        || lower.starts_with("no")
        || lower.starts_with("fi")
        || lower.starts_with("pl")
    {
        (",", "\u{202f}")
    } else {
        (".", ",")
    };
    let currency = match country.as_str() {
        "GB" => "GBP",
        "US" => "USD",
        "CA" => "CAD",
        "AU" => "AUD",
        "NZ" => "NZD",
        "JP" => "JPY",
        "CH" => "CHF",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "PL" => "PLN",
        "DE" | "FR" | "ES" | "IT" | "NL" | "BE" | "AT" | "IE" | "FI" | "PT" => "EUR",
        _ => "",
    };
    (
        tag,
        decimal.to_owned(),
        group.to_owned(),
        currency.to_owned(),
        country,
    )
}

pub fn user_locale() -> (String, String, String, String, String) {
    let raw = std::env::var("LC_ALL")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| std::env::var("LC_MONETARY").ok().filter(|v| !v.is_empty()))
        .or_else(|| std::env::var("LANG").ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    parse_posix_locale(&raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn regression_linux_charging_battery_uses_time_until_full() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("energy_now"), "40").unwrap();
        std::fs::write(dir.path().join("energy_full"), "50").unwrap();
        std::fs::write(dir.path().join("power_now"), "10").unwrap();
        assert_eq!(
            battery_minutes(dir.path(), crate::system_status::BatteryState::Charging),
            Some(60)
        );
        assert_eq!(
            battery_minutes(dir.path(), crate::system_status::BatteryState::Discharging),
            Some(240)
        );

        std::fs::remove_file(dir.path().join("energy_full")).unwrap();
        std::fs::write(dir.path().join("charge_now"), "40").unwrap();
        std::fs::write(dir.path().join("charge_full"), "50").unwrap();
        std::fs::write(dir.path().join("current_now"), "10").unwrap();
        assert_eq!(
            battery_minutes(dir.path(), crate::system_status::BatteryState::Charging),
            Some(60)
        );
    }

    #[test]
    fn rejects_equals_in_desktop_exec_paths() {
        assert!(validate_desktop_exec_path("/home/u/.local/bin/runecall").is_ok());
        assert!(validate_desktop_exec_path("/home/u/a=b/runecall").is_err());
    }

    #[test]
    fn quotes_autostart_exec_paths_with_spaces_and_specials() {
        assert_eq!(
            quote_desktop_exec_arg("/usr/bin/runecall"),
            "/usr/bin/runecall"
        );
        assert_eq!(
            quote_desktop_exec_arg("/home/u/My Apps/runecall"),
            "\"/home/u/My Apps/runecall\""
        );
        assert_eq!(
            quote_desktop_exec_arg("/home/u/$HOME/runecall"),
            "\"/home/u/\\\\$HOME/runecall\""
        );
        assert_eq!(
            quote_desktop_exec_arg("/home/u/`id`/runecall"),
            "\"/home/u/\\\\`id\\\\`/runecall\""
        );
        assert_eq!(
            quote_desktop_exec_arg("/home/u/100%/runecall"),
            "\"/home/u/100%%/runecall\""
        );
        assert_eq!(
            quote_desktop_exec_arg("/home/u/a\\b/runecall"),
            "\"/home/u/a\\\\\\\\b/runecall\""
        );
    }

    #[test]
    fn parses_meminfo_total_and_available() {
        let info = parse_meminfo(
            "MemTotal:       16384000 kB\nMemFree:         1234567 kB\nMemAvailable:    9437184 kB\n",
        )
        .unwrap();
        assert_eq!(info.total_bytes, 16_384_000 * 1024);
        assert_eq!(info.available_bytes, 9_437_184 * 1024);

        let fallback = parse_meminfo("MemTotal: 1000 kB\nMemFree: 400 kB\n").unwrap();
        assert_eq!(fallback.available_bytes, 400 * 1024);
        let clamped = parse_meminfo("MemTotal: 1000 kB\nMemAvailable: 5000 kB\n").unwrap();
        assert_eq!(clamped.available_bytes, 1000 * 1024);
        assert!(parse_meminfo("MemTotal: 0 kB\n").is_none());
        assert!(parse_meminfo("").is_none());
    }

    #[test]
    fn parses_posix_locales() {
        assert_eq!(
            parse_posix_locale("en_GB.UTF-8"),
            (
                "en-GB".to_owned(),
                ".".to_owned(),
                ",".to_owned(),
                "GBP".to_owned(),
                "GB".to_owned()
            )
        );
        assert_eq!(
            parse_posix_locale("de_DE.UTF-8"),
            (
                "de-DE".to_owned(),
                ",".to_owned(),
                ".".to_owned(),
                "EUR".to_owned(),
                "DE".to_owned()
            )
        );
        assert_eq!(
            parse_posix_locale("C"),
            (
                "en-US".to_owned(),
                ".".to_owned(),
                ",".to_owned(),
                "USD".to_owned(),
                "US".to_owned()
            )
        );
    }
}
