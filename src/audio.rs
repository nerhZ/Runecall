//! Audio endpoints, volume query parsing, and cached audio state.
//!
//! Platform access lives behind `UiHost`; this module stays pure so query parsing, clamping,
//! device formatting, and row construction are deterministic in tests.

/// Whether an endpoint plays audio or records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioFlow {
    Output,
    Input,
}

impl AudioFlow {
    pub const fn title(self) -> &'static str {
        match self {
            AudioFlow::Output => "Output",
            AudioFlow::Input => "Input",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AudioFlow::Output => "output",
            AudioFlow::Input => "input",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            AudioFlow::Output => "output",
            AudioFlow::Input => "input",
        }
    }
}

/// One active Core Audio endpoint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

/// Live audio snapshot: active endpoints plus the default output's master volume.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioInfo {
    pub outputs: Vec<AudioDevice>,
    pub inputs: Vec<AudioDevice>,
    pub volume: u8,
    pub muted: bool,
}

impl AudioInfo {
    pub fn devices(&self, flow: AudioFlow) -> &[AudioDevice] {
        match flow {
            AudioFlow::Output => &self.outputs,
            AudioFlow::Input => &self.inputs,
        }
    }

    pub fn default_device(&self, flow: AudioFlow) -> Option<&AudioDevice> {
        self.devices(flow).iter().find(|device| device.is_default)
    }

    pub fn default_output_name(&self) -> Option<&str> {
        self.default_device(AudioFlow::Output)
            .map(|device| device.name.as_str())
    }

    pub fn volume_title(&self) -> String {
        if self.muted {
            format!("Volume {}% - Muted", self.volume)
        } else {
            format!("Volume {}%", self.volume)
        }
    }
}

/// Cached audio state for the active devices, or why audio is unavailable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum AudioState {
    #[default]
    Unknown,
    Ready(AudioInfo),
    Unavailable(String),
}

/// What Enter on an audio row or an Action Panel item does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioAction {
    Refresh,
    SwitchDevice {
        flow: AudioFlow,
        id: String,
        name: String,
    },
    SetVolume {
        percent: u8,
    },
    AdjustVolume {
        delta: i16,
    },
    SetMute {
        muted: bool,
    },
    ToggleMute,
    OpenSoundSettings,
}

impl AudioAction {
    pub const fn primary_verb(&self) -> &'static str {
        match self {
            AudioAction::Refresh => "Refresh",
            AudioAction::SwitchDevice { .. } => "Set as Default",
            AudioAction::SetVolume { .. } => "Set",
            AudioAction::AdjustVolume { .. } => "Apply",
            AudioAction::SetMute { muted: true } => "Mute",
            AudioAction::SetMute { muted: false } => "Unmute",
            AudioAction::ToggleMute => "Toggle",
            AudioAction::OpenSoundSettings => "Open",
        }
    }
}

/// Parsed audio query entered in the search box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioQuery {
    OutputDevices,
    InputDevices,
    Status,
    SetVolume { percent: u8 },
    AdjustVolume { delta: i16 },
    SetMute { muted: bool },
    Invalid(String),
}

/// Recognise device-list and volume commands. Returns `None` for unrelated queries.
pub fn parse_query(raw: &str) -> Option<AudioQuery> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    let collapsed = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    match collapsed.as_str() {
        "output devices" | "output device" | "outputs" | "playback devices" => {
            return Some(AudioQuery::OutputDevices);
        }
        "input devices" | "input device" | "inputs" | "microphones" | "recording devices" => {
            return Some(AudioQuery::InputDevices);
        }
        _ => {}
    }
    let rest = collapsed.strip_prefix("volume")?;
    if rest.is_empty() {
        return Some(AudioQuery::Status);
    }
    if !rest.starts_with(' ') {
        return None;
    }
    let rest = rest.trim();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    match tokens.as_slice() {
        [] => Some(AudioQuery::Status),
        ["status"] | ["current"] | ["show"] => Some(AudioQuery::Status),
        ["up"] => Some(AudioQuery::AdjustVolume { delta: 10 }),
        ["down"] => Some(AudioQuery::AdjustVolume { delta: -10 }),
        ["up", step] => match parse_step(step) {
            Some(step) => Some(AudioQuery::AdjustVolume {
                delta: i16::from(step),
            }),
            None => Some(AudioQuery::Invalid(
                "Volume step must be between 1 and 100.".to_owned(),
            )),
        },
        ["down", step] => match parse_step(step) {
            Some(step) => Some(AudioQuery::AdjustVolume {
                delta: -i16::from(step),
            }),
            None => Some(AudioQuery::Invalid(
                "Volume step must be between 1 and 100.".to_owned(),
            )),
        },
        ["mute"] => Some(AudioQuery::SetMute { muted: true }),
        ["unmute"] => Some(AudioQuery::SetMute { muted: false }),
        [value] => match parse_percent(value) {
            Some(percent) => Some(AudioQuery::SetVolume { percent }),
            None => Some(AudioQuery::Invalid(
                "Enter a volume from 0 to 100, or up / down / mute / unmute.".to_owned(),
            )),
        },
        _ => Some(AudioQuery::Invalid(
            "Use volume, volume 30, volume up, volume down, volume mute, or volume unmute."
                .to_owned(),
        )),
    }
}

fn parse_percent(token: &str) -> Option<u8> {
    let raw = token.strip_suffix('%').unwrap_or(token);
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: u32 = raw.parse().ok()?;
    (value <= 100).then_some(value as u8)
}

fn parse_step(token: &str) -> Option<u8> {
    let value = parse_percent(token)?;
    (value > 0).then_some(value)
}

/// Apply a relative adjustment and clamp the result to a valid percentage.
pub fn apply_delta(percent: u8, delta: i16) -> u8 {
    i16::from(percent).saturating_add(delta).clamp(0, 100) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_device_list_and_volume_queries() {
        assert_eq!(
            parse_query("  Output   Devices "),
            Some(AudioQuery::OutputDevices)
        );
        assert_eq!(
            parse_query("playback devices"),
            Some(AudioQuery::OutputDevices)
        );
        assert_eq!(parse_query("input devices"), Some(AudioQuery::InputDevices));
        assert_eq!(parse_query("microphones"), Some(AudioQuery::InputDevices));
        assert_eq!(parse_query("Volume"), Some(AudioQuery::Status));
        assert_eq!(
            parse_query("volume 35"),
            Some(AudioQuery::SetVolume { percent: 35 })
        );
        assert_eq!(
            parse_query("volume 35%"),
            Some(AudioQuery::SetVolume { percent: 35 })
        );
        assert_eq!(
            parse_query("volume up"),
            Some(AudioQuery::AdjustVolume { delta: 10 })
        );
        assert_eq!(
            parse_query("volume down 15%"),
            Some(AudioQuery::AdjustVolume { delta: -15 })
        );
        assert_eq!(
            parse_query("volume mute"),
            Some(AudioQuery::SetMute { muted: true })
        );
        assert_eq!(
            parse_query("volume unmute"),
            Some(AudioQuery::SetMute { muted: false })
        );
        assert!(matches!(
            parse_query("volume 101"),
            Some(AudioQuery::Invalid(_))
        ));
        assert!(matches!(
            parse_query("volume up 0"),
            Some(AudioQuery::Invalid(_))
        ));
        assert_eq!(parse_query("volumex"), None);
        assert_eq!(parse_query("output"), None);
        assert_eq!(
            parse_query("volume up down"),
            Some(AudioQuery::Invalid(
                "Volume step must be between 1 and 100.".to_owned()
            ))
        );
        assert_eq!(
            parse_query("volume up down extra"),
            Some(AudioQuery::Invalid(
                "Use volume, volume 30, volume up, volume down, volume mute, or volume unmute."
                    .to_owned()
            ))
        );
        assert_eq!(parse_query(""), None);
    }

    #[test]
    fn clamps_volume_and_formats_default_device() {
        assert_eq!(apply_delta(60, 10), 70);
        assert_eq!(apply_delta(5, -10), 0);
        assert_eq!(apply_delta(95, 10), 100);
        let info = AudioInfo {
            outputs: vec![AudioDevice {
                id: "out:speakers".into(),
                name: "Speakers".into(),
                is_default: true,
            }],
            inputs: vec![],
            volume: 40,
            muted: false,
        };
        assert_eq!(info.default_output_name(), Some("Speakers"));
        assert_eq!(info.volume_title(), "Volume 40%");
        let muted = AudioInfo {
            muted: true,
            ..info.clone()
        };
        assert_eq!(muted.volume_title(), "Volume 40% - Muted");
    }
}
