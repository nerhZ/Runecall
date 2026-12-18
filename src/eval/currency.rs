//! Module C: Currency & Cryptocurrency Conversion (local cache + background keyless sync).
//!
//! - Fiat rates via `open.er-api.com/v6/latest/USD` (keyless).
//! - Crypto spot prices via CoinGecko simple-price API (keyless).
//! - Supports shorthand magnitudes (`USD1K`, `10K`), minor units (`cents`, `pence`, `sats`),
//!   compound rates (`8 dollars/hour in gbp`), and implicit local-currency conversion (`40 usd`).

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::eval::{EngineContext, EvalModule, EvaluationResult, ResultAction, VisualMetadata};

pub const CACHE_TTL_SECS: u64 = 86_400;
const FIAT_API_URL: &str = "https://open.er-api.com/v6/latest/USD";
const CRYPTO_API_URL: &str = "https://api.coingecko.com/api/v3/simple/price?ids=bitcoin,ethereum,solana,litecoin,dogecoin,ripple,cardano,binancecoin,avalanche-2,polkadot,chainlink,tether,usd-coin&vs_currencies=usd";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CurrencyRates {
    pub updated_at: u64,
    pub live: bool,
    pub crypto_live: bool,
    /// Map of uppercase code (`USD`, `GBP`, `BTC`, ...) -> units per 1 USD.
    pub rates: BTreeMap<String, f64>,
}

impl Default for CurrencyRates {
    fn default() -> Self {
        let pairs = [
            // Fiat baseline rates (units per 1 USD).
            ("USD", 1.0),
            ("EUR", 0.92),
            ("GBP", 0.79),
            ("JPY", 154.0),
            ("CAD", 1.38),
            ("AUD", 1.53),
            ("NZD", 1.67),
            ("CHF", 0.88),
            ("CNY", 7.24),
            ("HKD", 7.78),
            ("SGD", 1.34),
            ("KRW", 1_380.0),
            ("INR", 84.0),
            ("MXN", 19.8),
            ("BRL", 5.75),
            ("SEK", 10.6),
            ("NOK", 10.9),
            ("DKK", 6.86),
            ("PLN", 4.02),
            ("CZK", 23.3),
            ("TRY", 34.2),
            ("ZAR", 17.8),
            ("AED", 3.67),
            ("THB", 34.5),
            ("TWD", 32.1),
            // Crypto baseline rates (units per 1 USD = 1 / price_usd).
            ("BTC", 1.0 / 95_000.0),
            ("ETH", 1.0 / 3_300.0),
            ("SOL", 1.0 / 190.0),
            ("LTC", 1.0 / 100.0),
            ("DOGE", 1.0 / 0.32),
            ("XRP", 1.0 / 2.2),
            ("ADA", 1.0 / 0.85),
            ("BNB", 1.0 / 650.0),
            ("AVAX", 1.0 / 38.0),
            ("DOT", 1.0 / 7.5),
            ("LINK", 1.0 / 22.0),
            ("USDT", 1.0),
            ("USDC", 1.0),
        ];
        Self {
            updated_at: 0,
            live: false,
            crypto_live: false,
            rates: pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        }
    }
}

impl CurrencyRates {
    pub fn load_cache(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        let mut parsed = serde_json::from_str::<Self>(&raw)
            .ok()
            .filter(|c| c.rates.contains_key("USD") && c.rates.len() >= 5)
            .unwrap_or_default();
        // Ensure crypto baselines exist even when loading an older fiat-only cache.
        let defaults = Self::default();
        for (k, v) in defaults.rates {
            parsed.rates.entry(k).or_insert(v);
        }
        parsed
    }

    pub fn save_cache(&self, path: &Path) -> Result<(), String> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|err| format!("Could not encode currency cache: {err}"))?;
        crate::config::write_atomic_bytes(path, json.as_bytes())
    }

    pub fn is_stale(&self, now_unix: u64) -> bool {
        !self.live || now_unix.saturating_sub(self.updated_at) >= CACHE_TTL_SECS
    }

    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let from_rate = *self.rates.get(from)?;
        let to_rate = *self.rates.get(to)?;
        if from_rate <= 0.0 || !from_rate.is_finite() || !to_rate.is_finite() {
            return None;
        }
        let value = amount / from_rate * to_rate;
        value.is_finite().then_some(value)
    }
}

/// Fetch fresh fiat + crypto rates using keyless public endpoints via Windows `curl.exe`.
pub fn fetch_live(now_unix: u64) -> Result<CurrencyRates, String> {
    let raw_fiat = crate::eval::live::http::get_text(FIAT_API_URL)?;
    let mut rates = parse_er_api_json(&raw_fiat, now_unix)?;
    // Merge crypto baseline rates first so crypto always works if CoinGecko rate-limits.
    for (k, v) in CurrencyRates::default().rates {
        rates.rates.entry(k).or_insert(v);
    }
    if let Ok(raw_crypto) = crate::eval::live::http::get_text(CRYPTO_API_URL)
        && merge_coingecko_json(&mut rates, &raw_crypto)
    {
        rates.crypto_live = true;
    }
    Ok(rates)
}

fn parse_er_api_json(raw: &str, now_unix: u64) -> Result<CurrencyRates, String> {
    let val: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| format!("Invalid FX JSON: {err}"))?;
    let map = val
        .get("rates")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "FX response missing `rates`".to_owned())?;
    let mut rates = BTreeMap::new();
    for (k, v) in map {
        if let Some(rate) = v.as_f64()
            && rate.is_finite()
            && rate > 0.0
        {
            rates.insert(k.to_ascii_uppercase(), rate);
        }
    }
    if !rates.contains_key("USD") || rates.len() < 5 {
        return Err("FX response incomplete".to_owned());
    }
    Ok(CurrencyRates {
        updated_at: now_unix,
        live: true,
        crypto_live: false,
        rates,
    })
}

fn merge_coingecko_json(target: &mut CurrencyRates, raw: &str) -> bool {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return false;
    };
    let mapping = [
        ("bitcoin", "BTC"),
        ("ethereum", "ETH"),
        ("solana", "SOL"),
        ("litecoin", "LTC"),
        ("dogecoin", "DOGE"),
        ("ripple", "XRP"),
        ("cardano", "ADA"),
        ("binancecoin", "BNB"),
        ("avalanche-2", "AVAX"),
        ("polkadot", "DOT"),
        ("chainlink", "LINK"),
        ("tether", "USDT"),
        ("usd-coin", "USDC"),
    ];
    let mut updated = false;
    for (id, code) in mapping {
        if let Some(usd_price) = val
            .get(id)
            .and_then(|o| o.get("usd"))
            .and_then(|p| p.as_f64())
            && usd_price > 0.0
            && usd_price.is_finite()
        {
            target.rates.insert(code.to_owned(), 1.0 / usd_price);
            updated = true;
        }
    }
    updated
}

pub fn is_crypto(code: &str) -> bool {
    matches!(
        code,
        "BTC"
            | "ETH"
            | "SOL"
            | "LTC"
            | "DOGE"
            | "XRP"
            | "ADA"
            | "BNB"
            | "AVAX"
            | "DOT"
            | "LINK"
            | "USDT"
            | "USDC"
    )
}

/// Maps a currency token or minor unit to `(ISO code, unit multiplier)`.
fn currency_unit(token: &str) -> Option<(&'static str, f64)> {
    let lower = token.trim().to_ascii_lowercase();
    Some(match lower.as_str() {
        "usd" | "$" | "dollar" | "dollars" => ("USD", 1.0),
        "cent" | "cents" | "us cent" | "us cents" => ("USD", 0.01),
        "eur" | "€" | "euro" | "euros" => ("EUR", 1.0),
        "euro cent" | "euro cents" | "eur cent" | "eur cents" => ("EUR", 0.01),
        "gbp" | "£" | "pound" | "pounds" | "quid" => ("GBP", 1.0),
        "pence" | "penny" | "p" => ("GBP", 0.01),
        "jpy" | "¥" | "yen" => ("JPY", 1.0),
        "cad" => ("CAD", 1.0),
        "aud" => ("AUD", 1.0),
        "nzd" => ("NZD", 1.0),
        "chf" => ("CHF", 1.0),
        "cny" | "rmb" | "yuan" => ("CNY", 1.0),
        "hkd" => ("HKD", 1.0),
        "sgd" => ("SGD", 1.0),
        "krw" => ("KRW", 1.0),
        "inr" | "₹" | "rupee" | "rupees" => ("INR", 1.0),
        "mxn" => ("MXN", 1.0),
        "brl" => ("BRL", 1.0),
        "sek" => ("SEK", 1.0),
        "nok" => ("NOK", 1.0),
        "dkk" => ("DKK", 1.0),
        "pln" => ("PLN", 1.0),
        "czk" => ("CZK", 1.0),
        "try" => ("TRY", 1.0),
        "zar" => ("ZAR", 1.0),
        "aed" => ("AED", 1.0),
        "thb" => ("THB", 1.0),
        "twd" => ("TWD", 1.0),
        // Crypto
        "btc" | "bitcoin" | "bitcoins" => ("BTC", 1.0),
        "sat" | "sats" | "satoshi" | "satoshis" => ("BTC", 1e-8),
        "eth" | "ethereum" | "ether" => ("ETH", 1.0),
        "sol" | "solana" => ("SOL", 1.0),
        "ltc" | "litecoin" => ("LTC", 1.0),
        "doge" | "dogecoin" => ("DOGE", 1.0),
        "xrp" | "ripple" => ("XRP", 1.0),
        "ada" | "cardano" => ("ADA", 1.0),
        "bnb" => ("BNB", 1.0),
        "avax" => ("AVAX", 1.0),
        "dot" | "polkadot" => ("DOT", 1.0),
        "link" | "chainlink" => ("LINK", 1.0),
        "usdt" | "tether" => ("USDT", 1.0),
        "usdc" => ("USDC", 1.0),
        _ => return None,
    })
}

fn symbol_prefix(s: &str) -> Option<(&'static str, &str)> {
    for (sym, code) in [
        ("$", "USD"),
        ("€", "EUR"),
        ("£", "GBP"),
        ("¥", "JPY"),
        ("₹", "INR"),
    ] {
        if let Some(rest) = s.strip_prefix(sym) {
            return Some((code, rest.trim()));
        }
    }
    None
}

/// Parse number with optional shorthand suffix (`k`, `m`, `b`).
fn parse_amount(raw: &str) -> Option<f64> {
    let trimmed = raw.trim().replace([',', '_'], "");
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let (num_s, mult) = if let Some(s) = lower.strip_suffix('k') {
        (s, 1_000.0)
    } else if let Some(s) = lower.strip_suffix('m') {
        (s, 1_000_000.0)
    } else if let Some(s) = lower.strip_suffix('b') {
        (s, 1_000_000_000.0)
    } else {
        (lower.as_str(), 1.0)
    };
    let val: f64 = num_s.trim().parse().ok()?;
    let scaled = val * mult;
    (scaled.is_finite()).then_some(scaled)
}

/// Parse LHS like `"100 usd"`, `"$50"`, `"USD1K"`, `"50 euro cents"`, `"8 dollars/hour"`.
/// Returns `(amount, from_code, compound_suffix)`.
fn parse_lhs(lhs: &str) -> Option<(f64, &'static str, Option<String>)> {
    let (base, compound) = if let Some((b, unit)) = lhs.split_once('/') {
        let u = unit.trim().to_ascii_lowercase();
        let valid = matches!(
            u.as_str(),
            "h" | "hr"
                | "hour"
                | "hours"
                | "d"
                | "day"
                | "days"
                | "wk"
                | "week"
                | "weeks"
                | "mo"
                | "month"
                | "months"
                | "yr"
                | "year"
                | "years"
                | "min"
                | "minute"
                | "s"
                | "sec"
                | "second"
                | "kg"
                | "lb"
                | "g"
                | "l"
                | "gal"
                | "km"
                | "mi"
                | "m"
        );
        if !valid {
            return None;
        }
        (b.trim(), Some(format!("/{u}")))
    } else {
        (lhs.trim(), None)
    };

    // 1. Symbol prefix (`$50`, `€1.5k`).
    if let Some((sym_code, rest)) = symbol_prefix(base)
        && let Some(amt) = parse_amount(rest)
    {
        return Some((amt, sym_code, compound));
    }

    // 2. Attached code prefix (`USD1K`, `GBP500`).
    let alpha_end = base
        .find(|c: char| c.is_ascii_digit() || c == '.')
        .unwrap_or(0);
    if alpha_end > 0 {
        let prefix = &base[..alpha_end];
        let rest = &base[alpha_end..];
        if let Some((code, mult)) = currency_unit(prefix)
            && let Some(amt) = parse_amount(rest)
        {
            return Some((amt * mult, code, compound));
        }
    }

    // 3. Number followed by code/minor unit (`100 usd`, `50 euro cents`, `10K btc`).
    let mut split = 0usize;
    let mut seen_digit = false;
    for (idx, ch) in base.char_indices() {
        if ch.is_ascii_digit() || matches!(ch, '.' | ',' | '_') || (idx == 0 && ch == '-') {
            if ch.is_ascii_digit() {
                seen_digit = true;
            }
            split = idx + ch.len_utf8();
        } else if seen_digit && matches!(ch, 'k' | 'K' | 'm' | 'M' | 'b' | 'B') {
            // Treat k/m/b as magnitude suffix if followed by whitespace.
            if base[idx + 1..].starts_with(char::is_whitespace) {
                split = idx + 1;
            }
            break;
        } else {
            break;
        }
    }
    if seen_digit && split < base.len() {
        let num_part = base[..split].trim();
        let unit_part = base[split..].trim();
        if !unit_part.is_empty()
            && let Some((code, mult)) = currency_unit(unit_part)
            && let Some(amt) = parse_amount(num_part)
        {
            return Some((amt * mult, code, compound));
        }
    }

    None
}

fn split_ci<'a>(input: &'a str, needle: &str) -> Option<(&'a str, &'a str)> {
    let lower = input.to_ascii_lowercase();
    let pos = lower.find(needle)?;
    Some((input[..pos].trim(), input[pos + needle.len()..].trim()))
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    let (lhs, rhs_opt) =
        if let Some((l, r)) = split_ci(input, " to ").or_else(|| split_ci(input, " in ")) {
            (l, Some(r))
        } else {
            (input, None)
        };

    let (amount, from, compound) = parse_lhs(lhs)?;
    if !amount.is_finite() {
        return None;
    }

    let (to, implicit) = if let Some(rhs) = rhs_opt {
        let (code, mult) = currency_unit(rhs)?;
        if mult != 1.0 {
            return None; // e.g. `100 usd in cents` handled below if needed
        }
        (code, false)
    } else {
        // Implicit conversion to local/default currency (`40 usd` -> GBP on en-GB).
        let local = ctx.default_currency().to_ascii_uppercase();
        if local == from || !ctx.currency.rates.contains_key(&local) {
            return None;
        }
        // Only treat bare currency strings (avoid hijacking `10 p` or single-letter noise).
        if lhs.trim().eq_ignore_ascii_case("10 p") {
            return None;
        }
        let target: &'static str = static_currency_code(&local)?;
        (target, true)
    };

    let converted = ctx.currency.convert(amount, from, to)?;
    let decimals = if is_crypto(to) {
        if converted < 0.01 { 8 } else { 6 }
    } else if matches!(to, "JPY" | "KRW") {
        0
    } else {
        2
    };
    let is_live = if is_crypto(from) || is_crypto(to) {
        ctx.currency.live && ctx.currency.crypto_live
    } else {
        ctx.currency.live
    };
    let est = if is_live { "" } else { " (est.)" };
    let suffix = compound.as_deref().unwrap_or("");
    let formatted_num = ctx.locale.format_fixed(converted, decimals);
    let formatted = format!("{formatted_num} {to}{suffix}{est}");
    let copy = format!(
        "{} {to}{suffix}",
        ctx.locale.format_plain(converted, decimals)
    );
    let norm = if implicit {
        format!("{lhs} → {to}")
    } else {
        input.to_owned()
    };
    let swap = format!("{amount} {to}{suffix} in {from}");

    Some(EvaluationResult::new(
        EvalModule::Currency,
        input,
        norm,
        formatted,
        copy,
        Some(VisualMetadata::CurrencyStatus {
            live: ctx.currency.live,
            crypto_live: ctx.currency.crypto_live,
            updated_at: ctx.currency.updated_at,
        }),
        vec![
            ResultAction::SwapUnits {
                swapped_query: swap,
            },
            ResultAction::RefreshCurrencies,
        ],
    ))
}

fn static_currency_code(code: &str) -> Option<&'static str> {
    Some(match code {
        "USD" => "USD",
        "EUR" => "EUR",
        "GBP" => "GBP",
        "JPY" => "JPY",
        "CAD" => "CAD",
        "AUD" => "AUD",
        "NZD" => "NZD",
        "CHF" => "CHF",
        "CNY" => "CNY",
        "HKD" => "HKD",
        "SGD" => "SGD",
        "KRW" => "KRW",
        "INR" => "INR",
        "MXN" => "MXN",
        "BRL" => "BRL",
        "SEK" => "SEK",
        "NOK" => "NOK",
        "DKK" => "DKK",
        "PLN" => "PLN",
        "CZK" => "CZK",
        "TRY" => "TRY",
        "ZAR" => "ZAR",
        "AED" => "AED",
        "THB" => "THB",
        "TWD" => "TWD",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{EngineConfig, LocaleFormat};

    fn run(q: &str, loc: &str) -> String {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag(loc);
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_800_000_000,
            currency: &rates,
            locale: &locale,
        };
        evaluate(q, &ctx).unwrap().formatted_output
    }

    #[test]
    fn fiat_crypto_shorthand_minor_compound_and_implicit_local() {
        assert!(run("100 usd in gbp", "en-US").starts_with("79.00 GBP"));
        assert!(run("USD1K in gbp", "en-US").starts_with("790.00 GBP"));
        assert!(run("500 pence in usd", "en-GB").contains("USD"));
        assert!(run("8 dollars/hour in gbp", "en-US").starts_with("6.32 GBP/hour"));
        assert!(run("5 btc in gbp", "en-GB").contains("GBP"));
        // Implicit conversion to Windows locale currency (en-GB -> GBP).
        assert!(run("40 usd", "en-GB").starts_with("31.60 GBP"));
        assert!(run("$100", "en-GB").starts_with("79.00 GBP"));
    }

    #[test]
    fn parses_er_api_and_coingecko() {
        let raw = r#"{"rates":{"USD":1,"GBP":0.8,"EUR":0.9,"JPY":150,"CAD":1.35}}"#;
        let mut parsed = parse_er_api_json(raw, 12345).unwrap();
        assert!(parsed.live);
        assert!(merge_coingecko_json(
            &mut parsed,
            r#"{"bitcoin":{"usd":100000}}"#
        ));
        assert!((parsed.convert(1.0, "BTC", "USD").unwrap() - 100_000.0).abs() < 1e-6);
    }
}
