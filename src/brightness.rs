//! Display brightness query parsing, range conversion, and cached UI state.
//!
//! Platform access lives behind `UiHost::read_brightness` and `UiHost::set_brightness`; this
//! module stays pure so parsing, clamping, and row generation are deterministic in tests.

/// Latest brightness reading reported by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrightnessInfo {
    pub percent: u8,
    pub min: u32,
    pub max: u32,
}

/// Cached brightness state for the active display, or why it is unavailable.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum BrightnessState {
    #[default]
    Unknown,
    Supported(BrightnessInfo),
    Unsupported(String),
}

/// What Enter on a brightness row or an Action Panel item does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrightnessAction {
    Refresh,
    Set { percent: u8 },
    Adjust { delta: i16 },
    OpenDisplaySettings,
}

impl BrightnessAction {
    pub const fn primary_verb(self) -> &'static str {
        match self {
            BrightnessAction::Refresh => "Refresh",
            BrightnessAction::Set { .. } => "Set",
            BrightnessAction::Adjust { .. } => "Apply",
            BrightnessAction::OpenDisplaySettings => "Open",
        }
    }
}

/// Parsed brightness query entered in the search box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrightnessQuery {
    Status,
    Set { percent: u8 },
    Adjust { delta: i16 },
    Invalid(String),
}

/// Recognise `brightness` and its argument forms. Returns `None` for unrelated queries.
pub fn parse_query(raw: &str) -> Option<BrightnessQuery> {
    let trimmed = raw.trim();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let head = parts.next()?;
    if !head.eq_ignore_ascii_case("brightness") {
        return None;
    }
    let rest = parts.next().unwrap_or("").trim().to_ascii_lowercase();
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    match tokens.as_slice() {
        [] => Some(BrightnessQuery::Status),
        [one] if matches!(*one, "status" | "current" | "show") => Some(BrightnessQuery::Status),
        [one] if *one == "up" => Some(BrightnessQuery::Adjust { delta: 10 }),
        [one] if *one == "down" => Some(BrightnessQuery::Adjust { delta: -10 }),
        [dir, step] if *dir == "up" || *dir == "down" => match parse_step(step) {
            Some(step) => Some(BrightnessQuery::Adjust {
                delta: if *dir == "up" {
                    i16::from(step)
                } else {
                    -i16::from(step)
                },
            }),
            None => Some(BrightnessQuery::Invalid(
                "Brightness step must be between 1 and 100.".to_owned(),
            )),
        },
        [value] => match parse_percent(value) {
            Some(percent) => Some(BrightnessQuery::Set { percent }),
            None => Some(BrightnessQuery::Invalid(
                "Enter a brightness from 0 to 100, or up / down.".to_owned(),
            )),
        },
        _ => Some(BrightnessQuery::Invalid(
            "Use brightness, brightness 50, brightness up, or brightness down.".to_owned(),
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

/// Convert a native hardware brightness value into a rounded 0 to 100 percentage.
#[cfg(windows)]
pub fn percent_from_raw(raw: u32, min: u32, max: u32) -> u8 {
    if max <= min {
        return 0;
    }
    let range = u64::from(max - min);
    let offset = u64::from(raw.clamp(min, max) - min);
    ((offset * 100 + range / 2) / range).min(100) as u8
}

/// Convert a 0 to 100 percentage into the nearest native hardware brightness value.
#[cfg(windows)]
pub fn raw_for_percent(percent: u8, min: u32, max: u32) -> u32 {
    if max <= min {
        return min;
    }
    let range = u64::from(max - min);
    let scaled = (u64::from(percent.min(100)) * range + 50) / 100;
    min.saturating_add(scaled as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_brightness_queries_and_rejects_invalid_values() {
        assert_eq!(parse_query("brightness"), Some(BrightnessQuery::Status));
        assert_eq!(
            parse_query("  BRIGHTNESS status "),
            Some(BrightnessQuery::Status)
        );
        assert_eq!(
            parse_query("brightness 42"),
            Some(BrightnessQuery::Set { percent: 42 })
        );
        assert_eq!(
            parse_query("brightness 42%"),
            Some(BrightnessQuery::Set { percent: 42 })
        );
        assert_eq!(
            parse_query("brightness up"),
            Some(BrightnessQuery::Adjust { delta: 10 })
        );
        assert_eq!(
            parse_query("brightness down 25%"),
            Some(BrightnessQuery::Adjust { delta: -25 })
        );
        assert!(matches!(
            parse_query("brightness 101"),
            Some(BrightnessQuery::Invalid(_))
        ));
        assert!(matches!(
            parse_query("brightness up 0"),
            Some(BrightnessQuery::Invalid(_))
        ));
        assert!(matches!(
            parse_query("brightness abc"),
            Some(BrightnessQuery::Invalid(_))
        ));
        assert_eq!(parse_query("brightnessx"), None);
        assert_eq!(parse_query("bright"), None);
        assert_eq!(parse_query(""), None);
    }

    #[test]
    fn converts_native_ranges_and_clamps_adjustments() {
        #[cfg(windows)]
        {
            assert_eq!(percent_from_raw(0, 0, 100), 0);
            assert_eq!(percent_from_raw(60, 0, 100), 60);
            assert_eq!(percent_from_raw(100, 0, 100), 100);
            assert_eq!(percent_from_raw(60, 10, 110), 50);
            assert_eq!(percent_from_raw(999, 0, 100), 100);
            assert_eq!(raw_for_percent(50, 10, 110), 60);
            assert_eq!(raw_for_percent(0, 10, 110), 10);
            assert_eq!(raw_for_percent(100, 10, 110), 110);
            assert_eq!(raw_for_percent(120, 0, 100), 100);
        }
        assert_eq!(apply_delta(60, 10), 70);
        assert_eq!(apply_delta(5, -10), 0);
        assert_eq!(apply_delta(95, 10), 100);
    }
}
