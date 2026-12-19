//! Module B: Physical Units, CSS Relative Sizing & Print/PPI Conversions (local).

use crate::eval::{EngineContext, EvalModule, EvaluationResult, ResultAction};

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

fn unit_kind(unit: &str) -> Option<(UnitKind, f64)> {
    let trimmed = unit.trim();
    if trimmed == "°" {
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
        // Temperature (affine)
        "c" | "celsius" | "centigrade" | "f" | "fahrenheit" | "k" | "kelvin" => {
            (UnitKind::Temperature, 1.0)
        }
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
    matches!(u.to_ascii_lowercase().as_str(), "px" | "rem" | "em")
}

/// Inches per unit for print/PPI sizing (`px` handled separately via `ppi`).
fn inches_per_print_unit(u: &str) -> Option<f64> {
    match u.to_ascii_lowercase().trim_end_matches('.') {
        "in" | "inch" | "inches" | "\"" => Some(1.0),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Some(1.0 / 2.54),
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => Some(1.0 / 25.4),
        "pt" | "point" | "points" => Some(1.0 / 72.0),
        "pc" | "pica" | "picas" => Some(1.0 / 6.0),
        _ => None,
    }
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let (left, right_full) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;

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
            let formatted = format!("{} {to_unit}", ctx.locale.format_number(result, 4));
            let copy = format!("{} {to_unit}", ctx.locale.format_plain(result, 4));
            let swap = format!("{value} {to_unit} in {from_unit} at {ppi} ppi");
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
        let base_px = at_clause
            .and_then(|at| {
                let cleaned = at.to_ascii_lowercase();
                let num = cleaned.strip_suffix("px").unwrap_or(&cleaned);
                num.trim().parse::<f64>().ok()
            })
            .filter(|b| *b > 0.0 && b.is_finite())
            .unwrap_or_else(|| ctx.config.rem_base_px.max(1.0));
        let fl = from_unit.to_ascii_lowercase();
        let tl = to_unit.to_ascii_lowercase();
        let px = if fl == "px" { value } else { value * base_px };
        let result = if tl == "px" { px } else { px / base_px };
        let formatted = format!("{} {tl}", ctx.locale.format_number(result, 4));
        let copy = format!("{} {tl}", ctx.locale.format_plain(result, 4));
        let swap = format!("{} {tl} in {fl}", ctx.locale.format_plain(result, 4));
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

    // 3. Temperature (affine).
    if let (Some(from_temp), Some(to_temp)) = (canonical_temp(&from_unit), canonical_temp(to_unit))
    {
        let result = convert_temperature(value, from_temp, to_temp);
        if !result.is_finite() {
            return None;
        }
        let unit_label = to_unit.to_owned();
        let formatted = format!("{} {unit_label}", ctx.locale.format_number(result, 4));
        let copy = format!("{} {unit_label}", ctx.locale.format_plain(result, 4));
        let swap = format!("{value} {to_unit} in {from_unit}");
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
    let unit_label = to_unit.split_whitespace().last().unwrap_or(to_unit);
    let decimals = if result.abs() >= 1.0 { 4 } else { 6 };
    let formatted = format!(
        "{} {unit_label}",
        ctx.locale.format_number(result, decimals)
    );
    let copy = format!("{} {unit_label}", ctx.locale.format_plain(result, decimals));
    let swap = format!("{value} {unit_label} in {from_unit}");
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

#[cfg(test)]
mod tests {
    use super::*;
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
}
