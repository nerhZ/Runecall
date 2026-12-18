//! Inline converters: units, colors, Unix timestamps, and time zones.
//!
//! Each evaluator returns `None` when the input is not clearly a converter expression, and
//! `Some(Err(..))` when the shape is recognized but a value/unit/target is invalid.

use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

use crate::model::{parse_hex_color, parse_rgb_literal};

/// Evaluate converter syntax. `now_unix` is injected for deterministic tests and snapshots.
pub fn evaluate(input: &str, now_unix: u64) -> Option<Result<String, String>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(result) = try_color(trimmed) {
        return Some(result);
    }
    if let Some(result) = try_timestamp(trimmed, now_unix) {
        return Some(result);
    }
    if let Some(result) = try_timezone(trimmed, now_unix) {
        return Some(result);
    }
    if let Some(result) = try_unit(trimmed) {
        return Some(result);
    }
    None
}

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    let end = pos + needle.len();
    Some((input[..pos].trim(), input[end..].trim()))
}

// ---- Colors ----------------------------------------------------------------------------------

fn hue_to_rgb(p: f64, q: f64, mut t: f64) -> f64 {
    if t < 0.0 {
        t += 1.0;
    }
    if t > 1.0 {
        t -= 1.0;
    }
    if t < 1.0 / 6.0 {
        p + (q - p) * 6.0 * t
    } else if t < 0.5 {
        q
    } else if t < 2.0 / 3.0 {
        p + (q - p) * (2.0 / 3.0 - t) * 6.0
    } else {
        p
    }
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> [u8; 3] {
    let h = (h.rem_euclid(360.0)) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s == 0.0 {
        let v = (l * 255.0).round() as u8;
        return [v, v, v];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    [
        (hue_to_rgb(p, q, h + 1.0 / 3.0) * 255.0).round() as u8,
        (hue_to_rgb(p, q, h) * 255.0).round() as u8,
        (hue_to_rgb(p, q, h - 1.0 / 3.0) * 255.0).round() as u8,
    ]
}

fn rgb_to_hsl(rgb: [u8; 3]) -> (i64, i64, i64) {
    let r = f64::from(rgb[0]) / 255.0;
    let g = f64::from(rgb[1]) / 255.0;
    let b = f64::from(rgb[2]) / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    let s = if d == 0.0 {
        0.0
    } else {
        d / (1.0 - (2.0 * l - 1.0).abs())
    };
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    if h < 0.0 {
        h += 360.0;
    }
    (
        h.round() as i64 % 360,
        (s * 100.0).round() as i64,
        (l * 100.0).round() as i64,
    )
}

fn parse_hsl_literal(text: &str) -> Option<[u8; 3]> {
    let lower = text.trim().to_ascii_lowercase();
    let rest = lower.strip_prefix("hsl(")?.strip_suffix(')')?;
    let parts: Vec<&str> = rest.split(',').map(str::trim).collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let s: f64 = parts[1].strip_suffix('%')?.parse::<f64>().ok()? / 100.0;
    let l: f64 = parts[2].strip_suffix('%')?.parse::<f64>().ok()? / 100.0;
    if !h.is_finite() || !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&l) {
        return None;
    }
    Some(hsl_to_rgb(h, s, l))
}

fn try_color(input: &str) -> Option<Result<String, String>> {
    let (left, right) = split_ci(input, " to ")?;
    let target = right.trim().to_ascii_lowercase();
    let target = target.trim_start_matches('#');
    if !matches!(target, "hex" | "rgb" | "hsl") {
        // If the left side is clearly a color, report an unknown target instead of searching apps.
        let lower = left.to_ascii_lowercase();
        if lower.starts_with('#') || lower.starts_with("rgb(") || lower.starts_with("hsl(") {
            return Some(Err(format!(
                "Unknown color format `{right}` (try hex, rgb, or hsl)"
            )));
        }
        return None;
    }
    let lower = left.to_ascii_lowercase();
    let rgb: [u8; 3] = if lower.starts_with('#') {
        match parse_hex_color(left) {
            Some(rgba) => [rgba[0], rgba[1], rgba[2]],
            None => return Some(Err(format!("Invalid hex color `{left}`"))),
        }
    } else if lower.starts_with("rgb(") || lower.starts_with("rgba(") {
        match parse_rgb_literal(left) {
            Some(rgba) => [rgba[0], rgba[1], rgba[2]],
            None => return Some(Err(format!("Invalid rgb color `{left}`"))),
        }
    } else if lower.starts_with("hsl(") {
        match parse_hsl_literal(left) {
            Some(rgb) => rgb,
            None => return Some(Err(format!("Invalid hsl color `{left}`"))),
        }
    } else {
        return None;
    };
    let result = match target {
        "hex" => format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
        "rgb" => format!("rgb({}, {}, {})", rgb[0], rgb[1], rgb[2]),
        "hsl" => {
            let (h, s, l) = rgb_to_hsl(rgb);
            format!("hsl({h}, {s}%, {l}%)")
        }
        _ => return None,
    };
    Some(Ok(result))
}

// ---- Timestamps ------------------------------------------------------------------------------

fn format_utc(secs: i64) -> Option<String> {
    let dt = DateTime::<Utc>::from_timestamp(secs, 0)?;
    Some(dt.format("%Y-%m-%d %H:%M:%S UTC").to_string())
}

fn format_local(secs: i64) -> Option<String> {
    let dt = DateTime::<Utc>::from_timestamp(secs, 0)?.with_timezone(&Local);
    Some(dt.format("%Y-%m-%d %H:%M:%S %Z").to_string())
}

fn format_iso(secs: i64) -> Option<String> {
    let dt = DateTime::<Utc>::from_timestamp(secs, 0)?;
    Some(dt.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

fn parse_epoch(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    if digits.len() < 9 || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: i64 = trimmed.parse().ok()?;
    // 13-digit values are milliseconds.
    Some(if value.unsigned_abs() >= 100_000_000_000 {
        value / 1000
    } else {
        value
    })
}

fn try_timestamp(input: &str, now_unix: u64) -> Option<Result<String, String>> {
    let lower = input.trim().to_ascii_lowercase();
    if lower == "now" || lower == "now to unix" || lower == "now to timestamp" {
        return Some(Ok(now_unix.to_string()));
    }
    let (left, right) = split_ci(input, " to ")?;
    let target = right.trim().to_ascii_lowercase();
    let left_lower = left.trim().to_ascii_lowercase();
    let known_target = matches!(
        target.as_str(),
        "date" | "utc" | "local" | "iso" | "unix" | "time" | "timestamp"
    );
    if left_lower == "now" {
        if !known_target {
            return Some(Err(format!("Unknown time target `{right}`")));
        }
        let now = now_unix as i64;
        return Some(match target.as_str() {
            "date" | "local" | "time" => {
                format_local(now).ok_or_else(|| "Could not format local time".to_owned())
            }
            "utc" => format_utc(now).ok_or_else(|| "Could not format UTC time".to_owned()),
            "iso" => format_iso(now).ok_or_else(|| "Could not format ISO time".to_owned()),
            _ => Ok(now_unix.to_string()),
        });
    }
    if let Some(secs) = parse_epoch(left) {
        if !known_target {
            return Some(Err(format!("Unknown time target `{right}`")));
        }
        return Some(match target.as_str() {
            "date" | "local" | "time" => {
                format_local(secs).ok_or_else(|| format!("Timestamp {secs} is out of range"))
            }
            "utc" => format_utc(secs).ok_or_else(|| format!("Timestamp {secs} is out of range")),
            "iso" => format_iso(secs).ok_or_else(|| format!("Timestamp {secs} is out of range")),
            _ => Ok(secs.to_string()),
        });
    }
    // Date string -> Unix timestamp: `2026-12-18`, `2026-12-18 14:30`, or `2026-12-18 14:30:05`.
    if matches!(target.as_str(), "unix" | "timestamp") && left.contains('-') {
        let naive = if let Ok(dt) = NaiveDateTime::parse_from_str(left.trim(), "%Y-%m-%d %H:%M:%S")
        {
            Some(dt)
        } else if let Ok(dt) = NaiveDateTime::parse_from_str(left.trim(), "%Y-%m-%d %H:%M") {
            Some(dt)
        } else {
            NaiveDate::parse_from_str(left.trim(), "%Y-%m-%d")
                .ok()
                .and_then(|d| d.and_hms_opt(0, 0, 0))
        };
        if let Some(naive) = naive {
            let Some(local) = Local.from_local_datetime(&naive).earliest() else {
                return Some(Err("That local time does not exist".to_owned()));
            };
            return Some(Ok(local.timestamp().to_string()));
        }
    }
    None
}

// ---- Time zones ------------------------------------------------------------------------------

#[derive(Clone, Copy)]
enum Zone {
    Fixed(FixedOffset, &'static str),
    Named(Tz),
}

fn fixed(minutes: i32, label: &'static str) -> Option<Zone> {
    FixedOffset::east_opt(minutes * 60).map(|o| Zone::Fixed(o, label))
}

fn parse_zone(raw: &str) -> Option<Zone> {
    let lower = raw.trim().to_ascii_lowercase();
    let fixed_minutes: Option<(i32, &'static str)> = match lower.as_str() {
        "utc" | "gmt" | "z" => Some((0, "UTC")),
        "est" => Some((-5 * 60, "EST")),
        "edt" => Some((-4 * 60, "EDT")),
        "cst" => Some((-6 * 60, "CST")),
        "cdt" => Some((-5 * 60, "CDT")),
        "mst" => Some((-7 * 60, "MST")),
        "mdt" => Some((-6 * 60, "MDT")),
        "pst" => Some((-8 * 60, "PST")),
        "pdt" => Some((-7 * 60, "PDT")),
        "cet" => Some((60, "CET")),
        "cest" => Some((120, "CEST")),
        "bst" => Some((60, "BST")),
        "ist" => Some((330, "IST")),
        "jst" => Some((540, "JST")),
        "kst" => Some((540, "KST")),
        "aest" => Some((600, "AEST")),
        "aedt" => Some((660, "AEDT")),
        "nzst" => Some((720, "NZST")),
        "nzdt" => Some((780, "NZDT")),
        _ => None,
    };
    if let Some((minutes, label)) = fixed_minutes {
        return fixed(minutes, label);
    }
    let alias = match lower.as_str() {
        "tokyo" => "Asia/Tokyo",
        "london" => "Europe/London",
        "paris" => "Europe/Paris",
        "berlin" => "Europe/Berlin",
        "newyork" | "nyc" => "America/New_York",
        "chicago" => "America/Chicago",
        "denver" => "America/Denver",
        "losangeles" | "la" | "sf" => "America/Los_Angeles",
        "sydney" => "Australia/Sydney",
        "singapore" => "Asia/Singapore",
        "india" | "mumbai" | "delhi" => "Asia/Kolkata",
        "seoul" => "Asia/Seoul",
        "shanghai" | "beijing" => "Asia/Shanghai",
        "hongkong" => "Asia/Hong_Kong",
        "dubai" => "Asia/Dubai",
        "moscow" => "Europe/Moscow",
        "saopaulo" => "America/Sao_Paulo",
        "toronto" => "America/Toronto",
        "vancouver" => "America/Vancouver",
        "auckland" => "Pacific/Auckland",
        "honolulu" => "Pacific/Honolulu",
        _ => "",
    };
    let name = if alias.is_empty() { raw.trim() } else { alias };
    name.parse::<Tz>().ok().map(Zone::Named)
}

fn parse_clock(raw: &str) -> Option<NaiveTime> {
    let lower = raw.trim().to_ascii_lowercase();
    for format in ["%H:%M:%S", "%H:%M", "%I:%M%p", "%I%p", "%I:%M %p", "%I %p"] {
        if let Ok(time) = NaiveTime::parse_from_str(&lower, format) {
            return Some(time);
        }
    }
    None
}

fn zone_label(dt: &DateTime<FixedOffset>, zone: Zone, raw: &str) -> String {
    match zone {
        Zone::Fixed(_, label) => label.to_owned(),
        Zone::Named(tz) => {
            let abbr = dt.with_timezone(&tz).format("%Z").to_string();
            if abbr.is_empty() || abbr.starts_with('+') || abbr.starts_with('-') {
                tz.name()
                    .rsplit('/')
                    .next()
                    .unwrap_or(raw)
                    .replace('_', " ")
            } else {
                abbr
            }
        }
    }
}

fn try_timezone(input: &str, now_unix: u64) -> Option<Result<String, String>> {
    let tokens: Vec<&str> = input.split_whitespace().collect();
    let (clock_str, from_str, to_str) = if tokens.len() == 4 && tokens[2].eq_ignore_ascii_case("to")
    {
        (tokens[0].to_owned(), tokens[1], tokens[3])
    } else if tokens.len() == 5
        && tokens[3].eq_ignore_ascii_case("to")
        && (tokens[1].eq_ignore_ascii_case("am") || tokens[1].eq_ignore_ascii_case("pm"))
    {
        (format!("{} {}", tokens[0], tokens[1]), tokens[2], tokens[4])
    } else {
        return None;
    };
    let clock = parse_clock(&clock_str)?;
    let from_zone = parse_zone(from_str)?;
    let to_zone = match parse_zone(to_str) {
        Some(zone) => zone,
        None => {
            return Some(Err(format!(
                "Unknown time zone `{to_str}` (try utc, est, pst, jst, or an IANA name)"
            )));
        }
    };
    // Use today's date in `from_zone` so DST rules match the source zone's current calendar day.
    let now_utc = DateTime::<Utc>::from_timestamp(now_unix as i64, 0)?;
    let today = match from_zone {
        Zone::Fixed(offset, _) => now_utc.with_timezone(&offset).date_naive(),
        Zone::Named(tz) => now_utc.with_timezone(&tz).date_naive(),
    };
    let naive = NaiveDateTime::new(today, clock);
    let source_dt: DateTime<FixedOffset> = match from_zone {
        Zone::Fixed(offset, _) => match offset.from_local_datetime(&naive).single() {
            Some(dt) => dt,
            None => return Some(Err("That local time is ambiguous or invalid".to_owned())),
        },
        Zone::Named(tz) => match tz.from_local_datetime(&naive).earliest() {
            Some(dt) => dt.fixed_offset(),
            None => {
                return Some(Err(format!(
                    "{clock_str} does not exist on that date in {from_str} (DST gap)"
                )));
            }
        },
    };
    let target_dt = match to_zone {
        Zone::Fixed(offset, _) => source_dt.with_timezone(&offset),
        Zone::Named(tz) => source_dt.with_timezone(&tz).fixed_offset(),
    };
    let label = zone_label(&target_dt, to_zone, to_str);
    Some(Ok(format!(
        "{} {}",
        target_dt.format("%Y-%m-%d %H:%M"),
        label
    )))
}

// ---- Units -----------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UnitKind {
    Length,
    Mass,
    Volume,
    Data,
    Duration,
    Speed,
    Area,
    Angle,
    Temperature,
}

fn unit_kind(unit: &str) -> Option<(UnitKind, f64)> {
    let trimmed = unit.trim();
    if trimmed == "°" {
        return Some((UnitKind::Angle, 1.0));
    }
    let u: String = trimmed
        .to_ascii_lowercase()
        .replace('°', "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let u = u.trim_end_matches('.');
    let entry = match u {
        // Length (base metre)
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => {
            (UnitKind::Length, 0.001)
        }
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => {
            (UnitKind::Length, 0.01)
        }
        "m" | "meter" | "meters" | "metre" | "metres" => (UnitKind::Length, 1.0),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => {
            (UnitKind::Length, 1000.0)
        }
        "in" | "inch" | "inches" => (UnitKind::Length, 0.0254),
        "ft" | "foot" | "feet" => (UnitKind::Length, 0.3048),
        "yd" | "yard" | "yards" => (UnitKind::Length, 0.9144),
        "mi" | "mile" | "miles" => (UnitKind::Length, 1609.344),
        "nmi" | "nauticalmile" | "nauticalmiles" => (UnitKind::Length, 1852.0),
        // Mass (base kilogram)
        "mg" | "milligram" | "milligrams" => (UnitKind::Mass, 0.000_001),
        "g" | "gram" | "grams" => (UnitKind::Mass, 0.001),
        "kg" | "kilogram" | "kilograms" => (UnitKind::Mass, 1.0),
        "t" | "tonne" | "tonnes" | "metricton" => (UnitKind::Mass, 1000.0),
        "oz" | "ounce" | "ounces" => (UnitKind::Mass, 0.028_349_523_125),
        "lb" | "lbs" | "pound" | "pounds" => (UnitKind::Mass, 0.453_592_37),
        "st" | "stone" | "stones" => (UnitKind::Mass, 6.350_293_18),
        // Volume (base litre)
        "ml" | "milliliter" | "milliliters" | "millilitre" | "millilitres" => {
            (UnitKind::Volume, 0.001)
        }
        "l" | "liter" | "liters" | "litre" | "litres" => (UnitKind::Volume, 1.0),
        "tsp" | "teaspoon" | "teaspoons" => (UnitKind::Volume, 0.004_928_921_593_75),
        "tbsp" | "tablespoon" | "tablespoons" => (UnitKind::Volume, 0.014_786_764_781_25),
        "floz" | "fluidounce" | "fluidounces" => (UnitKind::Volume, 0.029_573_529_562_5),
        "cup" | "cups" => (UnitKind::Volume, 0.236_588_236_5),
        "pt" | "pint" | "pints" => (UnitKind::Volume, 0.473_176_473),
        "qt" | "quart" | "quarts" => (UnitKind::Volume, 0.946_352_946),
        "gal" | "gallon" | "gallons" => (UnitKind::Volume, 3.785_411_784),
        // Data (base byte; decimal SI and binary IEC)
        "b" | "byte" | "bytes" => (UnitKind::Data, 1.0),
        "kb" => (UnitKind::Data, 1_000.0),
        "mb" => (UnitKind::Data, 1_000_000.0),
        "gb" => (UnitKind::Data, 1_000_000_000.0),
        "tb" => (UnitKind::Data, 1_000_000_000_000.0),
        "kib" => (UnitKind::Data, 1024.0),
        "mib" => (UnitKind::Data, 1_048_576.0),
        "gib" => (UnitKind::Data, 1_073_741_824.0),
        "tib" => (UnitKind::Data, 1_099_511_627_776.0),
        // Duration (base second)
        "ms" | "millisecond" | "milliseconds" => (UnitKind::Duration, 0.001),
        "s" | "sec" | "secs" | "second" | "seconds" => (UnitKind::Duration, 1.0),
        "min" | "mins" | "minute" | "minutes" => (UnitKind::Duration, 60.0),
        "h" | "hr" | "hrs" | "hour" | "hours" => (UnitKind::Duration, 3600.0),
        "day" | "days" | "d" => (UnitKind::Duration, 86_400.0),
        "week" | "weeks" | "wk" => (UnitKind::Duration, 604_800.0),
        // Speed (base m/s)
        "m/s" | "mps" => (UnitKind::Speed, 1.0),
        "km/h" | "kmh" | "kph" => (UnitKind::Speed, 0.277_777_777_777_8),
        "mph" => (UnitKind::Speed, 0.447_04),
        "kn" | "knot" | "knots" => (UnitKind::Speed, 0.514_444_444_444),
        // Area (base m²)
        "m2" | "sqm" => (UnitKind::Area, 1.0),
        "cm2" => (UnitKind::Area, 0.0001),
        "km2" => (UnitKind::Area, 1_000_000.0),
        "ft2" | "sqft" => (UnitKind::Area, 0.092_903_04),
        "mi2" | "sqmi" => (UnitKind::Area, 2_589_988.110_336),
        "ha" | "hectare" | "hectares" => (UnitKind::Area, 10_000.0),
        "acre" | "acres" => (UnitKind::Area, 4_046.856_422_4),
        // Angle (base degree)
        "deg" | "degree" | "degrees" | "°" => (UnitKind::Angle, 1.0),
        "rad" | "radian" | "radians" => (UnitKind::Angle, 57.295_779_513_1),
        "turn" | "turns" | "rev" => (UnitKind::Angle, 360.0),
        // Temperature (affine; factor unused)
        "c" | "celsius" | "centigrade" => (UnitKind::Temperature, 1.0),
        "f" | "fahrenheit" => (UnitKind::Temperature, 1.0),
        "k" | "kelvin" => (UnitKind::Temperature, 1.0),
        _ => return None,
    };
    Some(entry)
}

fn canonical_temp(unit: &str) -> Option<&'static str> {
    let cleaned = unit
        .trim()
        .to_ascii_lowercase()
        .replace('°', "")
        .trim()
        .trim_end_matches('.')
        .to_owned();
    match cleaned.as_str() {
        "c" | "celsius" | "centigrade" => Some("celsius"),
        "f" | "fahrenheit" => Some("fahrenheit"),
        "k" | "kelvin" => Some("kelvin"),
        _ => None,
    }
}

fn convert_temperature(value: f64, from: &str, to: &str) -> f64 {
    let celsius = match from {
        "fahrenheit" => (value - 32.0) * 5.0 / 9.0,
        "kelvin" => value - 273.15,
        _ => value,
    };
    match to {
        "fahrenheit" => celsius * 9.0 / 5.0 + 32.0,
        "kelvin" => celsius + 273.15,
        _ => celsius,
    }
}

/// Format a numeric result concisely without trailing zero noise.
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    let abs = value.abs();
    let mut text = if abs != 0.0 && (abs >= 1e12 || abs < 1e-6) {
        let sci = format!("{value:.6e}");
        if let Some((mantissa, exp)) = sci.split_once('e') {
            let mut m = mantissa.to_owned();
            if m.contains('.') {
                while m.ends_with('0') {
                    m.pop();
                }
                if m.ends_with('.') {
                    m.pop();
                }
            }
            format!("{m}e{exp}")
        } else {
            sci
        }
    } else {
        let decimals = if abs >= 1.0 { 4 } else { 6 };
        let mut s = format!("{value:.decimals$}");
        if s.contains('.') {
            while s.ends_with('0') {
                s.pop();
            }
            if s.ends_with('.') {
                s.pop();
            }
        }
        s
    };
    if text == "-0" {
        text = "0".to_owned();
    }
    text
}

fn try_unit(input: &str) -> Option<Result<String, String>> {
    let (left, right) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;
    let left_tokens: Vec<&str> = left.split_whitespace().collect();
    if left_tokens.len() < 2 {
        return None;
    }
    let raw_value = left_tokens[0].replace(',', "");
    let value: f64 = raw_value.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    let from_unit = left_tokens[1..].join(" ");
    let to_unit = right.trim().to_owned();
    if from_unit.is_empty() || to_unit.is_empty() {
        return None;
    }
    let target_unit = to_unit.split_whitespace().last().unwrap_or(&to_unit);
    if let (Some(from_temp), Some(to_temp)) = (canonical_temp(&from_unit), canonical_temp(&to_unit))
    {
        let result = convert_temperature(value, from_temp, to_temp);
        if !result.is_finite() {
            return Some(Err("Result is out of numeric range".to_owned()));
        }
        return Some(Ok(format!("{} {}", format_number(result), to_unit)));
    }
    let (from_kind, from_factor) = unit_kind(&from_unit)?;
    let (to_kind, to_factor) = match unit_kind(&to_unit) {
        Some(found) => found,
        None => {
            return Some(Err(format!(
                "Unknown unit `{to_unit}` (try km, mi, kg, lb, c, f, gb, mib, min, h)"
            )));
        }
    };
    if from_kind != to_kind {
        return Some(Err(format!(
            "Cannot convert {} to {} — different kinds of units",
            from_unit, to_unit
        )));
    }
    debug_assert_ne!(to_factor, 0.0);
    let result = value * from_factor / to_factor;
    if !result.is_finite() {
        return Some(Err("Result is out of numeric range".to_owned()));
    }
    let unit_label = target_unit.to_owned();
    Some(Ok(format!("{} {}", format_number(result), unit_label)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000; // 2027-01-15 08:00:00 UTC

    fn ok(input: &str) -> String {
        evaluate(input, NOW)
            .unwrap_or_else(|| panic!("expected converter for {input:?}"))
            .unwrap_or_else(|err| panic!("conversion failed for {input:?}: {err}"))
    }

    fn err(input: &str) -> String {
        evaluate(input, NOW)
            .unwrap_or_else(|| panic!("expected converter for {input:?}"))
            .expect_err("expected conversion error")
    }

    #[test]
    fn unit_conversions_cover_length_mass_data_time_speed_area_volume_angle() {
        assert_eq!(ok("10 km to mi"), "6.2137 mi");
        assert_eq!(ok("1 kg to lb"), "2.2046 lb");
        assert_eq!(ok("1 gb to mib"), "953.6743 mib");
        assert_eq!(ok("2 h to min"), "120 min");
        assert_eq!(ok("100 km/h to mph"), "62.1371 mph");
        assert_eq!(ok("1 acre to m2"), "4046.8564 m2");
        assert_eq!(ok("1 l to ml"), "1000 ml");
        assert_eq!(ok("180 deg to rad"), "3.1416 rad");
        assert_eq!(ok("5000 m in km"), "5 km");
        assert_eq!(ok("1,000 m to km"), "1 km");
        assert!(evaluate("foo to bar", NOW).is_none());
    }

    #[test]
    fn temperatures_are_affine() {
        assert_eq!(ok("0 c to f"), "32 f");
        assert_eq!(ok("32 f to c"), "0 c");
        assert_eq!(ok("100 c to k"), "373.15 k");
        assert_eq!(ok("273.15 k to c"), "0 c");
        assert_eq!(ok("72 f to c"), "22.2222 c");
    }

    #[test]
    fn unit_errors_are_reported_for_known_left_units() {
        assert!(err("10 km to zzz").contains("Unknown unit"));
        assert!(err("10 km to kg").contains("Cannot convert"));
        assert!(evaluate("how to center a div", NOW).is_none());
    }

    #[test]
    fn color_conversions_hex_rgb_hsl() {
        assert_eq!(ok("#7c88ff to rgb"), "rgb(124, 136, 255)");
        assert_eq!(ok("rgb(124, 136, 255) to hex"), "#7C88FF");
        assert_eq!(ok("#7c88ff to hsl"), "hsl(235, 100%, 74%)");
        assert_eq!(ok("hsl(235, 100%, 74%) to rgb"), "rgb(122, 133, 255)");
        assert_eq!(ok("#fff to hex"), "#FFFFFF");
        assert!(err("#12 to rgb").contains("Invalid hex"));
        assert!(err("#7c88ff to cmyk").contains("Unknown color format"));
        assert!(evaluate("color to rgb", NOW).is_none());
    }

    #[test]
    fn timestamp_conversions_seconds_millis_now_and_dates() {
        assert_eq!(ok("1700000000 to unix"), "1700000000");
        assert_eq!(ok("1700000000000 to utc"), "2023-11-14 22:13:20 UTC");
        assert!(ok("1700000000 to utc").starts_with("2023-11-14"));
        assert_eq!(ok("1700000000 to date"), ok("1700000000 to local"));
        assert_eq!(ok("now to unix"), NOW.to_string());
        assert_eq!(ok("now"), NOW.to_string());
        assert!(err("1700000000 to banana").contains("Unknown time target"));
        assert!(ok("2026-12-18 14:30 to unix").parse::<i64>().is_ok());
        assert!(
            evaluate("42 to utc", NOW).is_none(),
            "short numbers stay search text"
        );
    }

    #[test]
    fn timezone_conversions_fixed_and_named() {
        let utc_to_jst = ok("14:30 utc to jst");
        assert!(utc_to_jst.contains("23:30"), "utc->jst: {utc_to_jst}");
        let est_to_utc = ok("9:30am est to utc");
        assert!(est_to_utc.contains("14:30"), "est->utc: {est_to_utc}");
        let tokyo = ok("09:00 tokyo to utc");
        assert!(tokyo.contains("00:00"), "tokyo->utc: {tokyo}");
        assert!(ok("14:30 utc to Asia/Tokyo").contains("23:30"));
        assert!(err("14:30 utc to mars/olympus").contains("Unknown time zone"));
        assert!(evaluate("meet at 9 est to utc", NOW).is_none());
    }

    #[test]
    fn regressions_sci_temp_epoch_iso_kst_and_spaced_ampm() {
        assert_eq!(format_number(1e20), "1e20");
        assert_eq!(format_number(1e-10), "1e-10");
        assert_eq!(ok("100 °C to °F"), "212 °F");
        assert!(ok("180 ° to rad").starts_with("3.1416"));
        assert_eq!(ok("1700000000 to iso"), "2023-11-14T22:13:20Z");
        assert_eq!(ok("-1700000000 to utc"), "1916-02-18 01:46:40 UTC");
        assert!(ok("14:30 utc to kst").ends_with("KST"));
        assert!(ok("9:30 am est to utc").contains("14:30"));
        assert!(err("1e308 tb to b").contains("out of numeric range"));
    }
}
