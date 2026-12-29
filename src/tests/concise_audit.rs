use super::*;

// ---- Concise command audit -------------------------------------------------------------------

#[test]
fn concise_command_audit_covers_eval_and_live_families() {
    use crate::eval::live::LiveIntent;
    use crate::eval::live::air_quality::AirKind;
    use crate::eval::live::dns::RecordType;
    use crate::eval::live::sun::SunKind;
    use crate::eval::{EngineConfig, EngineContext, EvalModule, LocaleFormat};

    let config = EngineConfig::default();
    let rates = crate::eval::CurrencyRates::default();
    let locale = LocaleFormat::for_tag("en-GB");
    let ctx = EngineContext {
        config: &config,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };
    let eval_cases: &[(&str, EvalModule)] = &[
        // Maths, units, currency and colour.
        ("2+2", EvalModule::Math),
        ("52% of 900", EvalModule::Math),
        ("square root of 625", EvalModule::Math),
        ("2 power 10", EvalModule::Math),
        ("3.14159 to nearest hundredth", EvalModule::Math),
        ("20% off 80", EvalModule::Math),
        ("percentage difference between 40 and 50", EvalModule::Math),
        ("255 to hex", EvalModule::Math),
        ("255 to base 7", EvalModule::Math),
        ("0xff", EvalModule::Math),
        ("10 km to mi", EvalModule::Unit),
        ("23C to F", EvalModule::Unit),
        ("2rem in px", EvalModule::Unit),
        ("2 inches in px at 72 ppi", EvalModule::Unit),
        ("145 mins to timespan", EvalModule::DateTime),
        ("55h in workdays", EvalModule::DateTime),
        ("100 usd in gbp", EvalModule::Currency),
        ("USD1K in gbp", EvalModule::Currency),
        ("8 dollars/hour in gbp", EvalModule::Currency),
        ("5 btc in gbp", EvalModule::Currency),
        ("40 usd", EvalModule::Currency),
        ("$100", EvalModule::Currency),
        ("#ff6363", EvalModule::Color),
        ("rgb(255 0 0)", EvalModule::Color),
        ("purple", EvalModule::Color),
        ("contrast #fff on #000", EvalModule::Color),
        // Dates, times, work schedules and date extras.
        ("time japan", EvalModule::DateTime),
        ("time in japan", EvalModule::DateTime),
        ("current time japan", EvalModule::DateTime),
        ("local time japan", EvalModule::DateTime),
        ("time at japan", EvalModule::DateTime),
        ("time diff japan", EvalModule::DateTime),
        ("diff japan", EvalModule::DateTime),
        ("time brisbane + 4 hours", EvalModule::DateTime),
        ("3pm to minnesota", EvalModule::DateTime),
        ("5pm ldn in sf", EvalModule::DateTime),
        ("now", EvalModule::DateTime),
        ("today", EvalModule::DateTime),
        ("tomorrow", EvalModule::DateTime),
        ("yesterday", EvalModule::DateTime),
        ("now to unix", EvalModule::DateTime),
        ("1700000000 to utc", EvalModule::DateTime),
        ("workhours 2026", EvalModule::DateTime),
        ("workdays 2026", EvalModule::DateTime),
        ("age 1990-05-01", EvalModule::DateTime),
        ("days since 2020-01-01", EvalModule::DateTime),
        ("days until 2026-12-31", EvalModule::DateTime),
        (
            "workdays between 2026-01-01 and 2026-01-31",
            EvalModule::DateTime,
        ),
        // Randomness and utilities.
        ("uuid", EvalModule::Generator),
        ("uuid v7", EvalModule::Generator),
        ("password 20", EvalModule::Generator),
        ("passphrase 4", EvalModule::Generator),
        ("dice 2d6", EvalModule::Generator),
        ("coin flip", EvalModule::Generator),
        ("random 1-100", EvalModule::Generator),
        ("pick tea coffee water", EvalModule::Generator),
        ("lorem 1", EvalModule::Generator),
        ("hash sha256 hello", EvalModule::Generator),
        ("cron \"0 * * * *\"", EvalModule::Generator),
        ("192.168.1.10/24", EvalModule::Generator),
        // Developer one-liners and URL inspector.
        ("base64 hello", EvalModule::Dev),
        ("base64 encode hello", EvalModule::Dev),
        ("base64 decode aGVsbG8=", EvalModule::Dev),
        ("urlencode a b", EvalModule::Dev),
        ("url encode a b", EvalModule::Dev),
        ("urldecode a%20b", EvalModule::Dev),
        ("url decode a%20b", EvalModule::Dev),
        (
            "jwt eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiJ4In0.c2ln",
            EvalModule::Dev,
        ),
        ("json {\"a\":1}", EvalModule::Dev),
        ("json minify {\"a\": 1}", EvalModule::Dev),
        ("unicode U+1F600", EvalModule::Dev),
        ("unicode 0x1f600", EvalModule::Dev),
        ("unicode 128512", EvalModule::Dev),
        ("unicode snowman", EvalModule::Dev),
        ("1994 to roman", EvalModule::Dev),
        ("roman 1994", EvalModule::Dev),
        ("roman MCMXCIV", EvalModule::Dev),
        ("MCMXCIV to number", EvalModule::Dev),
        ("inspect https://example.com", EvalModule::Dev),
        ("url https://example.com", EvalModule::Dev),
    ];
    for (query, module) in eval_cases {
        let result = crate::eval::evaluate(query, &ctx)
            .unwrap_or_else(|| panic!("expected eval card for {query:?}"));
        assert_eq!(result.module, *module, "eval module for {query:?}");
    }
    for query in [
        "time management",
        "time is",
        "time atlantis",
        "time in",
        "time at",
        "10 km to",
    ] {
        assert!(
            crate::eval::evaluate(query, &ctx).is_none(),
            "{query:?} must not be an eval card"
        );
    }
    let (time_in, _) = crate::eval::predict::suggest("time in", &ctx);
    assert!(time_in.iter().any(|p| p.fill == "time "));
    assert!(crate::eval::predict::suggest("time is", &ctx).0.is_empty());
    assert!(
        crate::eval::predict::suggest("time management", &ctx)
            .0
            .is_empty()
    );
    assert!(
        crate::eval::predict::suggest("time jap", &ctx)
            .0
            .iter()
            .any(|p| p.fill == "time ")
    );

    let intent = |query: &str| crate::eval::live::detect_intent(query, &config);
    assert_eq!(intent("my ip"), Some(LiveIntent::PublicIp));
    assert_eq!(
        intent("weather"),
        Some(LiveIntent::Weather {
            city: String::new()
        })
    );
    for query in ["weather tokyo", "weather in tokyo", "forecast tokyo"] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Weather {
                city: "tokyo".to_owned()
            }),
            "{query}"
        );
    }
    for query in [
        "drive bristol to bath",
        "drive from bristol to bath",
        "bristol to bath travel time",
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Travel {
                origin: "bristol".to_owned(),
                destination: "bath".to_owned(),
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("sunrise"),
        Some(LiveIntent::Sun {
            city: String::new(),
            kind: SunKind::Sunrise,
        })
    );
    for (query, kind) in [
        ("sunrise tokyo", SunKind::Sunrise),
        ("sunrise in tokyo", SunKind::Sunrise),
        ("sunset tokyo", SunKind::Sunset),
        ("golden hour tokyo", SunKind::GoldenHour),
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Sun {
                city: "tokyo".to_owned(),
                kind,
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("aqi"),
        Some(LiveIntent::Air {
            city: String::new(),
            kind: AirKind::Aqi,
        })
    );
    for (query, kind) in [
        ("aqi london", AirKind::Aqi),
        ("air quality london", AirKind::Aqi),
        ("uv lisbon", AirKind::Uv),
        ("uv index lisbon", AirKind::Uv),
    ] {
        let city = if query.contains("london") {
            "london"
        } else {
            "lisbon"
        };
        assert_eq!(
            intent(query),
            Some(LiveIntent::Air {
                city: city.to_owned(),
                kind,
            }),
            "{query}"
        );
    }
    assert_eq!(
        intent("next bank holiday"),
        Some(LiveIntent::Holiday(
            crate::eval::live::holidays::HolidayScope::Local
        ))
    );
    for query in [
        "holidays japan",
        "holidays in japan",
        "next bank holiday japan",
    ] {
        assert_eq!(
            intent(query),
            Some(LiveIntent::Holiday(
                crate::eval::live::holidays::HolidayScope::Country("japan".to_owned())
            )),
            "{query}"
        );
    }
    assert!(matches!(
        intent("dns github.com"),
        Some(LiveIntent::Dns { ref query })
            if query.host == "github.com" && query.record_type == RecordType::A
    ));
    assert!(matches!(
        intent("mx example.com"),
        Some(LiveIntent::Dns { ref query })
            if query.host == "example.com" && query.record_type == RecordType::Mx
    ));
    // Keyword + text is still a valid remote lookup, even when the place is unknown.
    assert_eq!(
        intent("sunrise whatever"),
        Some(LiveIntent::Sun {
            city: "whatever".to_owned(),
            kind: SunKind::Sunrise,
        })
    );
    assert_eq!(
        intent("uv please"),
        Some(LiveIntent::Air {
            city: "please".to_owned(),
            kind: AirKind::Uv,
        })
    );
    for incomplete in [
        "weather in",
        "sunrise in",
        "aqi in",
        "holidays in",
        "drive from",
        "dns",
    ] {
        assert_eq!(intent(incomplete), None, "{incomplete}");
    }
}

#[test]
fn concise_command_audit_covers_builtins_and_system_commands() {
    use crate::model::{Action, BuiltinAction, RowKind, SystemAction};

    let (mut rt, _host) = runtime();
    let check = |rt: &mut Runtime<AppState>, query: &str, expected: Action| {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state
                .search
                .results
                .iter()
                .any(|row| row.action == expected),
            "missing result {expected:?} for {query:?}; got {:?}",
            rt.state
                .search
                .results
                .iter()
                .map(|row| row.title.as_str())
                .collect::<Vec<_>>()
        );
    };

    check(
        &mut rt,
        "settings",
        Action::Builtin(BuiltinAction::OpenSettings),
    );
    check(
        &mut rt,
        "appearance",
        Action::Builtin(BuiltinAction::OpenAppearance),
    );
    check(
        &mut rt,
        "hotkeys",
        Action::Builtin(BuiltinAction::OpenHotkeys),
    );
    check(&mut rt, "help", Action::Builtin(BuiltinAction::OpenGuide));
    check(
        &mut rt,
        "patch notes",
        Action::Builtin(BuiltinAction::OpenPatchNotes),
    );
    check(
        &mut rt,
        "update",
        Action::Builtin(BuiltinAction::CheckForUpdates),
    );
    for (query, action) in [
        ("snap left", SystemAction::SnapLeft),
        ("snap right", SystemAction::SnapRight),
        ("snap top", SystemAction::SnapTop),
        ("snap bottom", SystemAction::SnapBottom),
        ("snap top left", SystemAction::SnapTopLeft),
        ("snap top right", SystemAction::SnapTopRight),
        ("snap bottom left", SystemAction::SnapBottomLeft),
        ("snap bottom right", SystemAction::SnapBottomRight),
        ("snap left third", SystemAction::SnapLeftThird),
        ("snap center third", SystemAction::SnapCenterThird),
        ("snap right third", SystemAction::SnapRightThird),
        ("maximize", SystemAction::MaximizeWindow),
        ("center", SystemAction::CenterWindow),
        ("always on top", SystemAction::ToggleAlwaysOnTop),
        ("next display", SystemAction::NextDisplay),
        ("previous display", SystemAction::PreviousDisplay),
        ("keep awake", SystemAction::ToggleKeepAwake),
        ("caffeine", SystemAction::ToggleKeepAwake),
        ("hibernate", SystemAction::Hibernate),
        ("sign out", SystemAction::SignOut),
        ("lock", SystemAction::LockScreen),
        ("sleep", SystemAction::Sleep),
        ("restart", SystemAction::Restart),
        ("shutdown", SystemAction::ShutDown),
        ("empty recycle bin", SystemAction::EmptyRecycleBin),
        ("empty bin", SystemAction::EmptyRecycleBin),
        ("dark mode", SystemAction::ToggleDarkMode),
        ("mute", SystemAction::ToggleMute),
        ("flush dns", SystemAction::FlushDns),
        ("copy local ip", SystemAction::CopyLocalIp),
        ("display settings", SystemAction::DisplaySettings),
        ("sound settings", SystemAction::SoundSettings),
        ("network settings", SystemAction::NetworkSettings),
        ("bluetooth settings", SystemAction::BluetoothSettings),
        ("windows update", SystemAction::WindowsUpdate),
        ("system updates", SystemAction::WindowsUpdate),
    ] {
        check(
            &mut rt,
            query,
            Action::Builtin(BuiltinAction::System(action)),
        );
    }
    check(
        &mut rt,
        "text from screen",
        Action::Builtin(BuiltinAction::ScreenOcr),
    );
    check(
        &mut rt,
        "eyedropper",
        Action::Builtin(BuiltinAction::ColorPicker),
    );
    check(
        &mut rt,
        "show colours",
        Action::Builtin(BuiltinAction::ColorPalette),
    );
    check(
        &mut rt,
        "paste next from stack",
        Action::Builtin(BuiltinAction::PasteStackNext),
    );

    // Status cards, timers, audio, media and emoji use dedicated rows rather than static actions.
    for (query, kind, title) in [
        ("battery", RowKind::Calculator, "82%"),
        ("disk", RowKind::Calculator, "GB free of"),
        ("memory", RowKind::Calculator, "GB free of"),
        ("uptime", RowKind::Calculator, "3d 4h 12m"),
        ("local ip", RowKind::Calculator, "192.168.1.42"),
        ("timer 15m tea", RowKind::Timer, "Start timer"),
        ("stopwatch", RowKind::Timer, "Start stopwatch"),
        ("pomodoro", RowKind::Timer, "Start Pomodoro"),
        ("remind 17:00 standup", RowKind::Timer, "Set reminder"),
        ("brightness", RowKind::Brightness, "Brightness 60%"),
        (
            "brightness 50",
            RowKind::Brightness,
            "Set brightness to 50%",
        ),
        ("brightness up", RowKind::Brightness, "Brightness up 10%"),
        ("volume", RowKind::Audio, "Volume 60%"),
        ("volume 30", RowKind::Audio, "Set volume to 30%"),
        ("volume up", RowKind::Audio, "Volume up 10%"),
        ("output devices", RowKind::Audio, "Speakers"),
        ("input devices", RowKind::Audio, "Microphone"),
        ("now playing", RowKind::Media, "Midnight City"),
        ("media next", RowKind::Media, "Next track"),
    ] {
        rt.update(|s, _| s.set_query_text(query));
        rt.frame(1.0 / 60.0);
        let row = rt
            .state
            .search
            .results
            .first()
            .unwrap_or_else(|| panic!("missing result for {query:?}"));
        assert_eq!(row.kind, kind, "row kind for {query:?}");
        assert!(
            row.title.contains(title),
            "{query:?} title {:?} should contain {title:?}",
            row.title
        );
    }
    rt.update(|s, tx| s.enter_view(Scope::Emoji, "rocket", tx));
    rt.frame(1.0 / 60.0);
    assert!(
        rt.state
            .search
            .results
            .iter()
            .any(|row| row.kind == RowKind::Emoji),
        "emoji query should list emoji rows"
    );
}

#[test]
fn aero_theme_starts_from_first_frame_and_resets_on_hide_and_pause() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| s.set_theme_preset("aero", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("aero-backdrop").is_some());
    assert!(rt.find("aero-water").is_some());

    // While the shader is still compiling, anim_time stays at 0.0 matching aero_backdrop.png.
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert!(!rt.state.appearance.aero.is_ready());
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(12.5, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // Once the shader reports Ready, polling starts at 0.0 and advances with wall-clock elapsed
    // time from `AppSpec::poll`.
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.appearance.aero.is_ready());
    rt.update(|s, tx| {
        s.poll_aero_animation(12.5, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), Some(12.5));
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(15.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 2.5);

    // Hiding resets elapsed time so the next open starts cleanly from frame 0.
    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // Repeated dismiss/reshow cycles with large wall-clock gaps must always resume immediately
    // from 0.0 and never stall.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(135.0, tx);
        assert_eq!(s.appearance.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(135.5, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), Some(135.0));
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.5);

    rt.update(|s, tx| s.hide(tx));
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(500.0, tx);
        assert_eq!(s.appearance.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(501.25, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), Some(500.0));
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 1.25);

    // Toggling reduced motion resets cleanly to frame 0.
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    assert!(rt.state.settings.reduced_motion);
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // If the shader fails to compile, polling does not advance and stays on the static PNG.
    rt.update(|s, tx| s.toggle_reduced_motion(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Failed);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.appearance.aero.is_ready());
    rt.update(|s, tx| {
        s.poll_aero_animation(525.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // `poll_app` while reduced_motion is true (even when Ready) or while hidden must not advance.
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.update(|s, tx| {
        s.hotkeys.ready = true;
        s.toggle_reduced_motion(tx);
    });
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        crate::app::poll_app(s, 600.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    rt.update(|s, tx| {
        s.toggle_reduced_motion(tx);
        s.hide(tx);
        crate::app::poll_app(s, 610.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // `toggle_clipboard_scope` opening from hidden and closing resets aero cleanly.
    rt.update(|s, tx| s.toggle_clipboard_scope(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(620.0, tx);
        s.poll_aero_animation(621.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 1.0);
    rt.update(|s, tx| s.toggle_clipboard_scope(tx));
    assert!(!rt.state.visible);
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // `handle_window_closed` (Alt+F4) resets aero and next show resumes cleanly from 0.0.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(700.0, tx);
        s.poll_aero_animation(702.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 2.0);
    rt.update(|s, _tx| s.handle_window_closed());
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // GPU loss while visible (Ready -> Pending -> Ready) resets start_clock so recovery does not jump.
    rt.update(|s, tx| s.show(tx));
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(800.0, tx);
        s.poll_aero_animation(803.0, tx);
    });
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 3.0);
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Pending);
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);
    rt.set_shader_status(&crate::aero::shader_spec(), rune::ShaderStatus::Ready);
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| {
        s.poll_aero_animation(810.0, tx);
        assert_eq!(s.appearance.aero.anim_time.get(), 0.0);
        s.poll_aero_animation(810.5, tx);
    });
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.5);

    // Permanent SoftwareCpu render tier marks software_cpu and keeps anim_time at 0.0.
    rt.set_render_tier(Some(rune::RenderTier::SoftwareCpu));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.appearance.aero.software_cpu.get());
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);
    rt.update(|s, tx| s.poll_aero_animation(820.0, tx));
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);

    // Switching back to Warm Carbon resets aero, unmounts aero-backdrop, and keeps thread-local
    // theme state clean for single-threaded test runs.
    rt.update(|s, tx| s.set_theme_preset("warm", tx));
    rt.frame(1.0 / 60.0);
    assert!(rt.find("aero-backdrop").is_none());
    assert_eq!(rt.state.appearance.aero.start_clock(), None);
    assert_eq!(rt.state.appearance.aero.anim_time.get(), 0.0);
    assert_eq!(theme::theme_key(), "warm");
}
