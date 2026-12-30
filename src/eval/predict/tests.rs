use super::*;
use crate::eval::{CurrencyRates, LocaleFormat};

#[test]
fn predicts_partial_eval_commands_and_respects_toggles() {
    let cfg = EngineConfig::default();
    let rates = CurrencyRates::default();
    let locale = LocaleFormat::for_tag("en-GB");
    let ctx = EngineContext {
        config: &cfg,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };

    let (preds, top) = suggest("wea", &ctx);
    assert!(top);
    assert_eq!(preds[0].fill, "weather");
    assert!(preds.iter().any(|p| p.fill == "weather "));

    // Complete keyword should not duplicate itself as a prediction.
    let (done, _) = suggest("weather", &ctx);
    assert!(done.iter().all(|p| p.fill != "weather"));

    // Toggling weather off removes weather predictions.
    let off_cfg = EngineConfig {
        enable_weather: false,
        ..Default::default()
    };
    let off_ctx = EngineContext {
        config: &off_cfg,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };
    assert!(suggest("wea", &off_ctx).0.is_empty());

    // Live preview fills subtitle for zero-arg date keywords.
    let (tod, _) = suggest("tod", &ctx);
    assert_eq!(tod[0].fill, "today");
    assert!(tod[0].subtitle.contains("2026"));

    // Contrast & math predictions.
    assert_eq!(suggest("con", &ctx).0[0].fill, "contrast ");
    assert_eq!(suggest("squ", &ctx).0[0].fill, "square root of ");

    // Related options below active default cards.
    let wx = crate::eval::EvaluationResult::new(
        EvalModule::Weather,
        "wea",
        "Dunstable, GB",
        "9°C · Overcast",
        "Dunstable: 9°C",
        None,
        Vec::new(),
    );
    let rel = related_for(&wx, &cfg);
    assert_eq!(rel.len(), 1);
    assert_eq!(rel[0].fill, "weather ");

    // New live-data templates appear for partial prefixes.
    let (sun, _) = suggest("sunr", &ctx);
    assert!(sun.iter().any(|p| p.fill == "sunrise"));
    assert!(sun.iter().any(|p| p.fill == "sunrise "));
    assert_eq!(suggest("gold", &ctx).0[0].fill, "golden hour");
    let (aqi, _) = suggest("aq", &ctx);
    assert_eq!(aqi[0].fill, "aqi");
    assert!(aqi.iter().any(|p| p.fill == "aqi "));
    assert!(suggest("uv", &ctx).0.iter().any(|p| p.fill == "uv "));
    assert_eq!(suggest("next bank", &ctx).0[0].fill, "next bank holiday");
    assert_eq!(suggest("holid", &ctx).0[0].fill, "holidays ");
    assert_eq!(suggest("dn", &ctx).0[0].fill, "dns ");

    let off_live = EngineConfig {
        enable_sun: false,
        enable_air_quality: false,
        enable_holidays: false,
        enable_dns: false,
        ..Default::default()
    };
    let off_live_ctx = EngineContext {
        config: &off_live,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };
    assert!(suggest("sunr", &off_live_ctx).0.is_empty());
    assert!(suggest("aq", &off_live_ctx).0.is_empty());
    assert!(suggest("holid", &off_live_ctx).0.is_empty());
    assert!(suggest("dn", &off_live_ctx).0.is_empty());

    // Related options below active sun and air cards.
    let sun_card = crate::eval::EvaluationResult::new(
        EvalModule::Sun,
        "sunrise",
        "Tokyo, JP · sunrise · sunset 16:31",
        "06:47",
        "Tokyo, JP: sunrise 06:47",
        None,
        Vec::new(),
    );
    let sun_rel = related_for(&sun_card, &cfg);
    assert_eq!(sun_rel.len(), 2);
    assert_eq!(sun_rel[0].fill, "sunset");
    assert_eq!(sun_rel[1].fill, "golden hour");

    let aqi_card = crate::eval::EvaluationResult::new(
        EvalModule::AirQuality,
        "aqi",
        "London, GB · PM2.5 8.3 µg/m³",
        "33 · Good",
        "London, GB: US AQI 33 (Good)",
        None,
        Vec::new(),
    );
    let air_rel = related_for(&aqi_card, &cfg);
    assert_eq!(air_rel.len(), 1);
    assert_eq!(air_rel[0].fill, "uv");
    assert_eq!(air_rel[0].module, EvalModule::Uv);
}

#[test]
fn suggests_exact_incomplete_commands_and_near_typos() {
    let cfg = EngineConfig::default();
    let rates = CurrencyRates::default();
    let locale = LocaleFormat::for_tag("en-GB");
    let ctx = EngineContext {
        config: &cfg,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };

    let (time_in, top) = suggest("time in", &ctx);
    assert!(top);
    assert_eq!(time_in[0].fill, "time ");
    assert_eq!(time_in[0].title, "time <city, state, or country>");
    assert_eq!(suggest("time at", &ctx).0[0].fill, "time ");
    assert_eq!(suggest("time jap", &ctx).0[0].fill, "time ");
    assert_eq!(suggest("time Europe/Lo", &ctx).0[0].fill, "time ");
    assert_eq!(suggest("uv index", &ctx).0[0].fill, "uv index ");

    // Short plausible arguments show provisional hints, then promote once recognized.
    for query in ["time m", "time mi"] {
        let (preds, _) = suggest(query, &ctx);
        assert_eq!(preds[0].fill, "time ", "{query}");
        assert!(preds[0].provisional, "{query} should be provisional");
    }
    for query in ["time min", "time man", "time jap"] {
        let (preds, _) = suggest(query, &ctx);
        assert_eq!(preds[0].fill, "time ", "{query}");
        assert!(!preds[0].provisional, "{query} should be ready");
    }
    for query in [
        "time is",
        "time to",
        "time to go",
        "time i ran",
        "time management",
    ] {
        assert!(suggest(query, &ctx).0.is_empty(), "{query}");
    }
    let (work_partial, _) = suggest("workhours 202", &ctx);
    assert_eq!(work_partial[0].fill, "workhours ");
    assert!(work_partial[0].provisional);
    let (work_ready, _) = suggest("workhours 2026", &ctx);
    assert_eq!(work_ready[0].fill, "workhours ");
    assert!(!work_ready[0].provisional);
    let (route_partial, _) = suggest("drive Bristol", &ctx);
    assert_eq!(route_partial[0].fill, "drive ");
    assert!(route_partial[0].provisional);
    let (route_ready, _) = suggest("drive Bristol to Bath", &ctx);
    assert_eq!(route_ready[0].fill, "drive ");
    assert!(!route_ready[0].provisional);
    let (holiday_partial, _) = suggest("holidays j", &ctx);
    assert_eq!(holiday_partial[0].fill, "holidays ");
    assert!(holiday_partial[0].provisional);
    let (holiday_ready, _) = suggest("holidays jap", &ctx);
    assert_eq!(holiday_ready[0].fill, "holidays ");
    assert!(!holiday_ready[0].provisional);
    assert!(suggest("holidays zzz", &ctx).0.is_empty());
    assert!(suggest("holidays in xyz", &ctx).0.is_empty());
    assert!(!suggest("holidays in jap", &ctx).0[0].provisional);
    let (travel_exact, _) = suggest("travel", &ctx);
    assert_eq!(travel_exact[0].fill, "travel ");
    assert!(travel_exact[0].provisional);
    let (dns_partial, _) = suggest("dns exa", &ctx);
    assert_eq!(dns_partial[0].fill, "dns ");
    assert!(dns_partial[0].provisional);
    let (dns_ready, _) = suggest("dns example.com", &ctx);
    assert_eq!(dns_ready[0].fill, "dns ");
    assert!(!dns_ready[0].provisional);
    let (contrast_partial, _) = suggest("contrast #fff", &ctx);
    assert_eq!(contrast_partial[0].fill, "contrast ");
    assert!(contrast_partial[0].provisional);
    let (contrast_ready, _) = suggest("contrast #fff on #000", &ctx);
    assert_eq!(contrast_ready[0].fill, "contrast ");
    assert!(!contrast_ready[0].provisional);
    for tpl in TEMPLATES {
        assert!(
            tpl.min_chars <= tpl.trigger.trim_end().chars().count(),
            "{} min_chars exceeds trigger",
            tpl.title
        );
    }

    // Argument-taking hints stay visible while the argument is being typed.
    let (partial, top) = suggest("time in mi", &ctx);
    assert!(top);
    assert_eq!(partial[0].fill, "time ");
    assert_eq!(partial[0].title, "time <city, state, or country>");
    let (decode_partial, _) = suggest("base64 decode aGVs", &ctx);
    assert_eq!(decode_partial.len(), 1);
    assert_eq!(decode_partial[0].fill, "base64 decode ");

    assert_eq!(suggest("base64", &ctx).0[0].fill, "base64 ");
    assert_eq!(suggest("base64 decode", &ctx).0[0].fill, "base64 decode ");
    assert_eq!(suggest("base64 encode", &ctx).0[0].fill, "base64 encode ");
    assert_eq!(suggest("base64 d", &ctx).0[0].fill, "base64 decode ");
    assert_eq!(suggest("unbase64", &ctx).0[0].fill, "unbase64 ");
    assert_eq!(suggest("url decode", &ctx).0[0].fill, "url decode ");
    assert_eq!(suggest("json minify", &ctx).0[0].fill, "json minify ");
    assert_eq!(suggest("dns", &ctx).0[0].fill, "dns ");
    assert_eq!(
        suggest("percentage difference between", &ctx).0[0].fill,
        "percentage difference between "
    );
    assert_eq!(suggest("age", &ctx).0[0].fill, "age ");
    assert_eq!(suggest("days s", &ctx).0[0].fill, "days since ");
    assert_eq!(suggest("workdays b", &ctx).0[0].fill, "workdays between ");
    assert_eq!(suggest("remind", &ctx).0[0].fill, "remind ");
    assert_eq!(suggest("remind daily", &ctx).0[0].fill, "remind daily ");
    assert_eq!(suggest("inspect", &ctx).0[0].fill, "inspect ");
    assert_eq!(suggest("pass", &ctx).0[0].fill, "passphrase");
    assert_eq!(suggest("passw", &ctx).0[0].fill, "password");
    assert_eq!(suggest("passwo", &ctx).0[0].fill, "password");
    assert_eq!(suggest("uui", &ctx).0[0].fill, "uuid");
    assert_eq!(suggest("lor", &ctx).0[0].fill, "lorem");
    assert_eq!(suggest("hash", &ctx).0[0].fill, "hash ");
    assert_eq!(suggest("cro", &ctx).0[0].fill, "cron ");
    assert_eq!(suggest("cid", &ctx).0[0].fill, "cidr ");
    assert_eq!(suggest("mem", &ctx).0[0].fill, "memory");
    assert_eq!(suggest("memor", &ctx).0[0].fill, "memory");
    assert_eq!(suggest("stor", &ctx).0[0].fill, "storage");
    assert_eq!(suggest("free m", &ctx).0[0].fill, "free memory");
    assert_eq!(suggest("reminde", &ctx).0[0].fill, "reminders");
    assert_eq!(suggest("dic", &ctx).0[0].fill, "dice");
    assert_eq!(suggest("coi", &ctx).0[0].fill, "coin flip");
    assert_eq!(suggest("random", &ctx).0[0].fill, "random ");
    assert_eq!(suggest("pick", &ctx).0[0].fill, "pick ");

    // Exact standalone commands stay owned by the evaluator and are not re-suggested.
    assert!(suggest("today", &ctx).0.is_empty());

    // Near spellings and adjacent swaps resolve to the closest command template.
    let (typo, _) = suggest("tiem in", &ctx);
    assert_eq!(typo[0].fill, "time ");
    assert!(suggest_detailed("tiem in", &ctx).typo);
    assert!(!suggest_detailed("time in", &ctx).typo);
    let (weather_typo, _) = suggest("weathr", &ctx);
    assert_eq!(weather_typo[0].fill, "weather");
    assert_eq!(suggest("timein", &ctx).0[0].fill, "time ");
    assert_eq!(suggest("weatherin", &ctx).0[0].fill, "weather ");
    assert_eq!(suggest("weathrin", &ctx).0[0].fill, "weather ");
    assert_eq!(suggest("sunrisen", &ctx).0[0].fill, "sunrise ");
    let (tomorrow_typo, _) = suggest("tomorow", &ctx);
    assert_eq!(tomorrow_typo[0].fill, "tomorrow");
    assert!(suggest("what is the time in", &ctx).0.is_empty());
    assert!(suggest("what time is it in", &ctx).0.is_empty());
    assert!(suggest("whats the time in", &ctx).0.is_empty());
    // Directional connectors are only near-spellings for route templates, not `time`.
    assert!(suggest("time for", &ctx).0.is_empty());
    assert!(suggest("time from", &ctx).0.is_empty());
    let (json_typo, _) = suggest("jsno", &ctx);
    assert_eq!(json_typo[0].fill, "json ");

    // Ordinary words must not be hijacked by substitutions or inserted extra letters.
    for query in [
        "contract",
        "desk",
        "disc",
        "dish",
        "risk",
        "dusk",
        "unset",
        "jason",
        "leather",
        "woman",
        "buttery",
        "tiff",
        "time is",
        "api in",
        "free place",
        "distinct from",
        "todays",
        "yesterdays",
        "toddy",
        "tie in",
        "aq in",
        "url code",
    ] {
        assert!(
            suggest(query, &ctx).0.is_empty(),
            "ordinary query `{query}` must not typo-match a command"
        );
    }
    // These are ordinary prefixes of existing triggers (`contrast`, `roman`, `battery`), not
    // typo matches; prefix predictions predate typo tolerance and remain intentionally active.
    assert_eq!(suggest("contras", &ctx).0[0].fill, "contrast ");
    assert_eq!(suggest("roma", &ctx).0[0].fill, "roman ");
    assert_eq!(suggest("batter", &ctx).0[0].fill, "battery");

    // Disabled live sources remove their exact and typo hints too.
    let off_live = EngineConfig {
        enable_dns: false,
        enable_weather: false,
        ..Default::default()
    };
    let off_ctx = EngineContext {
        config: &off_live,
        now_unix: 1_767_268_800,
        currency: &rates,
        locale: &locale,
    };
    assert!(suggest("dns", &off_ctx).0.is_empty());
    assert!(suggest("weathr", &off_ctx).0.is_empty());
}
