use super::*;

#[test]
fn forced_live_eval_refresh_rejects_older_generation_responses() {
    let (mut rt, _host) = runtime();
    rt.update(|s, tx| {
        s.set_query_text("public ip");
        s.maybe_schedule_live_eval();
        let first_generation = s.eval.live_generation;
        assert!(s.eval.live.is_some());
        // Same-intent typing refresh keeps the generation so an in-flight request stays valid.
        s.maybe_schedule_live_eval();
        assert_eq!(s.eval.live_generation, first_generation);

        s.refresh_public_ip(tx);
        let refresh_generation = s.eval.live_generation;
        assert!(refresh_generation > first_generation);

        let stale = crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::PublicIp,
            "public ip",
            "public ip",
            "198.51.100.1",
            "198.51.100.1",
            None,
            Vec::new(),
        );
        s.finish_live_eval(first_generation, "public ip".into(), Ok(stale), tx);
        assert!(
            s.eval
                .live
                .as_ref()
                .is_some_and(|result| result.is_loading()),
            "stale response must not overwrite the forced refresh placeholder"
        );
        let fresh =
            crate::eval::live::public_ip::parse_response("public ip", r#"{"ip":"203.0.113.7"}"#)
                .unwrap();
        s.finish_live_eval(refresh_generation, "public ip".into(), Ok(fresh), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "203.0.113.7");
}

#[test]
fn live_sun_air_holiday_and_dns_cards_render_and_toggles_disable() {
    let (mut rt, _host) = runtime();

    rt.update(|s, tx| {
        s.set_query_text("sunrise in Tokyo");
        s.maybe_schedule_live_eval();
        assert!(
            s.eval
                .live
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Sun })
        );
        let generation = s.eval.live_generation;
        let result = crate::eval::live::sun::parse_sun(
            "sunrise in Tokyo",
            "Tokyo, JP",
            r#"{"daily":{"sunrise":["2026-12-21T06:47"],"sunset":["2026-12-21T16:31"]}}"#,
            crate::eval::live::sun::SunKind::Sunrise,
        )
        .unwrap();
        s.finish_live_eval(generation, "sunrise in Tokyo".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "06:47");
    assert_eq!(
        rt.state.search.results[0].subtitle,
        "Tokyo, JP · sunrise · sunset 16:31"
    );

    rt.update(|s, tx| {
        s.set_query_text("aqi in London");
        s.maybe_schedule_live_eval();
        assert!(s.eval.live.as_ref().is_some_and(|e| {
            e.is_loading() && e.module == crate::eval::EvalModule::AirQuality
        }));
        let generation = s.eval.live_generation;
        let result = crate::eval::live::air_quality::parse_air_quality(
            "aqi in London",
            "London, GB",
            r#"{"current":{"us_aqi":33,"european_aqi":36,"pm2_5":8.3}}"#,
            crate::eval::live::air_quality::AirKind::Aqi,
        )
        .unwrap();
        s.finish_live_eval(generation, "aqi in London".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "33 · Good");

    rt.update(|s, tx| {
        s.set_query_text("uv in Lisbon");
        s.maybe_schedule_live_eval();
        assert!(
            s.eval
                .live
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Uv })
        );
        let generation = s.eval.live_generation;
        let result = crate::eval::live::air_quality::parse_air_quality(
            "uv in Lisbon",
            "Lisbon, PT",
            r#"{"current":{"uv_index":6.6,"us_aqi":40}}"#,
            crate::eval::live::air_quality::AirKind::Uv,
        )
        .unwrap();
        s.finish_live_eval(generation, "uv in Lisbon".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "7 · High");

    rt.update(|s, tx| {
        s.set_query_text("holidays in Japan");
        s.maybe_schedule_live_eval();
        assert!(
            s.eval.live.as_ref().is_some_and(|e| {
                e.is_loading() && e.module == crate::eval::EvalModule::Holiday
            })
        );
        let generation = s.eval.live_generation;
        let country = crate::eval::live::holidays::country_for_code("JP").unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 20).unwrap();
        let result = crate::eval::live::holidays::parse_next_holiday(
            "holidays in Japan",
            country,
            r#"[{"date":"2027-01-01","name":"New Year's Day"}]"#,
            today,
        )
        .unwrap();
        s.finish_live_eval(generation, "holidays in Japan".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.search.results[0].title,
        "1 Jan 2027 · New Year's Day"
    );

    rt.update(|s, tx| {
        s.set_query_text("dns github.com");
        s.maybe_schedule_live_eval();
        assert!(
            s.eval
                .live
                .as_ref()
                .is_some_and(|e| { e.is_loading() && e.module == crate::eval::EvalModule::Dns })
        );
        let generation = s.eval.live_generation;
        let query = crate::eval::live::dns::parse_query("dns github.com").unwrap();
        let result = crate::eval::live::dns::parse_response(
            "dns github.com",
            &query,
            r#"{"Status":0,"Answer":[{"type":1,"data":"20.26.156.215"}]}"#,
        )
        .unwrap();
        s.finish_live_eval(generation, "dns github.com".into(), Ok(result), tx);
    });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.search.results[0].title, "20.26.156.215");

    rt.update(|s, _| {
        s.toggle_eval_flag("sun");
        s.toggle_eval_flag("air_quality");
        s.toggle_eval_flag("holidays");
        s.toggle_eval_flag("dns");
        assert!(!s.settings.evaluation.enable_sun);
        assert!(!s.settings.evaluation.enable_air_quality);
        assert!(!s.settings.evaluation.enable_holidays);
        assert!(!s.settings.evaluation.enable_dns);
    });
    rt.update(|s, _| {
        for query in ["sunrise", "aqi", "next bank holiday", "dns github.com"] {
            s.set_query_text(query);
            s.maybe_schedule_live_eval();
            assert!(
                s.eval.live.is_none(),
                "{query} must not schedule a live lookup when disabled"
            );
        }
    });
}
