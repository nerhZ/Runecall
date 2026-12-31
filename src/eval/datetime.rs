//! Module D: Dates, Times, Time Zones, Countdowns, ISO 8601, Durations & Work Schedules (local).

use chrono::{
    DateTime, Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime,
    TimeZone, Utc, Weekday,
};
use chrono_tz::Tz;

use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::grammar::{ConversionSpec, prefix_matches};
use crate::eval::{EngineContext, EvalHint, EvalModule, EvaluationResult, ResultAction};

#[derive(Clone, Copy)]
enum Zone {
    Fixed(FixedOffset, &'static str),
    Named(Tz),
}

fn fixed(minutes: i32, label: &'static str) -> Option<Zone> {
    FixedOffset::east_opt(minutes * 60).map(|o| Zone::Fixed(o, label))
}

/// Fold common Latin diacritics so `"São Paulo"` matches `"sao paulo"`.
fn fold_accents(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'ã' | 'á' | 'à' | 'â' | 'ä' | 'å' | 'Ã' | 'Á' | 'À' | 'Â' | 'Ä' | 'Å' => {
                'a'
            }
            'é' | 'è' | 'ê' | 'ë' | 'É' | 'È' | 'Ê' | 'Ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' | 'Í' | 'Ì' | 'Î' | 'Ï' => 'i',
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'Ó' | 'Ò' | 'Ô' | 'Ö' | 'Õ' | 'Ø' => {
                'o'
            }
            'ú' | 'ù' | 'û' | 'ü' | 'Ú' | 'Ù' | 'Û' | 'Ü' => 'u',
            'ç' | 'Ç' => 'c',
            'ñ' | 'Ñ' => 'n',
            other => other.to_ascii_lowercase(),
        })
        .collect()
}

const FIXED_ZONES: &[(&[&str], i32, &str)] = &[
    (&["utc", "gmt", "z"], 0, "UTC"),
    (&["est"], -5 * 60, "EST"),
    (&["edt"], -4 * 60, "EDT"),
    (&["cst"], -6 * 60, "CST"),
    (&["cdt"], -5 * 60, "CDT"),
    (&["mst"], -7 * 60, "MST"),
    (&["mdt"], -6 * 60, "MDT"),
    (&["pst"], -8 * 60, "PST"),
    (&["pdt"], -7 * 60, "PDT"),
    (&["cet"], 60, "CET"),
    (&["cest"], 120, "CEST"),
    (&["bst"], 60, "BST"),
    (&["ist"], 330, "IST"),
    (&["jst"], 540, "JST"),
    (&["kst"], 540, "KST"),
    (&["aest"], 600, "AEST"),
    (&["aedt"], 660, "AEDT"),
    (&["nzst"], 720, "NZST"),
    (&["nzdt"], 780, "NZDT"),
];

/// Compact location keys whose usual written forms contain whitespace. Multi-word `time`
/// arguments must match one of these keys so prose such as `time to go` or `time i ran` cannot
/// collapse into a single-word country alias.
const MULTIWORD_ZONE_KEYS: &[&str] = &[
    "abudhabi",
    "addisababa",
    "alaskatime",
    "americansamoa",
    "atlantictime",
    "bosniaandherzegovina",
    "britishcolumbia",
    "buenosaires",
    "burkinafaso",
    "capeverde",
    "capetown",
    "centralafricanrepublic",
    "centraltime",
    "coloradosprings",
    "costarica",
    "cotedivoire",
    "czechrepublic",
    "democraticrepublicofthecongo",
    "districtofcolumbia",
    "dominicanrepublic",
    "drcongo",
    "easterntime",
    "elsalvador",
    "europeancentraltime",
    "falklandislands",
    "faroeislands",
    "frenchguiana",
    "frenchpolynesia",
    "georgiacountry",
    "greatbritain",
    "hawaiitime",
    "hochiminh",
    "hochiminhcity",
    "hongkong",
    "isleofman",
    "ivorycoast",
    "kansascity",
    "kualalumpur",
    "lapaz",
    "lasvegas",
    "losangeles",
    "mexicocity",
    "mountaintime",
    "newbrunswick",
    "newcaledonia",
    "newfoundlandandlabrador",
    "newfoundlandtime",
    "newhampshire",
    "newjersey",
    "newmexico",
    "neworleans",
    "newyork",
    "newzealand",
    "northcarolina",
    "northdakota",
    "northernireland",
    "northernmarianaislands",
    "northkorea",
    "northmacedonia",
    "northwestterritories",
    "novascotia",
    "oklahomacity",
    "pacifictime",
    "panamacity",
    "papuanewguinea",
    "phnompenh",
    "princeedwardisland",
    "puertorico",
    "quebeccity",
    "rhodeisland",
    "riodejaneiro",
    "saintlouis",
    "saintpaul",
    "saltlakecity",
    "sanantonio",
    "sandiego",
    "sanfrancisco",
    "sanjose",
    "sanmarino",
    "santafe",
    "saopaulo",
    "sierraleone",
    "solomonislands",
    "southafrica",
    "southcarolina",
    "southdakota",
    "southkorea",
    "southsudan",
    "srilanka",
    "stjohns",
    "stlouis",
    "stpaul",
    "telaviv",
    "trinidadandtobago",
    "unitedarabemirates",
    "unitedkingdom",
    "unitedstates",
    "unitedstatesofamerica",
    "usvirginislands",
    "vaticancity",
    "washingtondc",
    "washingtonstate",
    "westvirginia",
];

fn compact_location(raw: &str) -> String {
    fold_accents(raw.trim())
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '/' || *c == '_')
        .collect()
}

fn parse_location_with_spaces(raw: &str) -> Option<Zone> {
    let key = compact_location(raw);
    if raw.split_whitespace().count() > 1 && !MULTIWORD_ZONE_KEYS.contains(&key.as_str()) {
        return None;
    }
    parse_zone(raw)
}

fn parse_zone(raw: &str) -> Option<Zone> {
    let compact = compact_location(raw);
    if let Some((_, minutes, label)) = FIXED_ZONES
        .iter()
        .find(|(aliases, _, _)| aliases.contains(&compact.as_str()))
    {
        return fixed(*minutes, label);
    }
    let alias = ZONE_ALIASES
        .iter()
        .find_map(|(aliases, zone)| aliases.contains(&compact.as_str()).then_some(*zone))
        .or_else(|| crate::eval::timezone::resolve_location(&compact))
        .unwrap_or("");
    let name = if alias.is_empty() { raw.trim() } else { alias };
    name.parse::<Tz>().ok().map(Zone::Named)
}

const ZONE_ALIASES: &[(&[&str], &str)] = &[
    // Cities, abbreviations & IATA airport codes.
    (
        &["london", "ldn", "lhr", "lgw", "stn", "ltn", "uk"],
        "Europe/London",
    ),
    (&["manchester", "man"], "Europe/London"),
    (&["edinburgh", "edi"], "Europe/London"),
    (&["dublin", "dub"], "Europe/Dublin"),
    (&["paris", "cdg", "ory"], "Europe/Paris"),
    (
        &["berlin", "ber", "munich", "muc", "frankfurt", "fra"],
        "Europe/Berlin",
    ),
    (&["amsterdam", "ams"], "Europe/Amsterdam"),
    (&["zurich", "zrh", "geneva", "gva"], "Europe/Zurich"),
    (&["madrid", "mad", "barcelona", "bcn"], "Europe/Madrid"),
    (&["rome", "fco", "milan", "mxp"], "Europe/Rome"),
    (&["lisbon", "lis"], "Europe/Lisbon"),
    (&["stockholm", "arn"], "Europe/Stockholm"),
    (&["oslo", "osl"], "Europe/Oslo"),
    (&["copenhagen", "cph"], "Europe/Copenhagen"),
    (&["warsaw", "waw"], "Europe/Warsaw"),
    (&["prague", "prg"], "Europe/Prague"),
    (&["athens", "ath"], "Europe/Athens"),
    (&["istanbul"], "Europe/Istanbul"),
    (&["moscow", "svo", "dme"], "Europe/Moscow"),
    (
        &[
            "newyork",
            "nyc",
            "jfk",
            "lga",
            "ewr",
            "boston",
            "bos",
            "miami",
            "mia",
            "atlanta",
            "atl",
            "dc",
            "washington",
            "iad",
        ],
        "America/New_York",
    ),
    (
        &[
            "chicago", "chi", "ord", "mdw", "dallas", "dfw", "houston", "iah", "austin", "aus",
        ],
        "America/Chicago",
    ),
    (&["denver", "den"], "America/Denver"),
    (&["phoenix", "phx"], "America/Phoenix"),
    (
        &[
            "losangeles",
            "la",
            "lax",
            "sf",
            "sanfrancisco",
            "sfo",
            "seattle",
            "sea",
            "lasvegas",
            "las",
            "sandiego",
            "san",
        ],
        "America/Los_Angeles",
    ),
    (&["toronto", "yyz", "montreal", "yul"], "America/Toronto"),
    (&["vancouver", "yvr"], "America/Vancouver"),
    (
        &["saopaulo", "gru", "cgh", "rio", "riodejaneiro", "gig"],
        "America/Sao_Paulo",
    ),
    (&["buenosaires", "eze"], "America/Argentina/Buenos_Aires"),
    (&["mexicocity", "mex"], "America/Mexico_City"),
    (
        &["tokyo", "tyo", "hnd", "nrt", "osaka", "kix"],
        "Asia/Tokyo",
    ),
    (&["seoul", "icn", "gmp"], "Asia/Seoul"),
    (
        &["shanghai", "pvg", "beijing", "pek", "china"],
        "Asia/Shanghai",
    ),
    (&["hongkong", "hk", "hkg"], "Asia/Hong_Kong"),
    (&["taipei", "tpe"], "Asia/Taipei"),
    (&["singapore", "sin"], "Asia/Singapore"),
    (&["bangkok", "bkk"], "Asia/Bangkok"),
    (
        &["india", "mumbai", "bom", "delhi", "del", "bangalore", "blr"],
        "Asia/Kolkata",
    ),
    (&["dubai", "dxb", "abudhabi", "auh"], "Asia/Dubai"),
    (&["sydney", "syd"], "Australia/Sydney"),
    (&["melbourne", "mel"], "Australia/Melbourne"),
    (&["brisbane", "bne"], "Australia/Brisbane"),
    (&["perth", "per"], "Australia/Perth"),
    (&["auckland", "akl"], "Pacific/Auckland"),
    (&["honolulu", "hnl"], "Pacific/Honolulu"),
    (&["cairo", "cai"], "Africa/Cairo"),
    (
        &["johannesburg", "jnb", "capetown", "cpt"],
        "Africa/Johannesburg",
    ),
];

/// Whether a partially typed argument after the concise `time ` keyword could be a location.
/// Explicit `in`/`at` connectors keep the legacy always-hint behavior; concise forms validate.
pub(crate) fn location_arg_prefix_ok(raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with(char::is_whitespace) {
        return false;
    }
    let trimmed = raw.trim_end_matches('?');
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "in" | "at") || lower.starts_with("in ") || lower.starts_with("at ")
    {
        return true;
    }
    trimmed.chars().count() >= 3 && zone_prefix_plausible(trimmed)
}

/// A short, promising location prefix that should show a provisional hint until more characters
/// confirm (or rule out) the location. Avoids flashing hints for prose such as `time is`/`time to`.
pub(crate) fn location_arg_provisional_ok(raw: &str) -> bool {
    if raw.is_empty() || raw.starts_with(char::is_whitespace) {
        return false;
    }
    let trimmed = raw.trim_end_matches('?').trim();
    if trimmed.is_empty()
        || trimmed.split_whitespace().count() != 1
        || crate::eval::concise::is_short_prose_token(trimmed)
    {
        return false;
    }
    (1..=2).contains(&trimmed.chars().count()) && zone_prefix_plausible(trimmed)
}

fn zone_prefix_plausible(raw: &str) -> bool {
    if parse_location_with_spaces(raw).is_some() {
        return true;
    }
    let compact = compact_location(raw).to_lowercase();
    if compact.is_empty() {
        return false;
    }
    if raw.split_whitespace().count() > 1
        && !MULTIWORD_ZONE_KEYS
            .iter()
            .any(|key| key.starts_with(&compact))
    {
        return false;
    }
    FIXED_ZONES
        .iter()
        .any(|(aliases, _, _)| aliases.iter().any(|alias| alias.starts_with(&compact)))
        || ZONE_ALIASES
            .iter()
            .any(|(aliases, _)| aliases.iter().any(|alias| alias.starts_with(&compact)))
        || crate::eval::timezone::location_prefix_matches(&compact)
        || chrono_tz::TZ_VARIANTS
            .iter()
            .any(|tz| tz.name().starts_with(raw.trim()))
}

fn zone_now(now_utc: DateTime<Utc>, zone: Zone) -> DateTime<FixedOffset> {
    match zone {
        Zone::Fixed(offset, _) => now_utc.with_timezone(&offset),
        Zone::Named(tz) => now_utc.with_timezone(&tz).fixed_offset(),
    }
}

fn zone_label(dt: &DateTime<FixedOffset>, zone: Zone, fallback: &str) -> String {
    match zone {
        Zone::Fixed(_, label) => label.to_owned(),
        Zone::Named(tz) => {
            let abbr = dt.with_timezone(&tz).format("%Z").to_string();
            if abbr.is_empty() || abbr.starts_with('+') || abbr.starts_with('-') {
                tz.name()
                    .rsplit('/')
                    .next()
                    .unwrap_or(fallback)
                    .replace('_', " ")
            } else {
                abbr
            }
        }
    }
}

fn parse_clock(raw: &str) -> Option<NaiveTime> {
    let lower = raw.trim().to_ascii_lowercase();
    for fmt in ["%H:%M:%S", "%H:%M", "%I:%M%p", "%I%p", "%I:%M %p", "%I %p"] {
        if let Ok(t) = NaiveTime::parse_from_str(&lower, fmt) {
            return Some(t);
        }
    }
    // Single-digit 12-hour shorthand like `"5pm"`, `"9am"`, `"5 pm"`.
    let (num_part, is_pm) = if let Some(s) = lower.strip_suffix("pm") {
        (s.trim(), true)
    } else {
        let s = lower.strip_suffix("am")?;
        (s.trim(), false)
    };
    let (h_s, m_s) = match num_part.split_once(':') {
        Some((h, m)) => (h.trim(), m.trim()),
        None => (num_part, "0"),
    };
    let h: u32 = h_s.parse().ok()?;
    let m: u32 = m_s.parse().ok()?;
    if !(1..=12).contains(&h) || m > 59 {
        return None;
    }
    let h24 = match (h, is_pm) {
        (12, false) => 0,
        (12, true) => 12,
        (x, true) => x + 12,
        (x, false) => x,
    };
    NaiveTime::from_hms_opt(h24, m, 0)
}

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    Some((input[..pos].trim(), input[pos + needle.len()..].trim()))
}

const EPOCH_TARGETS: &[&str] = &["date", "utc", "local", "iso", "unix", "time", "timestamp"];

const TIME_LOCATION_PREFIXES: &[&str] = &["current time in ", "local time in ", "time at "];

enum TimeTarget<'a> {
    ZoneOffset {
        city: &'a str,
        zone: Zone,
        offset: &'a str,
        secs: i64,
        plus: bool,
    },
    OffsetInZone {
        duration: &'a str,
        city: &'a str,
        zone: Zone,
        secs: i64,
    },
    Offset {
        duration: &'a str,
        secs: i64,
    },
    Zone(Zone),
}

/// Parse the argument after `time in ` so validation and evaluation share one relative grammar.
fn parse_time_target(rest: &str) -> Option<TimeTarget<'_>> {
    if let Some((city, offset)) = rest.split_once(" + ").or_else(|| rest.split_once('+'))
        && let Some(zone) = parse_location_with_spaces(city.trim())
        && let Some((secs, _)) = parse_duration_secs(offset)
    {
        return Some(TimeTarget::ZoneOffset {
            city: city.trim(),
            zone,
            offset: offset.trim(),
            secs,
            plus: true,
        });
    }
    if let Some((city, offset)) = rest.split_once(" - ")
        && let Some(zone) = parse_location_with_spaces(city.trim())
        && let Some((secs, _)) = parse_duration_secs(offset)
    {
        return Some(TimeTarget::ZoneOffset {
            city: city.trim(),
            zone,
            offset: offset.trim(),
            secs,
            plus: false,
        });
    }
    if let Some((duration, city)) = split_ci(rest, " in ")
        && let Some((secs, _)) = parse_duration_secs(duration)
        && let Some(zone) = parse_location_with_spaces(city)
    {
        return Some(TimeTarget::OffsetInZone {
            duration: duration.trim(),
            city: city.trim(),
            zone,
            secs,
        });
    }
    if let Some((secs, _)) = parse_duration_secs(rest) {
        return Some(TimeTarget::Offset {
            duration: rest.trim(),
            secs,
        });
    }
    parse_location_with_spaces(rest).map(TimeTarget::Zone)
}

fn normalize_time_query(input: &str) -> String {
    let apostrophes = input.replace(['\u{2019}', '\u{2018}'], "'");
    let compact = normalize_phrase(&apostrophes);
    if let Some(matched) = split_keyword_arg(
        &compact,
        &["current time", "local time", "time"],
        &["in", "at"],
    ) && parse_time_target(matched.arg).is_some()
    {
        return format!("time in {}", matched.arg);
    }
    compact
}

fn parse_duration_secs(s: &str) -> Option<(i64, String)> {
    let lower = s.trim().to_ascii_lowercase();
    let mut parts = lower.split_whitespace();
    let num_s = parts.next()?;
    let unit_s = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let val: f64 = num_s.replace(',', "").parse().ok()?;
    if !val.is_finite() {
        return None;
    }
    let factor = match unit_s {
        "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
        "min" | "mins" | "minute" | "minutes" => 60.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
        "d" | "day" | "days" => 86_400.0,
        "wk" | "week" | "weeks" => 604_800.0,
        _ => return None,
    };
    let scaled = (val * factor).round();
    if !scaled.is_finite() || scaled < i64::MIN as f64 || scaled >= 9_223_372_036_854_775_808.0 {
        return None;
    }
    let secs = scaled as i64;
    Duration::try_seconds(secs)?;
    Some((secs, format!("{num_s} {unit_s}")))
}

fn format_timespan(secs: i64) -> String {
    let neg = secs < 0;
    let mut secs = secs.unsigned_abs();
    let days = secs / 86_400;
    secs %= 86_400;
    let hours = secs / 3600;
    secs %= 3600;
    let mins = secs / 60;
    secs %= 60;
    let mut parts = Vec::new();
    if days > 0 {
        parts.push(format!("{days}d"));
    }
    if hours > 0 {
        parts.push(format!("{hours}h"));
    }
    if mins > 0 {
        parts.push(format!("{mins}m"));
    }
    if secs > 0 || parts.is_empty() {
        parts.push(format!("{secs}s"));
    }
    let joined = parts.join(" ");
    if neg { format!("-{joined}") } else { joined }
}

fn parse_weekday(s: &str) -> Option<Weekday> {
    match s.trim().to_ascii_lowercase().as_str() {
        "mon" | "monday" => Some(Weekday::Mon),
        "tue" | "tues" | "tuesday" => Some(Weekday::Tue),
        "wed" | "wednesday" => Some(Weekday::Wed),
        "thu" | "thur" | "thurs" | "thursday" => Some(Weekday::Thu),
        "fri" | "friday" => Some(Weekday::Fri),
        "sat" | "saturday" => Some(Weekday::Sat),
        "sun" | "sunday" => Some(Weekday::Sun),
        _ => None,
    }
}

fn parse_month_day(s: &str, default_year: i32) -> Option<NaiveDate> {
    let trimmed = s.trim();
    if let Ok(d) = NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        return Some(d);
    }
    for fmt in [
        "%d %b %Y",
        "%d %B %Y",
        "%b %d %Y",
        "%B %d %Y",
        "%b %d, %Y",
        "%B %d, %Y",
    ] {
        if let Ok(d) = NaiveDate::parse_from_str(trimmed, fmt) {
            return Some(d);
        }
    }
    let with_year = format!("{trimmed} {default_year}");
    for fmt in ["%d %b %Y", "%d %B %Y", "%b %d %Y", "%B %d %Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(&with_year, fmt) {
            return Some(d);
        }
    }
    None
}

fn format_offset_diff(secs: i32) -> String {
    if secs == 0 {
        return "Same time".to_owned();
    }
    let sign = if secs > 0 { "+" } else { "-" };
    let abs = secs.abs();
    let h = abs / 3600;
    let m = (abs % 3600) / 60;
    if m == 0 {
        format!("{sign}{h}h")
    } else {
        format!("{sign}{h}h {m}m")
    }
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let now_utc = DateTime::<Utc>::from_timestamp(ctx.now_unix as i64, 0)?;
    let local_now = match ctx.default_tz() {
        Some(tz) => now_utc.with_timezone(&tz).fixed_offset(),
        None => now_utc.with_timezone(&Local).fixed_offset(),
    };
    let canonical = normalize_time_query(input);
    let lower = canonical.to_ascii_lowercase();

    // 1. Immediate keywords: `now`, `today`, `tomorrow`, `yesterday`, `time`.
    match lower.as_str() {
        "now" | "time" => {
            let fmt = local_now.format("%H:%M · %a %d %b %Y").to_string();
            let copy = local_now.format("%H:%M").to_string();
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                "Current local time",
                fmt,
                copy,
                None,
                Vec::new(),
            ));
        }
        "today" => {
            let fmt = local_now.format("%A, %d %B %Y").to_string();
            let copy = local_now.format("%Y-%m-%d").to_string();
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                "Today",
                fmt,
                copy,
                None,
                Vec::new(),
            ));
        }
        "tomorrow" => {
            let d = local_now.date_naive() + Duration::days(1);
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                "Tomorrow",
                d.format("%A, %d %B %Y").to_string(),
                d.format("%Y-%m-%d").to_string(),
                None,
                Vec::new(),
            ));
        }
        "yesterday" => {
            let d = local_now.date_naive() - Duration::days(1);
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                "Yesterday",
                d.format("%A, %d %B %Y").to_string(),
                d.format("%Y-%m-%d").to_string(),
                None,
                Vec::new(),
            ));
        }
        _ => {}
    }

    // 2. ISO 8601 timestamp (`2024-03-15T14:30:00Z` or with offset).
    if (input.contains('T') || input.contains('t'))
        && input.len() >= 19
        && input.as_bytes()[4] == b'-'
        && let Ok(parsed) = DateTime::parse_from_rfc3339(input)
    {
        let local_dt = parsed.with_timezone(&Local);
        let fmt = local_dt.format("%a %d %b %Y · %H:%M %Z").to_string();
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!("ISO 8601 · unix {}", parsed.timestamp()),
            fmt.clone(),
            local_dt.format("%Y-%m-%d %H:%M:%S %Z").to_string(),
            None,
            Vec::new(),
        ));
    }

    // 3. Epoch timestamps (`1700000000 to utc|iso|local|date`, `now to unix|iso|utc`).
    if let Some(res) = try_epoch(input, now_utc, ctx.now_unix, ctx) {
        return Some(res);
    }

    // 4. Durations & work schedules (`145 mins to timespan`, `55h in workdays`, `workhours in 2026`).
    if let Some(res) = try_durations_and_work(input, ctx) {
        return Some(res);
    }

    // 5. Time differences (`time diff Paris`, `diff Paris`).
    if let Some(city) = lower
        .strip_prefix("time diff ")
        .or_else(|| lower.strip_prefix("time difference "))
        .or_else(|| lower.strip_prefix("diff "))
    {
        let zone = parse_zone(city)?;
        let target = zone_now(now_utc, zone);
        let diff_secs = target.offset().local_minus_utc() - local_now.offset().local_minus_utc();
        let label = zone_label(&target, zone, city);
        let out = format!(
            "{} ({})",
            format_offset_diff(diff_secs),
            target.format("%H:%M")
        );
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!("Local vs {label}"),
            out,
            format_offset_diff(diff_secs),
            None,
            Vec::new(),
        ));
    }

    // 6. Relative target offsets (`time in brisbane + 4 hours`, `time in 4 hours in San Francisco`,
    //    `time in 4 hours`).
    if lower.starts_with("time in ")
        && let Some(rest) = canonical.get("time in ".len()..)
    {
        match parse_time_target(rest) {
            Some(TimeTarget::ZoneOffset {
                city,
                zone,
                offset,
                secs,
                plus,
            }) => {
                let delta = Duration::try_seconds(secs)?;
                let target_utc = if plus {
                    now_utc.checked_add_signed(delta)?
                } else {
                    now_utc.checked_sub_signed(delta)?
                };
                let target = zone_now(target_utc, zone);
                let label = zone_label(&target, zone, city);
                let fmt = target.format("%H:%M %a %d %b").to_string();
                let sign = if plus { "+" } else { "-" };
                return Some(EvaluationResult::new(
                    EvalModule::DateTime,
                    input,
                    format!("{label} {sign} {offset}"),
                    fmt.clone(),
                    fmt,
                    None,
                    Vec::new(),
                ));
            }
            Some(TimeTarget::OffsetInZone {
                duration,
                city,
                zone,
                secs,
            }) => {
                let target_utc = now_utc.checked_add_signed(Duration::try_seconds(secs)?)?;
                let target = zone_now(target_utc, zone);
                let label = zone_label(&target, zone, city);
                let fmt = target.format("%H:%M %a %d %b").to_string();
                return Some(EvaluationResult::new(
                    EvalModule::DateTime,
                    input,
                    format!("Now + {duration} in {label}"),
                    fmt.clone(),
                    fmt,
                    None,
                    Vec::new(),
                ));
            }
            Some(TimeTarget::Offset { duration, secs }) => {
                let target_utc = now_utc.checked_add_signed(Duration::try_seconds(secs)?)?;
                let target = match ctx.default_tz() {
                    Some(tz) => target_utc.with_timezone(&tz).fixed_offset(),
                    None => target_utc.with_timezone(&Local).fixed_offset(),
                };
                let fmt = target.format("%H:%M · %a %d %b").to_string();
                return Some(EvaluationResult::new(
                    EvalModule::DateTime,
                    input,
                    format!("Now + {duration}"),
                    fmt.clone(),
                    target.format("%H:%M").to_string(),
                    None,
                    Vec::new(),
                ));
            }
            Some(TimeTarget::Zone(zone)) => {
                let orig_city = rest.trim();
                let target = zone_now(now_utc, zone);
                let label = zone_label(&target, zone, orig_city);
                let fmt = format!("{} · {label}", target.format("%H:%M · %a %d %b"));
                return Some(EvaluationResult::new(
                    EvalModule::DateTime,
                    input,
                    format!("Time in {orig_city}"),
                    fmt,
                    target.format("%H:%M").to_string(),
                    None,
                    Vec::new(),
                ));
            }
            None => {}
        }
    }

    // 7. Countdowns: `days until 31 Mar`.
    if let Some(target_s) = lower
        .strip_prefix("days until ")
        .or_else(|| lower.strip_prefix("days to "))
    {
        let today = local_now.date_naive();
        let date = if let Some(explicit) = parse_full_date(target_s) {
            explicit
        } else {
            // Month/day countdowns always select the next occurrence. February 29
            // can be eight years away across a non-leap century.
            let mut next = None;
            for offset in 0..=8 {
                let year = today.year().checked_add(offset)?;
                if let Some(candidate) = parse_month_day(target_s, year)
                    && candidate >= today
                {
                    next = Some(candidate);
                    break;
                }
            }
            next?
        };
        let days = (date - today).num_days();
        let label = format!("{days} {}", if days.abs() == 1 { "day" } else { "days" });
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!("Until {}", date.format("%d %b %Y")),
            label,
            days.to_string(),
            None,
            Vec::new(),
        ));
    }

    // 7b. Date extras: `age 1990-05-01`, `days since 2020-01-01`, `workdays between ...`.
    if let Some(res) = try_date_extras(input, local_now.date_naive(), ctx) {
        return Some(res);
    }

    // 8. Relative weekday: `monday in 3 weeks`, `next friday`.
    if let Some((wd_s, dur_s)) = split_ci(&lower, " in ")
        && let Some(target_wd) = parse_weekday(wd_s)
        && let Some((secs, _)) = parse_duration_secs(dur_s)
    {
        let base_date = local_now
            .checked_add_signed(Duration::try_seconds(secs)?)?
            .date_naive();
        let cur = base_date.weekday().num_days_from_monday() as i64;
        let want = target_wd.num_days_from_monday() as i64;
        let delta = (want - cur).rem_euclid(7);
        let result = base_date + Duration::days(delta);
        let fmt = result.format("%A, %d %B %Y").to_string();
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            fmt,
            result.format("%Y-%m-%d").to_string(),
            None,
            Vec::new(),
        ));
    }

    // 9. Direct addition/subtraction: `August 5 + 5` (days), `3:45pm + 5` (hours).
    if let Some((lhs, rhs)) = input.split_once(" + ").or_else(|| input.split_once(" - ")) {
        let is_sub = input.contains(" - ");
        let rhs_trim = rhs.trim();
        let sign = if is_sub { -1 } else { 1 };
        if let Some(clock) = parse_clock(lhs) {
            let hours: i64 = rhs_trim
                .strip_suffix("hours")
                .or_else(|| rhs_trim.strip_suffix("hour"))
                .or_else(|| rhs_trim.strip_suffix("hrs"))
                .or_else(|| rhs_trim.strip_suffix("h"))
                .unwrap_or(rhs_trim)
                .trim()
                .parse()
                .ok()?;
            let delta = Duration::try_hours(hours.checked_mul(sign)?)?;
            let dt = NaiveDateTime::new(local_now.date_naive(), clock).checked_add_signed(delta)?;
            let fmt = dt.format("%H:%M · %a %d %b").to_string();
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                input,
                fmt,
                dt.format("%H:%M").to_string(),
                None,
                Vec::new(),
            ));
        }
        if let Some(date) = parse_month_day(lhs, local_now.year()) {
            let days: i64 = rhs_trim
                .strip_suffix("days")
                .or_else(|| rhs_trim.strip_suffix("day"))
                .or_else(|| rhs_trim.strip_suffix('d'))
                .unwrap_or(rhs_trim)
                .trim()
                .parse()
                .ok()?;
            let res = date.checked_add_signed(Duration::try_days(days.checked_mul(sign)?)?)?;
            let fmt = res.format("%A, %d %B %Y").to_string();
            return Some(EvaluationResult::new(
                EvalModule::DateTime,
                input,
                input,
                fmt,
                res.format("%Y-%m-%d").to_string(),
                None,
                Vec::new(),
            ));
        }
    }

    // 10. Time zone conversions: `5pm ldn in sf`, `3pm to minnesota`, `14:30 utc to jst`.
    try_tz_convert(input, now_utc, ctx)
}

fn try_epoch(
    input: &str,
    now_utc: DateTime<Utc>,
    now_unix: u64,
    ctx: &EngineContext<'_>,
) -> Option<EvaluationResult> {
    let (left, right) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;
    let target = right.to_ascii_lowercase();
    if !EPOCH_TARGETS.contains(&target.as_str()) {
        return None;
    }
    if left.eq_ignore_ascii_case("now") {
        let out = match target.as_str() {
            "date" | "local" | "time" => match ctx.default_tz() {
                Some(tz) => now_utc.with_timezone(&tz).fixed_offset(),
                None => now_utc.with_timezone(&Local).fixed_offset(),
            }
            .format("%Y-%m-%d %H:%M:%S %Z")
            .to_string(),
            "utc" => now_utc.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            "iso" => now_utc.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            _ => now_unix.to_string(),
        };
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            out.clone(),
            out,
            None,
            Vec::new(),
        ));
    }
    let digits = left.strip_prefix('-').unwrap_or(left);
    if digits.len() >= 9 && digits.chars().all(|c| c.is_ascii_digit()) {
        let raw: i64 = left.parse().ok()?;
        let secs = if raw.unsigned_abs() >= 100_000_000_000 {
            raw / 1000
        } else {
            raw
        };
        let dt = DateTime::<Utc>::from_timestamp(secs, 0)?;
        let out = match target.as_str() {
            "date" | "local" | "time" => match ctx.default_tz() {
                Some(tz) => dt.with_timezone(&tz).fixed_offset(),
                None => dt.with_timezone(&Local).fixed_offset(),
            }
            .format("%Y-%m-%d %H:%M:%S %Z")
            .to_string(),
            "utc" => dt.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
            "iso" => dt.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
            _ => secs.to_string(),
        };
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            out.clone(),
            out,
            None,
            Vec::new(),
        ));
    }
    None
}

fn strip_ci_prefix<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let trimmed = input.trim();
    let head = trimmed.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &trimmed[prefix.len()..])
}

fn parse_full_date(input: &str) -> Option<NaiveDate> {
    let trimmed = input.trim();
    for fmt in [
        "%Y-%m-%d",
        "%Y/%m/%d",
        "%d %b %Y",
        "%d %B %Y",
        "%b %d %Y",
        "%B %d %Y",
        "%b %d, %Y",
        "%B %d, %Y",
    ] {
        if let Ok(date) = NaiveDate::parse_from_str(trimmed, fmt) {
            return Some(date);
        }
    }
    None
}

fn date_error_result(input: &str, label: &str, message: String) -> EvaluationResult {
    EvaluationResult::new(
        EvalModule::DateTime,
        input,
        label,
        message,
        String::new(),
        None,
        Vec::new(),
    )
    .without_history()
}

fn plural_unit(count: i64, unit: &str) -> String {
    format!("{count} {unit}{}", if count == 1 { "" } else { "s" })
}

fn anniversary(from: NaiveDate, year: i32) -> Option<NaiveDate> {
    if from.month() == 2 && from.day() == 29 && NaiveDate::from_ymd_opt(year, 2, 29).is_none() {
        NaiveDate::from_ymd_opt(year, 2, 28)
    } else {
        NaiveDate::from_ymd_opt(year, from.month(), from.day())
    }
}

fn add_months_clamped(date: NaiveDate, months: i32) -> Option<NaiveDate> {
    let total = date.year() * 12 + date.month0() as i32 + months;
    let year = total.div_euclid(12);
    let month = total.rem_euclid(12) as u32 + 1;
    let mut day = date.day();
    loop {
        if let Some(candidate) = NaiveDate::from_ymd_opt(year, month, day) {
            return Some(candidate);
        }
        if day <= 1 {
            return None;
        }
        day -= 1;
    }
}

fn calendar_age(from: NaiveDate, to: NaiveDate) -> (i32, u32, u32) {
    if from > to {
        return (0, 0, 0);
    }
    let mut years = to.year() - from.year();
    if anniversary(from, to.year()).is_some_and(|anniversary| anniversary > to) {
        years -= 1;
    }
    let base = anniversary(from, from.year() + years).unwrap_or(from);
    let mut months = 0i32;
    while months < 11 {
        let Some(next) = add_months_clamped(base, months + 1) else {
            break;
        };
        if next <= to {
            months += 1;
        } else {
            break;
        }
    }
    let anchor = add_months_clamped(base, months).unwrap_or(base);
    let days = (to - anchor).num_days().max(0);
    (years, months as u32, days as u32)
}

fn count_weekdays_inclusive(start: NaiveDate, end: NaiveDate) -> u32 {
    if end < start {
        return 0;
    }
    let total = (end - start).num_days() + 1;
    let full_weeks = total / 7;
    let mut count = full_weeks * 5;
    let remainder = total % 7;
    let start_weekday = start.weekday().num_days_from_monday();
    for offset in 0..remainder {
        if (start_weekday + offset as u32) % 7 < 5 {
            count += 1;
        }
    }
    count as u32
}

fn try_date_extras(
    input: &str,
    today: NaiveDate,
    ctx: &EngineContext<'_>,
) -> Option<EvaluationResult> {
    if let Some(rest) = strip_ci_prefix(input, "age ") {
        let raw = rest.trim();
        if raw.is_empty() {
            return None;
        }
        let Some(birth) = parse_full_date(raw) else {
            return Some(date_error_result(
                input,
                "Age",
                format!("Could not parse date `{raw}`. Try age 1990-05-01."),
            ));
        };
        if birth > today {
            return Some(date_error_result(
                input,
                "Age",
                "That date is in the future.".to_owned(),
            ));
        }
        let (years, months, days) = calendar_age(birth, today);
        let out = format!(
            "{}, {}, {}",
            plural_unit(i64::from(years), "year"),
            plural_unit(i64::from(months), "month"),
            plural_unit(i64::from(days), "day")
        );
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!("Age · born {}", birth.format("%-d %b %Y")),
            out.clone(),
            out,
            None,
            Vec::new(),
        ));
    }
    if let Some(rest) = strip_ci_prefix(input, "days since ") {
        let raw = rest.trim();
        if raw.is_empty() {
            return None;
        }
        let Some(date) = parse_full_date(raw) else {
            return Some(date_error_result(
                input,
                "Days since",
                format!("Could not parse date `{raw}`. Try days since 2020-01-01."),
            ));
        };
        if date > today {
            return Some(date_error_result(
                input,
                "Days since",
                "That date is in the future.".to_owned(),
            ));
        }
        let days = (today - date).num_days();
        let formatted = ctx.locale.format_number(days as f64, 0);
        let out = format!("{formatted} {}", if days == 1 { "day" } else { "days" });
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!("Days since {}", date.format("%-d %b %Y")),
            out,
            days.to_string(),
            None,
            Vec::new(),
        ));
    }
    if let Some(rest) = strip_ci_prefix(input, "workdays between ") {
        let raw = rest.trim();
        if raw.is_empty() {
            return None;
        }
        let Some((start_raw, end_raw)) = split_ci(raw, " and ").or_else(|| split_ci(raw, " to "))
        else {
            return Some(date_error_result(
                input,
                "Workdays between",
                "Use workdays between 2026-01-01 and 2026-02-01.".to_owned(),
            ));
        };
        let (Some(start), Some(end)) = (
            parse_full_date(start_raw.trim()),
            parse_full_date(end_raw.trim()),
        ) else {
            return Some(date_error_result(
                input,
                "Workdays between",
                "Could not parse both dates. Use dates like 2026-01-01.".to_owned(),
            ));
        };
        let (start, end) = if start <= end {
            (start, end)
        } else {
            (end, start)
        };
        let count = count_weekdays_inclusive(start, end);
        let out = plural_unit(i64::from(count), "workday");
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            format!(
                "Workdays between {} and {}",
                start.format("%-d %b %Y"),
                end.format("%-d %b %Y")
            ),
            out,
            count.to_string(),
            None,
            Vec::new(),
        ));
    }
    None
}

fn try_durations_and_work(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let normalized = command_text(input);

    // `workhours 2026` / `workhours in 2026`.
    if let Some(matched) = split_keyword_arg(normalized, &["work hours", "workhours"], &["in"]) {
        let year: i32 = matched.arg.trim().parse().ok()?;
        let days = count_weekdays_in_year(year)?;
        let hours = days * 8;
        let out = format!(
            "{} work hours ({days} days)",
            ctx.locale.format_number(hours as f64, 0)
        );
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            out,
            hours.to_string(),
            None,
            Vec::new(),
        ));
    }
    if let Some(matched) = split_keyword_arg(normalized, &["work days", "workdays"], &["in"]) {
        let year: i32 = matched.arg.trim().parse().ok()?;
        let days = count_weekdays_in_year(year)?;
        let out = format!("{days} workdays");
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            out,
            days.to_string(),
            None,
            Vec::new(),
        ));
    }

    let (lhs, rhs) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;
    let target = rhs.to_ascii_lowercase();

    // `145 mins to timespan`.
    if matches!(target.as_str(), "timespan" | "duration" | "hh:mm") {
        let (secs, _) = parse_duration_secs(lhs)?;
        let span = format_timespan(secs);
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            span.clone(),
            span,
            None,
            Vec::new(),
        ));
    }

    // `55h in workdays` / `55 hours to work days`.
    if matches!(
        target.as_str(),
        "workday" | "workdays" | "work day" | "work days"
    ) {
        let clean = lhs
            .to_ascii_lowercase()
            .replace("hours", " hours")
            .replace("hrs", " hrs");
        let (secs, _) = if let Some(h_s) = clean
            .strip_suffix('h')
            .filter(|s| s.trim().parse::<f64>().is_ok())
        {
            let h: f64 = h_s.trim().parse().ok()?;
            ((h * 3600.0).round() as i64, lhs.to_owned())
        } else {
            parse_duration_secs(&clean)?
        };
        let workdays = (secs as f64) / (8.0 * 3600.0);
        let fmt = format!("{} workdays", ctx.locale.format_number(workdays, 3));
        return Some(EvaluationResult::new(
            EvalModule::DateTime,
            input,
            input,
            fmt,
            ctx.locale.format_plain(workdays, 3),
            None,
            Vec::new(),
        ));
    }

    None
}

fn count_weekdays_in_year(year: i32) -> Option<u32> {
    if !(1900..=2200).contains(&year) {
        return None;
    }
    let mut d = NaiveDate::from_ymd_opt(year, 1, 1)?;
    let end = NaiveDate::from_ymd_opt(year, 12, 31)?;
    let mut count = 0u32;
    while d <= end {
        if !matches!(d.weekday(), Weekday::Sat | Weekday::Sun) {
            count += 1;
        }
        d = d.succ_opt()?;
    }
    Some(count)
}

fn try_tz_convert(
    input: &str,
    now_utc: DateTime<Utc>,
    ctx: &EngineContext<'_>,
) -> Option<EvaluationResult> {
    let (lhs, to_str) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;
    let to_zone = parse_zone(to_str)?;
    // Split `lhs` into clock + optional source zone (supports `5pm ldn`, `9:30 am est`,
    // `14:30 São Paulo`, and local-origin clocks such as `3pm` / `3 pm`).
    let tokens: Vec<&str> = lhs.split_whitespace().collect();
    if tokens.is_empty() {
        return None;
    }
    let (clock_str, from_str) = if tokens.len() >= 2
        && (tokens[1].eq_ignore_ascii_case("am") || tokens[1].eq_ignore_ascii_case("pm"))
    {
        (
            format!("{} {}", tokens[0], tokens[1]),
            tokens[2..].join(" "),
        )
    } else {
        (tokens[0].to_owned(), tokens[1..].join(" "))
    };
    let clock = parse_clock(&clock_str)?;
    let from_zone = if from_str.trim().is_empty() {
        None
    } else {
        Some(parse_zone(&from_str)?)
    };

    let source_dt = match from_zone {
        Some(Zone::Fixed(offset, _)) => {
            let today = now_utc.with_timezone(&offset).date_naive();
            let naive = NaiveDateTime::new(today, clock);
            offset.from_local_datetime(&naive).single()?.fixed_offset()
        }
        Some(Zone::Named(tz)) => {
            let today = now_utc.with_timezone(&tz).date_naive();
            let naive = NaiveDateTime::new(today, clock);
            tz.from_local_datetime(&naive).earliest()?.fixed_offset()
        }
        None => match ctx.default_tz() {
            Some(tz) => {
                let today = now_utc.with_timezone(&tz).date_naive();
                let naive = NaiveDateTime::new(today, clock);
                tz.from_local_datetime(&naive).earliest()?.fixed_offset()
            }
            None => {
                let today = now_utc.with_timezone(&Local).date_naive();
                let naive = NaiveDateTime::new(today, clock);
                Local.from_local_datetime(&naive).earliest()?.fixed_offset()
            }
        },
    };
    let target_dt = match to_zone {
        Zone::Fixed(offset, _) => source_dt.with_timezone(&offset),
        Zone::Named(tz) => source_dt.with_timezone(&tz).fixed_offset(),
    };
    let label = zone_label(&target_dt, to_zone, to_str);
    let out = format!("{} {label}", target_dt.format("%H:%M · %a %d %b"));
    let copy = format!("{} {label}", target_dt.format("%Y-%m-%d %H:%M"));
    let mut actions = Vec::new();
    if !from_str.trim().is_empty() {
        let swap = format!("{clock_str} {to_str} in {from_str}");
        actions.push(ResultAction::SwapUnits {
            swapped_query: swap,
        });
    }
    Some(EvaluationResult::new(
        EvalModule::DateTime,
        input,
        input,
        out,
        copy,
        None,
        actions,
    ))
}

fn nth_word_end(text: &str, words: usize) -> Option<usize> {
    if words == 0 {
        return Some(0);
    }
    let mut count = 0usize;
    let mut in_word = false;
    for (index, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if in_word {
                count += 1;
                if count == words {
                    return Some(index);
                }
                in_word = false;
            }
        } else {
            in_word = true;
        }
    }
    if in_word {
        count += 1;
        if count == words {
            return Some(text.len());
        }
    }
    None
}

fn epoch_left_valid(left: &str) -> bool {
    if left.eq_ignore_ascii_case("now") {
        return true;
    }
    let digits = left.strip_prefix('-').unwrap_or(left);
    digits.len() >= 9 && digits.chars().all(|ch| ch.is_ascii_digit())
}

fn epoch_target_prefix(raw: &str) -> bool {
    raw.split_whitespace().count() <= 1
        && prefix_matches(&raw.to_ascii_lowercase(), EPOCH_TARGETS.iter().copied())
}

const EPOCH_CONVERSION: ConversionSpec = ConversionSpec {
    module: EvalModule::DateTime,
    key: "datetime-epoch",
    placeholder: "<format>",
    subtitle: "Convert to unix, iso, utc, local, or date",
    to_only: false,
    left_valid: epoch_left_valid,
    target_prefix: epoch_target_prefix,
};

/// Hint while a date/time or timezone conversion is waiting for its target argument.
pub(crate) fn incomplete_with_split(
    trimmed: &str,
    split: Option<&crate::eval::IncompleteConversion<'_>>,
) -> Option<EvalHint> {
    let compact = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let compact_lower = compact.to_ascii_lowercase();
    for prefix in TIME_LOCATION_PREFIXES {
        let connector = prefix.trim_end();
        let is_exact = compact_lower == connector;
        let is_partial =
            compact_lower.starts_with(prefix) && !compact_lower[prefix.len()..].trim().is_empty();
        if !is_exact && !is_partial {
            continue;
        }
        let words = prefix.split_whitespace().count();
        let end = nth_word_end(trimmed, words)?;
        let prefix_typed = trimmed[..end].trim_end();
        return Some(EvalHint {
            module: EvalModule::DateTime,
            key: "datetime-location",
            title: format!("{prefix_typed} <location>"),
            subtitle: "Add a city, state, or country".to_owned(),
            fill: format!("{prefix_typed} "),
        });
    }
    let split = split?;
    if let Some(hint) = EPOCH_CONVERSION.hint_from_split(split) {
        return Some(hint);
    }
    if !split.left.is_empty()
        && split.right.chars().count() <= 48
        && (split.right.is_empty() || zone_prefix_plausible(split.right))
    {
        let tokens: Vec<&str> = split.left.split_whitespace().collect();
        let (clock_str, from_str) = if tokens.len() >= 2
            && (tokens[1].eq_ignore_ascii_case("am") || tokens[1].eq_ignore_ascii_case("pm"))
        {
            (
                format!("{} {}", tokens[0], tokens[1]),
                tokens[2..].join(" "),
            )
        } else {
            (tokens[0].to_owned(), tokens[1..].join(" "))
        };
        if parse_clock(&clock_str).is_some()
            && (from_str.trim().is_empty() || parse_zone(&from_str).is_some())
        {
            return Some(EvalHint {
                module: EvalModule::DateTime,
                key: "datetime-timezone",
                title: format!("{} <timezone>", split.prefix),
                subtitle: "Add a target time zone, e.g. UTC or Minnesota".to_owned(),
                fill: split.fill(),
            });
        }
    }
    None
}

#[cfg(test)]
pub fn incomplete(input: &str, _ctx: &EngineContext<'_>) -> Option<EvalHint> {
    let trimmed = input.trim();
    let split = crate::eval::split_incomplete_conversion(trimmed);
    incomplete_with_split(trimmed, split.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{CurrencyRates, EngineConfig, LocaleFormat};

    fn run(q: &str) -> String {
        run_with(q, EngineConfig::default())
    }

    fn run_with(q: &str, cfg: EngineConfig) -> String {
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_767_268_800, // 2026-01-01 12:00:00 UTC (Thu)
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx)
            .unwrap_or_else(|| panic!("evaluate returned None for {q:?}"))
            .formatted_output
    }

    fn regression_linux_eval(q: &str, now_unix: u64) -> Option<EvaluationResult> {
        let cfg = EngineConfig {
            default_time_zone: "UTC".to_owned(),
            ..Default::default()
        };
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix,
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx)
    }

    #[test]
    fn regression_linux_lowercase_rfc3339_is_accepted() {
        assert!(regression_linux_eval("2024-03-15t14:30:00z", 1_767_268_800).is_some());
    }

    #[test]
    fn regression_linux_countdown_finds_next_leap_day() {
        let next = regression_linux_eval("days until 29 Feb", 1_767_268_800);
        assert!(
            next.as_ref()
                .is_some_and(|result| { result.formatted_output.contains("789 days") }),
            "got {next:?}"
        );
        let after_leap_day = regression_linux_eval("days until 29 Feb", 1_709_251_200);
        assert!(
            after_leap_day
                .as_ref()
                .is_some_and(|result| { result.formatted_output.contains("1460 days") }),
            "got {after_leap_day:?}"
        );
    }

    #[test]
    fn keywords_airports_iso_offsets_durations_and_work() {
        assert!(!run("now").is_empty());
        assert!(run("today").contains("2026"));
        assert!(run("tomorrow").contains("2026"));
        assert!(run("yesterday").contains("2025"));
        assert!(run("time in tokyo").contains("JST"));
        assert!(
            run("time in São Paulo").contains("Paulo") || run("time in São Paulo").contains("BRT")
        );
        assert!(run("time in JFK").contains("EST"));
        assert!(run("5pm ldn in sf").contains("09:00"));
        assert!(run("time diff Paris").contains("h"));
        assert!(run("time in 4 hours in San Francisco").contains("08:00"));
        assert!(run("time in brisbane + 4 hours").contains("02:00"));
        assert!(run("monday in 3 weeks").contains("Monday"));
        assert!(run("days until 31 Mar").contains("days"));
        assert!(run("August 5 + 5").contains("10 August"));
        assert!(run("3:45pm + 5").contains("20:45"));
        assert!(run("2024-03-15T14:30:00Z").contains("2024"));
        assert_eq!(run("145 mins to timespan"), "2h 25m");
        assert!(run("55h in workdays").contains("6.875 workdays"));
        assert!(run("workhours in 2026").contains("2,088 work hours"));
        assert_eq!(run("workhours 2026"), run("workhours in 2026"));
        assert_eq!(run("work days 2026?"), run("workdays in 2026"));
        assert!(run("workdays 2026").contains("workdays"));
    }

    #[test]
    fn date_extras_handle_age_days_since_and_workdays_between() {
        let cfg = EngineConfig {
            default_time_zone: "UTC".to_owned(),
            ..Default::default()
        };
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_767_268_800, // 2026-01-01 12:00:00 UTC
            currency: &rates,
            locale: &locale,
        };
        let result = |q: &str| evaluate(q, &ctx).unwrap();

        let age = result("age 1990-05-01");
        assert_eq!(age.formatted_output, "35 years, 8 months, 0 days");
        assert_eq!(age.normalized_expression, "Age · born 1 May 1990");
        assert!(
            result("age 1 May 1990")
                .formatted_output
                .starts_with("35 years")
        );
        assert_eq!(
            result("age 2000-02-29").formatted_output,
            "25 years, 10 months, 4 days"
        );
        let leap = result("age 2000-02-29");
        assert_eq!(leap.copy_value, "25 years, 10 months, 4 days");
        let future = result("age 2030-01-01");
        assert!(future.formatted_output.contains("future"));
        assert!(!future.is_history_eligible());
        let bad = result("age not-a-date");
        assert!(bad.formatted_output.contains("Could not parse date"));
        assert!(!bad.is_history_eligible());

        let since = result("days since 2025-12-25");
        assert_eq!(since.formatted_output, "7 days");
        assert_eq!(since.copy_value, "7");
        assert_eq!(since.normalized_expression, "Days since 25 Dec 2025");
        let one = result("days since 2025-12-31");
        assert_eq!(one.formatted_output, "1 day");
        assert!(
            result("days since 2030-01-01")
                .formatted_output
                .contains("future")
        );

        let workdays = result("workdays between 2026-01-01 and 2026-01-31");
        assert_eq!(workdays.formatted_output, "22 workdays");
        assert_eq!(workdays.copy_value, "22");
        assert_eq!(
            workdays.normalized_expression,
            "Workdays between 1 Jan 2026 and 31 Jan 2026"
        );
        let swapped = result("workdays between 2026-01-31 to 2026-01-01");
        assert_eq!(swapped.formatted_output, "22 workdays");
        assert_eq!(
            result("workdays between 2026-01-03 and 2026-01-04").formatted_output,
            "0 workdays"
        );
        assert_eq!(
            result("workdays between 2026-01-05 and 2026-01-05").formatted_output,
            "1 workday"
        );
        let bad_range = result("workdays between 2026-01-01");
        assert!(bad_range.formatted_output.contains("workdays between"));
        assert!(!bad_range.is_history_eligible());
    }

    #[test]
    fn resolves_states_regions_countries_and_natural_time_phrases() {
        assert!(run("time in minnesota").contains("06:00"));
        assert!(run("time in minnesota").contains("CST"));
        assert!(run("current time in california").contains("04:00"));
        assert!(run("local time in california").contains("04:00"));
        assert!(run("time in california").contains("PST"));
        assert!(run("time in ontario").contains("EST"));
        assert!(run("time in japan").contains("JST"));
        assert_eq!(run("time japan"), run("time in japan"));
        assert_eq!(run("current time japan"), run("time in japan"));
        assert_eq!(run("local time japan"), run("time in japan"));
        assert_eq!(run("time at japan?"), run("time in japan"));
        assert!(location_arg_provisional_ok("m"));
        assert!(location_arg_provisional_ok("mi"));
        assert!(!location_arg_provisional_ok("is"));
        assert!(!location_arg_provisional_ok("to"));
        assert!(!location_arg_prefix_ok("mi"));
        assert!(location_arg_prefix_ok("min"));
        assert_eq!(
            run("time brisbane + 4 hours"),
            run("time in brisbane + 4 hours")
        );
        assert!(run("time at minnesota").contains("CST"));
        assert_eq!(run("time new york"), run("time in new york"));
        assert_eq!(run("time rhode island"), run("time in rhode island"));
        for key in MULTIWORD_ZONE_KEYS {
            assert!(parse_zone(key).is_some(), "stale multi-word zone key {key}");
        }
        for location in [
            "Rhode Island",
            "Vatican City",
            "Isle of Man",
            "Faroe Islands",
            "Phnom Penh",
            "Georgia Country",
        ] {
            assert!(
                parse_location_with_spaces(location).is_some(),
                "multi-word location {location} should resolve"
            );
        }
        assert!(run("time diff minnesota").contains("h"));

        let verbose_cfg = EngineConfig::default();
        let verbose_rates = CurrencyRates::default();
        let verbose_locale = LocaleFormat::for_tag("en-GB");
        let verbose_ctx = EngineContext {
            config: &verbose_cfg,
            now_unix: 1_767_268_800,
            currency: &verbose_rates,
            locale: &verbose_locale,
        };
        for query in [
            "what is the time in minnesota",
            "what's the time in london",
            "what time is it in tokyo",
            "what is the local time in minnesota",
            "what time is it right now in tokyo",
            "current local time in california",
        ] {
            assert!(
                evaluate(query, &verbose_ctx).is_none(),
                "verbose time phrase {query:?} should no longer be a command"
            );
        }

        let utc_cfg = EngineConfig {
            default_time_zone: "UTC".to_owned(),
            ..Default::default()
        };
        for query in [
            "3pm to minnesota",
            "3 pm to minnesota",
            "15:00 to minnesota",
            "3pm in minnesota",
            "3pm to minnesota?",
        ] {
            let out = run_with(query, utc_cfg.clone());
            assert!(out.contains("09:00"), "{query}: {out}");
            assert!(out.contains("CST"), "{query}: {out}");
        }
        let london_source = EngineConfig {
            default_time_zone: "Europe/London".to_owned(),
            ..Default::default()
        };
        assert!(run_with("3pm to minnesota", london_source).contains("09:00"));
        assert!(run("3pm london to minnesota").contains("09:00"));

        // Summer DST: Chicago is UTC-5, London is UTC+1.
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let summer = EngineContext {
            config: &utc_cfg,
            now_unix: 1_782_907_200, // 2026-07-01 12:00:00 UTC
            currency: &rates,
            locale: &locale,
        };
        let summer_minn = evaluate("time in minnesota", &summer).unwrap();
        assert!(
            summer_minn.formatted_output.contains("07:00"),
            "{:?}",
            summer_minn.formatted_output
        );
        assert!(summer_minn.formatted_output.contains("CDT"));
        let summer_conv = evaluate("3pm to minnesota", &summer).unwrap();
        assert!(
            summer_conv.formatted_output.contains("10:00"),
            "{:?}",
            summer_conv.formatted_output
        );
        assert!(summer_conv.formatted_output.contains("CDT"));

        let unknown = EngineContext {
            config: &utc_cfg,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };
        assert!(evaluate("time in atlantis", &unknown).is_none());
        assert!(evaluate("time atlantis", &unknown).is_none());
        assert!(evaluate("time management", &unknown).is_none());
        assert!(evaluate("time to go", &unknown).is_none());
        assert!(evaluate("time i ran", &unknown).is_none());
        assert!(evaluate("3pm to atlantis", &unknown).is_none());
    }

    #[test]
    fn hints_incomplete_datetime_conversions() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };
        for (aliases, _, _) in FIXED_ZONES {
            for alias in aliases.iter().copied() {
                assert!(parse_zone(alias).is_some(), "{alias}");
            }
        }
        let clock = incomplete("3pm to", &ctx).unwrap();
        assert_eq!(clock.module, EvalModule::DateTime);
        assert_eq!(clock.title, "3pm to <timezone>");
        assert_eq!(clock.fill, "3pm to ");
        assert_eq!(
            incomplete("3pm london to mi", &ctx).unwrap().title,
            "3pm london to <timezone>"
        );
        assert_eq!(
            incomplete("3pm to Europe/Lo", &ctx).unwrap().title,
            "3pm to <timezone>"
        );
        assert_eq!(
            incomplete("3pm to America/New", &ctx).unwrap().title,
            "3pm to <timezone>"
        );
        assert_eq!(
            incomplete("14:30 utc in", &ctx).unwrap().title,
            "14:30 utc in <timezone>"
        );
        let epoch = incomplete("now to", &ctx).unwrap();
        assert_eq!(epoch.title, "now to <format>");
        assert_eq!(epoch.fill, "now to ");
        assert_eq!(
            incomplete("1700000000 to un", &ctx).unwrap().title,
            "1700000000 to <format>"
        );
        assert!(
            incomplete("what is the local time in", &ctx).is_none(),
            "verbose what-is time hint should be removed"
        );
        assert!(
            incomplete("what is the time in", &ctx).is_none(),
            "verbose what-is time hint should be removed"
        );
        assert_eq!(
            incomplete("time at min", &ctx).unwrap().title,
            "time at <location>"
        );
        assert!(incomplete("3pm", &ctx).is_none());
        assert!(incomplete("hello to", &ctx).is_none());
        for query in [
            "3pm to 5pm",
            "3pm to 5",
            "3pm to home",
            "3pm in home",
            "14:30 in londonn",
            "3pm to europe/lo",
            "3pm to europe/london",
            "3pm to america/new_york",
        ] {
            assert!(incomplete(query, &ctx).is_none(), "{query}");
        }
    }

    #[test]
    fn regression_extreme_arithmetic_rollover_and_epoch_zone() {
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let utc_cfg = EngineConfig {
            default_time_zone: "UTC".into(),
            ..EngineConfig::default()
        };
        let utc_ctx = EngineContext {
            config: &utc_cfg,
            now_unix: 1_805_587_200,
            currency: &rates,
            locale: &locale,
        };
        assert!(evaluate("-1e30 seconds to timespan", &utc_ctx).is_none());
        assert!(evaluate("3:45pm - -9223372036854775808", &utc_ctx).is_none());
        assert_eq!(
            evaluate("days until 20 Mar", &utc_ctx)
                .unwrap()
                .formatted_output,
            "365 days"
        );
        let kiritimati_cfg = EngineConfig {
            default_time_zone: "Pacific/Kiritimati".into(),
            ..EngineConfig::default()
        };
        let kiritimati_ctx = EngineContext {
            config: &kiritimati_cfg,
            now_unix: 1_700_000_000,
            currency: &rates,
            locale: &locale,
        };
        let utc_epoch = evaluate("1700000000 to local", &utc_ctx)
            .unwrap()
            .formatted_output;
        let kiritimati_epoch = evaluate("1700000000 to local", &kiritimati_ctx)
            .unwrap()
            .formatted_output;
        assert_ne!(utc_epoch, kiritimati_epoch);
    }
}
