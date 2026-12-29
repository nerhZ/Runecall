//! Pre-emptive autocomplete predictions for evaluation engine commands.
//!
//! Surfaces up to 2 compact suggestions when the user types a partial eval keyword (for example
//! `wea` -> `weather`, `con` -> `contrast <fg> on <bg>`, `tim` -> `time <city>`).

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
    /// True while the argument is still incomplete or not yet locally valid. Provisional hints
    /// stay visible below the strongest local result until they can be promoted to `Top Result`.
    pub provisional: bool,
}

/// Detailed prediction result for search callers that need to distinguish typo-origin hints.
pub struct EvalSuggestions {
    pub predictions: Vec<EvalPrediction>,
    pub prefer_top: bool,
    /// True when the suggestions came from typo tolerance rather than a prefix/partial match.
    pub typo: bool,
}

mod templates;

use templates::*;

/// Return up to 2 pre-emptive eval command suggestions matching a partial or nearly typed query.
///
/// Incomplete prefixes and argument-taking keywords that are typed exactly (`time in`, `base64`)
/// still return a suggestion because they are waiting for input. Complete standalone keywords are
/// skipped when they exactly match, since `evaluate()` / `live::detect_intent()` handles them.
/// When no prefix matches, bounded omission/transposition typo matching catches near spellings.
#[cfg(test)]
pub fn suggest(raw_query: &str, ctx: &EngineContext<'_>) -> (Vec<EvalPrediction>, bool) {
    let suggestions = suggest_detailed(raw_query, ctx);
    (suggestions.predictions, suggestions.prefer_top)
}

/// Like [`suggest`], also reporting whether the matches came from typo tolerance.
#[cfg(test)]
pub fn suggest_detailed(raw_query: &str, ctx: &EngineContext<'_>) -> EvalSuggestions {
    suggest_detailed_with_typo(raw_query, ctx, true)
}

/// Like [`suggest_detailed`], allowing callers to skip the bounded typo search when a strong
/// local match already suppresses typo-origin hints.
pub fn suggest_detailed_with_typo(
    raw_query: &str,
    ctx: &EngineContext<'_>,
    allow_typo: bool,
) -> EvalSuggestions {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') {
        return EvalSuggestions {
            predictions: Vec::new(),
            prefer_top: false,
            typo: false,
        };
    }
    let lower = trimmed.to_ascii_lowercase();
    let query_chars = lower.chars().count();
    let mut matches: Vec<(&Template, f32, bool)> = Vec::new();
    for tpl in TEMPLATES {
        if !(tpl.enabled)(ctx.config) {
            continue;
        }
        if query_chars < tpl.min_chars {
            continue;
        }
        let exact = lower == tpl.trigger || lower == tpl.fill.trim_end();
        if exact {
            // Standalone keywords are handled directly by the evaluator/live lookup. Keywords
            // whose fill ends with a space still need an argument, so keep suggesting them.
            if !tpl.fill.ends_with(' ') {
                continue;
            }
            let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
            // Exact keyword with no argument yet is still an incomplete command hint.
            matches.push((tpl, 1.0 + boost, true));
        } else if tpl.trigger.starts_with(&lower) {
            let ratio = query_chars as f32 / tpl.trigger.chars().count().max(1) as f32;
            let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
            matches.push((tpl, ratio + boost, false));
        }
    }
    // Keep argument-taking hints visible while the user is still typing the argument. Pick the
    // most specific matching template so `base64 decode xyz` does not also show generic `base64`.
    if matches.is_empty() {
        let mut partial: Vec<(&Template, usize, bool)> = Vec::new();
        for tpl in TEMPLATES {
            if !(tpl.enabled)(ctx.config) || !tpl.fill.ends_with(' ') {
                continue;
            }
            let Some(rest) = lower.strip_prefix(tpl.fill) else {
                continue;
            };
            if rest.trim().is_empty() {
                continue;
            }
            let Some(original_rest) = trimmed.get(tpl.fill.len()..) else {
                continue;
            };
            let stage = partial_argument_stage(tpl, trimmed, original_rest, ctx);
            if stage == ArgStage::Rejected {
                continue;
            }
            partial.push((
                tpl,
                tpl.fill.chars().count(),
                stage == ArgStage::Provisional,
            ));
        }
        if let Some(max_len) = partial.iter().map(|(_, len, _)| *len).max() {
            for (tpl, len, provisional) in partial {
                if len == max_len {
                    let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
                    matches.push((tpl, 1.0 + boost, provisional));
                }
            }
        }
    }
    // Typo tolerance only fills in when no prefix/exact-incomplete suggestion matched, and is
    // capped in query length so long argument text stays on exact/partial matching.
    let mut typo = false;
    if allow_typo && matches.is_empty() && (4..=28).contains(&query_chars) {
        for tpl in TEMPLATES {
            if !(tpl.enabled)(ctx.config) {
                continue;
            }
            if lower == tpl.trigger || lower == tpl.fill.trim_end() {
                continue;
            }
            let base = tpl.trigger.trim_end();
            let base_chars = base.chars().count();
            if base_chars < 4 {
                continue;
            }
            let typo_limit = |target_chars: usize| {
                if query_chars.max(target_chars) >= 10 {
                    2
                } else {
                    1
                }
            };
            let mut best = near_typo_distance(&lower, base, typo_limit(base_chars))
                .map(|distance| (distance, query_chars.max(base_chars)));
            if tpl.fill.ends_with(' ') {
                for &connector in legacy_template_connectors(tpl) {
                    let candidate = format!("{base} {connector}");
                    let candidate_chars = candidate.chars().count();
                    if let Some(distance) =
                        near_typo_distance(&lower, &candidate, typo_limit(candidate_chars))
                    {
                        let max_len = query_chars.max(candidate_chars);
                        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
                            best = Some((distance, max_len));
                        }
                    }
                }
            }
            if let Some((distance, max_len)) = best {
                let similarity = 1.0 - distance as f32 / max_len as f32;
                let boost = if tpl.prefer_top { 0.05 } else { 0.0 };
                matches.push((tpl, similarity + boost, false));
                typo = true;
            }
        }
    }
    if matches.is_empty() {
        return EvalSuggestions {
            predictions: Vec::new(),
            prefer_top: false,
            typo: false,
        };
    }
    matches.sort_by(|a, b| b.1.total_cmp(&a.1));
    matches.truncate(2);
    let prefer_top = matches[0].0.prefer_top;
    let predictions = matches
        .into_iter()
        .map(|(tpl, score, provisional)| {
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
                provisional,
            }
        })
        .collect();
    EvalSuggestions {
        predictions,
        prefer_top,
        typo,
    }
}

/// Connector tokens that formed legacy trigger variants before concise forms.
fn legacy_template_connectors(tpl: &Template) -> &'static [&'static str] {
    match (tpl.module, tpl.fill) {
        (
            EvalModule::Weather
            | EvalModule::Sun
            | EvalModule::AirQuality
            | EvalModule::Uv
            | EvalModule::Holiday,
            _,
        ) => &["in", "for"],
        (EvalModule::Travel, _) => &["from"],
        (EvalModule::DateTime, "time ") => &["in", "at"],
        (EvalModule::DateTime, "workhours " | "workdays ") => &["in"],
        _ => &[],
    }
}

/// Readiness of an argument-taking command hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ArgStage {
    Ready,
    Provisional,
    Rejected,
}

fn parse_argument_stage(parsed: bool) -> ArgStage {
    if parsed {
        ArgStage::Ready
    } else {
        ArgStage::Provisional
    }
}

/// Classify a non-empty partial argument so every argument-taking command either stays hidden,
/// shows a provisional hint below local results, or is promoted to its normal priority.
fn partial_argument_stage(
    tpl: &Template,
    raw_query: &str,
    rest: &str,
    ctx: &EngineContext<'_>,
) -> ArgStage {
    match tpl.fill {
        "time " | "time diff " | "diff " => {
            if crate::eval::datetime::location_arg_prefix_ok(rest) {
                ArgStage::Ready
            } else if crate::eval::datetime::location_arg_provisional_ok(rest) {
                ArgStage::Provisional
            } else {
                ArgStage::Rejected
            }
        }
        "workhours " | "workdays " => year_argument_stage(rest),
        "travel time " | "travel " | "drive time " | "drive " | "route " | "distance "
        | "directions " => travel_argument_stage(raw_query),
        "dns " => parse_argument_stage(crate::eval::live::dns::parse_query(raw_query).is_some()),
        "days until " | "days since " | "age " | "workdays between " => {
            evaluated_argument_stage(raw_query, ctx)
        }
        "remind " | "remind daily " | "remind weekdays " | "remind weekly " => {
            reminder_argument_stage(raw_query, ctx)
        }
        "weather " | "forecast " | "sunrise " | "sunset " | "golden hour " | "aqi "
        | "air quality " | "uv " | "uv index " => {
            live_location_argument_stage(tpl, raw_query, rest)
        }
        _ if tpl.module == EvalModule::Holiday => holiday_argument_stage(rest),
        _ => evaluated_argument_stage(raw_query, ctx),
    }
}

fn evaluated_argument_stage(raw_query: &str, ctx: &EngineContext<'_>) -> ArgStage {
    parse_argument_stage(crate::eval::evaluate(raw_query, ctx).is_some())
}

fn travel_argument_stage(raw_query: &str) -> ArgStage {
    parse_argument_stage(crate::eval::live::travel::parse_query(raw_query).is_some())
}

fn live_location_argument_stage(tpl: &Template, raw_query: &str, rest: &str) -> ArgStage {
    let lower = rest.trim().to_ascii_lowercase();
    if matches!(lower.as_str(), "in" | "for") {
        return ArgStage::Ready;
    }
    let parsed = match tpl.module {
        EvalModule::Weather => crate::eval::live::weather::parse_query(raw_query).is_some(),
        EvalModule::Sun => crate::eval::live::sun::parse_query(raw_query).is_some(),
        EvalModule::AirQuality | EvalModule::Uv => {
            crate::eval::live::air_quality::parse_query(raw_query).is_some()
        }
        _ => return ArgStage::Ready,
    };
    parse_argument_stage(parsed)
}

fn holiday_argument_stage(rest: &str) -> ArgStage {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return ArgStage::Rejected;
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "in" | "for") {
        return ArgStage::Ready;
    }
    let country = if lower.starts_with("in ") || lower.starts_with("for ") {
        trimmed.get(3..).unwrap_or("").trim()
    } else {
        trimmed
    };
    if country.is_empty() {
        return ArgStage::Ready;
    }
    if crate::eval::live::holidays::resolve_country(country).is_some() {
        return ArgStage::Ready;
    }
    if !crate::eval::live::holidays::country_prefix_plausible(country) {
        return ArgStage::Rejected;
    }
    if country.chars().count() >= 3 {
        ArgStage::Ready
    } else if crate::eval::concise::is_short_prose_token(country) {
        ArgStage::Rejected
    } else {
        ArgStage::Provisional
    }
}

fn year_argument_stage(rest: &str) -> ArgStage {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return ArgStage::Rejected;
    }
    let lower = trimmed.to_ascii_lowercase();
    if "in".starts_with(lower.as_str()) {
        return ArgStage::Provisional;
    }
    let digits = lower
        .strip_prefix("in ")
        .map_or(lower.as_str(), str::trim_start);
    if digits.is_empty() {
        return ArgStage::Provisional;
    }
    if !digits.chars().all(|ch| ch.is_ascii_digit()) {
        return ArgStage::Rejected;
    }
    match digits.len() {
        1..=3 => ArgStage::Provisional,
        4 => match digits.parse::<i32>() {
            Ok(year) if (1900..=2200).contains(&year) => ArgStage::Ready,
            _ => ArgStage::Rejected,
        },
        _ => ArgStage::Rejected,
    }
}

fn reminder_argument_stage(raw_query: &str, ctx: &EngineContext<'_>) -> ArgStage {
    match crate::timers::parse_reminder_query(raw_query, ctx.now_unix) {
        Some(crate::timers::ReminderQuery::Add(_) | crate::timers::ReminderQuery::List) => {
            ArgStage::Ready
        }
        Some(crate::timers::ReminderQuery::Invalid(_)) | None => ArgStage::Provisional,
    }
}

/// Distance for likely typos only: vowel/whitespace/repeated-letter omissions or adjacent swaps,
/// starting with the same character as the trigger. Substitutions and inserted extra characters
/// are rejected so ordinary words do not hijack real search matches.
fn near_typo_distance(query: &str, trigger: &str, limit: usize) -> Option<usize> {
    let first_query = query.chars().next()?;
    let first_trigger = trigger.chars().next()?;
    if first_query != first_trigger {
        return None;
    }
    let query_len = query.chars().count();
    let trigger_len = trigger.chars().count();
    if query_len == 0 || query_len > trigger_len || trigger_len - query_len > limit {
        return None;
    }
    let first_word_len = trigger
        .split_whitespace()
        .next()
        .map_or(0, |word| word.chars().count());
    const STACK_CHARS: usize = 32;
    if query_len <= STACK_CHARS && trigger_len <= STACK_CHARS {
        let mut q = ['\0'; STACK_CHARS];
        let mut t = ['\0'; STACK_CHARS];
        for (slot, ch) in q.iter_mut().zip(query.chars()) {
            *slot = ch;
        }
        for (slot, ch) in t.iter_mut().zip(trigger.chars()) {
            *slot = ch;
        }
        near_typo_distance_small(&q[..query_len], &t[..trigger_len], first_word_len, limit)
    } else {
        let q: Vec<char> = query.chars().collect();
        let t: Vec<char> = trigger.chars().collect();
        near_typo_distance_large(&q, &t, first_word_len, limit)
    }
}

fn near_typo_distance_small(
    q: &[char],
    t: &[char],
    first_word_len: usize,
    limit: usize,
) -> Option<usize> {
    const N: usize = 33;
    let inf = limit + 1;
    let mut prev2 = [inf; N];
    let mut prev = [inf; N];
    let mut cur = [inf; N];
    prev[0] = 0;
    for i in 1..=q.len() {
        cur.fill(inf);
        for j in 1..=t.len() {
            let mut best = inf;
            if q[i - 1] == t[j - 1] {
                best = best.min(prev[j - 1]);
            }
            if first_word_len >= 4 && soft_omission(t, j - 1) {
                best = best.min(cur[j - 1].saturating_add(1));
            }
            if i >= 2 && j >= 2 && q[i - 1] == t[j - 2] && q[i - 2] == t[j - 1] {
                best = best.min(prev2[j - 2].saturating_add(1));
            }
            cur[j] = best.min(inf);
        }
        prev2 = prev;
        prev = cur;
    }
    let distance = prev[t.len()];
    (distance <= limit).then_some(distance)
}

fn near_typo_distance_large(
    q: &[char],
    t: &[char],
    first_word_len: usize,
    limit: usize,
) -> Option<usize> {
    let inf = limit + 1;
    let width = t.len() + 1;
    let mut prev2 = vec![inf; width];
    let mut prev = vec![inf; width];
    let mut cur = vec![inf; width];
    prev[0] = 0;
    for i in 1..=q.len() {
        cur.fill(inf);
        for j in 1..=t.len() {
            let mut best = inf;
            if q[i - 1] == t[j - 1] {
                best = best.min(prev[j - 1]);
            }
            if first_word_len >= 4 && soft_omission(t, j - 1) {
                best = best.min(cur[j - 1].saturating_add(1));
            }
            if i >= 2 && j >= 2 && q[i - 1] == t[j - 2] && q[i - 2] == t[j - 1] {
                best = best.min(prev2[j - 2].saturating_add(1));
            }
            cur[j] = best.min(inf);
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let distance = prev[t.len()];
    (distance <= limit).then_some(distance)
}

fn soft_omission(chars: &[char], index: usize) -> bool {
    let ch = chars[index];
    ch.is_whitespace()
        || matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u')
        || (index > 0 && chars[index - 1] == ch)
        || (index + 1 < chars.len() && chars[index + 1] == ch)
}

/// Return related follow-up options to display directly underneath an active default `eval_card`
/// (e.g. `weather <city>` below the local weather card on `wea` / `weather`).
pub fn related_for(
    active: &crate::eval::EvaluationResult,
    config: &EngineConfig,
) -> Vec<EvalPrediction> {
    let lower = active.raw_input.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    match active.module {
        EvalModule::Weather => {
            if config.enable_weather {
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
                        title: "weather <city>".to_owned(),
                        fill: "weather ".to_owned(),
                        subtitle: "Live forecast for any city".to_owned(),
                        score: 1.0,
                        provisional: false,
                    });
                }
            }
        }
        EvalModule::DateTime => match lower.as_str() {
            "time" | "now" | "tim" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time <location>".to_owned(),
                    fill: "time ".to_owned(),
                    subtitle: "Look up time in Tokyo, Minnesota, London…".to_owned(),
                    score: 1.0,
                    provisional: false,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time diff <city>".to_owned(),
                    fill: "time diff ".to_owned(),
                    subtitle: "Compare local time with another city".to_owned(),
                    score: 0.9,
                    provisional: false,
                });
            }
            "today" | "tod" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "tomorrow".to_owned(),
                    fill: "tomorrow".to_owned(),
                    subtitle: "Tomorrow's date".to_owned(),
                    score: 1.0,
                    provisional: false,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 0.9,
                    provisional: false,
                });
            }
            "tomorrow" | "tom" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 1.0,
                    provisional: false,
                });
            }
            "yesterday" | "yes" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "today".to_owned(),
                    fill: "today".to_owned(),
                    subtitle: "Today's date".to_owned(),
                    score: 1.0,
                    provisional: false,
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
                    provisional: false,
                });
                out.push(EvalPrediction {
                    module: EvalModule::Color,
                    title: format!("{raw} to oklch"),
                    fill: format!("{raw} to oklch"),
                    subtitle: "Convert to perceptually uniform OKLCH".to_owned(),
                    score: 0.9,
                    provisional: false,
                });
            }
        }
        EvalModule::Sun => {
            if config.enable_sun {
                let related: &[(&str, &str)] = match lower.as_str() {
                    "sunrise" | "sun up" => &[
                        ("sunset", "Sunset time for your location"),
                        ("golden hour", "Golden hour windows for your location"),
                    ],
                    "sunset" | "sun down" => &[
                        ("sunrise", "Sunrise time for your location"),
                        ("golden hour", "Golden hour windows for your location"),
                    ],
                    "golden hour" => &[
                        ("sunrise", "Sunrise time for your location"),
                        ("sunset", "Sunset time for your location"),
                    ],
                    _ => &[],
                };
                for (index, (fill, subtitle)) in related.iter().enumerate() {
                    out.push(EvalPrediction {
                        module: EvalModule::Sun,
                        title: (*fill).to_owned(),
                        fill: (*fill).to_owned(),
                        subtitle: (*subtitle).to_owned(),
                        score: 1.0 - index as f32 * 0.1,
                        provisional: false,
                    });
                }
            }
        }
        EvalModule::AirQuality => {
            if config.enable_air_quality && matches!(lower.as_str(), "aqi" | "air quality") {
                out.push(EvalPrediction {
                    module: EvalModule::Uv,
                    title: "uv".to_owned(),
                    fill: "uv".to_owned(),
                    subtitle: "Check the local UV index".to_owned(),
                    score: 1.0,
                    provisional: false,
                });
            }
        }
        EvalModule::Uv => {
            if config.enable_air_quality && matches!(lower.as_str(), "uv" | "uv index") {
                out.push(EvalPrediction {
                    module: EvalModule::AirQuality,
                    title: "aqi".to_owned(),
                    fill: "aqi".to_owned(),
                    subtitle: "Check the local air quality index".to_owned(),
                    score: 1.0,
                    provisional: false,
                });
            }
        }
        EvalModule::Math
        | EvalModule::Unit
        | EvalModule::Currency
        | EvalModule::Travel
        | EvalModule::Generator
        | EvalModule::PublicIp
        | EvalModule::Holiday
        | EvalModule::Dns
        | EvalModule::System
        | EvalModule::Dev => {}
    }
    out.truncate(2);
    out
}

#[cfg(test)]
mod tests;
