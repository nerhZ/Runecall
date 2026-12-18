//! Inline arithmetic: a small lexer, recursive-descent parser, and result formatter.
//!
//! No dynamic code execution. Errors are classified so the UI can distinguish an expression that
//! is still being typed from one that cannot be evaluated.

use std::fmt;

const MAX_DEPTH: u32 = 48;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    /// The expression stops early, e.g. `2 +` or `sqrt(`.
    Incomplete,
    /// Structurally or semantically invalid input.
    Invalid(String),
    /// Division or modulo by zero.
    DivisionByZero,
    /// Overflow, NaN, or a domain error such as `sqrt(-1)`.
    NotFinite,
}

impl CalcError {
    pub fn message(&self) -> String {
        match self {
            CalcError::Incomplete => "Keep typing an expression".to_owned(),
            CalcError::Invalid(detail) => detail.clone(),
            CalcError::DivisionByZero => "Division by zero".to_owned(),
            CalcError::NotFinite => "Result is not a finite number".to_owned(),
        }
    }
}

impl fmt::Display for CalcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

/// A successfully evaluated expression plus its display-ready result.
#[derive(Clone, Debug, PartialEq)]
pub struct Evaluation {
    pub value: f64,
    pub formatted: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    Comma,
}

impl Token {
    fn describe(&self) -> String {
        match self {
            Token::Number(n) => format_number(*n),
            Token::Ident(name) => name.clone(),
            Token::Plus => "+".into(),
            Token::Minus => "-".into(),
            Token::Star => "*".into(),
            Token::Slash => "/".into(),
            Token::Percent => "%".into(),
            Token::Caret => "^".into(),
            Token::LParen => "(".into(),
            Token::RParen => ")".into(),
            Token::Comma => ",".into(),
        }
    }
}

/// Normalize common typographic operators to their ASCII spellings.
fn normalize_input(input: &str) -> String {
    input
        .chars()
        .map(|c| match c {
            '×' | '·' => '*',
            '÷' => '/',
            '−' | '–' => '-',
            '（' => '(',
            '）' => ')',
            '，' => ',',
            other => other,
        })
        .collect()
}

fn tokenize(source: &str) -> Result<Vec<Token>, CalcError> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        match ch {
            '+' => {
                tokens.push(Token::Plus);
                i += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                i += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                i += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                i += 1;
            }
            '%' => {
                tokens.push(Token::Percent);
                i += 1;
            }
            '^' => {
                tokens.push(Token::Caret);
                i += 1;
            }
            '(' => {
                tokens.push(Token::LParen);
                i += 1;
            }
            ')' => {
                tokens.push(Token::RParen);
                i += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                i += 1;
            }
            c if c.is_ascii_digit() || c == '.' => {
                let start = i;
                let mut dots = 0u32;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    if chars[i] == '.' {
                        dots = dots.saturating_add(1);
                    }
                    i += 1;
                }
                if dots > 1 {
                    return Err(CalcError::Invalid(
                        "A number can contain only one decimal point".into(),
                    ));
                }
                // Scientific notation: only consume `e`/`E` when it is followed by a valid exponent.
                if i < chars.len() && matches!(chars[i], 'e' | 'E') {
                    let mut j = i + 1;
                    if j < chars.len() && matches!(chars[j], '+' | '-') {
                        j += 1;
                    }
                    let digit_start = j;
                    while j < chars.len() && chars[j].is_ascii_digit() {
                        j += 1;
                    }
                    if j > digit_start {
                        i = j;
                    }
                }
                let text: String = chars[start..i].iter().collect();
                let value: f64 = text
                    .parse()
                    .map_err(|_| CalcError::Invalid(format!("Invalid number `{text}`")))?;
                if !value.is_finite() {
                    return Err(CalcError::NotFinite);
                }
                tokens.push(Token::Number(value));
            }
            c if c.is_ascii_alphabetic() || c == '_' || c == 'π' || c == 'τ' => {
                if c == 'π' || c == 'τ' {
                    tokens.push(Token::Ident(c.to_string()));
                    i += 1;
                    continue;
                }
                let start = i;
                i += 1;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let name: String = chars[start..i]
                    .iter()
                    .collect::<String>()
                    .to_ascii_lowercase();
                tokens.push(Token::Ident(name));
            }
            other => {
                return Err(CalcError::Invalid(format!(
                    "Unexpected character `{other}`"
                )));
            }
        }
    }
    Ok(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    depth: u32,
}

impl Parser {
    fn new(tokens: Vec<Token>) -> Self {
        Self {
            tokens,
            pos: 0,
            depth: 0,
        }
    }

    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        if token.is_some() {
            self.pos += 1;
        }
        token
    }

    fn enter(&mut self) -> Result<(), CalcError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(CalcError::Invalid("Expression is nested too deeply".into()));
        }
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn parse(&mut self) -> Result<f64, CalcError> {
        if self.tokens.is_empty() {
            return Err(CalcError::Incomplete);
        }
        let value = self.parse_expr()?;
        if let Some(token) = self.peek() {
            return Err(CalcError::Invalid(format!(
                "Unexpected `{}`",
                token.describe()
            )));
        }
        checked(value)
    }

    fn parse_expr(&mut self) -> Result<f64, CalcError> {
        let mut value = self.parse_term()?;
        loop {
            let op = match self.peek() {
                Some(Token::Plus) => Some(0),
                Some(Token::Minus) => Some(1),
                _ => None,
            };
            let Some(op) = op else { break };
            self.pos += 1;
            // Allow a trailing operator while typing; the caller sees `Incomplete`.
            if self.peek().is_none() {
                return Err(CalcError::Incomplete);
            }
            let rhs = self.parse_term()?;
            value = match op {
                0 => value + rhs,
                _ => value - rhs,
            };
            checked(value)?;
        }
        Ok(value)
    }

    fn parse_term(&mut self) -> Result<f64, CalcError> {
        let mut value = self.parse_unary()?;
        loop {
            let op = match self.peek() {
                Some(Token::Star) => Some(0),
                Some(Token::Slash) => Some(1),
                Some(Token::Percent) => Some(2),
                _ => None,
            };
            let Some(op) = op else { break };
            self.pos += 1;
            if self.peek().is_none() {
                return Err(CalcError::Incomplete);
            }
            let rhs = self.parse_unary()?;
            value = match op {
                0 => value * rhs,
                1 => {
                    if rhs == 0.0 {
                        return Err(CalcError::DivisionByZero);
                    }
                    value / rhs
                }
                _ => {
                    if rhs == 0.0 {
                        return Err(CalcError::DivisionByZero);
                    }
                    value % rhs
                }
            };
            checked(value)?;
        }
        Ok(value)
    }

    fn parse_unary(&mut self) -> Result<f64, CalcError> {
        match self.peek() {
            Some(Token::Plus) => {
                self.pos += 1;
                if self.peek().is_none() {
                    return Err(CalcError::Incomplete);
                }
                self.enter()?;
                let value = self.parse_unary();
                self.leave();
                value
            }
            Some(Token::Minus) => {
                self.pos += 1;
                if self.peek().is_none() {
                    return Err(CalcError::Incomplete);
                }
                self.enter()?;
                let value = self.parse_unary();
                self.leave();
                Ok(-value?)
            }
            _ => self.parse_power(),
        }
    }

    fn parse_power(&mut self) -> Result<f64, CalcError> {
        let base = self.parse_primary()?;
        if matches!(self.peek(), Some(Token::Caret)) {
            self.pos += 1;
            if self.peek().is_none() {
                return Err(CalcError::Incomplete);
            }
            self.enter()?;
            let exponent = self.parse_unary();
            self.leave();
            return checked(base.powf(exponent?));
        }
        Ok(base)
    }

    fn parse_primary(&mut self) -> Result<f64, CalcError> {
        let Some(token) = self.next() else {
            return Err(CalcError::Incomplete);
        };
        match token {
            Token::Number(value) => Ok(value),
            Token::Ident(name) => {
                if matches!(self.peek(), Some(Token::LParen)) {
                    self.pos += 1;
                    self.parse_call(&name)
                } else {
                    constant(&name)
                }
            }
            Token::LParen => {
                if self.peek().is_none() {
                    return Err(CalcError::Incomplete);
                }
                self.enter()?;
                let value = self.parse_expr();
                self.leave();
                let value = value?;
                match self.peek() {
                    Some(Token::RParen) => {
                        self.pos += 1;
                        Ok(value)
                    }
                    None => Err(CalcError::Incomplete),
                    Some(token) => Err(CalcError::Invalid(format!(
                        "Expected `)` before `{}`",
                        token.describe()
                    ))),
                }
            }
            Token::RParen => Err(CalcError::Invalid("Unexpected `)`".into())),
            Token::Comma => Err(CalcError::Invalid("Unexpected `,`".into())),
            other => Err(CalcError::Invalid(format!(
                "Expected a number before `{}`",
                other.describe()
            ))),
        }
    }

    fn parse_call(&mut self, name: &str) -> Result<f64, CalcError> {
        let mut args = Vec::new();
        if matches!(self.peek(), Some(Token::RParen)) {
            self.pos += 1;
        } else {
            loop {
                if self.peek().is_none() {
                    return Err(CalcError::Incomplete);
                }
                self.enter()?;
                let arg = self.parse_expr();
                self.leave();
                args.push(arg?);
                match self.peek() {
                    Some(Token::Comma) => {
                        self.pos += 1;
                        if self.peek().is_none() {
                            return Err(CalcError::Incomplete);
                        }
                    }
                    Some(Token::RParen) => {
                        self.pos += 1;
                        break;
                    }
                    None => return Err(CalcError::Incomplete),
                    Some(token) => {
                        return Err(CalcError::Invalid(format!(
                            "Expected `,` or `)` before `{}`",
                            token.describe()
                        )));
                    }
                }
            }
        }
        call_function(name, &args)
    }
}

fn constant(name: &str) -> Result<f64, CalcError> {
    match name {
        "pi" | "π" => Ok(std::f64::consts::PI),
        "e" => Ok(std::f64::consts::E),
        "tau" | "τ" => Ok(std::f64::consts::TAU),
        _ => Err(CalcError::Invalid(format!("Unknown name `{name}`"))),
    }
}

fn call_function(name: &str, args: &[f64]) -> Result<f64, CalcError> {
    let unary = |f: fn(f64) -> f64| -> Result<f64, CalcError> {
        if args.len() != 1 {
            return Err(CalcError::Invalid(format!(
                "`{name}` takes 1 argument, got {}",
                args.len()
            )));
        }
        checked(f(args[0]))
    };
    match name {
        "sqrt" => {
            if args.len() != 1 {
                return Err(CalcError::Invalid(format!(
                    "`sqrt` takes 1 argument, got {}",
                    args.len()
                )));
            }
            if args[0] < 0.0 {
                return Err(CalcError::Invalid(
                    "Square root needs a non-negative number".into(),
                ));
            }
            checked(args[0].sqrt())
        }
        "abs" => unary(f64::abs),
        "round" => unary(f64::round),
        "floor" => unary(f64::floor),
        "ceil" => unary(f64::ceil),
        "sin" => unary(f64::sin),
        "cos" => unary(f64::cos),
        "tan" => unary(f64::tan),
        "exp" => unary(f64::exp),
        "ln" => {
            if args.len() != 1 {
                return Err(CalcError::Invalid(format!(
                    "`ln` takes 1 argument, got {}",
                    args.len()
                )));
            }
            if args[0] <= 0.0 {
                return Err(CalcError::Invalid(
                    "Natural log needs a positive number".into(),
                ));
            }
            checked(args[0].ln())
        }
        "log" | "log10" => {
            if args.len() != 1 {
                return Err(CalcError::Invalid(format!(
                    "`{name}` takes 1 argument, got {}",
                    args.len()
                )));
            }
            if args[0] <= 0.0 {
                return Err(CalcError::Invalid("Log needs a positive number".into()));
            }
            checked(args[0].log10())
        }
        "log2" => {
            if args.len() != 1 {
                return Err(CalcError::Invalid(format!(
                    "`log2` takes 1 argument, got {}",
                    args.len()
                )));
            }
            if args[0] <= 0.0 {
                return Err(CalcError::Invalid("Log needs a positive number".into()));
            }
            checked(args[0].log2())
        }
        "min" | "max" | "pow" => {
            if args.len() != 2 {
                return Err(CalcError::Invalid(format!(
                    "`{name}` takes 2 arguments, got {}",
                    args.len()
                )));
            }
            let value = match name {
                "min" => args[0].min(args[1]),
                "max" => args[0].max(args[1]),
                _ => args[0].powf(args[1]),
            };
            checked(value)
        }
        _ => Err(CalcError::Invalid(format!("Unknown function `{name}`"))),
    }
}

fn checked(value: f64) -> Result<f64, CalcError> {
    if value.is_finite() {
        // Normalize negative zero while preserving all other values.
        Ok(if value == 0.0 { 0.0 } else { value })
    } else {
        Err(CalcError::NotFinite)
    }
}

/// Evaluate an expression string. A trailing-incomplete expression is reported as
/// `CalcError::Incomplete`.
pub fn evaluate(input: &str) -> Result<f64, CalcError> {
    let normalized = normalize_input(input.trim());
    if normalized.trim().is_empty() {
        return Err(CalcError::Incomplete);
    }
    let tokens = tokenize(&normalized)?;
    Parser::new(tokens).parse()
}

/// Evaluate and format a non-empty expression.
pub fn calculate(input: &str) -> Result<Evaluation, CalcError> {
    let value = evaluate(input)?;
    Ok(Evaluation {
        value,
        formatted: format_number(value),
    })
}

/// Whether the text looks like arithmetic rather than a search phrase.
///
/// Bare numbers and constants are intentionally excluded so typing `42` or `edge` never turns
/// into a calculator result. A leading `=` is handled separately by [`explicit_calculate`].
pub fn has_math_signal(text: &str) -> bool {
    text.chars().any(|c| {
        matches!(
            c,
            '+' | '-'
                | '*'
                | '/'
                | '%'
                | '^'
                | '('
                | ')'
                | '×'
                | '·'
                | '÷'
                | '−'
                | '–'
                | '（'
                | '）'
        )
    })
}

/// Auto-detected calculator result for normal search input.
pub fn auto_calculate(query: &str) -> Option<Evaluation> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') || !has_math_signal(trimmed) {
        return None;
    }
    calculate(trimmed).ok()
}

/// Explicit calculator mode for queries starting with `=`.
///
/// Returns the expression without `=`, plus the result or the reason it could not be evaluated.
pub fn explicit_calculate(query: &str) -> Option<(&str, Result<Evaluation, CalcError>)> {
    let trimmed = query.trim_start();
    let rest = trimmed.strip_prefix('=')?;
    let expression = rest.trim();
    if expression.is_empty() {
        return Some(("", Err(CalcError::Incomplete)));
    }
    Some((expression, calculate(expression)))
}

/// Format a calculator result for display and copying.
///
/// - Integers get thousands separators (`1,234,567`).
/// - Non-integers are rounded to 10 decimal places with trailing zeros removed.
/// - Very large or tiny magnitudes fall back to compact scientific notation.
pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    let abs = value.abs();
    if abs >= 1e15 || abs < 1e-9 {
        return format_scientific(value);
    }
    let negative = value < 0.0;
    let fixed = format!("{abs:.10}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    let (int_part, frac_part) = match trimmed.split_once('.') {
        Some((int_part, frac_part)) => (int_part, Some(frac_part)),
        None => (trimmed, None),
    };
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&group_digits(int_part));
    if let Some(frac) = frac_part {
        out.push('.');
        out.push_str(frac);
    }
    out
}

fn format_scientific(value: f64) -> String {
    let raw = format!("{value:.9e}");
    let Some((mantissa, exponent)) = raw.split_once('e') else {
        return raw;
    };
    let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
    let exponent_num: i32 = exponent.parse().unwrap_or(0);
    format!("{mantissa}e{exponent_num}")
}

fn group_digits(digits: &str) -> String {
    let len = digits.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(input: &str) -> f64 {
        calculate(input).unwrap().value
    }

    fn shown(input: &str) -> String {
        calculate(input).unwrap().formatted
    }

    #[test]
    fn precedence_and_associativity() {
        assert_eq!(value("2+3*4"), 14.0);
        assert_eq!(value("(2+3)*4"), 20.0);
        assert_eq!(value("100/10/2"), 5.0);
        assert_eq!(value("10-3-2"), 5.0);
        assert_eq!(value("2^3^2"), 512.0, "power is right-associative");
        assert_eq!(value("-2^2"), -4.0, "unary minus applies after power");
        assert_eq!(value("2^-2"), 0.25);
        assert_eq!(value("10%3"), 1.0);
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(value("sqrt(144)"), 12.0);
        assert!((value("sin(pi/2)") - 1.0).abs() < 1e-12);
        assert!((value("cos(0)") - 1.0).abs() < 1e-12);
        assert!((value("ln(e)") - 1.0).abs() < 1e-12);
        assert_eq!(value("log(1000)"), 3.0);
        assert_eq!(value("log2(1024)"), 10.0);
        assert_eq!(value("min(9, 4) + max(2, 8)"), 12.0);
        assert_eq!(value("round(2.5)"), 3.0);
        assert_eq!(value("abs(-7.25)"), 7.25);
        assert_eq!(value("floor(2.9) + ceil(2.1)"), 5.0);
        assert_eq!(value("pow(2, 10)"), 1024.0);
        assert!(
            calculate("2(3)").is_err(),
            "implicit multiplication is not supported"
        );
    }

    #[test]
    fn errors_are_classified() {
        assert_eq!(evaluate(""), Err(CalcError::Incomplete));
        assert_eq!(evaluate("2+"), Err(CalcError::Incomplete));
        assert_eq!(evaluate("sqrt("), Err(CalcError::Incomplete));
        assert_eq!(evaluate("(2+3"), Err(CalcError::Incomplete));
        assert_eq!(evaluate("1/0"), Err(CalcError::DivisionByZero));
        assert_eq!(evaluate("5%0"), Err(CalcError::DivisionByZero));
        assert!(matches!(evaluate("1+*2"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("2 3"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("sqrt(-1)"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("ln(0)"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("foo(2)"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("2 @ 3"), Err(CalcError::Invalid(_))));
        assert!(matches!(evaluate("1e999"), Err(CalcError::NotFinite)));
        assert!(matches!(evaluate("10^10^10"), Err(CalcError::NotFinite)));
        assert!(matches!(evaluate("@"), Err(CalcError::Invalid(_))));
        // Regression: unary/power chains respect MAX_DEPTH and 256+ dots don't overflow u8.
        let negs = format!("{}1", "-".repeat(200));
        assert!(matches!(evaluate(&negs), Err(CalcError::Invalid(_))));
        let powers = format!("{}1", "1^".repeat(200));
        assert!(matches!(evaluate(&powers), Err(CalcError::Invalid(_))));
        let dots = ".".repeat(300);
        assert!(matches!(evaluate(&dots), Err(CalcError::Invalid(_))));
        // Unicode constants.
        assert!((evaluate("π").unwrap() - std::f64::consts::PI).abs() < 1e-12);
        assert!((evaluate("τ").unwrap() - std::f64::consts::TAU).abs() < 1e-12);
    }

    #[test]
    fn typographic_operators_are_accepted() {
        assert_eq!(value("6 × 7"), 42.0);
        assert_eq!(value("12 ÷ 4"), 3.0);
        assert_eq!(value("5 − 2"), 3.0);
    }

    #[test]
    fn auto_detection_avoids_bare_words_and_numbers() {
        assert!(auto_calculate("42").is_none());
        assert!(auto_calculate("pi").is_none());
        assert!(auto_calculate("edge").is_none());
        assert!(auto_calculate("").is_none());
        assert_eq!(auto_calculate("2+2").unwrap().formatted, "4");
        assert_eq!(auto_calculate(" sqrt(16) ").unwrap().formatted, "4");
        assert!(
            auto_calculate("2+").is_none(),
            "incomplete expressions do not pop in automatically"
        );
        assert!(auto_calculate("1/0").is_none());
    }

    #[test]
    fn explicit_mode_reports_progress_and_errors() {
        assert_eq!(
            explicit_calculate("= 2+2").unwrap().1.unwrap().formatted,
            "4"
        );
        let (expr, result) = explicit_calculate("=sqrt(").unwrap();
        assert_eq!(expr, "sqrt(");
        assert_eq!(result, Err(CalcError::Incomplete));
        let (_, result) = explicit_calculate("=1/0").unwrap();
        assert_eq!(result, Err(CalcError::DivisionByZero));
        assert!(explicit_calculate("2+2").is_none());
    }

    #[test]
    fn number_formatting_trims_noise_and_groups_digits() {
        assert_eq!(shown("2+2"), "4");
        assert_eq!(shown("2^0.5"), "1.4142135624");
        assert_eq!(shown("1234567 + 0.5"), "1,234,567.5");
        assert_eq!(shown("-0.1 - 0.2"), "-0.3");
        assert_eq!(shown("1 / 4"), "0.25");
        assert_eq!(shown("-0"), "0");
        assert_eq!(format_number(-1234.5), "-1,234.5");
        assert_eq!(format_number(1e20), "1e20");
        assert_eq!(format_number(1.25e-10), "1.25e-10");
        assert_eq!(format_number(-1.5e20), "-1.5e20");
        assert_eq!(format_number(0.000000123), "0.000000123");
    }

    #[test]
    fn deep_nesting_is_bounded_not_crashing() {
        let deep = format!("{}1{}", "(".repeat(80), ")".repeat(80));
        assert!(matches!(evaluate(&deep), Err(CalcError::Invalid(_))));
    }
}
