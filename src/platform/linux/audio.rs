//! Linux audio endpoint switching, master volume, and mute control.
//!
//! Uses PulseAudio/PipeWire `pactl` (with JSON output) and falls back to `wpctl` if needed.

use std::process::{Command, Stdio};

use serde_json::Value;

use crate::audio::{AudioDevice, AudioFlow, AudioInfo};

/// Parse `pactl --format=json list sinks|sources` output into `AudioDevice` entries.
pub fn parse_pactl_devices(json: &str, default_name: &str, is_source: bool) -> Vec<AudioDevice> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    let mut devices = Vec::new();
    for item in items {
        let Some(name) = item.get("name").and_then(|v| v.as_str()) else {
            continue;
        };
        if is_source && name.ends_with(".monitor") {
            continue;
        }
        let desc = item
            .get("description")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(name);
        devices.push(AudioDevice {
            id: name.to_owned(),
            name: desc.to_owned(),
            is_default: name == default_name,
        });
    }
    devices
}

/// Parse percentage from `pactl get-sink-volume @DEFAULT_SINK@` output.
pub fn parse_pactl_volume(output: &str) -> Option<u8> {
    for token in output.split_whitespace() {
        if let Some(raw) = token.strip_suffix('%')
            && let Ok(val) = raw.parse::<u32>()
        {
            return Some(val.min(100) as u8);
        }
    }
    None
}

/// Parse mute state from `pactl get-sink-mute @DEFAULT_SINK@` output.
pub fn parse_pactl_mute(output: &str) -> bool {
    output.to_ascii_lowercase().contains("yes")
}

/// Parse `wpctl get-volume @DEFAULT_AUDIO_SINK@` output (e.g. `Volume: 0.42 [MUTED]`).
pub fn parse_wpctl_volume(output: &str) -> Option<(u8, bool)> {
    let muted = output.contains("[MUTED]");
    let num_str = output.split_whitespace().nth(1)?;
    let val = num_str.parse::<f32>().ok()?;
    Some(((val * 100.0).round().clamp(0.0, 100.0) as u8, muted))
}

fn snapshot_pactl() -> Result<AudioInfo, String> {
    let default_sink = super::run_output("pactl", &["get-default-sink"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();
    let default_source = super::run_output("pactl", &["get-default-source"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
        .unwrap_or_default();

    let sinks_out = super::run_output("pactl", &["--format=json", "list", "sinks"])?;
    if !sinks_out.status.success() {
        return Err("pactl could not list output devices".to_owned());
    }
    let sources_out = super::run_output("pactl", &["--format=json", "list", "sources"])?;
    let outputs = parse_pactl_devices(
        &String::from_utf8_lossy(&sinks_out.stdout),
        &default_sink,
        false,
    );
    let inputs = if sources_out.status.success() {
        parse_pactl_devices(
            &String::from_utf8_lossy(&sources_out.stdout),
            &default_source,
            true,
        )
    } else {
        Vec::new()
    };
    let volume = super::run_output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"])
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| parse_pactl_volume(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(0);
    let muted = super::run_output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_pactl_mute(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or(false);

    Ok(AudioInfo {
        outputs,
        inputs,
        volume,
        muted,
    })
}

/// Parse `wpctl status` Audio Sinks and Sources into `(outputs, inputs)`.
pub fn parse_wpctl_status(output: &str) -> (Vec<AudioDevice>, Vec<AudioDevice>) {
    let mut outputs = Vec::new();
    let mut inputs = Vec::new();
    let mut in_audio = false;
    let mut section: Option<AudioFlow> = None;

    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed == "Audio" {
            in_audio = true;
            section = None;
            continue;
        }
        if !in_audio {
            continue;
        }
        if matches!(trimmed, "Video" | "Settings") {
            break;
        }
        if trimmed.contains("Sinks:") {
            section = Some(AudioFlow::Output);
            continue;
        }
        if trimmed.contains("Sources:") {
            section = Some(AudioFlow::Input);
            continue;
        }
        if trimmed.contains("Filters:")
            || trimmed.contains("Streams:")
            || trimmed.contains("Devices:")
        {
            section = None;
            continue;
        }
        let Some(flow) = section else {
            continue;
        };
        let stripped = trimmed.trim_start_matches(['│', '├', '└', '─', ' ']);
        let (is_default, rest) = match stripped.strip_prefix('*') {
            Some(r) => (true, r.trim_start()),
            None => (false, stripped),
        };
        let Some((id_str, desc_part)) = rest.split_once('.') else {
            continue;
        };
        let id = id_str.trim();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let name = desc_part
            .split("[vol:")
            .next()
            .unwrap_or(desc_part)
            .trim()
            .to_owned();
        if name.is_empty() {
            continue;
        }
        let device = AudioDevice {
            id: id.to_owned(),
            name,
            is_default,
        };
        match flow {
            AudioFlow::Output => outputs.push(device),
            AudioFlow::Input => inputs.push(device),
        }
    }
    (outputs, inputs)
}

fn snapshot_wpctl() -> Result<AudioInfo, String> {
    let out = super::run_output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"])?;
    if !out.status.success() {
        return Err("wpctl could not read volume".to_owned());
    }
    let (volume, muted) = parse_wpctl_volume(&String::from_utf8_lossy(&out.stdout))
        .ok_or_else(|| "Could not parse wpctl volume output".to_owned())?;
    let (outputs, inputs) = super::run_output("wpctl", &["status"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_wpctl_status(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default();
    Ok(AudioInfo {
        outputs,
        inputs,
        volume,
        muted,
    })
}

pub fn snapshot() -> Result<AudioInfo, String> {
    if super::command_exists("pactl") {
        return snapshot_pactl();
    }
    if super::command_exists("wpctl") {
        return snapshot_wpctl();
    }
    Err("Audio control requires `pactl` or `wpctl`".to_owned())
}

pub fn set_default_device(flow: AudioFlow, id: &str) -> Result<AudioInfo, String> {
    if super::command_exists("pactl") {
        let sub = match flow {
            AudioFlow::Output => "set-default-sink",
            AudioFlow::Input => "set-default-source",
        };
        let status = Command::new("pactl")
            .args([sub, id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .output()
            .map_err(|err| format!("pactl failed: {err}"))?;
        if !status.status.success() {
            return Err(format!(
                "Could not switch audio device: {}",
                String::from_utf8_lossy(&status.stderr).trim()
            ));
        }
        return snapshot();
    }
    if super::command_exists("wpctl") {
        let status = Command::new("wpctl")
            .args(["set-default", id])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("wpctl failed: {err}"))?;
        if status.success() {
            return snapshot();
        }
    }
    Err("Switching audio devices requires `pactl` or `wpctl`".to_owned())
}

pub fn set_volume(percent: u8) -> Result<AudioInfo, String> {
    let clamped = percent.min(100);
    if super::command_exists("wpctl") {
        let arg = format!("{clamped}%");
        let status = Command::new("wpctl")
            .args(["set-volume", "-l", "1", "@DEFAULT_AUDIO_SINK@", &arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("wpctl failed: {err}"))?;
        if status.success() {
            return snapshot();
        }
    }
    if super::command_exists("pactl") {
        let arg = format!("{clamped}%");
        let status = Command::new("pactl")
            .args(["set-sink-volume", "@DEFAULT_SINK@", &arg])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("pactl failed: {err}"))?;
        if status.success() {
            return snapshot();
        }
    }
    Err("Setting volume requires `wpctl` or `pactl`".to_owned())
}

pub fn set_mute(muted: bool) -> Result<AudioInfo, String> {
    if super::command_exists("pactl") {
        let val = if muted { "1" } else { "0" };
        let status = Command::new("pactl")
            .args(["set-sink-mute", "@DEFAULT_SINK@", val])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("pactl failed: {err}"))?;
        if status.success() {
            return snapshot();
        }
    }
    if super::command_exists("wpctl") {
        let val = if muted { "1" } else { "0" };
        let status = Command::new("wpctl")
            .args(["set-mute", "@DEFAULT_AUDIO_SINK@", val])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .map_err(|err| format!("wpctl failed: {err}"))?;
        if status.success() {
            return snapshot();
        }
    }
    Err("Mute control requires `pactl` or `wpctl`".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pactl_devices_and_filters_monitors() {
        let json = r#"[
            {"name":"alsa_input.mic","description":"USB Mic"},
            {"name":"alsa_output.spk.monitor","description":"Monitor of Speakers"}
        ]"#;
        let inputs = parse_pactl_devices(json, "alsa_input.mic", true);
        assert_eq!(inputs.len(), 1);
        assert!(inputs[0].is_default);
        assert_eq!(inputs[0].name, "USB Mic");
    }

    #[test]
    fn parses_pactl_and_wpctl_volume() {
        assert_eq!(
            parse_pactl_volume("Volume: front-left: 32768 /  50% / -18.06 dB"),
            Some(50)
        );
        assert!(parse_pactl_mute("Mute: yes\n"));
        assert!(!parse_pactl_mute("Mute: no\n"));
        assert_eq!(parse_wpctl_volume("Volume: 0.42 [MUTED]"), Some((42, true)));
    }

    #[test]
    fn parses_wpctl_status_devices() {
        let status = "\
Audio
 ├─ Devices:
 │      57. GPU HDMI [alsa]
 ├─ Sinks:
 │      34. Speakers [vol: 1.00]
 │  *   70. Arctis Nova 7 [vol: 0.80]
 ├─ Sources:
 │  *   71. Yeti Stereo Microphone [vol: 1.00]
 │      72. Webcam Mic [vol: 1.00]
 └─ Streams:
Video
";
        let (outputs, inputs) = parse_wpctl_status(status);
        assert_eq!(outputs.len(), 2);
        assert_eq!(outputs[1].id, "70");
        assert_eq!(outputs[1].name, "Arctis Nova 7");
        assert!(outputs[1].is_default);
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0].id, "71");
        assert!(inputs[0].is_default);
    }
}
