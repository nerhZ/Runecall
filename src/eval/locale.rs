//! Locale-aware number formatting and Windows user locale resolution.

/// Formatting rules and regional defaults derived from Windows locale or user overrides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleFormat {
    /// BCP-47 tag, e.g. `"en-GB"`, `"en-US"`, `"de-DE"`.
    pub tag: String,
    pub decimal_sep: String,
    pub group_sep: String,
    /// Uppercase ISO 4217 currency code, e.g. `"GBP"`, `"USD"`, `"EUR"`.
    pub currency_code: String,
    /// Two-letter ISO 3166 country code, e.g. `"GB"`, `"US"`.
    pub country_code: String,
    /// True for locales that default to °F / mph / miles (US, Liberia, Myanmar).
    pub uses_imperial: bool,
}

impl Default for LocaleFormat {
    fn default() -> Self {
        Self {
            tag: "en-US".to_owned(),
            decimal_sep: ".".to_owned(),
            group_sep: ",".to_owned(),
            currency_code: "USD".to_owned(),
            country_code: "US".to_owned(),
            uses_imperial: true,
        }
    }
}

impl LocaleFormat {
    /// Read the active OS user locale (falls back to `en-US` when unavailable).
    pub fn from_system() -> Self {
        #[cfg(any(windows, target_os = "linux"))]
        {
            #[cfg(windows)]
            let (tag, decimal, group, currency, country) =
                crate::platform::windows::system::user_locale();
            #[cfg(target_os = "linux")]
            let (tag, decimal, group, currency, country) =
                crate::platform::linux::system::user_locale();
            let decimal_sep = if decimal.is_empty() {
                ".".to_owned()
            } else {
                decimal
            };
            let group_sep = if group == decimal_sep {
                String::new()
            } else {
                group
            };
            let currency_code = if currency.len() == 3 {
                currency.to_ascii_uppercase()
            } else {
                currency_from_tag(&tag).to_owned()
            };
            let country_code = if country.is_empty() {
                country_from_tag(&tag).to_owned()
            } else {
                country.to_ascii_uppercase()
            };
            let uses_imperial = matches!(country_code.as_str(), "US" | "LR" | "MM");
            Self {
                tag,
                decimal_sep,
                group_sep,
                currency_code,
                country_code,
                uses_imperial,
            }
        }
        #[cfg(not(any(windows, target_os = "linux")))]
        {
            Self::default()
        }
    }

    /// Apply explicit config overrides over the detected system locale.
    pub fn resolve(locale_override: &str, currency_override: &str) -> Self {
        let mut base = Self::from_system();
        let loc = locale_override.trim();
        if !loc.is_empty() {
            base.apply_tag(loc);
        }
        let cur = currency_override.trim().to_ascii_uppercase();
        if cur.len() == 3 && cur.chars().all(|c| c.is_ascii_alphabetic()) {
            base.currency_code = cur;
        }
        base
    }

    /// Construct a deterministic locale for tests (e.g. `"en-GB"`, `"de-DE"`, `"fr-FR"`).
    #[cfg(test)]
    pub fn for_tag(tag: &str) -> Self {
        let mut loc = Self::default();
        loc.apply_tag(tag);
        loc.currency_code = currency_from_tag(tag).to_owned();
        loc
    }

    fn apply_tag(&mut self, tag: &str) {
        self.tag = tag.to_owned();
        let lower = tag.to_ascii_lowercase();
        let (dec, grp) = if lower.starts_with("de-ch") || lower.starts_with("fr-ch") {
            (".", "'")
        } else if lower.starts_with("de")
            || lower.starts_with("es")
            || lower.starts_with("it")
            || lower.starts_with("nl")
            || lower.starts_with("pt-br")
            || lower.starts_with("da")
            || lower.starts_with("tr")
            || lower.starts_with("id")
        {
            (",", ".")
        } else if lower.starts_with("fr")
            || lower.starts_with("sv")
            || lower.starts_with("no")
            || lower.starts_with("nb")
            || lower.starts_with("fi")
            || lower.starts_with("pl")
            || lower.starts_with("cs")
            || lower.starts_with("ru")
            || lower.starts_with("uk")
        {
            (",", "\u{202f}")
        } else {
            (".", ",")
        };
        self.decimal_sep = dec.to_owned();
        self.group_sep = grp.to_owned();
        let country = country_from_tag(tag);
        if !country.is_empty() {
            self.country_code = country.to_owned();
            self.uses_imperial = matches!(country, "US" | "LR" | "MM");
        }
    }

    /// Format a general numeric value (up to `max_decimals`, trimming trailing zeros).
    pub fn format_number(&self, value: f64, max_decimals: usize) -> String {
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
        let fixed = format!("{abs:.max_decimals$}");
        let trimmed = if max_decimals > 0 && fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.')
        } else {
            fixed.as_str()
        };
        self.format_raw_decimal(negative, trimmed)
    }

    /// Format currency with exact decimal places (no trailing zero trimming).
    pub fn format_fixed(&self, value: f64, decimals: usize) -> String {
        if !value.is_finite() {
            return value.to_string();
        }
        let abs = if value == 0.0 { 0.0 } else { value.abs() };
        let negative = value < 0.0 && abs != 0.0;
        let fixed = format!("{abs:.decimals$}");
        self.format_raw_decimal(negative, &fixed)
    }

    /// Format a plain copyable number (always `.` decimal, no thousands separators).
    pub fn format_plain(&self, value: f64, max_decimals: usize) -> String {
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
        let fixed = format!("{value:.max_decimals$}");
        if max_decimals > 0 && fixed.contains('.') {
            fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            fixed
        }
    }

    fn format_raw_decimal(&self, negative: bool, raw: &str) -> String {
        let (int_part, frac_part) = match raw.split_once('.') {
            Some((i, f)) => (i, Some(f)),
            None => (raw, None),
        };
        let mut out = String::with_capacity(raw.len() + raw.len() / 3 + 2);
        if negative {
            out.push('-');
        }
        if self.group_sep.is_empty() {
            out.push_str(int_part);
        } else {
            let len = int_part.len();
            for (i, ch) in int_part.chars().enumerate() {
                if i > 0 && (len - i).is_multiple_of(3) {
                    out.push_str(&self.group_sep);
                }
                out.push(ch);
            }
        }
        if let Some(frac) = frac_part
            && !frac.is_empty()
        {
            out.push_str(&self.decimal_sep);
            out.push_str(frac);
        }
        out
    }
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

fn country_from_tag(tag: &str) -> &'static str {
    let lower = tag.to_ascii_lowercase();
    let region = lower.split(['-', '_']).nth(1).unwrap_or("");
    match region {
        "gb" | "uk" => "GB",
        "us" => "US",
        "ca" => "CA",
        "au" => "AU",
        "nz" => "NZ",
        "de" => "DE",
        "fr" => "FR",
        "es" => "ES",
        "it" => "IT",
        "nl" => "NL",
        "pt" => "PT",
        "ie" => "IE",
        "be" => "BE",
        "at" => "AT",
        "ch" => "CH",
        "jp" => "JP",
        "kr" => "KR",
        "cn" => "CN",
        "hk" => "HK",
        "sg" => "SG",
        "in" => "IN",
        "br" => "BR",
        "mx" => "MX",
        "se" => "SE",
        "no" => "NO",
        "dk" => "DK",
        "pl" => "PL",
        "cz" => "CZ",
        "tr" => "TR",
        "za" => "ZA",
        "ae" => "AE",
        "th" => "TH",
        "tw" => "TW",
        "lr" => "LR",
        "mm" => "MM",
        _ => "",
    }
}

fn currency_from_tag(tag: &str) -> &'static str {
    match country_from_tag(tag) {
        "GB" => "GBP",
        "US" => "USD",
        "CA" => "CAD",
        "AU" => "AUD",
        "NZ" => "NZD",
        "DE" | "FR" | "ES" | "IT" | "NL" | "PT" | "IE" | "BE" | "AT" => "EUR",
        "CH" => "CHF",
        "JP" => "JPY",
        "KR" => "KRW",
        "CN" => "CNY",
        "HK" => "HKD",
        "SG" => "SGD",
        "IN" => "INR",
        "BR" => "BRL",
        "MX" => "MXN",
        "SE" => "SEK",
        "NO" => "NOK",
        "DK" => "DKK",
        "PL" => "PLN",
        "CZ" => "CZK",
        "TR" => "TRY",
        "ZA" => "ZAR",
        "AE" => "AED",
        "TH" => "THB",
        "TW" => "TWD",
        _ => "USD",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_numbers_per_locale() {
        let us = LocaleFormat::for_tag("en-US");
        assert_eq!(us.format_number(1234567.5, 10), "1,234,567.5");
        assert_eq!(us.format_fixed(79.0, 2), "79.00");
        assert_eq!(us.currency_code, "USD");

        let gb = LocaleFormat::for_tag("en-GB");
        assert_eq!(gb.currency_code, "GBP");
        assert!(!gb.uses_imperial);

        let de = LocaleFormat::for_tag("de-DE");
        assert_eq!(de.format_number(1234567.5, 10), "1.234.567,5");
        assert_eq!(de.format_fixed(1234.5, 2), "1.234,50");
        assert_eq!(de.currency_code, "EUR");

        let ch = LocaleFormat::for_tag("de-CH");
        assert_eq!(ch.decimal_sep, ".");
        assert_eq!(ch.group_sep, "'");
    }
}
