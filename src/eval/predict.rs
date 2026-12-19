//! Pre-emptive autocomplete predictions for evaluation engine commands.
//!
//! Surfaces up to 2 compact suggestions when the user types a partial eval keyword (for example
//! `wea` -> `weather`, `con` -> `contrast <fg> on <bg>`, `tim` -> `time in <city>`).

use crate::eval::{EngineConfig, EngineContext, EvalModule};

pub struct EvalPrediction {
    pub module: EvalModule,
    /// Display title shown on the suggestion row (prefix-highlighted as the user types).
    pub title: String,
    /// Text inserted into the search bar when accepted.
    pub fill: String,
    /// Short description (or live preview for zero-arg date/time keywords).
    pub subtitle: String,
    /// Exact prefix-match strength (higher ranks first).
    pub score: f32,
}

struct Template {
    module: EvalModule,
    /// Lowercase prefix matched against user input.
    trigger: &'static str,
    /// Minimum typed characters before showing this suggestion.
    min_chars: usize,
    title: &'static str,
    fill: &'static str,
    subtitle: &'static str,
    /// If true, evaluate `fill` synchronously to show a live preview value in the subtitle.
    live_preview: bool,
    /// Lower priority than strong app matches when the query is very short.
    prefer_top: bool,
    enabled: fn(&EngineConfig) -> bool,
}

const fn always(_: &EngineConfig) -> bool {
    true
}
const fn weather_on(c: &EngineConfig) -> bool {
    c.enable_weather
}
const fn travel_on(c: &EngineConfig) -> bool {
    c.enable_travel_time
}
const fn color_on(c: &EngineConfig) -> bool {
    c.enable_color_conversion
}

const TEMPLATES: &[Template] = &[
    // Weather (keyless Open-Meteo).
    Template {
        module: EvalModule::Weather,
        trigger: "weather",
        min_chars: 3,
        title: "weather",
        fill: "weather",
        subtitle: "Local weather forecast (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "weather in",
        min_chars: 3,
        title: "weather in <city>",
        fill: "weather in ",
        subtitle: "Live forecast for any city",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "forecast",
        min_chars: 3,
        title: "forecast",
        fill: "forecast",
        subtitle: "Today's weather forecast",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    // Colours & WCAG contrast.
    Template {
        module: EvalModule::Color,
        trigger: "contrast",
        min_chars: 3,
        title: "contrast #fff on #000",
        fill: "contrast ",
        subtitle: "WCAG 2.1 contrast ratio & AAA/AA badge",
        live_preview: false,
        prefer_top: true,
        enabled: color_on,
    },
    // Dates, times & time zones.
    Template {
        module: EvalModule::DateTime,
        trigger: "time in",
        min_chars: 3,
        title: "time in <city / airport>",
        fill: "time in ",
        subtitle: "Look up time in Tokyo, São Paulo, JFK…",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "time diff",
        min_chars: 3,
        title: "time diff <city>",
        fill: "time diff ",
        subtitle: "Compare local time with another city",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "diff",
        min_chars: 3,
        title: "diff <city>",
        fill: "diff ",
        subtitle: "Time zone difference from local",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "today",
        min_chars: 3,
        title: "today",
        fill: "today",
        subtitle: "Today's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "tomorrow",
        min_chars: 3,
        title: "tomorrow",
        fill: "tomorrow",
        subtitle: "Tomorrow's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "yesterday",
        min_chars: 3,
        title: "yesterday",
        fill: "yesterday",
        subtitle: "Yesterday's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "now",
        min_chars: 2,
        title: "now",
        fill: "now",
        subtitle: "Current local time",
        live_preview: true,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "days until",
        min_chars: 3,
        title: "days until <date>",
        fill: "days until ",
        subtitle: "Countdown (e.g. days until 31 Mar)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "workhours in",
        min_chars: 3,
        title: "workhours in <year>",
        fill: "workhours in ",
        subtitle: "Weekday work hours in a year",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "workdays in",
        min_chars: 3,
        title: "workdays in <year>",
        fill: "workdays in ",
        subtitle: "Weekday count in a year",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    // Math natural language.
    Template {
        module: EvalModule::Math,
        trigger: "square root of",
        min_chars: 3,
        title: "square root of <n>",
        fill: "square root of ",
        subtitle: "Compute √n (e.g. square root of 625)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Math,
        trigger: "cube root of",
        min_chars: 3,
        title: "cube root of <n>",
        fill: "cube root of ",
        subtitle: "Compute ∛n (e.g. cube root of 27)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Math,
        trigger: "percentage difference between",
        min_chars: 3,
        title: "percentage difference between <a> and <b>",
        fill: "percentage difference between ",
        subtitle: "Compare two values as a percentage",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    // Travel time (keyless Nominatim + OSRM).
    Template {
        module: EvalModule::Travel,
        trigger: "travel time from",
        min_chars: 3,
        title: "travel time from <a> to <b>",
        fill: "travel time from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "drive from",
        min_chars: 3,
        title: "drive from <a> to <b>",
        fill: "drive from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "distance from",
        min_chars: 3,
        title: "distance from <a> to <b>",
        fill: "distance from ",
        subtitle: "Driving distance & route ETA",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
];

/// Return up to 2 pre-emptive eval command suggestions matching a partial prefix.
///
/// Only triggers on incomplete prefixes (returns empty if the query already exactly matches a
/// standalone keyword, since `evaluate()` / `live::detect_intent()` will handle it directly).
pub fn suggest(raw_query: &str, ctx: &EngineContext<'_>) -> (Vec<EvalPrediction>, bool) {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') || trimmed.len() > 28 {
        return (Vec::new(), false);
    }
    let lower = trimmed.to_ascii_lowercase();
    let mut matches: Vec<(&Template, f32)> = Vec::new();
    for tpl in TEMPLATES {
        if !(tpl.enabled)(ctx.config) {
            continue;
        }
        if lower.len() < tpl.min_chars {
            continue;
        }
        if lower == tpl.trigger || lower == tpl.fill.trim_end() {
            continue;
        }
        if tpl.trigger.starts_with(&lower) {
            let ratio = lower.len() as f32 / tpl.trigger.len() as f32;
            let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
            matches.push((tpl, ratio + boost));
        }
    }
    if matches.is_empty() {
        return (Vec::new(), false);
    }
    matches.sort_by(|a, b| b.1.total_cmp(&a.1));
    matches.truncate(2);
    let prefer_top = matches[0].0.prefer_top;
    let out = matches
        .into_iter()
        .map(|(tpl, score)| {
            let subtitle = if tpl.live_preview
                && let Some(preview) = crate::eval::evaluate(tpl.fill, ctx)
            {
                preview.formatted_output
            } else {
                tpl.subtitle.to_owned()
            };
            EvalPrediction {
                module: tpl.module,
                title: tpl.title.to_owned(),
                fill: tpl.fill.to_owned(),
                subtitle,
                score,
            }
        })
        .collect();
    (out, prefer_top)
}

/// Return related follow-up options to display directly underneath an active default `eval_card`
/// (e.g. `weather in <city>` below the local weather card on `wea` / `weather`).
pub fn related_for(
    active: &crate::eval::EvaluationResult,
    config: &EngineConfig,
) -> Vec<EvalPrediction> {
    let lower = active.raw_input.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    match active.module {
        EvalModule::Weather => {
            if config.enable_weather && !lower.contains(" in ") && !lower.contains(" for ") {
                let is_bare = matches!(
                    lower.as_str(),
                    "wea"
                        | "weat"
                        | "weath"
                        | "weathe"
                        | "weather"
                        | "fore"
                        | "forec"
                        | "foreca"
                        | "forecas"
                        | "forecast"
                );
                if is_bare {
                    out.push(EvalPrediction {
                        module: EvalModule::Weather,
                        title: "weather in <city>".to_owned(),
                        fill: "weather in ".to_owned(),
                        subtitle: "Live forecast for any city".to_owned(),
                        score: 1.0,
                    });
                }
            }
        }
        EvalModule::DateTime => match lower.as_str() {
            "time" | "now" | "tim" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time in <city / airport>".to_owned(),
                    fill: "time in ".to_owned(),
                    subtitle: "Look up time in Tokyo, São Paulo, JFK…".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time diff <city>".to_owned(),
                    fill: "time diff ".to_owned(),
                    subtitle: "Compare local time with another city".to_owned(),
                    score: 0.9,
                });
            }
            "today" | "tod" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "tomorrow".to_owned(),
                    fill: "tomorrow".to_owned(),
                    subtitle: "Tomorrow's date".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 0.9,
                });
            }
            "tomorrow" | "tom" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 1.0,
                });
            }
            "yesterday" | "yes" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "today".to_owned(),
                    fill: "today".to_owned(),
                    subtitle: "Today's date".to_owned(),
                    score: 1.0,
                });
            }
            _ => {}
        },
        EvalModule::Color => {
            if config.enable_color_conversion
                && !lower.starts_with("contrast ")
                && !lower.contains(" to ")
                && !lower.contains(" in ")
            {
                let raw = active.raw_input.trim();
                out.push(EvalPrediction {
                    module: EvalModule::Color,
                    title: format!("contrast {raw} on #000"),
                    fill: format!("contrast {raw} on "),
                    subtitle: "Check WCAG 2.1 contrast ratio".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::Color,
                    title: format!("{raw} to oklch"),
                    fill: format!("{raw} to oklch"),
                    subtitle: "Convert to perceptually uniform OKLCH".to_owned(),
                    score: 0.9,
                });
            }
        }
        EvalModule::Math
        | EvalModule::Unit
        | EvalModule::Currency
        | EvalModule::Travel
        | EvalModule::Generator
        | EvalModule::PublicIp => {}
    }
    out.truncate(2);
    out
}

#[cfg(test)]
mod tests {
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
        assert!(preds.iter().any(|p| p.fill == "weather in "));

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
        assert_eq!(rel[0].fill, "weather in ");
    }
}
