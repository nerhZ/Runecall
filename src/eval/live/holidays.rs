//! Keyless public holiday lookups via Nager.Date.

use chrono::{Local, NaiveDate};

use crate::eval::concise::{command_text, normalize_phrase, split_keyword_arg};
use crate::eval::live::http;
use crate::eval::{EvalModule, EvaluationResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Country {
    pub code: &'static str,
    pub name: &'static str,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HolidayScope {
    /// Use the country detected from the user's locale.
    Local,
    /// A country name, alias, or two-letter code supplied by the user.
    Country(String),
}

/// Parse `next bank holiday` and `holidays japan` / `holidays in japan` style queries.
pub fn parse_query(input: &str) -> Option<HolidayScope> {
    let trimmed = command_text(input);
    if trimmed.is_empty() {
        return None;
    }
    let lower = normalize_phrase(trimmed).to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "next bank holiday" | "next public holiday" | "next holiday"
    ) {
        return Some(HolidayScope::Local);
    }
    let matched = split_keyword_arg(
        trimmed,
        &[
            "next public holiday",
            "next bank holiday",
            "next holiday",
            "public holidays",
            "bank holidays",
            "holidays",
            "public holiday",
            "bank holiday",
            "holiday",
        ],
        &["in", "for"],
    )?;
    Some(HolidayScope::Country(normalize_phrase(matched.arg)))
}

pub fn country_for_code(code: &str) -> Option<Country> {
    let code = code.trim();
    if code.is_empty() {
        return None;
    }
    COUNTRIES
        .iter()
        .copied()
        .find(|country| country.code.eq_ignore_ascii_case(code))
}

struct HolidayIndex {
    alias_keys: Vec<(String, &'static str)>,
    country_keys: Vec<(String, String, Country)>,
    exact_alias: std::collections::HashMap<String, &'static str>,
    exact_country: std::collections::HashMap<String, Country>,
}

fn holiday_index() -> &'static HolidayIndex {
    static INDEX: std::sync::OnceLock<HolidayIndex> = std::sync::OnceLock::new();
    INDEX.get_or_init(|| {
        let mut alias_keys = Vec::with_capacity(ALIASES.len());
        let mut exact_alias = std::collections::HashMap::with_capacity(ALIASES.len());
        for &(alias, code) in ALIASES {
            let key = normalize_key(alias);
            exact_alias.entry(key.clone()).or_insert(code);
            alias_keys.push((key, code));
        }
        let mut country_keys = Vec::with_capacity(COUNTRIES.len());
        let mut exact_country = std::collections::HashMap::with_capacity(COUNTRIES.len() * 2);
        for &country in COUNTRIES {
            let name_key = normalize_key(country.name);
            let code_key = country.code.to_ascii_lowercase();
            exact_country.entry(code_key.clone()).or_insert(country);
            exact_country.entry(name_key.clone()).or_insert(country);
            country_keys.push((name_key, code_key, country));
        }
        HolidayIndex {
            alias_keys,
            country_keys,
            exact_alias,
            exact_country,
        }
    })
}

/// Whether `input` is a prefix of a known country name, alias, or ISO 3166-1 alpha-2 code.
pub(crate) fn country_prefix_plausible(input: &str) -> bool {
    let key = normalize_key(input);
    if key.is_empty() {
        return false;
    }
    let idx = holiday_index();
    idx.alias_keys
        .iter()
        .any(|(alias, _)| alias.starts_with(&key))
        || idx
            .country_keys
            .iter()
            .any(|(name, code, _)| name.starts_with(&key) || code.starts_with(&key))
}

/// Resolve a country name, common alias, or ISO 3166-1 alpha-2 code.
pub fn resolve_country(input: &str) -> Option<Country> {
    let key = normalize_key(input);
    if key.is_empty() {
        return None;
    }
    let idx = holiday_index();
    if let Some(&code) = idx.exact_alias.get(&key) {
        return country_for_code(code);
    }
    idx.exact_country.get(&key).copied()
}

/// Fetch the next upcoming public holiday for a country from Nager.Date (keyless).
pub fn fetch_next_holiday(
    raw_query: &str,
    country: Country,
    today: NaiveDate,
) -> Result<EvaluationResult, String> {
    let url = format!(
        "https://date.nager.at/api/v3/NextPublicHolidays/{}",
        country.code
    );
    let raw = http::get_text(&url)?;
    parse_next_holiday(raw_query, country, &raw, today)
}

pub fn today_local() -> NaiveDate {
    Local::now().date_naive()
}

pub fn parse_next_holiday(
    raw_query: &str,
    country: Country,
    raw: &str,
    today: NaiveDate,
) -> Result<EvaluationResult, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid public holidays JSON: {e}"))?;
    let items = value
        .as_array()
        .ok_or_else(|| "Invalid public holidays response".to_owned())?;
    let mut entries: Vec<(NaiveDate, String)> = Vec::new();
    for item in items {
        let Some(date) = item
            .get("date")
            .and_then(|v| v.as_str())
            .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        else {
            continue;
        };
        if date < today {
            continue;
        }
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                item.get("localName")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            });
        if let Some(name) = name {
            let entry = (date, name.to_owned());
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
    }
    entries.sort_by_key(|(date, _)| *date);
    let Some((date, name)) = entries.first() else {
        return Err(format!(
            "No upcoming public holidays found for {}",
            country.name
        ));
    };
    let days = (*date - today).num_days();
    let relative = match days {
        ..=0 => "today".to_owned(),
        1 => "tomorrow".to_owned(),
        days => format!("in {days} days"),
    };
    let formatted_output = format!("{} · {name}", date.format("%-d %b %Y"));
    let normalized_expression = format!("{} · {} · {relative}", country.name, date.format("%A"));
    let copy_value = format!("{}: {formatted_output}", country.name);
    Ok(EvaluationResult::new(
        EvalModule::Holiday,
        raw_query,
        normalized_expression,
        formatted_output,
        copy_value,
        None,
        Vec::new(),
    ))
}

fn normalize_key(input: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for raw in input.chars().flat_map(char::to_lowercase) {
        let folded = fold_accent(raw);
        if folded.is_ascii_alphanumeric() {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(folded);
        } else {
            pending_space = true;
        }
    }
    if let Some(rest) = out.strip_prefix("the ") {
        return rest.to_owned();
    }
    out
}

fn fold_accent(ch: char) -> char {
    match ch {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' => 'e',
        'ì' | 'í' | 'î' | 'ï' | 'ī' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => 'o',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => 'u',
        'ý' | 'ÿ' => 'y',
        'ß' => 's',
        other => other,
    }
}

const ALIASES: &[(&str, &str)] = &[
    ("uk", "GB"),
    ("u.k.", "GB"),
    ("britain", "GB"),
    ("great britain", "GB"),
    ("england", "GB"),
    ("scotland", "GB"),
    ("wales", "GB"),
    ("northern ireland", "GB"),
    ("usa", "US"),
    ("u.s.", "US"),
    ("u.s.a.", "US"),
    ("america", "US"),
    ("united states of america", "US"),
    ("korea", "KR"),
    ("russia", "RU"),
    ("russian federation", "RU"),
    ("czech republic", "CZ"),
    ("holland", "NL"),
    ("turkey", "TR"),
    ("ivory coast", "CI"),
    ("cote d'ivoire", "CI"),
    ("cape verde", "CV"),
    ("cabo verde", "CV"),
    ("swaziland", "SZ"),
    ("vatican", "VA"),
    ("holy see", "VA"),
    ("us virgin islands", "VI"),
    ("dr congo", "CD"),
    ("democratic republic of the congo", "CD"),
    ("congo kinshasa", "CD"),
    ("republic of the congo", "CG"),
    ("congo brazzaville", "CG"),
    ("netherlands antilles", "BQ"),
    ("caribbean netherlands", "BQ"),
];

const COUNTRIES: &[Country] = &[
    Country {
        code: "AD",
        name: "Andorra",
    },
    Country {
        code: "AG",
        name: "Antigua and Barbuda",
    },
    Country {
        code: "AI",
        name: "Anguilla",
    },
    Country {
        code: "AL",
        name: "Albania",
    },
    Country {
        code: "AM",
        name: "Armenia",
    },
    Country {
        code: "AO",
        name: "Angola",
    },
    Country {
        code: "AR",
        name: "Argentina",
    },
    Country {
        code: "AT",
        name: "Austria",
    },
    Country {
        code: "AU",
        name: "Australia",
    },
    Country {
        code: "AW",
        name: "Aruba",
    },
    Country {
        code: "AX",
        name: "Åland Islands",
    },
    Country {
        code: "BA",
        name: "Bosnia and Herzegovina",
    },
    Country {
        code: "BB",
        name: "Barbados",
    },
    Country {
        code: "BD",
        name: "Bangladesh",
    },
    Country {
        code: "BE",
        name: "Belgium",
    },
    Country {
        code: "BF",
        name: "Burkina Faso",
    },
    Country {
        code: "BG",
        name: "Bulgaria",
    },
    Country {
        code: "BH",
        name: "Bahrain",
    },
    Country {
        code: "BI",
        name: "Burundi",
    },
    Country {
        code: "BJ",
        name: "Benin",
    },
    Country {
        code: "BL",
        name: "Saint Barthélemy",
    },
    Country {
        code: "BM",
        name: "Bermuda",
    },
    Country {
        code: "BO",
        name: "Bolivia",
    },
    Country {
        code: "BQ",
        name: "Caribbean Netherlands",
    },
    Country {
        code: "BR",
        name: "Brazil",
    },
    Country {
        code: "BS",
        name: "Bahamas",
    },
    Country {
        code: "BW",
        name: "Botswana",
    },
    Country {
        code: "BY",
        name: "Belarus",
    },
    Country {
        code: "BZ",
        name: "Belize",
    },
    Country {
        code: "CA",
        name: "Canada",
    },
    Country {
        code: "CC",
        name: "Cocos (Keeling) Islands",
    },
    Country {
        code: "CD",
        name: "DR Congo",
    },
    Country {
        code: "CF",
        name: "Central African Republic",
    },
    Country {
        code: "CG",
        name: "Congo",
    },
    Country {
        code: "CH",
        name: "Switzerland",
    },
    Country {
        code: "CI",
        name: "Ivory Coast",
    },
    Country {
        code: "CK",
        name: "Cook Islands",
    },
    Country {
        code: "CL",
        name: "Chile",
    },
    Country {
        code: "CM",
        name: "Cameroon",
    },
    Country {
        code: "CN",
        name: "China",
    },
    Country {
        code: "CO",
        name: "Colombia",
    },
    Country {
        code: "CR",
        name: "Costa Rica",
    },
    Country {
        code: "CU",
        name: "Cuba",
    },
    Country {
        code: "CV",
        name: "Cape Verde",
    },
    Country {
        code: "CW",
        name: "Curaçao",
    },
    Country {
        code: "CX",
        name: "Christmas Island",
    },
    Country {
        code: "CY",
        name: "Cyprus",
    },
    Country {
        code: "CZ",
        name: "Czechia",
    },
    Country {
        code: "DE",
        name: "Germany",
    },
    Country {
        code: "DJ",
        name: "Djibouti",
    },
    Country {
        code: "DK",
        name: "Denmark",
    },
    Country {
        code: "DM",
        name: "Dominica",
    },
    Country {
        code: "DO",
        name: "Dominican Republic",
    },
    Country {
        code: "DZ",
        name: "Algeria",
    },
    Country {
        code: "EC",
        name: "Ecuador",
    },
    Country {
        code: "EE",
        name: "Estonia",
    },
    Country {
        code: "EG",
        name: "Egypt",
    },
    Country {
        code: "ER",
        name: "Eritrea",
    },
    Country {
        code: "ES",
        name: "Spain",
    },
    Country {
        code: "ET",
        name: "Ethiopia",
    },
    Country {
        code: "FI",
        name: "Finland",
    },
    Country {
        code: "FK",
        name: "Falkland Islands",
    },
    Country {
        code: "FM",
        name: "Micronesia",
    },
    Country {
        code: "FO",
        name: "Faroe Islands",
    },
    Country {
        code: "FR",
        name: "France",
    },
    Country {
        code: "GA",
        name: "Gabon",
    },
    Country {
        code: "GB",
        name: "United Kingdom",
    },
    Country {
        code: "GD",
        name: "Grenada",
    },
    Country {
        code: "GE",
        name: "Georgia",
    },
    Country {
        code: "GF",
        name: "French Guiana",
    },
    Country {
        code: "GG",
        name: "Guernsey",
    },
    Country {
        code: "GH",
        name: "Ghana",
    },
    Country {
        code: "GI",
        name: "Gibraltar",
    },
    Country {
        code: "GL",
        name: "Greenland",
    },
    Country {
        code: "GM",
        name: "Gambia",
    },
    Country {
        code: "GN",
        name: "Guinea",
    },
    Country {
        code: "GP",
        name: "Guadeloupe",
    },
    Country {
        code: "GQ",
        name: "Equatorial Guinea",
    },
    Country {
        code: "GR",
        name: "Greece",
    },
    Country {
        code: "GT",
        name: "Guatemala",
    },
    Country {
        code: "GW",
        name: "Guinea-Bissau",
    },
    Country {
        code: "GY",
        name: "Guyana",
    },
    Country {
        code: "HK",
        name: "Hong Kong",
    },
    Country {
        code: "HN",
        name: "Honduras",
    },
    Country {
        code: "HR",
        name: "Croatia",
    },
    Country {
        code: "HT",
        name: "Haiti",
    },
    Country {
        code: "HU",
        name: "Hungary",
    },
    Country {
        code: "ID",
        name: "Indonesia",
    },
    Country {
        code: "IE",
        name: "Ireland",
    },
    Country {
        code: "IM",
        name: "Isle of Man",
    },
    Country {
        code: "IQ",
        name: "Iraq",
    },
    Country {
        code: "IS",
        name: "Iceland",
    },
    Country {
        code: "IT",
        name: "Italy",
    },
    Country {
        code: "JE",
        name: "Jersey",
    },
    Country {
        code: "JM",
        name: "Jamaica",
    },
    Country {
        code: "JP",
        name: "Japan",
    },
    Country {
        code: "KE",
        name: "Kenya",
    },
    Country {
        code: "KH",
        name: "Cambodia",
    },
    Country {
        code: "KI",
        name: "Kiribati",
    },
    Country {
        code: "KM",
        name: "Comoros",
    },
    Country {
        code: "KN",
        name: "Saint Kitts and Nevis",
    },
    Country {
        code: "KR",
        name: "South Korea",
    },
    Country {
        code: "KY",
        name: "Cayman Islands",
    },
    Country {
        code: "KZ",
        name: "Kazakhstan",
    },
    Country {
        code: "LC",
        name: "Saint Lucia",
    },
    Country {
        code: "LI",
        name: "Liechtenstein",
    },
    Country {
        code: "LR",
        name: "Liberia",
    },
    Country {
        code: "LS",
        name: "Lesotho",
    },
    Country {
        code: "LT",
        name: "Lithuania",
    },
    Country {
        code: "LU",
        name: "Luxembourg",
    },
    Country {
        code: "LV",
        name: "Latvia",
    },
    Country {
        code: "LY",
        name: "Libya",
    },
    Country {
        code: "MA",
        name: "Morocco",
    },
    Country {
        code: "MC",
        name: "Monaco",
    },
    Country {
        code: "MD",
        name: "Moldova",
    },
    Country {
        code: "ME",
        name: "Montenegro",
    },
    Country {
        code: "MF",
        name: "Saint Martin",
    },
    Country {
        code: "MG",
        name: "Madagascar",
    },
    Country {
        code: "MH",
        name: "Marshall Islands",
    },
    Country {
        code: "MK",
        name: "North Macedonia",
    },
    Country {
        code: "ML",
        name: "Mali",
    },
    Country {
        code: "MN",
        name: "Mongolia",
    },
    Country {
        code: "MP",
        name: "Northern Mariana Islands",
    },
    Country {
        code: "MQ",
        name: "Martinique",
    },
    Country {
        code: "MR",
        name: "Mauritania",
    },
    Country {
        code: "MS",
        name: "Montserrat",
    },
    Country {
        code: "MT",
        name: "Malta",
    },
    Country {
        code: "MW",
        name: "Malawi",
    },
    Country {
        code: "MX",
        name: "Mexico",
    },
    Country {
        code: "MZ",
        name: "Mozambique",
    },
    Country {
        code: "NA",
        name: "Namibia",
    },
    Country {
        code: "NC",
        name: "New Caledonia",
    },
    Country {
        code: "NE",
        name: "Niger",
    },
    Country {
        code: "NF",
        name: "Norfolk Island",
    },
    Country {
        code: "NG",
        name: "Nigeria",
    },
    Country {
        code: "NI",
        name: "Nicaragua",
    },
    Country {
        code: "NL",
        name: "Netherlands",
    },
    Country {
        code: "NO",
        name: "Norway",
    },
    Country {
        code: "NR",
        name: "Nauru",
    },
    Country {
        code: "NU",
        name: "Niue",
    },
    Country {
        code: "NZ",
        name: "New Zealand",
    },
    Country {
        code: "PA",
        name: "Panama",
    },
    Country {
        code: "PE",
        name: "Peru",
    },
    Country {
        code: "PF",
        name: "French Polynesia",
    },
    Country {
        code: "PG",
        name: "Papua New Guinea",
    },
    Country {
        code: "PH",
        name: "Philippines",
    },
    Country {
        code: "PL",
        name: "Poland",
    },
    Country {
        code: "PM",
        name: "Saint Pierre and Miquelon",
    },
    Country {
        code: "PN",
        name: "Pitcairn Islands",
    },
    Country {
        code: "PR",
        name: "Puerto Rico",
    },
    Country {
        code: "PT",
        name: "Portugal",
    },
    Country {
        code: "PW",
        name: "Palau",
    },
    Country {
        code: "PY",
        name: "Paraguay",
    },
    Country {
        code: "RO",
        name: "Romania",
    },
    Country {
        code: "RS",
        name: "Serbia",
    },
    Country {
        code: "RU",
        name: "Russia",
    },
    Country {
        code: "RW",
        name: "Rwanda",
    },
    Country {
        code: "SB",
        name: "Solomon Islands",
    },
    Country {
        code: "SC",
        name: "Seychelles",
    },
    Country {
        code: "SD",
        name: "Sudan",
    },
    Country {
        code: "SE",
        name: "Sweden",
    },
    Country {
        code: "SG",
        name: "Singapore",
    },
    Country {
        code: "SH",
        name: "Saint Helena, Ascension and Tristan da Cunha",
    },
    Country {
        code: "SI",
        name: "Slovenia",
    },
    Country {
        code: "SJ",
        name: "Svalbard and Jan Mayen",
    },
    Country {
        code: "SK",
        name: "Slovakia",
    },
    Country {
        code: "SL",
        name: "Sierra Leone",
    },
    Country {
        code: "SM",
        name: "San Marino",
    },
    Country {
        code: "SN",
        name: "Senegal",
    },
    Country {
        code: "SO",
        name: "Somalia",
    },
    Country {
        code: "SR",
        name: "Suriname",
    },
    Country {
        code: "SS",
        name: "South Sudan",
    },
    Country {
        code: "ST",
        name: "São Tomé and Príncipe",
    },
    Country {
        code: "SV",
        name: "El Salvador",
    },
    Country {
        code: "SX",
        name: "Sint Maarten",
    },
    Country {
        code: "SY",
        name: "Syria",
    },
    Country {
        code: "SZ",
        name: "Eswatini",
    },
    Country {
        code: "TC",
        name: "Turks and Caicos Islands",
    },
    Country {
        code: "TD",
        name: "Chad",
    },
    Country {
        code: "TG",
        name: "Togo",
    },
    Country {
        code: "TK",
        name: "Tokelau",
    },
    Country {
        code: "TN",
        name: "Tunisia",
    },
    Country {
        code: "TO",
        name: "Tonga",
    },
    Country {
        code: "TR",
        name: "Türkiye",
    },
    Country {
        code: "TT",
        name: "Trinidad and Tobago",
    },
    Country {
        code: "TV",
        name: "Tuvalu",
    },
    Country {
        code: "TZ",
        name: "Tanzania",
    },
    Country {
        code: "UA",
        name: "Ukraine",
    },
    Country {
        code: "UG",
        name: "Uganda",
    },
    Country {
        code: "US",
        name: "United States",
    },
    Country {
        code: "UY",
        name: "Uruguay",
    },
    Country {
        code: "VA",
        name: "Vatican City",
    },
    Country {
        code: "VC",
        name: "Saint Vincent and the Grenadines",
    },
    Country {
        code: "VE",
        name: "Venezuela",
    },
    Country {
        code: "VG",
        name: "British Virgin Islands",
    },
    Country {
        code: "VI",
        name: "United States Virgin Islands",
    },
    Country {
        code: "VN",
        name: "Vietnam",
    },
    Country {
        code: "VU",
        name: "Vanuatu",
    },
    Country {
        code: "WF",
        name: "Wallis and Futuna",
    },
    Country {
        code: "WS",
        name: "Samoa",
    },
    Country {
        code: "YE",
        name: "Yemen",
    },
    Country {
        code: "ZA",
        name: "South Africa",
    },
    Country {
        code: "ZM",
        name: "Zambia",
    },
    Country {
        code: "ZW",
        name: "Zimbabwe",
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn parses_holiday_queries() {
        assert_eq!(parse_query("next bank holiday"), Some(HolidayScope::Local));
        assert_eq!(parse_query("  Next   Holiday "), Some(HolidayScope::Local));
        assert_eq!(
            parse_query("holidays in Japan"),
            Some(HolidayScope::Country("Japan".to_owned()))
        );
        assert_eq!(
            parse_query("public holidays in São Paulo"),
            Some(HolidayScope::Country("São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("next bank holiday in the UK"),
            Some(HolidayScope::Country("the UK".to_owned()))
        );
        assert_eq!(
            parse_query("holidays Japan"),
            Some(HolidayScope::Country("Japan".to_owned()))
        );
        assert_eq!(
            parse_query("holidays AT"),
            Some(HolidayScope::Country("AT".to_owned()))
        );
        assert_eq!(
            parse_query("public holidays São Paulo?"),
            Some(HolidayScope::Country("São Paulo".to_owned()))
        );
        assert_eq!(
            parse_query("next bank holiday Japan"),
            Some(HolidayScope::Country("Japan".to_owned()))
        );
        assert_eq!(
            parse_query("bank holiday tomorrow"),
            Some(HolidayScope::Country("tomorrow".to_owned()))
        );
        assert_eq!(parse_query("holidays in"), None);
        assert_eq!(parse_query("holidays"), None);
        assert_eq!(parse_query("holidaymaker Japan"), None);
    }

    #[test]
    fn resolves_country_names_codes_aliases_and_accents() {
        assert_eq!(resolve_country("Japan").unwrap().code, "JP");
        assert_eq!(resolve_country("  japan ").unwrap().code, "JP");
        assert_eq!(resolve_country("jp").unwrap().code, "JP");
        assert_eq!(resolve_country("AT").unwrap().code, "AT");
        assert_eq!(resolve_country("UK").unwrap().code, "GB");
        assert_eq!(resolve_country("United Kingdom").unwrap().code, "GB");
        assert_eq!(resolve_country("USA").unwrap().code, "US");
        assert_eq!(resolve_country("the United States").unwrap().code, "US");
        assert_eq!(resolve_country("Türkiye").unwrap().code, "TR");
        assert_eq!(resolve_country("turkey").unwrap().code, "TR");
        assert_eq!(resolve_country("curacao").unwrap().code, "CW");
        assert_eq!(resolve_country("Aland Islands").unwrap().code, "AX");
        assert_eq!(resolve_country("Côte d'Ivoire").unwrap().code, "CI");
        assert_eq!(resolve_country("Guinea-Bissau").unwrap().code, "GW");
        assert_eq!(resolve_country("South Korea").unwrap().code, "KR");
        assert!(country_prefix_plausible("jap"));
        assert!(country_prefix_plausible("south k"));
        assert!(!country_prefix_plausible("zzz"));
        assert_eq!(resolve_country("Atlantis"), None);
        assert_eq!(country_for_code("gb").unwrap().name, "United Kingdom");
        assert_eq!(country_for_code("ZZ"), None);
    }

    #[test]
    fn picks_next_holiday_and_formats_relative_day() {
        let country = country_for_code("GB").unwrap();
        let raw = r#"[
            {"date":"2026-12-25","name":"Christmas Day","localName":"Christmas Day","countryCode":"GB"},
            {"date":"2026-12-28","name":"St. Stephen's Day","localName":"Boxing Day","countryCode":"GB"},
            {"date":"2026-01-01","name":"Old Holiday","countryCode":"GB"}
        ]"#;
        let res =
            parse_next_holiday("next bank holiday", country, raw, date(2026, 12, 20)).unwrap();
        assert_eq!(res.module, EvalModule::Holiday);
        assert_eq!(res.formatted_output, "25 Dec 2026 · Christmas Day");
        assert_eq!(
            res.normalized_expression,
            "United Kingdom · Friday · in 5 days"
        );
        assert_eq!(
            res.copy_value,
            "United Kingdom: 25 Dec 2026 · Christmas Day"
        );

        let today =
            parse_next_holiday("next bank holiday", country, raw, date(2026, 12, 25)).unwrap();
        assert!(today.normalized_expression.ends_with(" · today"));
        let tomorrow =
            parse_next_holiday("next bank holiday", country, raw, date(2026, 12, 24)).unwrap();
        assert!(tomorrow.normalized_expression.ends_with(" · tomorrow"));
    }

    #[test]
    fn holidays_rejects_empty_or_invalid_payloads() {
        let country = country_for_code("JP").unwrap();
        assert!(
            parse_next_holiday("holidays in Japan", country, "[]", date(2026, 12, 20)).is_err()
        );
        assert!(
            parse_next_holiday(
                "holidays in Japan",
                country,
                r#"[{"date":"2020-01-01","name":"Past"}]"#,
                date(2026, 12, 20)
            )
            .is_err()
        );
        assert!(
            parse_next_holiday("holidays in Japan", country, "{}", date(2026, 12, 20)).is_err()
        );
        assert!(
            parse_next_holiday("holidays in Japan", country, "nope", date(2026, 12, 20)).is_err()
        );
    }
}
