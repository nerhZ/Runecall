//! Syntax tokenizer emitting byte-range spans for live expression highlighting.

use crate::eval::{EvalToken, TokenKind};

/// Tokenize an expression into non-overlapping, char-boundary-safe byte ranges.
pub fn tokenize(input: &str) -> Vec<EvalToken> {
    let mut tokens = Vec::new();
    let bytes = input.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let ch = match input[i..].chars().next() {
            Some(c) => c,
            None => break,
        };
        let ch_len = ch.len_utf8();

        if ch.is_whitespace() {
            i += ch_len;
            continue;
        }

        // Hex colour literal (`#fff`, `#ff6363`, `#12F999aa`).
        if ch == '#' {
            let start = i;
            i += ch_len;
            while i < bytes.len() && bytes[i].is_ascii_hexdigit() {
                i += 1;
            }
            if i > start + 1 {
                tokens.push(EvalToken {
                    start,
                    end: i,
                    kind: TokenKind::Color,
                });
                continue;
            }
            tokens.push(EvalToken {
                start,
                end: i,
                kind: TokenKind::Punctuation,
            });
            continue;
        }

        // Currency symbol prefix (`$`, `€`, `£`, `¥`, `₹`).
        if matches!(ch, '$' | '€' | '£' | '¥' | '₹') {
            tokens.push(EvalToken {
                start: i,
                end: i + ch_len,
                kind: TokenKind::Currency,
            });
            i += ch_len;
            continue;
        }

        // Operators.
        if matches!(
            ch,
            '+' | '-' | '*' | '/' | '^' | '%' | '=' | '×' | '·' | '÷' | '−' | '–'
        ) {
            tokens.push(EvalToken {
                start: i,
                end: i + ch_len,
                kind: TokenKind::Operator,
            });
            i += ch_len;
            continue;
        }

        // Punctuation.
        if matches!(ch, '(' | ')' | ',' | ':' | '（' | '）' | '，') {
            tokens.push(EvalToken {
                start: i,
                end: i + ch_len,
                kind: TokenKind::Punctuation,
            });
            i += ch_len;
            continue;
        }

        // Numbers (including 0x/0b/0o, decimal, scientific, optional K/M/B magnitude, or clock).
        if ch.is_ascii_digit() || (ch == '.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            if ch == '0'
                && i + 1 < bytes.len()
                && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B' | b'o' | b'O')
            {
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                    i += 1;
                }
                tokens.push(EvalToken {
                    start,
                    end: i,
                    kind: TokenKind::Number,
                });
                continue;
            }
            while i < bytes.len()
                && (bytes[i].is_ascii_digit() || bytes[i] == b'.' || bytes[i] == b'_')
            {
                i += 1;
            }
            // ISO date or timestamp segment like `2024-03-15T14:30:00Z`.
            if i + 2 < bytes.len()
                && bytes[i] == b'-'
                && (i - start == 4)
                && bytes[i + 1].is_ascii_digit()
            {
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric()
                        || matches!(bytes[i], b'-' | b':' | b'.' | b'+'))
                {
                    i += 1;
                }
                tokens.push(EvalToken {
                    start,
                    end: i,
                    kind: TokenKind::Date,
                });
                continue;
            }
            // Optional shorthand magnitude suffix (k/m/b) when not followed by another letter.
            if i < bytes.len() && matches!(bytes[i], b'k' | b'K' | b'm' | b'M' | b'b' | b'B') {
                let next_alpha = bytes.get(i + 1).is_some_and(u8::is_ascii_alphabetic);
                if !next_alpha {
                    i += 1;
                }
            }
            tokens.push(EvalToken {
                start,
                end: i,
                kind: TokenKind::Number,
            });
            continue;
        }

        // Words (including accented Unicode letters for cities like `São`).
        if ch.is_alphabetic() || ch == '_' || ch == '°' {
            let start = i;
            i += ch_len;
            while i < bytes.len() {
                let Some(next) = input[i..].chars().next() else {
                    break;
                };
                if next.is_alphanumeric() || next == '_' {
                    i += next.len_utf8();
                } else {
                    break;
                }
            }
            let word = &input[start..i];
            let lower = word.to_ascii_lowercase();
            let kind = classify_word(&lower);
            tokens.push(EvalToken {
                start,
                end: i,
                kind,
            });
            continue;
        }

        tokens.push(EvalToken {
            start: i,
            end: i + ch_len,
            kind: TokenKind::Text,
        });
        i += ch_len;
    }

    tokens
}

fn classify_word(lower: &str) -> TokenKind {
    match lower {
        // Keywords & prepositions.
        "in" | "to" | "of" | "off" | "on" | "at" | "by" | "from" | "between" | "and" | "until"
        | "since" | "nearest" | "base" | "power" | "squared" | "cubed" | "root" | "square"
        | "cube" | "diff" | "difference" | "percentage" | "percent" | "contrast" | "weather"
        | "forecast" | "travel" | "drive" | "route" | "distance" | "is" | "what" | "the"
        | "timespan" | "workdays" | "workhours" | "hex" | "binary" | "bin" | "octal"
        | "decimal" => TokenKind::Keyword,
        // Math & colour functions.
        "sqrt" | "cbrt" | "abs" | "round" | "floor" | "ceil" | "sin" | "cos" | "tan" | "cot"
        | "csc" | "sec" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh" | "exp" | "ln"
        | "log" | "log2" | "log10" | "min" | "max" | "pow" | "pi" | "tau" | "e" => {
            TokenKind::Function
        }
        // Colour formats.
        "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "lab" | "lch" | "oklab" | "oklch" => {
            TokenKind::Color
        }
        // Currencies & crypto.
        "usd" | "eur" | "gbp" | "jpy" | "cad" | "aud" | "nzd" | "chf" | "cny" | "rmb" | "hkd"
        | "sgd" | "krw" | "inr" | "mxn" | "brl" | "sek" | "nok" | "dkk" | "pln" | "czk" | "try"
        | "zar" | "aed" | "thb" | "twd" | "btc" | "eth" | "sol" | "ltc" | "doge" | "xrp"
        | "ada" | "bnb" | "avax" | "dot" | "link" | "usdt" | "usdc" | "dollar" | "dollars"
        | "euro" | "euros" | "pound" | "pounds" | "yen" | "cent" | "cents" | "pence" | "sats"
        | "satoshi" | "satoshis" => TokenKind::Currency,
        // Dates, days, months, time keywords.
        "now" | "today" | "tomorrow" | "yesterday" | "time" | "am" | "pm" | "utc" | "gmt"
        | "est" | "edt" | "cst" | "cdt" | "mst" | "mdt" | "pst" | "pdt" | "cet" | "cest"
        | "bst" | "ist" | "jst" | "kst" | "aest" | "aedt" | "nzst" | "nzdt" | "monday"
        | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday" | "mon"
        | "tue" | "wed" | "thu" | "fri" | "sat" | "sun" | "jan" | "feb" | "mar" | "apr" | "may"
        | "jun" | "jul" | "aug" | "sep" | "oct" | "nov" | "dec" | "january" | "february"
        | "march" | "april" | "june" | "july" | "august" | "september" | "october" | "november"
        | "december" | "next" | "last" => TokenKind::Date,
        // Physical, CSS, and time units.
        "mm" | "cm" | "m" | "km" | "inch" | "inches" | "ft" | "foot" | "feet" | "yd" | "yard"
        | "yards" | "mi" | "mile" | "miles" | "nmi" | "mg" | "g" | "kg" | "oz" | "lb" | "lbs"
        | "st" | "stone" | "stones" | "ml" | "l" | "tsp" | "teaspoon" | "teaspoons" | "tbsp"
        | "tablespoon" | "tablespoons" | "floz" | "cup" | "cups" | "pt" | "pint" | "pints"
        | "qt" | "quart" | "quarts" | "gal" | "gallon" | "gallons" | "b" | "kb" | "mb" | "gb"
        | "tb" | "kib" | "mib" | "gib" | "tib" | "ms" | "s" | "secs" | "second" | "seconds"
        | "mins" | "minute" | "minutes" | "h" | "hr" | "hrs" | "hour" | "hours" | "day"
        | "days" | "week" | "weeks" | "wk" | "month" | "months" | "year" | "years" | "mph"
        | "kph" | "kmh" | "mps" | "knot" | "knots" | "m2" | "cm2" | "km2" | "ft2" | "mi2"
        | "sqft" | "sqm" | "sqmi" | "ha" | "acre" | "acres" | "deg" | "rad" | "c" | "f" | "k"
        | "celsius" | "fahrenheit" | "kelvin" | "px" | "rem" | "em" | "pc" | "ppi" | "dpi"
        | "°c" | "°f" | "°" => TokenKind::Unit,
        _ => TokenKind::Text,
    }
}
