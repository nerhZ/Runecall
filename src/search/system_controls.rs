use super::*;

pub(super) fn brightness_query_output(
    input: &SearchInput<'_>,
    raw_query: &str,
) -> Option<SearchOutput> {
    let query = crate::brightness::parse_query(raw_query)?;
    let row = if let BrightnessQuery::Invalid(message) = &query {
        ResultRow::new(
            "brightness:invalid",
            RowKind::Brightness,
            "Brightness",
            message.clone(),
            Action::CompleteQuery {
                query: "brightness ".to_owned(),
            },
        )
    } else if let BrightnessState::Unsupported(message) = input.brightness {
        ResultRow::new(
            "brightness:unsupported",
            RowKind::Brightness,
            "Brightness unavailable",
            brightness_unavailable_subtitle(message),
            Action::Brightness(BrightnessAction::OpenDisplaySettings),
        )
    } else {
        match (&query, input.brightness) {
            (BrightnessQuery::Status, BrightnessState::Supported(info)) => ResultRow::new(
                "brightness:status",
                RowKind::Brightness,
                format!("Brightness {}%", info.percent),
                "Display under pointer - Ctrl+K for controls or type brightness 50",
                Action::Brightness(BrightnessAction::Refresh),
            ),
            (BrightnessQuery::Status, _) => ResultRow::new(
                "brightness:status",
                RowKind::Brightness,
                "Brightness",
                "Current level unavailable - Enter to refresh",
                Action::Brightness(BrightnessAction::Refresh),
            ),
            (BrightnessQuery::Set { percent }, BrightnessState::Supported(info)) => ResultRow::new(
                format!("brightness:set:{percent}"),
                RowKind::Brightness,
                format!("Set brightness to {percent}%"),
                if percent == &info.percent {
                    format!("Already at {percent}%")
                } else {
                    format!("Current {}%", info.percent)
                },
                Action::Brightness(BrightnessAction::Set { percent: *percent }),
            ),
            (BrightnessQuery::Set { percent }, _) => ResultRow::new(
                format!("brightness:set:{percent}"),
                RowKind::Brightness,
                format!("Set brightness to {percent}%"),
                "Current level unavailable",
                Action::Brightness(BrightnessAction::Set { percent: *percent }),
            ),
            (BrightnessQuery::Adjust { delta }, BrightnessState::Supported(info)) => {
                let target = crate::brightness::apply_delta(info.percent, *delta);
                let step = delta.unsigned_abs();
                let title = if *delta >= 0 {
                    format!("Brightness up {step}%")
                } else {
                    format!("Brightness down {step}%")
                };
                ResultRow::new(
                    format!("brightness:adjust:{delta}"),
                    RowKind::Brightness,
                    title,
                    format!("Current {}% -> {target}%", info.percent),
                    Action::Brightness(BrightnessAction::Adjust { delta: *delta }),
                )
            }
            (BrightnessQuery::Adjust { delta }, _) => {
                let step = delta.unsigned_abs();
                let title = if *delta >= 0 {
                    format!("Brightness up {step}%")
                } else {
                    format!("Brightness down {step}%")
                };
                ResultRow::new(
                    format!("brightness:adjust:{delta}"),
                    RowKind::Brightness,
                    title,
                    "Current level unavailable",
                    Action::Brightness(BrightnessAction::Adjust { delta: *delta }),
                )
            }
            (BrightnessQuery::Invalid(_), _) => unreachable!("invalid handled above"),
        }
    };
    Some(SearchOutput {
        rows: vec![row.in_section(Section::Top)],
        calc_error: None,
    })
}

pub(super) fn brightness_unavailable_subtitle(message: &str) -> String {
    if message.to_ascii_lowercase().contains("not supported") {
        "Not supported on this display - Enter opens Display Settings".to_owned()
    } else {
        let trimmed = message.trim().trim_end_matches('.');
        if trimmed.is_empty() {
            "Unavailable - Enter opens Display Settings".to_owned()
        } else {
            format!("{trimmed} - Enter opens Display Settings")
        }
    }
}

pub(super) fn early_builtin_output(
    input: &SearchInput<'_>,
    action: BuiltinAction,
) -> Option<SearchOutput> {
    let builtin = builtin_candidates(input.paused, !input.clipboard.is_empty())
        .iter()
        .find(|candidate| candidate.action == action)?;
    if input.hidden.iter().any(|hidden| hidden == &builtin.id) {
        return None;
    }
    let pinned = input.pinned.iter().any(|id| id == &builtin.id);
    let badge = alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
    let mut row = builtin.row.clone().with_alias(badge);
    row.pinned = pinned;
    row.section = Section::Top;
    Some(SearchOutput {
        rows: vec![row],
        calc_error: None,
    })
}

pub(super) fn media_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::media::parse_query(raw_query)?;
    let row = match input.media {
        MediaState::Unavailable(message) => ResultRow::new(
            "media:unavailable",
            RowKind::Media,
            "Media controls unavailable",
            media_unavailable_subtitle(message),
            Action::Media(MediaAction::Refresh),
        ),
        state => match query {
            MediaQuery::Status => media_status_row(state),
            command => media_command_row(command, state),
        },
    };
    Some(SearchOutput {
        rows: vec![row.in_section(Section::Top)],
        calc_error: None,
    })
}

pub(super) fn media_unavailable_subtitle(message: &str) -> String {
    let trimmed = message.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Media controls are unavailable - Enter retries".to_owned()
    } else {
        format!("{trimmed} - Enter retries")
    }
}

pub(super) fn media_status_row(state: &MediaState) -> ResultRow {
    match state {
        MediaState::Ready(info) => ResultRow::new(
            "media:status",
            RowKind::Media,
            info.display_title().to_owned(),
            info.status_line(),
            Action::Media(MediaAction::TogglePlayPause),
        ),
        MediaState::NoSession => ResultRow::new(
            "media:status",
            RowKind::Media,
            "Nothing playing",
            "Start playback in a media app, then press Enter to refresh",
            Action::Media(MediaAction::Refresh),
        ),
        MediaState::Unknown => ResultRow::new(
            "media:status",
            RowKind::Media,
            "Now Playing",
            "Checking media session - Enter to refresh",
            Action::Media(MediaAction::Refresh),
        ),
        MediaState::Unavailable(message) => ResultRow::new(
            "media:unavailable",
            RowKind::Media,
            "Media controls unavailable",
            media_unavailable_subtitle(message),
            Action::Media(MediaAction::Refresh),
        ),
    }
}

pub(super) fn media_command_row(query: MediaQuery, state: &MediaState) -> ResultRow {
    let (action, id, title) = match query {
        MediaQuery::Play => (MediaAction::Play, "media:play", "Play"),
        MediaQuery::Pause => (MediaAction::Pause, "media:pause", "Pause"),
        MediaQuery::Toggle => (MediaAction::TogglePlayPause, "media:toggle", "Play/Pause"),
        MediaQuery::Next => (MediaAction::Next, "media:next", "Next track"),
        MediaQuery::Previous => (MediaAction::Previous, "media:previous", "Previous track"),
        MediaQuery::Status => unreachable!("status is not a transport command"),
    };
    let subtitle = match state {
        MediaState::Ready(info) => info.command_subtitle(),
        MediaState::NoSession => "No active media session".to_owned(),
        MediaState::Unknown => "Checking media session".to_owned(),
        MediaState::Unavailable(message) => media_unavailable_subtitle(message),
    };
    ResultRow::new(id, RowKind::Media, title, subtitle, Action::Media(action))
}

pub(super) fn audio_query_output(input: &SearchInput<'_>, raw_query: &str) -> Option<SearchOutput> {
    let query = crate::audio::parse_query(raw_query)?;
    let mut rows: Vec<ResultRow> = match &query {
        AudioQuery::Invalid(message) => vec![ResultRow::new(
            "audio:invalid",
            RowKind::Audio,
            "Audio",
            message.clone(),
            Action::CompleteQuery {
                query: "volume ".to_owned(),
            },
        )],
        _ => match input.audio {
            AudioState::Unavailable(message) => {
                let title = match query {
                    AudioQuery::OutputDevices | AudioQuery::InputDevices => {
                        "Audio devices unavailable"
                    }
                    _ => "Volume unavailable",
                };
                vec![ResultRow::new(
                    "audio:unavailable",
                    RowKind::Audio,
                    title,
                    audio_unavailable_subtitle(message),
                    Action::Audio(AudioAction::OpenSoundSettings),
                )]
            }
            AudioState::Unknown => vec![audio_unknown_row(&query)],
            AudioState::Ready(info) => match &query {
                AudioQuery::OutputDevices => audio_device_rows(info, AudioFlow::Output),
                AudioQuery::InputDevices => audio_device_rows(info, AudioFlow::Input),
                AudioQuery::Status => vec![audio_volume_status_row(info)],
                AudioQuery::SetVolume { percent } => {
                    vec![audio_volume_set_row(info, *percent)]
                }
                AudioQuery::AdjustVolume { delta } => {
                    vec![audio_volume_adjust_row(info, *delta)]
                }
                AudioQuery::SetMute { muted } => vec![audio_volume_mute_row(info, *muted)],
                AudioQuery::Invalid(_) => unreachable!("invalid handled above"),
            },
        },
    };
    rows.truncate(input.max_rows);
    Some(SearchOutput {
        rows: rows
            .into_iter()
            .map(|row| row.in_section(Section::Top))
            .collect(),
        calc_error: None,
    })
}

pub(super) fn audio_unavailable_subtitle(message: &str) -> String {
    let trimmed = message.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        "Audio is unavailable - Enter opens Sound Settings".to_owned()
    } else {
        format!("{trimmed} - Enter opens Sound Settings")
    }
}

pub(super) fn audio_adjust_title(delta: i16) -> String {
    let step = delta.unsigned_abs();
    if delta >= 0 {
        format!("Volume up {step}%")
    } else {
        format!("Volume down {step}%")
    }
}

pub(super) fn audio_unknown_row(query: &AudioQuery) -> ResultRow {
    match query {
        AudioQuery::OutputDevices => ResultRow::new(
            "audio:output:refresh",
            RowKind::Audio,
            "Output devices",
            "Press Enter to refresh audio devices",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::InputDevices => ResultRow::new(
            "audio:input:refresh",
            RowKind::Audio,
            "Input devices",
            "Press Enter to refresh audio devices",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::Status => ResultRow::new(
            "audio:volume:status",
            RowKind::Audio,
            "Volume",
            "Current level unavailable - Enter to refresh",
            Action::Audio(AudioAction::Refresh),
        ),
        AudioQuery::SetVolume { percent } => ResultRow::new(
            format!("audio:volume:set:{percent}"),
            RowKind::Audio,
            format!("Set volume to {percent}%"),
            "Current level unavailable",
            Action::Audio(AudioAction::SetVolume { percent: *percent }),
        ),
        AudioQuery::AdjustVolume { delta } => ResultRow::new(
            format!("audio:volume:adjust:{delta}"),
            RowKind::Audio,
            audio_adjust_title(*delta),
            "Current level unavailable",
            Action::Audio(AudioAction::AdjustVolume { delta: *delta }),
        ),
        AudioQuery::SetMute { muted } => {
            let title = if *muted {
                "Mute volume"
            } else {
                "Unmute volume"
            };
            ResultRow::new(
                format!("audio:volume:mute:{muted}"),
                RowKind::Audio,
                title,
                "Current level unavailable",
                Action::Audio(AudioAction::SetMute { muted: *muted }),
            )
        }
        AudioQuery::Invalid(_) => unreachable!("invalid handled above"),
    }
}

pub(super) fn audio_device_rows(info: &AudioInfo, flow: AudioFlow) -> Vec<ResultRow> {
    let devices: Vec<&AudioDevice> = info
        .devices(flow)
        .iter()
        .filter(|device| !device.id.trim().is_empty())
        .collect();
    if devices.is_empty() {
        let (title, subtitle) = match flow {
            AudioFlow::Output => ("No output devices", "No active playback devices were found"),
            AudioFlow::Input => ("No input devices", "No active recording devices were found"),
        };
        return vec![ResultRow::new(
            format!("audio:{}:none", flow.key()),
            RowKind::Audio,
            title,
            subtitle,
            Action::Audio(AudioAction::Refresh),
        )];
    }
    devices
        .into_iter()
        .map(|device| {
            let name = if device.name.trim().is_empty() {
                format!("{} device", flow.title())
            } else {
                device.name.clone()
            };
            let subtitle = if device.is_default {
                format!("Current default {}", flow.label())
            } else {
                format!("{} device", flow.title())
            };
            ResultRow::new(
                format!("audio:{}:{}", flow.key(), device.id),
                RowKind::Audio,
                name.clone(),
                subtitle,
                Action::Audio(AudioAction::SwitchDevice {
                    flow,
                    id: device.id.clone(),
                    name,
                }),
            )
        })
        .collect()
}

pub(super) fn audio_volume_status_row(info: &AudioInfo) -> ResultRow {
    let output = info.default_output_name().unwrap_or("Default output");
    ResultRow::new(
        "audio:volume:status",
        RowKind::Audio,
        info.volume_title(),
        format!("{output} - Ctrl+K for controls or type volume 30"),
        Action::Audio(AudioAction::Refresh),
    )
}

pub(super) fn audio_volume_set_row(info: &AudioInfo, percent: u8) -> ResultRow {
    let subtitle = if percent == info.volume {
        if info.muted {
            format!("Already at {percent}% (muted)")
        } else {
            format!("Already at {percent}%")
        }
    } else if info.muted {
        format!("Current {}% (muted)", info.volume)
    } else {
        format!("Current {}%", info.volume)
    };
    ResultRow::new(
        format!("audio:volume:set:{percent}"),
        RowKind::Audio,
        format!("Set volume to {percent}%"),
        subtitle,
        Action::Audio(AudioAction::SetVolume { percent }),
    )
}

pub(super) fn audio_volume_adjust_row(info: &AudioInfo, delta: i16) -> ResultRow {
    let target = crate::audio::apply_delta(info.volume, delta);
    let current = if info.muted {
        format!("{}% (muted)", info.volume)
    } else {
        format!("{}%", info.volume)
    };
    ResultRow::new(
        format!("audio:volume:adjust:{delta}"),
        RowKind::Audio,
        audio_adjust_title(delta),
        format!("Current {current} -> {target}%"),
        Action::Audio(AudioAction::AdjustVolume { delta }),
    )
}

pub(super) fn audio_volume_mute_row(info: &AudioInfo, muted: bool) -> ResultRow {
    let (title, subtitle) = if muted {
        (
            "Mute volume",
            if info.muted {
                format!("Already muted at {}%", info.volume)
            } else {
                format!("Current {}%", info.volume)
            },
        )
    } else {
        (
            "Unmute volume",
            if info.muted {
                format!("Currently muted at {}%", info.volume)
            } else {
                format!("Already on at {}%", info.volume)
            },
        )
    };
    ResultRow::new(
        format!("audio:volume:mute:{muted}"),
        RowKind::Audio,
        title,
        subtitle,
        Action::Audio(AudioAction::SetMute { muted }),
    )
}
