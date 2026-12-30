use super::*;

// ---- Phase B: display brightness -------------------------------------------------------------

#[test]
fn brightness_queries_set_adjust_refresh_and_use_panel_controls() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "brightness");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.search.results[0].title, "Brightness 60%");
    assert_eq!(host.brightness_reads(), 1);
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::BrightnessUp)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::BrightnessDown)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::BrightnessMax)
    );
    assert!(
        rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::BrightnessHalf)
    );

    // Action Panel: increase by 10%.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    paste(&mut rt, "up");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::BrightnessUp]
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.brightness_sets(), vec![70]);
    assert_eq!(rt.state.search.results[0].title, "Brightness 70%");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Brightness set to 70%")
    );

    // Explicit set query applies on Enter and updates the row in place.
    rt.update(|s, _| s.set_query_text("brightness 42"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Set brightness to 42%");
    assert_eq!(rt.state.search.results[0].subtitle, "Current 70%");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Set");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets(), vec![70, 42]);
    assert_eq!(rt.state.search.results[0].subtitle, "Already at 42%");
    // Initial query read + re-read before the relative Action Panel adjustment.
    assert_eq!(host.brightness_reads(), 2);

    // Relative query previews the target and applies the step.
    rt.update(|s, _| s.set_query_text("brightness down 10%"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Brightness down 10%");
    assert_eq!(rt.state.search.results[0].subtitle, "Current 42% -> 32%");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Apply");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets(), vec![70, 42, 32]);
    assert_eq!(rt.state.search.results[0].subtitle, "Current 32% -> 22%");

    // Enter on the status row refreshes the cached level from the host.
    rt.update(|s, _| s.set_query_text("brightness"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Brightness 32%");
    send(&mut rt, key(Key::Enter));
    // Initial, panel adjust, relative adjust, and explicit status refresh.
    assert_eq!(host.brightness_reads(), 4);
    assert_eq!(rt.state.search.results[0].title, "Brightness 32%");

    // Max panel action sets 100% and clamps relative previews.
    rt.update(|s, _| s.set_query_text("brightness up"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].subtitle, "Current 32% -> 42%");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "100");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::BrightnessMax]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.brightness_sets().last().copied(), Some(100));
    assert_eq!(rt.state.search.results[0].subtitle, "Current 100% -> 100%");

    // Invalid queries show a helpful hint row.
    rt.update(|s, _| s.set_query_text("brightness high"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.search.results[0].title, "Brightness");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Fill");
}

#[test]
fn brightness_partial_query_ranks_above_clipboard_and_completes() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "bright");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.title == "Brightness")
        .expect("typing bright should surface the Brightness command");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::Brightness)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|r| r.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );

    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "brightness");
    assert_eq!(rt.state.search.results[0].title, "Brightness 60%");
}

#[test]
fn brightness_unsupported_display_shows_message_and_opens_display_settings() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    host.set_brightness_error(Some("Brightness control is not supported on this display."));
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::view,
        theme::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.update(|s, _| s.set_query_text("brightness 50"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Brightness);
    assert_eq!(rt.state.search.results[0].title, "Brightness unavailable");
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Not supported on this display")
    );
    assert_eq!(rt.state.search.results[0].enter_hint(), "Open");
    assert!(
        !rt.state
            .overlays
            .panel_actions
            .contains(&PanelAction::BrightnessUp),
        "brightness controls should not be offered on unsupported displays"
    );
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::Primary]);
    assert!(host.brightness_sets().is_empty());

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::DisplaySettings]
    );
}

// ---- Phase B: audio devices and volume -------------------------------------------------------

#[test]
fn audio_queries_switch_devices_control_volume_and_mute() {
    use crate::audio::{AudioAction, AudioFlow};
    let (mut rt, host) = runtime();
    paste(&mut rt, "volume");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Audio);
    assert_eq!(rt.state.search.results[0].title, "Volume 60%");
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Speakers (Realtek Audio)")
    );
    assert_eq!(host.audio_reads(), 1);
    for action in [
        PanelAction::VolumeUp,
        PanelAction::VolumeDown,
        PanelAction::VolumeMute,
        PanelAction::VolumeMax,
        PanelAction::VolumeHalf,
        PanelAction::AudioOutputs,
        PanelAction::AudioInputs,
    ] {
        assert!(
            rt.state.overlays.panel_actions.contains(&action),
            "missing panel action {action:?}"
        );
    }

    // Action Panel: increase volume by 10%.
    send(&mut rt, key(Key::Right));
    assert!(rt.state.overlays.panel_open);
    paste(&mut rt, "up");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::VolumeUp]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.audio_volume_sets(), vec![70]);
    assert_eq!(rt.state.search.results[0].title, "Volume 70%");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Volume set to 70%")
    );

    // Explicit set query applies on Enter and updates the row in place.
    rt.update(|s, _| s.set_query_text("volume 35"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Set volume to 35%");
    assert_eq!(rt.state.search.results[0].subtitle, "Current 70%");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Set");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_volume_sets(), vec![70, 35]);
    assert_eq!(rt.state.search.results[0].subtitle, "Already at 35%");
    // Initial query read + re-read before the relative Action Panel adjustment.
    assert_eq!(host.audio_reads(), 2);

    // Relative query previews the target and applies the step.
    rt.update(|s, _| s.set_query_text("volume down 10%"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Volume down 10%");
    assert_eq!(rt.state.search.results[0].subtitle, "Current 35% -> 25%");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Apply");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_volume_sets(), vec![70, 35, 25]);
    assert_eq!(rt.state.search.results[0].subtitle, "Current 25% -> 15%");

    // Mute from the Action Panel; the label flips to Unmute.
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Volume 25%");
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "mute");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::VolumeMute]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_mute_sets(), vec![true]);
    assert_eq!(rt.state.search.results[0].title, "Volume 25% - Muted");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Volume muted")
    );
    assert_eq!(rt.state.panel_label(PanelAction::VolumeMute), "Unmute");

    // Explicit unmute query applies and updates its target preview.
    rt.update(|s, _| s.set_query_text("volume unmute"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Unmute volume");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Currently muted at 25%"
    );
    assert_eq!(rt.state.search.results[0].enter_hint(), "Unmute");
    send(&mut rt, key(Key::Enter));
    assert_eq!(host.audio_mute_sets(), vec![true, false]);
    assert_eq!(rt.state.search.results[0].subtitle, "Already on at 25%");
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Volume unmuted")
    );

    // Output devices list marks the default and switches on Enter.
    rt.update(|s, _| s.set_query_text("output devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 2);
    assert_eq!(rt.state.search.results[0].title, "Speakers (Realtek Audio)");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Current default output"
    );
    assert_eq!(rt.state.search.results[1].title, "Headphones");
    assert_eq!(rt.state.search.results[1].subtitle, "Output device");
    assert_eq!(rt.state.search.results[1].enter_hint(), "Set as Default");
    assert!(matches!(
        rt.state.search.results[1].action,
        crate::model::Action::Audio(AudioAction::SwitchDevice {
            flow: AudioFlow::Output,
            ..
        })
    ));
    let headphones = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Headphones")
        .unwrap();
    for _ in 0..headphones {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.audio_default_calls(),
        vec![(AudioFlow::Output, "out:headphones".to_owned())]
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Output set to Headphones")
    );
    let state = match &rt.state.system.audio {
        crate::audio::AudioState::Ready(info) => info.clone(),
        other => panic!("expected ready audio state, got {other:?}"),
    };
    assert!(
        state
            .outputs
            .iter()
            .find(|device| device.id == "out:headphones")
            .unwrap()
            .is_default
    );
    assert!(
        !state
            .outputs
            .iter()
            .find(|device| device.id == "out:speakers")
            .unwrap()
            .is_default
    );

    // Input devices switch the default capture endpoint too.
    rt.update(|s, _| s.set_query_text("input devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results.len(), 2);
    assert_eq!(
        rt.state.search.results[0].title,
        "Microphone Array (Realtek Audio)"
    );
    assert_eq!(rt.state.search.results[0].subtitle, "Current default input");
    let line_in = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Line In")
        .unwrap();
    for _ in 0..line_in {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.audio_default_calls(),
        vec![
            (AudioFlow::Output, "out:headphones".to_owned()),
            (AudioFlow::Input, "in:line".to_owned()),
        ]
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Input set to Line In")
    );

    // Action Panel jumps from volume controls to the endpoint lists.
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "output");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::AudioOutputs]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "output devices");
    assert_eq!(rt.state.search.results.len(), 2);
    assert_eq!(rt.state.search.results[0].title, "Speakers (Realtek Audio)");
}

#[test]
fn audio_partial_queries_discover_commands_above_clipboard() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "volu");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Volume")
        .expect("typing volu should surface the Volume command");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::Volume)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "volume");
    assert_eq!(rt.state.search.results[0].title, "Volume 60%");

    rt.update(|s, _| s.set_query_text("outp"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Output Devices")
        .expect("typing outp should surface Output Devices");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::AudioOutputs)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "output devices");
    assert_eq!(rt.state.search.results[0].title, "Speakers (Realtek Audio)");

    rt.update(|s, _| s.set_query_text("inpu"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Input Devices")
        .expect("typing inpu should surface Input Devices");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::AudioInputs)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "input devices");
    assert_eq!(
        rt.state.search.results[0].title,
        "Microphone Array (Realtek Audio)"
    );
}

#[test]
fn audio_unavailable_shows_message_and_opens_sound_settings() {
    let host = FakeHost::with_windows(fixtures::demo_windows());
    host.set_audio_error(Some("Could not access Windows audio devices: COM error"));
    let (state, host) = state_with(host, fixtures::demo_windows());
    let mut rt = Runtime::new(
        state,
        view::view,
        theme::WINDOW_SIZE,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt.update(|s, _| s.set_query_text("volume"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Audio);
    assert_eq!(rt.state.search.results[0].title, "Volume unavailable");
    assert_eq!(rt.state.search.results[0].enter_hint(), "Open");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::Primary]);
    assert!(host.audio_volume_sets().is_empty());
    assert!(host.audio_mute_sets().is_empty());

    rt.update(|s, _| s.set_query_text("output devices"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Audio);
    assert_eq!(
        rt.state.search.results[0].title,
        "Audio devices unavailable"
    );
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Could not access Windows audio devices")
    );
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Enter opens Sound Settings")
    );
    assert_eq!(host.audio_reads(), 1);

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.system_actions(),
        vec![crate::model::SystemAction::SoundSettings]
    );
}

// ---- Phase B: SMTC media controls ------------------------------------------------------------

#[test]
fn media_now_playing_and_transport_controls_update_live() {
    use crate::media::{MediaAction, MediaInfo, MediaPlayback, MediaState};
    let (mut rt, host) = runtime();
    paste(&mut rt, "now playing");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Media);
    assert_eq!(rt.state.search.results[0].title, "Midnight City");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Playing - M83 - Hurry Up, We're Dreaming - Spotify"
    );
    assert!(matches!(
        rt.state.search.results[0].action,
        crate::model::Action::Media(MediaAction::TogglePlayPause)
    ));
    assert_eq!(rt.state.search.results[0].enter_hint(), "Play/Pause");
    assert_eq!(host.media_reads(), 1);
    for action in [
        PanelAction::MediaNext,
        PanelAction::MediaPrevious,
        PanelAction::MediaCopyInfo,
    ] {
        assert!(
            rt.state.overlays.panel_actions.contains(&action),
            "missing panel action {action:?}"
        );
    }
    assert_eq!(rt.state.overlays.panel_actions[0], PanelAction::Primary);
    assert_eq!(rt.state.panel_label(PanelAction::Primary), "Play/Pause");
    assert_eq!(rt.state.panel_label(PanelAction::MediaToggle), "Pause");

    // Action Panel Play/Pause (the primary media action) updates state and row live.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "pause");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::Primary]);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.overlays.panel_open);
    assert_eq!(host.media_commands(), vec![MediaAction::TogglePlayPause]);
    assert!(
        rt.state.search.results[0]
            .subtitle
            .starts_with("Paused - M83")
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Paused")
    );
    assert_eq!(rt.state.panel_label(PanelAction::MediaToggle), "Play");

    // Next Track from the Action Panel records the command and notice.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "next");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::MediaNext]
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands(),
        vec![MediaAction::TogglePlayPause, MediaAction::Next]
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Next track")
    );

    // Exact transport queries update state in place.
    rt.update(|s, _| s.set_query_text("media play"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Play");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Midnight City - M83 (Paused)"
    );
    assert_eq!(rt.state.search.results[0].enter_hint(), "Play");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Play)
    );
    assert!(rt.state.search.results[0].subtitle.ends_with("(Playing)"));
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Playing")
    );

    rt.update(|s, _| s.set_query_text("media pause"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Pause");
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Pause)
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Paused")
    );

    rt.update(|s, _| s.set_query_text("media previous"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Previous)
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Previous track")
    );

    // Worker-pushed snapshots and command completions update the row live.
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    let next = MediaState::Ready(MediaInfo {
        title: "Outro".into(),
        artist: "M83".into(),
        album: "Hurry Up, We're Dreaming".into(),
        app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
        playback: MediaPlayback::Playing,
    });
    rt.update(|s, tx| s.finish_media_snapshot(next.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "Outro");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Playing - M83 - Hurry Up, We're Dreaming - Spotify"
    );
    rt.update(|s, tx| s.finish_media_command(MediaAction::Next, Ok(()), next.clone(), tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Next track")
    );
    rt.update(|s, tx| {
        s.finish_media_command(
            MediaAction::Next,
            Err("Next track is not supported by the active media app".into()),
            next.clone(),
            tx,
        )
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Next track is not supported by the active media app")
    );

    // Copy Track Info copies "Title - Artist" and shows the HUD toast.
    send(&mut rt, key(Key::Right));
    paste(&mut rt, "copy");
    assert_eq!(
        rt.state.overlays.panel_actions,
        vec![PanelAction::MediaCopyInfo]
    );
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        host.copied().last().map(String::as_str),
        Some("Outro - M83")
    );
    assert!(
        host.huds()
            .iter()
            .any(|(title, _)| title == "Copied track info")
    );
}

#[test]
fn media_partial_queries_discover_commands_above_clipboard() {
    use crate::media::MediaAction;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.local.pinned = vec!["clip-demo-2".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
    });
    paste(&mut rt, "now p");
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Now Playing")
        .expect("typing now p should surface Now Playing");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::NowPlaying)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.search.query.text, "now playing");
    assert_eq!(rt.state.search.results[0].title, "Midnight City");

    rt.update(|s, _| s.set_query_text("nex"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Next Track")
        .expect("typing nex should surface Next Track");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::MediaNext)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Next)
    );

    rt.update(|s, _| s.set_query_text("previ"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Previous Track")
        .expect("typing previ should surface Previous Track");
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::Previous)
    );

    rt.update(|s, _| s.set_query_text("play/p"));
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Play/Pause")
        .expect("typing play/p should surface Play/Pause");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::MediaPlayPause)
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert_eq!(
        host.media_commands().last().copied(),
        Some(MediaAction::TogglePlayPause)
    );
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Paused")
    );
}

#[test]
fn media_no_session_and_unavailable_states() {
    // No active session.
    let (mut rt, host) = runtime();
    host.set_media_info(None);
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Media);
    assert_eq!(rt.state.search.results[0].title, "Nothing playing");
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Start playback")
    );
    assert_eq!(rt.state.search.results[0].enter_hint(), "Refresh");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::Primary]);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(rt.state.overlays.notice.is_none());

    // SMTC unavailable.
    let (mut rt, host) = runtime();
    host.set_media_error(Some("Media controls are unavailable: access denied"));
    rt.update(|s, _| s.set_query_text("now playing"));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].kind, RowKind::Media);
    assert_eq!(
        rt.state.search.results[0].title,
        "Media controls unavailable"
    );
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Media controls are unavailable: access denied")
    );
    assert!(
        rt.state.search.results[0]
            .subtitle
            .contains("Enter retries")
    );
    assert_eq!(rt.state.search.results[0].enter_hint(), "Refresh");
    assert_eq!(rt.state.overlays.panel_actions, vec![PanelAction::Primary]);
    let reads_before = host.media_reads();
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert_eq!(host.media_reads(), reads_before + 1);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("access denied"))
    );
}

// ---- Phase B: full-screen OCR -----------------------------------------------------------------

#[test]
fn screen_ocr_queries_capture_and_show_copyable_text() {
    use crate::screen_ocr::ScreenOcrOutcome;
    let (mut rt, host) = runtime();
    paste(&mut rt, "ocr");
    assert_eq!(rt.state.search.results[0].title, "Text from Screen");
    assert_eq!(
        rt.state.search.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)
    );
    assert_eq!(rt.state.search.results[0].alias.as_deref(), Some("TXT"));
    assert_eq!(rt.state.search.results[0].enter_hint(), "Select");

    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Running)
    );
    let generation = *host
        .screen_ocr_requests()
        .last()
        .expect("screen OCR request should be recorded");

    let text = "Quarterly report\nRevenue grew 18%";
    rt.update(|s, tx| {
        s.finish_screen_ocr(generation, Ok(Some(text.to_owned())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert_eq!(
        rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Text(text.to_owned()))
    );
    assert!(rt.find("screen-ocr-view").is_some());
    assert!(rt.find("screen-ocr-text").is_some());
    assert!(rt.find("screen-ocr-copy").is_some());
    assert!(rt.find("screen-ocr-retry").is_some());
    assert_eq!(rt.state.esc_layer(), EscLayer::SubView);

    // Ctrl+Enter and the Copy Text button copy while keeping the view open.
    send(&mut rt, with_mods(Key::Enter, ctrl()));
    assert_eq!(host.copied().last().map(String::as_str), Some(text));
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Copied screen text")
    );
    tap_key(&mut rt, "screen-ocr-copy");
    assert_eq!(host.copied().len(), 2);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));

    // Esc returns to the original query.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "ocr");

    // Enter copies, closes Runecall, and shows the HUD confirmation.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    let second_generation = *host
        .screen_ocr_requests()
        .last()
        .expect("second capture request should be recorded");
    rt.update(|s, tx| {
        s.finish_screen_ocr(second_generation, Ok(Some(text.to_owned())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(host.copied().len(), 3);
    assert_eq!(host.copied().last().map(String::as_str), Some(text));
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied screen text" && body.contains("Quarterly"))
    );
}

#[test]
fn screen_ocr_keywords_and_partial_discovery() {
    let (mut rt, host) = runtime();
    for query in [
        "ocr",
        "screen ocr",
        "capture screen text",
        "text from screen",
        "text in screen",
        "text on screen",
        "text in screenshot",
        "text from the screenshot",
        "copy text in screen",
        "copy the text in a screenshot",
        "grab text from screenshot",
        "extract text in screen",
        "read text on screen",
        "select text from screenshot",
        "screenshot text",
        "screenshot to text",
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.search.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr),
            "query {query:?} should map to Text from Screen"
        );
        assert_eq!(rt.state.search.results[0].title, "Text from Screen");
    }

    // Natural-language partial queries also surface the command without exact pre-emption.
    for partial in ["screenshot", "text in scr", "copy text in scr", "grab text"] {
        rt.update(|s, _| s.set_query_text(partial));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state
                .search
                .results
                .iter()
                .any(|row| row.title == "Text from Screen"
                    && row.action
                        == crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)),
            "partial query {partial:?} should surface Text from Screen"
        );
    }

    // Generic words stay fuzzy suggestions instead of taking over the result list.
    for broad in ["text", "extract text", "image to text"] {
        rt.update(|s, _| s.set_query_text(broad));
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.state.search.results.iter().any(|row| {
                row.title == "Text from Screen" && row.section == crate::model::Section::Top
            }),
            "broad query {broad:?} should not be an exact Text from Screen trigger"
        );
    }

    rt.update(|s, _| {
        s.clipboard
            .store
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-screen".into(),
                "screen ocr helper".into(),
                1,
            )]);
        s.local.pinned = vec!["clip-screen".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
        s.set_query_text("screen o");
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Text from Screen")
        .expect("partial query should surface Text from Screen");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ScreenOcr)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.screen_ocr_requests().len(), 1);
}

#[test]
fn screen_ocr_handles_empty_error_retry_and_stale_generations() {
    use crate::screen_ocr::ScreenOcrOutcome;
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.set_query_text("screen ocr"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let first_generation = host.screen_ocr_requests()[0];

    // Empty OCR result reopens with an empty state and no Copy button.
    rt.update(|s, tx| {
        s.finish_screen_ocr(first_generation, Ok(Some("  \n ".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert_eq!(rt.state.overlays.screen_ocr, Some(ScreenOcrOutcome::Empty));
    assert!(rt.find("screen-ocr-empty").is_some());
    assert!(rt.find("screen-ocr-copy").is_none());
    assert!(rt.find("screen-ocr-retry").is_some());

    // Retry hides the overlay and starts a fresh generation; stale results are ignored.
    tap_key(&mut rt, "screen-ocr-retry");
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Running)
    );
    assert_eq!(host.screen_ocr_requests().len(), 2);
    let second_generation = host.screen_ocr_requests()[1];
    assert!(second_generation > first_generation);
    rt.update(|s, tx| {
        s.finish_screen_ocr(first_generation, Ok(Some("Stale text".into())), tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Running)
    );

    // Errors reopen in the sub-view with the reason and a Retry button.
    rt.update(|s, tx| {
        s.finish_screen_ocr(
            second_generation,
            Err("Text recognition is unavailable: no language pack".into()),
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert!(matches!(
        &rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Error(message)) if message.contains("no language pack")
    ));
    assert!(rt.find("screen-ocr-error").is_some());
    assert!(rt.find("screen-ocr-copy").is_none());
    assert!(rt.find("screen-ocr-retry").is_some());
    send(&mut rt, key(Key::Enter));
    assert!(host.copied().is_empty());

    // Immediate host startup failure reopens with the error state too.
    host.set_screen_ocr_error(Some("Text from Screen worker is unavailable"));
    tap_key(&mut rt, "screen-ocr-retry");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    assert!(matches!(
        &rt.state.overlays.screen_ocr,
        Some(ScreenOcrOutcome::Error(message)) if message.contains("worker is unavailable")
    ));
}

#[test]
fn screen_ocr_cancel_reopens_the_query_without_a_result_view() {
    use crate::app::ListEntry;
    let (mut rt, host) = runtime();
    rt.update(|s, _| {
        s.clipboard
            .store
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-screen".into(),
                "screen ocr helper".into(),
                1,
            )]);
        s.invalidate_snapshot();
        s.set_query_text("screen o");
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. }))
    );
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Text from Screen")
        .expect("partial Text from Screen query should surface the command");
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(
        rt.state.overlays.screen_ocr,
        Some(crate::screen_ocr::ScreenOcrOutcome::Running)
    );
    let generation = host.screen_ocr_requests()[0];
    rt.update(|s, tx| s.finish_screen_ocr(generation, Ok(None), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.overlays.screen_ocr, None);
    assert_eq!(rt.state.search.query.text, "screen o");
    assert_eq!(rt.presented_focus_key(), Some("query"));
    assert!(
        rt.state
            .search
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. }))
    );
    assert!(host.copied().is_empty());
    assert!(host.screen_ocr_requests().len() == 1);

    // Cancelling after Retry must also rebuild section headers for the restored query view.
    send(&mut rt, key(Key::Enter));
    let retry_generation = host.screen_ocr_requests()[1];
    rt.update(|s, tx| {
        s.finish_screen_ocr(retry_generation, Ok(Some("Captured text".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.overlays.subview, Some(SubView::ScreenOcr));
    tap_key(&mut rt, "screen-ocr-retry");
    assert!(!rt.state.visible);
    let cancel_generation = host.screen_ocr_requests()[2];
    rt.update(|s, tx| s.finish_screen_ocr(cancel_generation, Ok(None), tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "screen o");
    assert!(
        rt.state
            .search
            .entries
            .iter()
            .any(|entry| matches!(entry, ListEntry::Header { .. })),
        "Retry cancellation should rebuild grouped entries"
    );
}

// ---- Phase B: colour picker / eyedropper ------------------------------------------------------

#[test]
fn colour_picker_queries_pick_hex_and_open_colour_card() {
    let (mut rt, host) = runtime();
    for query in [
        "eyedropper",
        "pick a color",
        "pick a colour",
        "pick color",
        "pick colour",
        "color picker",
        "colour picker",
        "color pick",
        "colour pick",
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rt.state.search.results.len(),
            1,
            "query {query:?} should show one colour picker row"
        );
        assert_eq!(
            rt.state.search.results[0].title, "Pick Colour",
            "query {query:?} should map to Pick Colour"
        );
        assert!(
            rt.state.search.results[0].subtitle.contains("colour card"),
            "query {query:?} should use British spelling in the subtitle"
        );
        assert_eq!(
            rt.state.search.results[0].action,
            crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPicker)
        );
        assert_eq!(rt.state.search.results[0].alias.as_deref(), Some("PICK"));
        assert_eq!(rt.state.search.results[0].enter_hint(), "Pick");
    }

    rt.update(|s, _| s.set_query_text("pick a color"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.color_pick_requests().len(), 1);
    let generation = host.color_pick_requests()[0];
    rt.update(|s, tx| {
        s.finish_color_pick(generation, Ok(Some("#3a86ff".into())), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "#3a86ff");
    assert_eq!(rt.state.search.results[0].kind, RowKind::Calculator);
    let eval = rt.state.search.results[0]
        .eval
        .as_ref()
        .expect("picked colour should open the colour evaluation card");
    assert_eq!(eval.module, crate::eval::EvalModule::Color);
    assert!(matches!(
        &eval.visual,
        Some(crate::eval::VisualMetadata::ColorSwatch { hex, .. })
            if hex.eq_ignore_ascii_case("#3a86ff")
    ));
    assert!(rt.presented("list-0").is_some());
    assert_eq!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .map(|notice| notice.text.as_str()),
        Some("Picked #3a86ff")
    );

    // Partial query discovery ranks above a matching pinned clipboard entry.
    rt.update(|s, _| {
        s.clipboard
            .store
            .replace_all(vec![crate::model::ClipEntry::from_text(
                "clip-pick".into(),
                "eyedropper helper".into(),
                1,
            )]);
        s.local.pinned = vec!["clip-pick".into()];
        s.clipboard.store.set_pinned(&s.local.pinned);
        s.invalidate_snapshot();
        s.set_query_text("eyed");
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.title == "Pick Colour")
        .expect("typing eyed should surface Pick Colour");
    assert_eq!(
        rt.state.search.results[index].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPicker)
    );
    let clip_index = rt
        .state
        .search
        .results
        .iter()
        .position(|row| row.kind == RowKind::Clipboard)
        .expect("clipboard matches should still be present");
    assert!(
        index < clip_index,
        "closest command must appear above clipboard results, including pinned clips"
    );
    for _ in 0..index {
        send(&mut rt, key(Key::Down));
    }
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.color_pick_requests().len(), 2);
}

#[test]
fn capture_cancel_reopen_restores_window_list() {
    let (mut rt, host) = runtime();
    let initial_windows = fixtures::demo_windows();
    assert_eq!(rt.state.catalog.window_count, initial_windows.len());
    rt.update(|s, _| s.set_query_text("eyedropper"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert!(rt.state.catalog.windows.is_empty());
    let replacement = vec![initial_windows[0].clone()];
    host.set_windows(replacement.clone());
    let generation = host.color_pick_requests()[0];
    rt.update(|s, tx| {
        s.finish_color_pick(generation, Ok(None), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.catalog.windows, replacement);
    assert_eq!(rt.state.catalog.window_count, replacement.len());
}

#[test]
fn failed_live_card_reopen_reschedules_live_eval() {
    use crate::eval::{EvalModule, EvaluationResult, ResultAction};
    let (mut rt, host) = runtime();
    host.set_launch_error(Some("no browser opener"));
    rt.update(|s, _| s.set_query_text("drive from paris to lyon"));
    rt.frame(1.0 / 60.0);
    rt.update(|s, _| {
        s.eval.live = Some(EvaluationResult::new(
            EvalModule::Travel,
            "drive from paris to lyon",
            "paris to lyon",
            "4h",
            "4h",
            None,
            vec![ResultAction::OpenExternal {
                url: "https://maps.example/dir".into(),
                label: "Open Route in Maps".into(),
            }],
        ));
        s.eval.live_intent = Some(crate::eval::live::LiveIntent::Travel {
            origin: "paris".into(),
            destination: "lyon".into(),
        });
        s.invalidate_snapshot();
        s.recompute(false);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.search.results[0].eval.is_some());
    rt.update(|s, tx| {
        s.open_panel(tx);
    });
    rt.frame(1.0 / 60.0);
    let index = rt
        .state
        .overlays
        .panel_actions
        .iter()
        .position(|action| *action == PanelAction::OpenExternal)
        .expect("OpenExternal action");
    rt.update(|s, _| s.overlays.panel_selected = index);
    send(&mut rt, key(Key::Enter));
    assert!(rt.state.visible);
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.tone == NoticeTone::Error)
    );
    assert!(
        rt.state
            .eval
            .live
            .as_ref()
            .is_some_and(|result| result.is_loading()),
        "live eval should be re-armed after a failed reopen"
    );
    assert!(
        rt.state.search.results[0]
            .eval
            .as_ref()
            .is_some_and(|result| result.is_loading()),
        "results must be rebuilt from the re-armed live eval"
    );
}

#[test]
fn colour_picker_cancel_error_and_stale_generations() {
    let (mut rt, host) = runtime();
    rt.update(|s, _| s.set_query_text("eyedropper"));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Enter));
    let first_generation = host.color_pick_requests()[0];
    assert!(!rt.state.visible);

    // Cancel reopens with the original query and no notice.
    rt.update(|s, tx| {
        s.finish_color_pick(first_generation, Ok(None), tx);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "eyedropper");
    assert_eq!(rt.state.search.results[0].title, "Pick Colour");
    assert!(rt.state.overlays.notice.is_none());

    // A stale completion from an earlier pick is ignored.
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    let second_generation = host.color_pick_requests()[1];
    assert!(second_generation > first_generation);
    rt.update(|s, tx| {
        s.finish_color_pick(first_generation, Ok(Some("#000000".into())), tx);
    });
    assert!(!rt.state.visible);
    assert_eq!(rt.state.search.query.text, "eyedropper");
    rt.update(|s, tx| {
        s.finish_color_pick(
            second_generation,
            Err("Could not capture the desktop".into()),
            tx,
        );
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "eyedropper");
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| notice.text.contains("Could not capture the desktop"))
    );

    // Immediate worker startup failure reopens with an error notice.
    host.set_color_pick_error(Some("Colour picker worker is unavailable"));
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.visible);
    assert_eq!(rt.state.search.query.text, "eyedropper");
    assert!(
        rt.state
            .overlays
            .notice
            .as_ref()
            .is_some_and(|notice| { notice.text.contains("Colour picker worker is unavailable") })
    );
}

#[test]
fn colour_palette_command_opens_grid_and_copies_hex() {
    let (mut rt, host) = runtime();
    paste(&mut rt, "show colours");
    assert_eq!(rt.state.search.results.len(), 1);
    assert_eq!(rt.state.search.results[0].title, "All Colours");
    assert_eq!(
        rt.state.search.results[0].action,
        crate::model::Action::Builtin(crate::model::BuiltinAction::ColorPalette)
    );
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.overlays.subview, Some(SubView::ColorPalette));
    assert_eq!(rt.state.esc_layer(), EscLayer::SubView);
    for key in [
        "color-palette-view",
        "color-palette-count",
        "color-palette-aliceblue",
        "color-palette-purple",
        "color-palette-yellowgreen",
        "color-palette-rebeccapurple",
    ] {
        assert!(rt.find(key).is_some(), "missing palette element {key}");
    }
    assert_eq!(
        rt.state.search.results[0].title, "All Colours",
        "opening the palette keeps the previous query results underneath"
    );

    // Keyboard navigation: grid steps, paging, clamping, and scroll-to-selection.
    assert_eq!(rt.state.overlays.palette_selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.overlays.palette_selected, 1);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.overlays.palette_selected, 4);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.overlays.palette_selected, 3);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.overlays.palette_selected, 0);
    send(&mut rt, key(Key::PageDown));
    assert_eq!(rt.state.overlays.palette_selected, 18);
    send(&mut rt, key(Key::End));
    assert_eq!(rt.state.overlays.palette_selected, 147);
    settle(&mut rt);
    assert!(
        rt.state.scroll.palette.offset() > 0.0,
        "End should scroll the last row into view"
    );
    send(&mut rt, key(Key::Home));
    assert_eq!(rt.state.overlays.palette_selected, 0);
    settle(&mut rt);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.overlays.palette_selected, 0);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.overlays.palette_selected, 0);

    // Static list: Escape returns to the command row with the query intact.
    send(&mut rt, key(Key::Escape));
    assert_eq!(rt.state.overlays.subview, None);
    assert_eq!(rt.state.search.query.text, "show colours");
    assert_eq!(rt.state.search.results[0].title, "All Colours");

    // Reopen and Enter on a selected swatch: copies hex, hides overlay, shows HUD.
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Right));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.overlays.palette_selected, 2);
    send(&mut rt, key(Key::Enter));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#00FFFF".to_owned()]);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied colour" && body.contains("#00FFFF"))
    );

    // Space copies the selected colour as well.
    let (mut rt, host) = runtime();
    paste(&mut rt, "all colours");
    send(&mut rt, key(Key::Enter));
    send(&mut rt, key(Key::Text(" ".into())));
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#F0F8FF".to_owned()]);

    // Clicking a visible swatch still copies hex, hides overlay, and shows HUD.
    let (mut rt, host) = runtime();
    paste(&mut rt, "show colours");
    send(&mut rt, key(Key::Enter));
    rt.frame(1.0 / 60.0);
    tap_key(&mut rt, "color-palette-aliceblue");
    assert!(!rt.state.visible);
    assert_eq!(host.copied(), vec!["#F0F8FF".to_owned()]);
    assert!(
        host.huds()
            .iter()
            .any(|(title, body)| title == "Copied colour" && body.contains("#F0F8FF"))
    );
}
