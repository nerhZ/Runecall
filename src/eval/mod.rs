//! Unified Instant Evaluation Engine.
//!
//! Single entry point (`evaluate`) routing root-search queries across deterministic local modules
//! (Maths, Units/CSS/Print, Currency/Crypto, Dates/Time Zones, Colour/WCAG) and optional keyless
//! async live resolvers (Weather, Travel Time, Public IP, Sun, Air Quality/UV, Holidays, DNS).

pub mod color;
mod concise;
pub mod currency;
pub mod datetime;
pub mod dev;
pub mod generators;
mod grammar;
pub mod history;
pub mod live;
pub mod locale;
pub mod math;
pub mod predict;
pub mod timezone;
pub mod token;
pub mod units;
pub mod url_inspect;
pub mod wordlist;

use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

pub use currency::CurrencyRates;
pub use history::{EvalHistory, EvalHistoryEntry};
pub use locale::LocaleFormat;
pub use token::tokenize;

/// Evaluation domain that produced a result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalModule {
    Math,
    Unit,
    Currency,
    DateTime,
    Color,
    Generator,
    Weather,
    Travel,
    PublicIp,
    Sun,
    AirQuality,
    Uv,
    Holiday,
    Dns,
    System,
    Dev,
}

impl EvalModule {
    pub const fn label(self) -> &'static str {
        match self {
            EvalModule::Math => "Maths",
            EvalModule::Unit => "Unit",
            EvalModule::Currency => "Currency",
            EvalModule::DateTime => "Date & Time",
            EvalModule::Color => "Colour",
            EvalModule::Generator => "Generator",
            EvalModule::Weather => "Weather",
            EvalModule::Travel => "Travel Time",
            EvalModule::PublicIp => "Public IP",
            EvalModule::Sun => "Sun",
            EvalModule::AirQuality => "Air Quality",
            EvalModule::Uv => "UV",
            EvalModule::Holiday => "Holidays",
            EvalModule::Dns => "DNS",
            EvalModule::System => "System",
            EvalModule::Dev => "Dev",
        }
    }

    pub const fn badge(self) -> &'static str {
        match self {
            EvalModule::Math => "=",
            EvalModule::Unit => "⇄",
            EvalModule::Currency => "$",
            EvalModule::DateTime => "◷",
            EvalModule::Color => "●",
            EvalModule::Generator => "*",
            EvalModule::Weather => "☁",
            EvalModule::Travel => "⇢",
            EvalModule::PublicIp => "IP",
            EvalModule::Sun => "☀",
            EvalModule::AirQuality => "AQ",
            EvalModule::Uv => "UV",
            EvalModule::Holiday => "▦",
            EvalModule::Dns => "DNS",
            EvalModule::System => "SYS",
            EvalModule::Dev => "DEV",
        }
    }
}

/// What `Ctrl+Enter` does on an evaluation result.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvalCtrlEnter {
    #[default]
    Paste,
    PutInSearchBar,
}

/// User-facing evaluation engine settings (persisted under `[evaluation]` in `config.toml`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EngineConfig {
    pub syntax_highlighting: bool,
    pub enable_color_conversion: bool,
    pub enable_weather: bool,
    pub enable_travel_time: bool,
    pub enable_public_ip: bool,
    pub enable_sun: bool,
    pub enable_air_quality: bool,
    pub enable_holidays: bool,
    pub enable_dns: bool,
    pub rem_base_px: f64,
    /// Empty = auto-detect from Windows user locale.
    pub locale: String,
    /// Empty = auto-detect from Windows user locale (e.g. `GBP`, `USD`).
    pub default_currency: String,
    /// Empty = auto-detect from system local timezone.
    pub default_time_zone: String,
    /// Empty = auto-detect via cached keyless IP geolocation for bare `weather`.
    pub default_location: String,
    /// Weather display units. `Auto` follows the resolved locale.
    pub weather_unit: crate::eval::live::weather::WeatherUnit,
    pub ctrl_enter_action: EvalCtrlEnter,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            syntax_highlighting: true,
            enable_color_conversion: true,
            enable_weather: true,
            enable_travel_time: true,
            enable_public_ip: true,
            enable_sun: true,
            enable_air_quality: true,
            enable_holidays: true,
            enable_dns: true,
            rem_base_px: 16.0,
            locale: String::new(),
            default_currency: String::new(),
            default_time_zone: String::new(),
            default_location: String::new(),
            weather_unit: crate::eval::live::weather::WeatherUnit::Auto,
            ctrl_enter_action: EvalCtrlEnter::Paste,
        }
    }
}

/// Token classification for live syntax highlighting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Number,
    Operator,
    Unit,
    Currency,
    Date,
    Color,
    Keyword,
    Function,
    Punctuation,
    Text,
}

/// A UTF-8 byte range inside the source/expression string.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EvalToken {
    pub start: usize,
    pub end: usize,
    pub kind: TokenKind,
}

/// WCAG 2.1 contrast compliance level.
#[allow(clippy::upper_case_acronyms)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WcagGrade {
    AAA,
    AA,
    AALarge,
    Fail,
}

impl WcagGrade {
    pub const fn badge(self) -> &'static str {
        match self {
            WcagGrade::AAA => "AAA",
            WcagGrade::AA => "AA",
            WcagGrade::AALarge => "AA Large",
            WcagGrade::Fail => "Fail",
        }
    }
}

/// Structured visual metadata used by `calc_card` in `src/view/results.rs`.
#[derive(Clone, Debug, PartialEq)]
pub enum VisualMetadata {
    ColorSwatch {
        rgba: [u8; 4],
        hex: String,
        alts: Vec<String>,
    },
    Contrast {
        fg: [u8; 4],
        bg: [u8; 4],
        ratio: f64,
        grade: WcagGrade,
    },
    CurrencyStatus {
        live: bool,
        crypto_live: bool,
        updated_at: u64,
    },
    Weather {
        code: u16,
        temp: f64,
        unit: &'static str,
        condition: String,
        location: String,
        high: f64,
        low: f64,
        wind: f64,
        wind_unit: &'static str,
        is_day: bool,
    },
    Travel {
        origin: String,
        destination: String,
        duration_mins: f64,
        distance_km: f64,
    },
    Loading {
        label: String,
    },
}

/// Actions exposed on an evaluation result card and its `Ctrl+K` action panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResultAction {
    Copy { value: String },
    Paste { value: String },
    PutInSearchBar { value: String },
    SwapUnits { swapped_query: String },
    RefreshCurrencies,
    RefreshPublicIp,
    OpenExternal { url: String, label: String },
    Regenerate,
    ShowHistory,
}

/// Normalised output returned by every evaluator (local or live).
#[derive(Clone, Debug, PartialEq)]
pub struct EvaluationResult {
    pub id: String,
    pub module: EvalModule,
    pub raw_input: String,
    pub normalized_expression: String,
    pub formatted_output: String,
    pub copy_value: String,
    pub tokens: Vec<EvalToken>,
    pub visual: Option<VisualMetadata>,
    pub actions: Vec<ResultAction>,
    /// False for secrets (generated passwords) and diagnostic failures that must never be
    /// written to evaluation history.
    pub history_eligible: bool,
}

impl EvaluationResult {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        module: EvalModule,
        raw_input: impl Into<String>,
        normalized_expression: impl Into<String>,
        formatted_output: impl Into<String>,
        copy_value: impl Into<String>,
        visual: Option<VisualMetadata>,
        mut extra_actions: Vec<ResultAction>,
    ) -> Self {
        let raw_input = raw_input.into();
        let normalized_expression = normalized_expression.into();
        let formatted_output = formatted_output.into();
        let copy_value = copy_value.into();
        let tokens = tokenize(&normalized_expression);
        let mut actions = vec![
            ResultAction::Copy {
                value: copy_value.clone(),
            },
            ResultAction::Paste {
                value: copy_value.clone(),
            },
            ResultAction::PutInSearchBar {
                value: copy_value.clone(),
            },
        ];
        actions.append(&mut extra_actions);
        actions.push(ResultAction::ShowHistory);
        Self {
            id: format!("eval:{}:{raw_input}", module.label().to_ascii_lowercase()),
            module,
            raw_input,
            normalized_expression,
            formatted_output,
            copy_value,
            tokens,
            visual,
            actions,
            history_eligible: true,
        }
    }

    /// Mark a result as unsafe to persist in evaluation history (for example a password).
    pub fn without_history(mut self) -> Self {
        self.history_eligible = false;
        self
    }

    pub fn is_history_eligible(&self) -> bool {
        self.history_eligible && !self.is_loading() && !self.copy_value.trim().is_empty()
    }

    pub fn swapped_query(&self) -> Option<&str> {
        self.actions.iter().find_map(|a| match a {
            ResultAction::SwapUnits { swapped_query } => Some(swapped_query.as_str()),
            _ => None,
        })
    }

    pub fn external_url(&self) -> Option<(&str, &str)> {
        self.actions.iter().find_map(|a| match a {
            ResultAction::OpenExternal { url, label } => Some((url.as_str(), label.as_str())),
            _ => None,
        })
    }

    pub fn can_refresh_currencies(&self) -> bool {
        self.actions
            .iter()
            .any(|a| matches!(a, ResultAction::RefreshCurrencies))
    }

    pub fn can_refresh_public_ip(&self) -> bool {
        self.actions
            .iter()
            .any(|a| matches!(a, ResultAction::RefreshPublicIp))
    }

    pub fn is_loading(&self) -> bool {
        matches!(self.visual, Some(VisualMetadata::Loading { .. }))
    }

    pub fn can_regenerate(&self) -> bool {
        self.actions
            .iter()
            .any(|a| matches!(a, ResultAction::Regenerate))
    }
}

/// Borrowed context passed to synchronous evaluation.
pub struct EngineContext<'a> {
    pub config: &'a EngineConfig,
    pub now_unix: u64,
    pub currency: &'a CurrencyRates,
    pub locale: &'a LocaleFormat,
}

impl<'a> EngineContext<'a> {
    pub fn default_currency(&self) -> &str {
        let cfg = self.config.default_currency.trim();
        if cfg.len() == 3 && cfg.chars().all(|c| c.is_ascii_alphabetic()) {
            cfg
        } else {
            &self.locale.currency_code
        }
    }

    pub fn default_tz(&self) -> Option<Tz> {
        let cfg = self.config.default_time_zone.trim();
        if !cfg.is_empty()
            && let Ok(tz) = cfg.parse::<Tz>()
        {
            return Some(tz);
        }
        None
    }
}

/// A near-command hint for an evaluation form that is still waiting for one or more arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalHint {
    pub module: EvalModule,
    /// Stable hint key used for row identity while the user types dynamic arguments.
    pub key: &'static str,
    pub title: String,
    pub subtitle: String,
    /// Base prefix (with trailing space) inserted when accepting an empty argument position.
    pub fill: String,
}

/// A conversion query split at an `in` or `to` connector into its typed parts and base prefix.
pub(crate) struct IncompleteConversion<'a> {
    pub left: &'a str,
    pub right: &'a str,
    pub connector: &'static str,
    /// Original text through the connector without the trailing space, e.g. `45 yen in`.
    pub prefix: &'a str,
}

impl IncompleteConversion<'_> {
    /// Prefix to insert when accepting, e.g. `45 yen in `.
    pub(crate) fn fill(&self) -> String {
        format!("{} ", self.prefix)
    }
}

/// Split a mid-typing conversion at ` in ` / ` to `, including a trailing connector without a
/// following space (`45 yen in`, `3pm to`).
pub(crate) fn split_incomplete_conversion(input: &str) -> Option<IncompleteConversion<'_>> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    for needle in [" in ", " to "] {
        if let Some(pos) = lower.find(needle) {
            let left = trimmed[..pos].trim();
            if left.is_empty() {
                continue;
            }
            let right = trimmed[pos + needle.len()..].trim();
            let prefix = trimmed[..pos + needle.len()].trim_end();
            return Some(IncompleteConversion {
                left,
                right,
                connector: needle.trim(),
                prefix,
            });
        }
    }
    for suffix in [" in", " to"] {
        if lower.ends_with(suffix) {
            let cut = trimmed.len().checked_sub(suffix.len())?;
            let left = trimmed[..cut].trim();
            if left.is_empty() {
                continue;
            }
            return Some(IncompleteConversion {
                left,
                right: "",
                connector: suffix.trim(),
                prefix: trimmed,
            });
        }
    }
    None
}

/// Single synchronous entry point for root-search evaluation.
///
/// Runs deterministic local evaluators in priority order so higher-specificity syntax (colours,
/// contrast, dates/time zones, currency/crypto, units/CSS/print) resolves before general math.
/// Returns `None` when the input should fall back cleanly to normal app/command/file search.
pub fn evaluate(query: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') {
        return None;
    }

    // 1. Colours & WCAG contrast.
    if ctx.config.enable_color_conversion
        && let Some(result) = color::evaluate(trimmed, ctx)
    {
        return Some(result);
    }

    // 2. Dates, times, time zones, countdowns, ISO 8601, durations & work schedules.
    if let Some(result) = datetime::evaluate(trimmed, ctx) {
        return Some(result);
    }

    // 3. Currency & crypto (including shorthand, minor units, compound rates, implicit local FX).
    if let Some(result) = currency::evaluate(trimmed, ctx) {
        return Some(result);
    }

    // 4. Generator utilities (UUID, passwords, hashes, lorem, cron, IPv4 CIDR).
    if let Some(result) = generators::evaluate(trimmed, ctx) {
        return Some(result);
    }

    // 4b. Developer one-liners (Base64, URL encoding, JWT, JSON, Unicode, Roman numerals).
    if let Some(result) = dev::evaluate(trimmed) {
        return Some(result);
    }

    // 4c. URL inspector (scheme, host, path, decoded query parameters).
    if let Some(result) = url_inspect::evaluate(trimmed) {
        return Some(result);
    }

    // 5. Units, CSS relative sizing, and print/PPI conversions.
    if let Some(result) = units::evaluate(trimmed, ctx) {
        return Some(result);
    }

    // 6. Math & natural-language expressions.
    if let Some(result) = math::evaluate_auto(trimmed, ctx) {
        return Some(result);
    }

    None
}

/// Detect a mid-typing evaluation command and return a near-command hint.
///
/// Called only after `evaluate` and live intent detection returned no result, so real evaluation
/// cards always win. Each module checks its own syntax so ordinary prose falls through to search.
pub fn incomplete_hint(query: &str, ctx: &EngineContext<'_>) -> Option<EvalHint> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') {
        return None;
    }
    let split = split_incomplete_conversion(trimmed);
    let split_ref = split.as_ref();
    if ctx.config.enable_color_conversion
        && let Some(hint) = color::incomplete_with_split(split_ref)
    {
        return Some(hint);
    }
    if let Some(hint) = datetime::incomplete_with_split(trimmed, split_ref) {
        return Some(hint);
    }
    if let Some(hint) = currency::incomplete_with_split(split_ref) {
        return Some(hint);
    }
    if let Some(hint) = units::incomplete_with_split(split_ref) {
        return Some(hint);
    }
    if let Some(hint) = math::incomplete_with_split(trimmed, split_ref) {
        return Some(hint);
    }
    dev::incomplete_with_split(split_ref)
}

/// Explicit calculator mode for queries starting with `=`.
pub fn evaluate_explicit_math(
    query: &str,
    ctx: &EngineContext<'_>,
) -> Option<(&'static str, Result<EvaluationResult, String>)> {
    let trimmed = query.trim_start();
    let rest = trimmed.strip_prefix('=')?;
    let expr = rest.trim();
    if expr.is_empty() {
        return Some((
            "empty",
            Err("Type an expression after =, for example =2+2".to_owned()),
        ));
    }
    Some(("expr", math::evaluate_explicit(expr, ctx)))
}
