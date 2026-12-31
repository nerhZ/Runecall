//! Module B: Physical Units, CSS Relative Sizing & Print/PPI Conversions (local).

use crate::eval::grammar::{alias_matches, alias_prefix_matches};
use crate::eval::{EngineContext, EvalHint, EvalModule, EvaluationResult, ResultAction};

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

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    Some((input[..pos].trim(), input[pos + needle.len()..].trim()))
}

const UNIT_GROUPS: &[(UnitKind, f64, &str)] = &[
    // Length (base metre)
    (
        UnitKind::Length,
        0.001,
        "mm|millimeter|millimeters|millimetre|millimetres",
    ),
    (
        UnitKind::Length,
        0.01,
        "cm|centimeter|centimeters|centimetre|centimetres",
    ),
    (UnitKind::Length, 1.0, "m|meter|meters|metre|metres"),
    (
        UnitKind::Length,
        1000.0,
        "km|kilometer|kilometers|kilometre|kilometres",
    ),
    (UnitKind::Length, 0.0254, "in|inch|inches"),
    (UnitKind::Length, 0.3048, "ft|foot|feet"),
    (UnitKind::Length, 0.9144, "yd|yard|yards"),
    (UnitKind::Length, 1609.344, "mi|mile|miles"),
    (UnitKind::Length, 1852.0, "nmi|nauticalmile|nauticalmiles"),
    // Mass (base kilogram)
    (UnitKind::Mass, 0.000_001, "mg|milligram|milligrams"),
    (UnitKind::Mass, 0.001, "g|gram|grams"),
    (UnitKind::Mass, 1.0, "kg|kilogram|kilograms"),
    (UnitKind::Mass, 1000.0, "t|tonne|tonnes|metricton"),
    (UnitKind::Mass, 0.028_349_523_125, "oz|ounce|ounces"),
    (UnitKind::Mass, 0.453_592_37, "lb|lbs|pound|pounds"),
    (UnitKind::Mass, 6.350_293_18, "st|stone|stones"),
    // Volume (base litre)
    (
        UnitKind::Volume,
        0.001,
        "ml|milliliter|milliliters|millilitre|millilitres",
    ),
    (UnitKind::Volume, 1.0, "l|liter|liters|litre|litres"),
    (
        UnitKind::Volume,
        0.004_928_921_593_75,
        "tsp|teaspoon|teaspoons",
    ),
    (
        UnitKind::Volume,
        0.014_786_764_781_25,
        "tbsp|tablespoon|tablespoons",
    ),
    (
        UnitKind::Volume,
        0.029_573_529_562_5,
        "floz|fluidounce|fluidounces",
    ),
    (UnitKind::Volume, 0.236_588_236_5, "cup|cups"),
    (UnitKind::Volume, 0.473_176_473, "pt|pint|pints"),
    (UnitKind::Volume, 0.946_352_946, "qt|quart|quarts"),
    (UnitKind::Volume, 3.785_411_784, "gal|gallon|gallons"),
    // Data (base byte; decimal SI and binary IEC)
    (UnitKind::Data, 1.0, "b|byte|bytes"),
    (UnitKind::Data, 1_000.0, "kb"),
    (UnitKind::Data, 1_000_000.0, "mb"),
    (UnitKind::Data, 1_000_000_000.0, "gb"),
    (UnitKind::Data, 1_000_000_000_000.0, "tb"),
    (UnitKind::Data, 1024.0, "kib"),
    (UnitKind::Data, 1_048_576.0, "mib"),
    (UnitKind::Data, 1_073_741_824.0, "gib"),
    (UnitKind::Data, 1_099_511_627_776.0, "tib"),
    // Duration (base second)
    (UnitKind::Duration, 0.001, "ms|millisecond|milliseconds"),
    (UnitKind::Duration, 1.0, "s|sec|secs|second|seconds"),
    (UnitKind::Duration, 60.0, "min|mins|minute|minutes"),
    (UnitKind::Duration, 3600.0, "h|hr|hrs|hour|hours"),
    (UnitKind::Duration, 86_400.0, "day|days|d"),
    (UnitKind::Duration, 604_800.0, "week|weeks|wk"),
    // Speed (base m/s)
    (UnitKind::Speed, 1.0, "m/s|mps"),
    (UnitKind::Speed, 0.277_777_777_777_8, "km/h|kmh|kph"),
    (UnitKind::Speed, 0.447_04, "mph"),
    (UnitKind::Speed, 0.514_444_444_444, "kn|knot|knots"),
    // Area (base m2)
    (UnitKind::Area, 1.0, "m2|sqm"),
    (UnitKind::Area, 0.0001, "cm2"),
    (UnitKind::Area, 1_000_000.0, "km2"),
    (UnitKind::Area, 0.092_903_04, "ft2|sqft"),
    (UnitKind::Area, 2_589_988.110_336, "mi2|sqmi"),
    (UnitKind::Area, 10_000.0, "ha|hectare|hectares"),
    (UnitKind::Area, 4_046.856_422_4, "acre|acres"),
    // Angle (base degree)
    (UnitKind::Angle, 1.0, "deg|degree|degrees"),
    (UnitKind::Angle, 57.295_779_513_1, "rad|radian|radians"),
    (UnitKind::Angle, 360.0, "turn|turns|rev"),
    // Temperature (affine)
    (
        UnitKind::Temperature,
        1.0,
        "c|celsius|centigrade|f|fahrenheit|k|kelvin",
    ),
];

const CSS_UNITS: &[&str] = &["px", "rem", "em"];

const TEMPERATURE_UNITS: &[(&str, &str)] = &[
    ("celsius", "c|celsius|centigrade"),
    ("fahrenheit", "f|fahrenheit"),
    ("kelvin", "k|kelvin"),
];

const PRINT_UNITS: &[(&str, f64)] = &[
    ("in|inch|inches", 1.0),
    (
        "cm|centimeter|centimeters|centimetre|centimetres",
        1.0 / 2.54,
    ),
    (
        "mm|millimeter|millimeters|millimetre|millimetres",
        1.0 / 25.4,
    ),
    ("pt|point|points", 1.0 / 72.0),
    ("pc|pica|picas", 1.0 / 6.0),
];

fn unit_kind(unit: &str) -> Option<(UnitKind, f64)> {
    let trimmed = unit.trim();
    if trimmed == "\u{00B0}" {
        return Some((UnitKind::Angle, 1.0));
    }
    if trimmed == "\"" {
        return Some((UnitKind::Length, 0.0254));
    }
    if trimmed == "'" {
        return Some((UnitKind::Length, 0.3048));
    }
    let u: String = trimmed
        .to_ascii_lowercase()
        .replace('\u{00B0}', "")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let u = u.trim_end_matches('.');
    UNIT_GROUPS
        .iter()
        .find_map(|(kind, factor, group)| alias_matches(group, u).then_some((*kind, *factor)))
}

fn canonical_temp(unit: &str) -> Option<&'static str> {
    let cleaned = unit
        .trim()
        .to_ascii_lowercase()
        .replace('\u{00B0}', "")
        .trim()
        .trim_end_matches('.')
        .to_owned();
    TEMPERATURE_UNITS
        .iter()
        .find_map(|(canonical, group)| alias_matches(group, &cleaned).then_some(*canonical))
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

/// Split a leading number from an optional attached unit (`"10ft"` -> `(10.0, "ft")`).
fn split_num_unit(s: &str) -> Option<(f64, String)> {
    let trimmed = s.trim();
    let mut split = 0usize;
    let mut seen_digit = false;
    for (idx, ch) in trimmed.char_indices() {
        if ch.is_ascii_digit() || ch == '.' || ch == ',' || (idx == 0 && matches!(ch, '+' | '-')) {
            if ch.is_ascii_digit() {
                seen_digit = true;
            }
            split = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if !seen_digit {
        return None;
    }
    let num_str = trimmed[..split].replace(',', "");
    let value: f64 = num_str.parse().ok()?;
    if !value.is_finite() {
        return None;
    }
    let unit = trimmed[split..].trim().to_owned();
    if unit.is_empty() {
        return None;
    }
    Some((value, unit))
}

fn is_css_unit(u: &str) -> bool {
    let lower = u.to_ascii_lowercase();
    CSS_UNITS.contains(&lower.as_str())
}

/// Inches per unit for print/PPI sizing (`px` handled separately via `ppi`).
fn inches_per_print_unit(u: &str) -> Option<f64> {
    let lower = u.to_ascii_lowercase();
    let cleaned = lower.trim_end_matches('.');
    if cleaned == "\"" {
        return Some(1.0);
    }
    PRINT_UNITS
        .iter()
        .find_map(|(group, factor)| alias_matches(group, cleaned).then_some(*factor))
}

fn split_unit_conversion(input: &str) -> Option<(&str, &str)> {
    let lower = input.to_ascii_lowercase();
    for needle in [" to ", " in "] {
        let mut search_from = 0;
        while let Some(offset) = lower[search_from..].find(needle) {
            let pos = search_from + offset;
            let left = input[..pos].trim();
            let right = input[pos + needle.len()..].trim();
            if !right.is_empty() && split_num_unit(left).is_some() {
                return Some((left, right));
            }
            search_from = pos + 1;
        }
    }
    None
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    if !input.bytes().any(|b| b.is_ascii_digit()) {
        return None;
    }
    let (left, right_full) = split_unit_conversion(input)?;

    // Check optional ` at <N> ppi|dpi|px` suffix for print sizing or CSS base override.
    let (right, at_clause) = if let Some((r, at)) = split_ci(right_full, " at ") {
        (r, Some(at))
    } else {
        (right_full, None)
    };

    let (value, from_unit) = split_num_unit(left)?;
    let to_unit = right.trim();
    if to_unit.is_empty() {
        return None;
    }

    // 1. Print / PPI sizing: `2 inches in px at 72 ppi`.
    if let Some(at) = at_clause {
        let lower_at = at.to_ascii_lowercase();
        if let Some(ppi_s) = lower_at
            .strip_suffix("ppi")
            .or_else(|| lower_at.strip_suffix("dpi"))
        {
            let ppi: f64 = ppi_s.trim().replace(',', "").parse().ok()?;
            if ppi <= 0.0 || !ppi.is_finite() {
                return None;
            }
            let from_is_px = from_unit.eq_ignore_ascii_case("px");
            let to_is_px = to_unit.eq_ignore_ascii_case("px");
            let result = if to_is_px {
                let inches = if from_is_px {
                    value / ppi
                } else {
                    value * inches_per_print_unit(&from_unit)?
                };
                inches * ppi
            } else if from_is_px {
                (value / ppi) / inches_per_print_unit(to_unit)?
            } else {
                let inches = value * inches_per_print_unit(&from_unit)?;
                inches / inches_per_print_unit(to_unit)?
            };
            if !result.is_finite() {
                return None;
            }
            let plain = ctx.locale.format_plain(result, 4);
            let formatted = format!("{} {to_unit}", ctx.locale.format_number(result, 4));
            let copy = format!("{plain} {to_unit}");
            let swap = format!("{plain} {to_unit} in {from_unit} at {at}");
            return Some(EvaluationResult::new(
                EvalModule::Unit,
                input,
                input,
                formatted,
                copy,
                None,
                vec![ResultAction::SwapUnits {
                    swapped_query: swap,
                }],
            ));
        }
    }

    // 2. CSS relative units: `2rem in px`, `32px in rem`, `1.5em in px at 18px`.
    if is_css_unit(&from_unit) && is_css_unit(to_unit) {
        let base_px = if let Some(at) = at_clause {
            let cleaned = at.to_ascii_lowercase();
            let num = cleaned.strip_suffix("px").unwrap_or(&cleaned);
            num.trim()
                .parse::<f64>()
                .ok()
                .filter(|b| *b > 0.0 && b.is_finite())?
        } else {
            ctx.config.rem_base_px.max(1.0)
        };
        let fl = from_unit.to_ascii_lowercase();
        let tl = to_unit.to_ascii_lowercase();
        let px = if fl == "px" { value } else { value * base_px };
        let result = if tl == "px" { px } else { px / base_px };
        if !result.is_finite() {
            return None;
        }
        let plain = ctx.locale.format_plain(result, 4);
        let formatted = format!("{} {tl}", ctx.locale.format_number(result, 4));
        let copy = format!("{plain} {tl}");
        let swap = if let Some(at) = at_clause {
            format!("{plain} {tl} in {fl} at {at}")
        } else {
            format!("{plain} {tl} in {fl}")
        };
        return Some(EvaluationResult::new(
            EvalModule::Unit,
            input,
            format!("{value}{fl} → {tl} (base {base_px}px)"),
            formatted,
            copy,
            None,
            vec![ResultAction::SwapUnits {
                swapped_query: swap,
            }],
        ));
    }

    // An `at` clause is only valid for the print/PPI and CSS branches above.
    if at_clause.is_some() {
        return None;
    }

    // 3. Temperature (affine).
    if let (Some(from_temp), Some(to_temp)) = (canonical_temp(&from_unit), canonical_temp(to_unit))
    {
        let result = convert_temperature(value, from_temp, to_temp);
        if !result.is_finite() {
            return None;
        }
        let unit_label = to_unit.to_owned();
        let plain = ctx.locale.format_plain(result, 4);
        let formatted = format!("{} {unit_label}", ctx.locale.format_number(result, 4));
        let copy = format!("{plain} {unit_label}");
        let swap = format!("{plain} {to_unit} in {from_unit}");
        return Some(EvaluationResult::new(
            EvalModule::Unit,
            input,
            format!("{value} {from_unit} to {unit_label}"),
            formatted,
            copy,
            None,
            vec![ResultAction::SwapUnits {
                swapped_query: swap,
            }],
        ));
    }

    // 4. Physical units.
    let (from_kind, from_factor) = unit_kind(&from_unit)?;
    let (to_kind, to_factor) = unit_kind(to_unit)?;
    if from_kind != to_kind || to_factor == 0.0 {
        return None;
    }
    let result = value * from_factor / to_factor;
    if !result.is_finite() {
        return None;
    }
    let unit_label = to_unit;
    let decimals = if result.abs() >= 1.0 { 4 } else { 6 };
    let plain = ctx.locale.format_plain(result, decimals);
    let formatted = format!(
        "{} {unit_label}",
        ctx.locale.format_number(result, decimals)
    );
    let copy = format!("{plain} {unit_label}");
    let swap = format!("{plain} {to_unit} in {from_unit}");
    Some(EvaluationResult::new(
        EvalModule::Unit,
        input,
        format!("{value} {from_unit} to {unit_label}"),
        formatted,
        copy,
        None,
        vec![ResultAction::SwapUnits {
            swapped_query: swap,
        }],
    ))
}

fn resolution_prefix(raw: &str, suffixes: &[&str]) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    let split = lower
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(lower.len());
    let number = &lower[..split];
    if !number.chars().any(|ch| ch.is_ascii_digit())
        || !number.chars().all(|ch| ch.is_ascii_digit() || ch == '.')
    {
        return false;
    }
    let suffix = lower[split..].trim();
    if suffix.is_empty() {
        return true;
    }
    suffixes.iter().any(|allowed| allowed.starts_with(suffix))
}

fn compact_target(raw: &str) -> String {
    raw.trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect()
}

fn print_target_prefix(raw: &str) -> bool {
    let compact = compact_target(raw);
    if compact.is_empty() {
        return true;
    }
    if compact == "px" || inches_per_print_unit(&compact).is_some() {
        return true;
    }
    PRINT_UNITS
        .iter()
        .any(|(group, _)| alias_prefix_matches(group, &compact))
}

fn unit_target_prefix(raw: &str) -> bool {
    let compact = compact_target(raw);
    if compact.is_empty() {
        return true;
    }
    unit_kind(&compact).is_some()
        || is_css_unit(&compact)
        || canonical_temp(&compact).is_some()
        || inches_per_print_unit(&compact).is_some()
        || UNIT_GROUPS
            .iter()
            .any(|(_, _, group)| alias_prefix_matches(group, &compact))
        || CSS_UNITS.iter().any(|unit| unit.starts_with(&compact))
        || PRINT_UNITS
            .iter()
            .any(|(group, _)| alias_prefix_matches(group, &compact))
}

/// Hint while a unit conversion is waiting for its target unit or resolution.
pub(crate) fn incomplete_with_split(
    split: Option<&crate::eval::IncompleteConversion<'_>>,
) -> Option<EvalHint> {
    let split = split?;
    let (value, from_unit) = split_num_unit(split.left)?;
    if !value.is_finite()
        || (unit_kind(&from_unit).is_none()
            && !is_css_unit(&from_unit)
            && canonical_temp(&from_unit).is_none()
            && inches_per_print_unit(&from_unit).is_none())
    {
        return None;
    }
    let right = split.right;
    let lower_right = right.to_ascii_lowercase();
    let at_parts = if lower_right.ends_with(" at") {
        Some((right[..right.len() - 3].trim(), ""))
    } else {
        lower_right
            .find(" at ")
            .map(|pos| (right[..pos].trim(), right[pos + 4..].trim()))
    };
    if let Some((target, resolution)) = at_parts {
        let target_compact: String = target
            .chars()
            .filter(|ch| !ch.is_whitespace())
            .collect::<String>()
            .to_ascii_lowercase();
        if target.is_empty()
            || target.split_whitespace().count() > 1
            || !unit_target_prefix(&target_compact)
        {
            return None;
        }
        let source_css = is_css_unit(&from_unit);
        let target_css = target_compact == "px" || is_css_unit(&target_compact);
        let source_print =
            inches_per_print_unit(&from_unit).is_some() || from_unit.eq_ignore_ascii_case("px");
        let target_print = print_target_prefix(&target_compact);
        let css_pair = source_css && target_css;
        let print_pair = !css_pair && source_print && target_print;
        if !(css_pair || print_pair) {
            return None;
        }
        let suffixes: &[&str] = if css_pair { &["px"] } else { &["ppi", "dpi"] };
        if !resolution_prefix(resolution, suffixes) {
            return None;
        }
        let prefix = format!("{} {target} at", split.prefix);
        let hint = if css_pair {
            EvalHint {
                module: EvalModule::Unit,
                key: "unit-css-base",
                title: format!("{prefix} <px base>"),
                subtitle: "Add a CSS base size, e.g. 18px".to_owned(),
                fill: format!("{prefix} "),
            }
        } else {
            EvalHint {
                module: EvalModule::Unit,
                key: "unit-resolution",
                title: format!("{prefix} <ppi> ppi"),
                subtitle: "Add resolution, e.g. 72 ppi".to_owned(),
                fill: format!("{prefix} "),
            }
        };
        return Some(hint);
    }
    if !right.is_empty() && (right.chars().count() > 24 || !unit_target_prefix(right)) {
        return None;
    }
    Some(EvalHint {
        module: EvalModule::Unit,
        key: "unit-target",
        title: format!("{} <unit>", split.prefix),
        subtitle: "Add a target unit, e.g. mi or m".to_owned(),
        fill: split.fill(),
    })
}

#[cfg(test)]
pub fn incomplete(input: &str, _ctx: &EngineContext<'_>) -> Option<EvalHint> {
    let split = crate::eval::split_incomplete_conversion(input);
    incomplete_with_split(split.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::grammar::aliases;
    use crate::eval::{CurrencyRates, EngineConfig, LocaleFormat};

    fn run(q: &str) -> String {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx).unwrap().formatted_output
    }

    fn regression_linux_eval(q: &str) -> Option<EvaluationResult> {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx)
    }

    #[test]
    fn regression_linux_invalid_at_clause_is_rejected() {
        assert!(regression_linux_eval("10 km to m at banana").is_none());
        assert!(regression_linux_eval("23C to F at 72").is_none());
    }

    #[test]
    fn regression_linux_nonfinite_ppi_results_are_rejected() {
        assert!(regression_linux_eval("2 inches in px at 1e308 ppi").is_none());
        assert!(regression_linux_eval("2em in px at 1e308px").is_none());
    }

    #[test]
    fn physical_css_and_print_ppi_conversions() {
        assert_eq!(run("10ft in m"), "3.048 m");
        assert_eq!(run("23C to F"), "73.4 F");
        assert_eq!(run("29 inches to cm"), "73.66 cm");
        assert_eq!(run("3 teaspoon in ml"), "14.7868 ml");
        assert_eq!(run("2 inches in px at 72 ppi"), "144 px");
        assert_eq!(run("144 px in inches at 72 ppi"), "2 inches");
        assert_eq!(run("2rem in px"), "32 px");
        assert_eq!(run("32px in rem"), "2 rem");
        assert_eq!(run("2em in px at 18px"), "36 px");
    }

    #[test]
    fn hints_incomplete_unit_and_ppi_conversions() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        for (kind, factor, group) in UNIT_GROUPS {
            for alias in aliases(group) {
                let (actual_kind, actual_factor) = unit_kind(alias).unwrap();
                assert_eq!(actual_kind, *kind, "{alias}");
                assert_eq!(actual_factor, *factor, "{alias}");
                assert!(unit_target_prefix(alias), "{alias}");
            }
        }
        for (group, factor) in PRINT_UNITS {
            for alias in aliases(group) {
                assert_eq!(inches_per_print_unit(alias), Some(*factor), "{alias}");
                assert!(print_target_prefix(alias), "{alias}");
                assert!(unit_target_prefix(alias), "{alias}");
            }
        }
        for alias in CSS_UNITS {
            assert!(is_css_unit(alias), "{alias}");
            assert!(unit_target_prefix(alias), "{alias}");
        }
        let km = incomplete("10 km to", &ctx).unwrap();
        assert_eq!(km.module, EvalModule::Unit);
        assert_eq!(km.title, "10 km to <unit>");
        assert_eq!(km.fill, "10 km to ");
        assert_eq!(
            incomplete("10 km in", &ctx).unwrap().title,
            "10 km in <unit>"
        );
        assert_eq!(incomplete("23C to", &ctx).unwrap().title, "23C to <unit>");
        assert_eq!(incomplete("2rem in", &ctx).unwrap().title, "2rem in <unit>");
        assert_eq!(
            incomplete("10 km to mil", &ctx).unwrap().title,
            "10 km to <unit>"
        );
        let ppi = incomplete("2 inches in px at", &ctx).unwrap();
        assert_eq!(ppi.title, "2 inches in px at <ppi> ppi");
        assert_eq!(ppi.fill, "2 inches in px at ");
        assert_eq!(
            incomplete("2 inches in px at 72 p", &ctx).unwrap().title,
            "2 inches in px at <ppi> ppi"
        );
        assert!(incomplete("45 yen in", &ctx).is_none());
        assert!(incomplete("3pm to", &ctx).is_none());
        assert!(incomplete("255 to", &ctx).is_none());
        assert!(incomplete("10 km to x y", &ctx).is_none());
        assert!(incomplete("10 km to london", &ctx).is_none());
        assert!(incomplete("10 km to x", &ctx).is_none());
        let css = incomplete("2rem in px at", &ctx).unwrap();
        assert_eq!(css.key, "unit-css-base");
        assert_eq!(css.title, "2rem in px at <px base>");
        assert!(css.subtitle.contains("CSS base"));
        assert_eq!(
            incomplete("2rem in px at 18p", &ctx).unwrap().title,
            "2rem in px at <px base>"
        );
        assert_eq!(
            incomplete("10 mm to poi at 72 ppi", &ctx).unwrap().title,
            "10 mm to poi at <ppi> ppi"
        );
        assert_eq!(
            incomplete("10 km to nautical mi", &ctx).unwrap().title,
            "10 km to <unit>"
        );
        assert!(incomplete("10 km to m at 72 ppi", &ctx).is_none());
        assert!(evaluate("2rem in px at 18p", &ctx).is_none());
        assert!(evaluate("2rem in px at banana", &ctx).is_none());
    }

    #[test]
    fn regression_unit_print_and_css_swaps_roundtrip() {
        for (query, expected) in [
            ("10 cm in inches at 96 ppi", "10 cm"),
            ("2 inches in px at 72 ppi", "2 inches"),
            ("2em in px at 18px", "2 em"),
            ("36 px in em at 18px", "36 px"),
        ] {
            let result = regression_linux_eval(query).unwrap();
            let swap = result.swapped_query().unwrap().to_owned();
            let roundtrip = regression_linux_eval(&swap).unwrap();
            assert_eq!(
                roundtrip.formatted_output, expected,
                "query {query:?} produced swap {swap:?}"
            );
        }
        let css = regression_linux_eval("2em in px at 18px").unwrap();
        assert!(css.swapped_query().unwrap().contains(" at 18px"));
    }

    #[test]
    fn regression_unit_connectors_labels_and_swaps() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        let inch = evaluate("10 in in cm", &ctx).unwrap();
        assert_eq!(inch.formatted_output, "25.4 cm");
        let nautical = evaluate("1 nmi to nautical miles", &ctx).unwrap();
        assert_eq!(nautical.formatted_output, "1 nautical miles");
        let temp = evaluate("23C to F", &ctx).unwrap();
        let swapped_query = temp.swapped_query().expect("expected unit swap");
        let roundtrip = evaluate(swapped_query, &ctx).unwrap();
        assert_eq!(roundtrip.formatted_output, "23 C");
    }
}
