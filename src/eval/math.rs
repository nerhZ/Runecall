//! Module A: Maths & Expressions (local, deterministic).
//!
//! Supports standard arithmetic, typographic operators, natural-language powers/roots,
//! percentages & discounts, natural-language rounding, full/reciprocal/inverse/hyperbolic trig,
//! and radix / number base conversions (`0x`, `0b`, `0o`, `to base N`).

use std::fmt;

use crate::eval::grammar::{ConversionSpec, alias_matches, alias_prefix_matches};
use crate::eval::{EngineContext, EvalHint, EvalModule, EvaluationResult};

const MAX_DEPTH: u32 = 48;

const BASE_TARGETS: &[(&str, u32, &str, &str)] = &[
    ("hex|hexadecimal", 16, "0x", "hex"),
    ("bin|binary", 2, "0b", "binary"),
    ("oct|octal", 8, "0o", "octal"),
    ("dec|decimal", 10, "", "decimal"),
];

#[derive(Clone, Copy)]
enum RoundingStep {
    Places(usize),
    Multiple { step: f64, max_dp: usize },
}

const ROUNDING_STEPS: &[(&str, RoundingStep)] = &[
    ("whole|integer|unit|one|1", RoundingStep::Places(0)),
    ("tenth|tenths|0.1", RoundingStep::Places(1)),
    ("hundredth|hundredths|0.01", RoundingStep::Places(2)),
    ("thousandth|thousandths|0.001", RoundingStep::Places(3)),
    ("ten-thousandth|0.0001", RoundingStep::Places(4)),
    (
        "ten|tens|10",
        RoundingStep::Multiple {
            step: 10.0,
            max_dp: 0,
        },
    ),
    (
        "hundred|hundreds|100",
        RoundingStep::Multiple {
            step: 100.0,
            max_dp: 0,
        },
    ),
    (
        "thousand|thousands|1000",
        RoundingStep::Multiple {
            step: 1000.0,
            max_dp: 0,
        },
    ),
];

const ROUNDING_TARGET_WORDS: &str = "decimal|decimal place|decimal places";
const ROUNDING_SEPARATORS: &[&str] = &[" to nearest ", " rounded to ", " round to "];
const POWER_SEPARATORS: &[&str] = &[
    " to the power of ",
    " to the power ",
    " raised to ",
    " power ",
];
const PERCENT_OF: &str = "% of ";
const PERCENT_OFF: &str = "% off ";
const PERCENT_ON: &str = "% on ";
const IS_WHAT_PCT_OF: &str = " is what % of ";
const IS_WHAT_PERCENT_OF: &str = " is what percent of ";
const PERCENTAGE_HINTS: &[(&str, &str, &str)] = &[
    (PERCENT_OF, "<value>", "Add a value, e.g. 900"),
    (PERCENT_OFF, "<price>", "Add a price, e.g. 80"),
    (PERCENT_ON, "<value>", "Add a value, e.g. 80"),
    (IS_WHAT_PCT_OF, "<value>", "Add the whole value, e.g. 200"),
    (
        IS_WHAT_PERCENT_OF,
        "<value>",
        "Add the whole value, e.g. 200",
    ),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalcError {
    Incomplete,
    Invalid(String),
    DivisionByZero,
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
            Token::Number(n) => format_number_plain(*n),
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

fn tokenize_math(source: &str) -> Result<Vec<Token>, CalcError> {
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
                // Base literals: 0x..., 0b..., 0o...
                if c == '0' && i + 2 < chars.len() {
                    let radix = match chars[i + 1] {
                        'x' | 'X' => Some(16),
                        'b' | 'B' => Some(2),
                        'o' | 'O' => Some(8),
                        _ => None,
                    };
                    if let Some(radix) = radix {
                        let start = i + 2;
                        let mut j = start;
                        while j < chars.len()
                            && (chars[j].is_ascii_alphanumeric() || chars[j] == '_')
                        {
                            j += 1;
                        }
                        if j > start {
                            let digits: String =
                                chars[start..j].iter().filter(|&&ch| ch != '_').collect();
                            let value = u64::from_str_radix(&digits, radix).map_err(|_| {
                                CalcError::Invalid(format!(
                                    "Invalid base-{radix} literal `{digits}`"
                                ))
                            })?;
                            tokens.push(Token::Number(value as f64));
                            i = j;
                            continue;
                        }
                    }
                }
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
    let require_one = || -> Result<f64, CalcError> {
        if args.len() != 1 {
            return Err(CalcError::Invalid(format!(
                "`{name}` takes 1 argument, got {}",
                args.len()
            )));
        }
        Ok(args[0])
    };
    match name {
        "sqrt" => {
            let x = require_one()?;
            if x < 0.0 {
                return Err(CalcError::Invalid(
                    "Square root needs a non-negative number".into(),
                ));
            }
            checked(x.sqrt())
        }
        "cbrt" => unary(f64::cbrt),
        "abs" => unary(f64::abs),
        "round" => unary(f64::round),
        "floor" => unary(f64::floor),
        "ceil" => unary(f64::ceil),
        // Standard trig.
        "sin" => unary(f64::sin),
        "cos" => unary(f64::cos),
        "tan" => unary(f64::tan),
        // Reciprocal trig.
        "cot" => {
            let t = require_one()?.tan();
            if t.abs() < 1e-15 {
                return Err(CalcError::DivisionByZero);
            }
            checked(1.0 / t)
        }
        "csc" => {
            let s = require_one()?.sin();
            if s.abs() < 1e-15 {
                return Err(CalcError::DivisionByZero);
            }
            checked(1.0 / s)
        }
        "sec" => {
            let c = require_one()?.cos();
            if c.abs() < 1e-15 {
                return Err(CalcError::DivisionByZero);
            }
            checked(1.0 / c)
        }
        // Inverse trig.
        "asin" => unary(f64::asin),
        "acos" => unary(f64::acos),
        "atan" => unary(f64::atan),
        // Hyperbolic trig.
        "sinh" => unary(f64::sinh),
        "cosh" => unary(f64::cosh),
        "tanh" => unary(f64::tanh),
        "exp" => unary(f64::exp),
        "ln" => {
            let x = require_one()?;
            if x <= 0.0 {
                return Err(CalcError::Invalid(
                    "Natural log needs a positive number".into(),
                ));
            }
            checked(x.ln())
        }
        "log" | "log10" => {
            let x = require_one()?;
            if x <= 0.0 {
                return Err(CalcError::Invalid("Log needs a positive number".into()));
            }
            checked(x.log10())
        }
        "log2" => {
            let x = require_one()?;
            if x <= 0.0 {
                return Err(CalcError::Invalid("Log needs a positive number".into()));
            }
            checked(x.log2())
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
        Ok(if value == 0.0 { 0.0 } else { value })
    } else {
        Err(CalcError::NotFinite)
    }
}

pub fn evaluate_expr(input: &str) -> Result<f64, CalcError> {
    let normalized = normalize_input(input.trim());
    if normalized.trim().is_empty() {
        return Err(CalcError::Incomplete);
    }
    let tokens = tokenize_math(&normalized)?;
    Parser::new(tokens).parse()
}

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

fn format_number_plain(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value == 0.0 {
        return "0".to_owned();
    }
    let fixed = format!("{value:.10}");
    if fixed.contains('.') {
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        fixed
    }
}

/// Evaluate natural-language & standard math for root search (`None` when not math).
pub fn evaluate_auto(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }

    // 1. Number base conversions: `255 to base 7`, `255 to hex`, `0xff to binary`.
    if let Some(res) = try_base_conversion(trimmed) {
        return Some(res);
    }

    // 2. Rounding: `3.14159 to nearest hundredth`.
    if let Some(res) = try_rounding(trimmed, ctx) {
        return Some(res);
    }

    // 3. Percentages & discounts: `52% of 900`, `20% off 80`, `percentage difference between 40 and 50`.
    if let Some(res) = try_percentage(trimmed, ctx) {
        return Some(res);
    }

    // 4. Natural-language powers & roots: `square root of 625`, `2 power 10`, `5 squared`.
    if let Some(res) = try_natural_power_root(trimmed, ctx) {
        return Some(res);
    }

    // 5. Base literals directly (`0xff`, `0b1010`, `0o755`).
    let lower = trimmed.to_ascii_lowercase();
    if (lower.starts_with("0x") || lower.starts_with("0b") || lower.starts_with("0o"))
        && let Ok(val) = evaluate_expr(trimmed)
    {
        let formatted = ctx.locale.format_number(val, 0);
        let copy = ctx.locale.format_plain(val, 0);
        return Some(EvaluationResult::new(
            EvalModule::Math,
            trimmed,
            trimmed,
            formatted,
            copy,
            None,
            Vec::new(),
        ));
    }

    // 6. Standard arithmetic expression (requires explicit operator signal).
    if !has_math_signal(trimmed) {
        return None;
    }
    let val = evaluate_expr(trimmed).ok()?;
    let formatted = ctx.locale.format_number(val, 10);
    let copy = ctx.locale.format_plain(val, 10);
    Some(EvaluationResult::new(
        EvalModule::Math,
        trimmed,
        trimmed,
        formatted,
        copy,
        None,
        Vec::new(),
    ))
}

fn is_partial_numeric_expr(raw: &str) -> bool {
    let s = raw.trim();
    if s.is_empty() {
        return true;
    }
    if evaluate_expr(s).is_ok() {
        return true;
    }
    s.chars().any(|ch| ch.is_ascii_digit())
        && s.chars().all(|ch| {
            ch.is_ascii_digit()
                || matches!(
                    ch,
                    '.' | ',' | '+' | '-' | '*' | '/' | '^' | '%' | '(' | ')'
                )
                || ch.is_whitespace()
        })
}

fn rounding_target_ok(raw: &str) -> bool {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return true;
    }
    if lower.split_whitespace().count() > 2 {
        return false;
    }
    if ROUNDING_STEPS
        .iter()
        .any(|(group, _)| alias_prefix_matches(group, &lower))
        || alias_prefix_matches(ROUNDING_TARGET_WORDS, &lower)
    {
        return true;
    }
    if let Some(prefix) = lower.strip_suffix('d')
        && !prefix.is_empty()
        && prefix.chars().all(|ch| ch.is_ascii_digit())
    {
        return true;
    }
    is_partial_numeric_expr(&lower)
}

fn math_base_left_valid(left: &str) -> bool {
    evaluate_expr(left)
        .ok()
        .is_some_and(|val| val.fract() == 0.0 && val.abs() <= (i64::MAX as f64))
}

fn math_base_target_prefix(raw: &str) -> bool {
    if raw.split_whitespace().count() > 1 {
        return false;
    }
    let lower = raw.to_ascii_lowercase();
    "base".starts_with(&lower)
        || BASE_TARGETS
            .iter()
            .any(|(group, _, _, _)| alias_prefix_matches(group, &lower))
}

const MATH_BASE_CONVERSION: ConversionSpec = ConversionSpec {
    module: EvalModule::Math,
    key: "math-base",
    placeholder: "<base>",
    subtitle: "Add a base or format, e.g. hex, bin, or base 7",
    to_only: false,
    left_valid: math_base_left_valid,
    target_prefix: math_base_target_prefix,
};

/// Hint while a natural-language maths conversion is waiting for its target argument.
pub(crate) fn incomplete_with_split(
    trimmed: &str,
    split: Option<&crate::eval::IncompleteConversion<'_>>,
) -> Option<EvalHint> {
    let lower = trimmed.to_ascii_lowercase();

    // Percentage operations with a missing base (`52% of`, `20% off 80` mid typing).
    for &(separator, placeholder, subtitle) in PERCENTAGE_HINTS {
        let suffix = separator.trim_end();
        if let Some(left_s) = lower.strip_suffix(suffix) {
            let left_s = left_s.trim();
            if !left_s.is_empty() && evaluate_expr(left_s).is_ok() {
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-percentage",
                    title: format!("{trimmed} {placeholder}"),
                    subtitle: subtitle.to_owned(),
                    fill: format!("{trimmed} "),
                });
            }
        }
    }
    for &(separator, placeholder, subtitle) in PERCENTAGE_HINTS {
        if let Some(pos) = lower.find(separator) {
            let left_s = trimmed[..pos].trim();
            let right_s = trimmed[pos + separator.len()..].trim();
            if !left_s.is_empty()
                && evaluate_expr(left_s).is_ok()
                && is_partial_numeric_expr(right_s)
            {
                let prefix = trimmed[..pos + separator.len()].trim_end();
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-percentage",
                    title: format!("{prefix} {placeholder}"),
                    subtitle: subtitle.to_owned(),
                    fill: format!("{prefix} "),
                });
            }
        }
    }

    // Rounding: `3.14159 to nearest`, `3.14159 to nearest hundredth`, `rounded to 2dp`.
    for separator in ROUNDING_SEPARATORS {
        let suffix = separator.trim_end();
        if let Some(left_s) = lower.strip_suffix(suffix) {
            let left_s = left_s.trim();
            if evaluate_expr(left_s).is_ok() {
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-rounding",
                    title: format!("{trimmed} <precision>"),
                    subtitle: "Add precision, e.g. hundredth or 2dp".to_owned(),
                    fill: format!("{trimmed} "),
                });
            }
        }
        if let Some(pos) = lower.find(separator) {
            let left_s = trimmed[..pos].trim();
            let right_s = trimmed[pos + separator.len()..].trim();
            if evaluate_expr(left_s).is_ok() && rounding_target_ok(right_s) {
                let prefix = trimmed[..pos + separator.len()].trim_end();
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-rounding",
                    title: format!("{prefix} <precision>"),
                    subtitle: "Add precision, e.g. hundredth or 2dp".to_owned(),
                    fill: format!("{prefix} "),
                });
            }
        }
    }

    // Natural-language powers: `2 power`, `2 to the power of 10`, `2 raised to`.
    for separator in POWER_SEPARATORS {
        if let Some(pos) = lower.find(separator) {
            let base_s = trimmed[..pos].trim();
            let exp_s = trimmed[pos + separator.len()..].trim();
            if evaluate_expr(base_s).is_ok() && is_partial_numeric_expr(exp_s) {
                let prefix = trimmed[..pos + separator.len()].trim_end();
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-power",
                    title: format!("{prefix} <exponent>"),
                    subtitle: "Add an exponent, e.g. 10".to_owned(),
                    fill: format!("{prefix} "),
                });
            }
        }
    }
    for separator in POWER_SEPARATORS {
        let suffix = separator.trim_end();
        if let Some(left_s) = lower.strip_suffix(suffix) {
            let base_s = trimmed[..left_s.len()].trim();
            if evaluate_expr(base_s).is_ok() {
                return Some(EvalHint {
                    module: EvalModule::Math,
                    key: "math-power",
                    title: format!("{trimmed} <exponent>"),
                    subtitle: "Add an exponent, e.g. 10".to_owned(),
                    fill: format!("{trimmed} "),
                });
            }
        }
    }

    // Base conversions: `255 to`, `255 to he`, `255 to base`.
    MATH_BASE_CONVERSION.hint_from_split(split?)
}

#[cfg(test)]
pub fn incomplete(input: &str, _ctx: &EngineContext<'_>) -> Option<EvalHint> {
    let trimmed = input.trim();
    let split = crate::eval::split_incomplete_conversion(trimmed);
    incomplete_with_split(trimmed, split.as_ref())
}

/// Evaluate explicit `=` calculator mode, returning descriptive errors.
pub fn evaluate_explicit(expr: &str, ctx: &EngineContext<'_>) -> Result<EvaluationResult, String> {
    if let Some(res) = evaluate_auto(expr, ctx) {
        return Ok(res);
    }
    let val = evaluate_expr(expr).map_err(|e| e.message())?;
    let formatted = ctx.locale.format_number(val, 10);
    let copy = ctx.locale.format_plain(val, 10);
    Ok(EvaluationResult::new(
        EvalModule::Math,
        format!("={expr}"),
        expr,
        formatted,
        copy,
        None,
        Vec::new(),
    ))
}

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    Some((input[..pos].trim(), input[pos + needle.len()..].trim()))
}

fn try_base_conversion(input: &str) -> Option<EvaluationResult> {
    let (lhs, rhs) = split_ci(input, " to ").or_else(|| split_ci(input, " in "))?;
    let target = rhs.to_ascii_lowercase();
    let (radix, prefix, label): (u32, &str, &str) = if let Some(b) = target.strip_prefix("base ") {
        let r: u32 = b.trim().parse().ok()?;
        if !(2..=36).contains(&r) {
            return None;
        }
        (r, "", "base")
    } else {
        BASE_TARGETS
            .iter()
            .find_map(|(group, radix, prefix, label)| {
                alias_matches(group, &target).then_some((*radix, *prefix, *label))
            })?
    };
    let n = if let Some(exact) = parse_exact_integer(lhs) {
        exact
    } else {
        let val = evaluate_expr(lhs).ok()?;
        if val.fract() != 0.0 {
            return None;
        }
        let candidate = val as i128;
        if candidate as f64 != val
            || candidate < i128::from(i64::MIN)
            || candidate > i128::from(i64::MAX)
        {
            return None;
        }
        candidate
    };
    let abs_digits = format_radix(n.unsigned_abs(), radix);
    let formatted = if n < 0 {
        format!("-{prefix}{abs_digits}")
    } else {
        format!("{prefix}{abs_digits}")
    };
    let norm = if label == "base" {
        format!("{lhs} to base {radix}")
    } else {
        format!("{lhs} to {label}")
    };
    Some(EvaluationResult::new(
        EvalModule::Math,
        input,
        norm,
        formatted.clone(),
        formatted,
        None,
        Vec::new(),
    ))
}

fn parse_exact_integer(input: &str) -> Option<i128> {
    let trimmed = input.trim();
    let (neg, digits) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed.strip_prefix('+').unwrap_or(trimmed)),
    };
    if digits.is_empty() {
        return None;
    }
    let mut previous_was_separator = false;
    for (index, ch) in digits.chars().enumerate() {
        if ch.is_ascii_digit() {
            previous_was_separator = false;
        } else if (ch == ',' || ch == '_') && index > 0 && !previous_was_separator {
            previous_was_separator = true;
        } else {
            return None;
        }
    }
    if previous_was_separator {
        return None;
    }
    let cleaned: String = digits
        .chars()
        .filter(|ch| *ch != ',' && *ch != '_')
        .collect();
    let value: i128 = cleaned.parse().ok()?;
    let signed = if neg { value.checked_neg()? } else { value };
    (signed >= i128::from(i64::MIN) && signed <= i128::from(i64::MAX)).then_some(signed)
}

fn format_radix(mut n: u128, radix: u32) -> String {
    if n == 0 {
        return "0".to_owned();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % u128::from(radix)) as usize] as char);
        n /= u128::from(radix);
    }
    out.into_iter().rev().collect()
}

fn try_rounding(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let (lhs, rhs) = ROUNDING_SEPARATORS
        .iter()
        .find_map(|separator| split_ci(input, separator))?;
    let val = evaluate_expr(lhs).ok()?;
    let target = rhs.to_ascii_lowercase();
    let (rounded, max_dp) = if let Some((_, step)) = ROUNDING_STEPS
        .iter()
        .find(|(group, _)| alias_matches(group, &target))
    {
        match step {
            RoundingStep::Places(dp) => {
                let factor = 10f64.powi(*dp as i32);
                ((val * factor).round() / factor, *dp)
            }
            RoundingStep::Multiple { step, max_dp } => ((val / *step).round() * *step, *max_dp),
        }
    } else if let Some(dp_str) = target
        .strip_suffix("dp")
        .or_else(|| target.strip_suffix("decimal places"))
        .or_else(|| target.strip_suffix("decimal place"))
    {
        let dp: u32 = dp_str.trim().parse().ok()?;
        if dp > 10 {
            return None;
        }
        let factor = 10f64.powi(dp as i32);
        ((val * factor).round() / factor, dp as usize)
    } else {
        let step = evaluate_expr(&target).ok()?;
        if step <= 0.0 || !step.is_finite() {
            return None;
        }
        ((val / step).round() * step, 10)
    };
    let formatted = if max_dp == 0 {
        ctx.locale.format_number(rounded, 0)
    } else {
        ctx.locale.format_number(rounded, max_dp)
    };
    let copy = ctx.locale.format_plain(rounded, max_dp);
    Some(EvaluationResult::new(
        EvalModule::Math,
        input,
        input,
        formatted,
        copy,
        None,
        Vec::new(),
    ))
}

fn try_percentage(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let lower = input.to_ascii_lowercase();

    // `percentage difference between 40 and 50` / `percent diff between 40 and 50`.
    let diff_rest = lower
        .strip_prefix("percentage difference between ")
        .or_else(|| lower.strip_prefix("percent difference between "))
        .or_else(|| lower.strip_prefix("percentage diff between "))
        .or_else(|| lower.strip_prefix("percent diff between "))
        .or_else(|| lower.strip_prefix("% diff between "));
    if let Some(rest) = diff_rest {
        let (a_str, b_str) = rest.split_once(" and ")?;
        let a = evaluate_expr(a_str).ok()?;
        let b = evaluate_expr(b_str).ok()?;
        let avg = (a.abs() + b.abs()) / 2.0;
        if avg == 0.0 {
            return None;
        }
        let pct = ((a - b).abs() / avg) * 100.0;
        let fmt_pct = format!("{}%", ctx.locale.format_number(pct, 2));
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            input,
            fmt_pct,
            format!("{}%", ctx.locale.format_plain(pct, 2)),
            None,
            Vec::new(),
        ));
    }

    // `50 is what % of 200` / `50 is what percent of 200`.
    if let Some((lhs, rhs)) =
        split_ci(input, IS_WHAT_PCT_OF).or_else(|| split_ci(input, IS_WHAT_PERCENT_OF))
    {
        let part = evaluate_expr(lhs).ok()?;
        let whole = evaluate_expr(rhs).ok()?;
        if whole == 0.0 {
            return None;
        }
        let pct = (part / whole) * 100.0;
        let fmt_pct = format!("{}%", ctx.locale.format_number(pct, 4));
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            input,
            fmt_pct,
            format!("{}%", ctx.locale.format_plain(pct, 4)),
            None,
            Vec::new(),
        ));
    }

    // `52% of 900`.
    if let Some((pct_s, base_s)) = split_ci(input, PERCENT_OF) {
        let pct = evaluate_expr(pct_s).ok()?;
        let base = evaluate_expr(base_s).ok()?;
        let val = checked(base * pct / 100.0).ok()?;
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            format!("{pct_s}% of {base_s}"),
            ctx.locale.format_number(val, 10),
            ctx.locale.format_plain(val, 10),
            None,
            Vec::new(),
        ));
    }

    // `20% off 80`.
    if let Some((pct_s, base_s)) = split_ci(input, PERCENT_OFF) {
        let pct = evaluate_expr(pct_s).ok()?;
        let base = evaluate_expr(base_s).ok()?;
        let val = checked(base * (1.0 - pct / 100.0)).ok()?;
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            format!("{pct_s}% off {base_s}"),
            ctx.locale.format_number(val, 10),
            ctx.locale.format_plain(val, 10),
            None,
            Vec::new(),
        ));
    }

    // `20% on 80` / `20% more than 80`.
    if let Some((pct_s, base_s)) = split_ci(input, PERCENT_ON) {
        let pct = evaluate_expr(pct_s).ok()?;
        let base = evaluate_expr(base_s).ok()?;
        let val = checked(base * (1.0 + pct / 100.0)).ok()?;
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            format!("{pct_s}% on {base_s}"),
            ctx.locale.format_number(val, 10),
            ctx.locale.format_plain(val, 10),
            None,
            Vec::new(),
        ));
    }

    // `80 + 20%` or `80 - 20%`.
    if let Some(trimmed_pct) = input.strip_suffix('%') {
        if let Some((base_s, pct_s)) = trimmed_pct.rsplit_once('+') {
            if let (Ok(base), Ok(pct)) = (evaluate_expr(base_s), evaluate_expr(pct_s)) {
                let val = checked(base * (1.0 + pct / 100.0)).ok()?;
                return Some(EvaluationResult::new(
                    EvalModule::Math,
                    input,
                    input,
                    ctx.locale.format_number(val, 10),
                    ctx.locale.format_plain(val, 10),
                    None,
                    Vec::new(),
                ));
            }
        } else if let Some((base_s, pct_s)) = trimmed_pct.rsplit_once('-')
            && let (Ok(base), Ok(pct)) = (evaluate_expr(base_s), evaluate_expr(pct_s))
        {
            let val = checked(base * (1.0 - pct / 100.0)).ok()?;
            return Some(EvaluationResult::new(
                EvalModule::Math,
                input,
                input,
                ctx.locale.format_number(val, 10),
                ctx.locale.format_plain(val, 10),
                None,
                Vec::new(),
            ));
        }
    }

    None
}

fn try_natural_power_root(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let lower = input.to_ascii_lowercase();

    // Roots: `square root of 625`, `sqrt of 625`, `cube root of 27`.
    for prefix in ["square root of ", "sqrt of "] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let x = evaluate_expr(rest).ok()?;
            if x < 0.0 {
                return None;
            }
            let val = checked(x.sqrt()).ok()?;
            return Some(EvaluationResult::new(
                EvalModule::Math,
                input,
                format!("√({rest})"),
                ctx.locale.format_number(val, 10),
                ctx.locale.format_plain(val, 10),
                None,
                Vec::new(),
            ));
        }
    }
    for prefix in ["cube root of ", "cbrt of "] {
        if let Some(rest) = lower.strip_prefix(prefix) {
            let x = evaluate_expr(rest).ok()?;
            let val = checked(x.cbrt()).ok()?;
            return Some(EvaluationResult::new(
                EvalModule::Math,
                input,
                format!("∛({rest})"),
                ctx.locale.format_number(val, 10),
                ctx.locale.format_plain(val, 10),
                None,
                Vec::new(),
            ));
        }
    }

    // Powers: `2 power 10`, `2 to the power of 10`, `2 raised to 10`.
    for sep in POWER_SEPARATORS {
        if let Some((base_s, exp_s)) = split_ci(input, sep) {
            let base = evaluate_expr(base_s).ok()?;
            let exp = evaluate_expr(exp_s).ok()?;
            let val = checked(base.powf(exp)).ok()?;
            return Some(EvaluationResult::new(
                EvalModule::Math,
                input,
                format!("{base_s} ^ {exp_s}"),
                ctx.locale.format_number(val, 10),
                ctx.locale.format_plain(val, 10),
                None,
                Vec::new(),
            ));
        }
    }

    // Postfix: `5 squared`, `3 cubed`.
    if let Some(base_s) = lower.strip_suffix(" squared") {
        let base = evaluate_expr(base_s).ok()?;
        let val = checked(base * base).ok()?;
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            format!("{base_s}²"),
            ctx.locale.format_number(val, 10),
            ctx.locale.format_plain(val, 10),
            None,
            Vec::new(),
        ));
    }
    if let Some(base_s) = lower.strip_suffix(" cubed") {
        let base = evaluate_expr(base_s).ok()?;
        let val = checked(base * base * base).ok()?;
        return Some(EvaluationResult::new(
            EvalModule::Math,
            input,
            format!("{base_s}³"),
            ctx.locale.format_number(val, 10),
            ctx.locale.format_plain(val, 10),
            None,
            Vec::new(),
        ));
    }

    None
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
        evaluate_auto(q, &ctx).unwrap().formatted_output
    }

    #[test]
    fn natural_language_percentages_rounding_trig_and_bases() {
        assert_eq!(run("square root of 625"), "25");
        assert_eq!(run("cube root of 27"), "3");
        assert_eq!(run("2 power 10"), "1,024");
        assert_eq!(run("5 squared"), "25");
        assert_eq!(run("52% of 900"), "468");
        assert_eq!(run("20% off 80"), "64");
        assert_eq!(run("80 + 20%"), "96");
        assert_eq!(run("percentage difference between 40 and 50"), "22.22%");
        assert_eq!(run("3.14159 to nearest hundredth"), "3.14");
        assert_eq!(run("255 to base 7"), "513");
        assert_eq!(run("255 to hex"), "0xff");
        assert_eq!(run("0xff to binary"), "0b11111111");
        assert!((evaluate_expr("sec(0)").unwrap() - 1.0).abs() < 1e-12);
        assert!((evaluate_expr("cot(pi/4)").unwrap() - 1.0).abs() < 1e-12);
        assert!((evaluate_expr("csc(pi/2)").unwrap() - 1.0).abs() < 1e-12);
        assert!((evaluate_expr("asin(1)").unwrap() - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!((evaluate_expr("sinh(0)").unwrap()).abs() < 1e-12);
        assert!(evaluate_expr("cot(0)").is_err());
        assert!(evaluate_expr("asin(2)").is_err());
    }

    #[test]
    fn hints_incomplete_math_conversions() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        let base = incomplete("255 to", &ctx).unwrap();
        assert_eq!(base.module, EvalModule::Math);
        for (group, _, _, _) in BASE_TARGETS {
            for alias in aliases(group) {
                assert!(try_base_conversion(&format!("255 to {alias}")).is_some());
                assert!(math_base_target_prefix(alias), "{alias}");
            }
        }
        for (group, _) in ROUNDING_STEPS {
            for alias in aliases(group) {
                assert!(
                    try_rounding(&format!("3.14159 to nearest {alias}"), &ctx).is_some(),
                    "{alias}"
                );
                assert!(rounding_target_ok(alias), "{alias}");
            }
        }
        assert_eq!(base.title, "255 to <base>");
        assert_eq!(base.fill, "255 to ");
        assert_eq!(
            incomplete("255 to he", &ctx).unwrap().title,
            "255 to <base>"
        );
        assert_eq!(
            incomplete("3.14159 to nearest", &ctx).unwrap().title,
            "3.14159 to nearest <precision>"
        );
        assert_eq!(
            incomplete("3.14159 rounded to 2d", &ctx).unwrap().title,
            "3.14159 rounded to <precision>"
        );
        assert_eq!(
            incomplete("2 power", &ctx).unwrap().title,
            "2 power <exponent>"
        );
        assert_eq!(incomplete("52% of", &ctx).unwrap().title, "52% of <value>");
        assert_eq!(
            incomplete("20% off", &ctx).unwrap().title,
            "20% off <price>"
        );
        assert_eq!(
            incomplete("50 is what % of", &ctx).unwrap().title,
            "50 is what % of <value>"
        );
        assert!(incomplete("hello to", &ctx).is_none());
        assert!(incomplete("255 to xyz", &ctx).is_none());
        assert!(incomplete("20% off sale", &ctx).is_none());
        assert!(incomplete("50% of people", &ctx).is_none());
        assert!(incomplete("2 power rangers", &ctx).is_none());
        assert!(incomplete("2 to the power of love", &ctx).is_none());
        assert!(incomplete("52% of a", &ctx).is_none());
        assert!(incomplete("20% off a", &ctx).is_none());
        assert!(incomplete("2 power x", &ctx).is_none());
    }

    #[test]
    fn regression_large_integer_base_conversion_is_exact() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-US");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        let out = evaluate_auto("9223372036854775807 to hex", &ctx)
            .unwrap()
            .formatted_output;
        assert_eq!(out, "0x7fffffffffffffff");
    }
}
