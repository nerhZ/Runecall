//! Pre-emptive autocomplete predictions for evaluation engine commands.
//!
//! Surfaces up to 2 compact suggestions when the user types a partial eval keyword (for example
//! `wea` -> `weather`, `con` -> `contrast <fg> on <bg>`, `tim` -> `time in <city>`).

use crate::eval::{EngineConfig, EngineContext, EvalModule};

pub struct EvalPrediction {
    pub module: EvalModule,
    /// Display title shown on the suggestion row (prefix-highlighted as the user types).
    pub title: String,
    /// Text inserted into the search bar when accepted.
    pub fill: String,
    /// Short description (or live preview for zero-arg date/time keywords).
    pub subtitle: String,
    /// Exact prefix-match strength (higher ranks first).
    pub score: f32,
}

/// Detailed prediction result for search callers that need to distinguish typo-origin hints.
pub struct EvalSuggestions {
    pub predictions: Vec<EvalPrediction>,
    pub prefer_top: bool,
    /// True when the suggestions came from typo tolerance rather than a prefix/partial match.
    pub typo: bool,
}

struct Template {
    module: EvalModule,
    /// Lowercase prefix matched against user input.
    trigger: &'static str,
    /// Minimum typed characters before showing this suggestion.
    min_chars: usize,
    title: &'static str,
    fill: &'static str,
    subtitle: &'static str,
    /// If true, evaluate `fill` synchronously to show a live preview value in the subtitle.
    live_preview: bool,
    /// Lower priority than strong app matches when the query is very short.
    prefer_top: bool,
    enabled: fn(&EngineConfig) -> bool,
}

const fn always(_: &EngineConfig) -> bool {
    true
}
const fn weather_on(c: &EngineConfig) -> bool {
    c.enable_weather
}
const fn travel_on(c: &EngineConfig) -> bool {
    c.enable_travel_time
}
const fn color_on(c: &EngineConfig) -> bool {
    c.enable_color_conversion
}
const fn sun_on(c: &EngineConfig) -> bool {
    c.enable_sun
}
const fn air_on(c: &EngineConfig) -> bool {
    c.enable_air_quality
}
const fn holidays_on(c: &EngineConfig) -> bool {
    c.enable_holidays
}
const fn dns_on(c: &EngineConfig) -> bool {
    c.enable_dns
}

const TEMPLATES: &[Template] = &[
    // Weather (keyless Open-Meteo).
    Template {
        module: EvalModule::Weather,
        trigger: "weather",
        min_chars: 3,
        title: "weather",
        fill: "weather",
        subtitle: "Local weather forecast (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "weather in",
        min_chars: 3,
        title: "weather in <city>",
        fill: "weather in ",
        subtitle: "Live forecast for any city",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "weather for",
        min_chars: 8,
        title: "weather for <city>",
        fill: "weather for ",
        subtitle: "Live forecast for any city",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "forecast in",
        min_chars: 9,
        title: "forecast in <city>",
        fill: "forecast in ",
        subtitle: "Today's forecast for any city",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "forecast for",
        min_chars: 9,
        title: "forecast for <city>",
        fill: "forecast for ",
        subtitle: "Today's forecast for any city",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    Template {
        module: EvalModule::Weather,
        trigger: "forecast",
        min_chars: 3,
        title: "forecast",
        fill: "forecast",
        subtitle: "Today's weather forecast",
        live_preview: false,
        prefer_top: true,
        enabled: weather_on,
    },
    // Colours & WCAG contrast.
    Template {
        module: EvalModule::Color,
        trigger: "contrast",
        min_chars: 3,
        title: "contrast #fff on #000",
        fill: "contrast ",
        subtitle: "WCAG 2.1 contrast ratio & AAA/AA badge",
        live_preview: false,
        prefer_top: true,
        enabled: color_on,
    },
    // Dates, times & time zones.
    Template {
        module: EvalModule::DateTime,
        trigger: "time in",
        min_chars: 3,
        title: "time in <city, state, or country>",
        fill: "time in ",
        subtitle: "Look up time in Tokyo, Minnesota, London…",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "what is the time in",
        min_chars: 4,
        title: "what is the time in <location>",
        fill: "what is the time in ",
        subtitle: "Natural-language time lookup for any city, state, or country",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "what time is it in",
        min_chars: 4,
        title: "what time is it in <location>",
        fill: "what time is it in ",
        subtitle: "Natural-language time lookup for any city, state, or country",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "time diff",
        min_chars: 3,
        title: "time diff <city>",
        fill: "time diff ",
        subtitle: "Compare local time with another city",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "diff",
        min_chars: 3,
        title: "diff <city>",
        fill: "diff ",
        subtitle: "Time zone difference from local",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "today",
        min_chars: 3,
        title: "today",
        fill: "today",
        subtitle: "Today's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "tomorrow",
        min_chars: 3,
        title: "tomorrow",
        fill: "tomorrow",
        subtitle: "Tomorrow's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "yesterday",
        min_chars: 3,
        title: "yesterday",
        fill: "yesterday",
        subtitle: "Yesterday's date",
        live_preview: true,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "now",
        min_chars: 2,
        title: "now",
        fill: "now",
        subtitle: "Current local time",
        live_preview: true,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "days until",
        min_chars: 3,
        title: "days until <date>",
        fill: "days until ",
        subtitle: "Countdown (e.g. days until 31 Mar)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "workhours in",
        min_chars: 3,
        title: "workhours in <year>",
        fill: "workhours in ",
        subtitle: "Weekday work hours in a year",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "workdays in",
        min_chars: 3,
        title: "workdays in <year>",
        fill: "workdays in ",
        subtitle: "Weekday count in a year",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "age",
        min_chars: 3,
        title: "age <date>",
        fill: "age ",
        subtitle: "Age from a birth date (e.g. age 1990-05-01)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "days since",
        min_chars: 5,
        title: "days since <date>",
        fill: "days since ",
        subtitle: "Days elapsed since a date (e.g. days since 2020-01-01)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "workdays between",
        min_chars: 9,
        title: "workdays between <start> and <end>",
        fill: "workdays between ",
        subtitle: "Count weekdays between two dates",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "remind",
        min_chars: 3,
        title: "remind <HH:MM> <label>",
        fill: "remind ",
        subtitle: "One-shot reminder (e.g. remind 17:00 standup)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "remind daily",
        min_chars: 8,
        title: "remind daily <HH:MM> <label>",
        fill: "remind daily ",
        subtitle: "Repeating reminder every day",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "remind weekdays",
        min_chars: 10,
        title: "remind weekdays <HH:MM> <label>",
        fill: "remind weekdays ",
        subtitle: "Repeating reminder Monday to Friday",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::DateTime,
        trigger: "remind weekly",
        min_chars: 10,
        title: "remind weekly <weekday> <HH:MM> <label>",
        fill: "remind weekly ",
        subtitle: "Repeating reminder on a weekday",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    // Math natural language.
    Template {
        module: EvalModule::Math,
        trigger: "square root of",
        min_chars: 3,
        title: "square root of <n>",
        fill: "square root of ",
        subtitle: "Compute √n (e.g. square root of 625)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Math,
        trigger: "cube root of",
        min_chars: 3,
        title: "cube root of <n>",
        fill: "cube root of ",
        subtitle: "Compute ∛n (e.g. cube root of 27)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Math,
        trigger: "percentage difference between",
        min_chars: 3,
        title: "percentage difference between <a> and <b>",
        fill: "percentage difference between ",
        subtitle: "Compare two values as a percentage",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    // Travel time (keyless Nominatim + OSRM).
    Template {
        module: EvalModule::Travel,
        trigger: "travel time from",
        min_chars: 3,
        title: "travel time from <a> to <b>",
        fill: "travel time from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "travel from",
        min_chars: 7,
        title: "travel from <a> to <b>",
        fill: "travel from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "drive time from",
        min_chars: 8,
        title: "drive time from <a> to <b>",
        fill: "drive time from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "drive from",
        min_chars: 3,
        title: "drive from <a> to <b>",
        fill: "drive from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "route from",
        min_chars: 5,
        title: "route from <a> to <b>",
        fill: "route from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "distance from",
        min_chars: 3,
        title: "distance from <a> to <b>",
        fill: "distance from ",
        subtitle: "Driving distance & route ETA",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    Template {
        module: EvalModule::Travel,
        trigger: "directions from",
        min_chars: 8,
        title: "directions from <a> to <b>",
        fill: "directions from ",
        subtitle: "Driving ETA & distance with Maps link",
        live_preview: false,
        prefer_top: true,
        enabled: travel_on,
    },
    // Sunrise, sunset, and golden hour (keyless Open-Meteo).
    Template {
        module: EvalModule::Sun,
        trigger: "sunrise",
        min_chars: 3,
        title: "sunrise",
        fill: "sunrise",
        subtitle: "Local sunrise time (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "sunrise in",
        min_chars: 3,
        title: "sunrise in <city>",
        fill: "sunrise in ",
        subtitle: "Sunrise time for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "sunrise for",
        min_chars: 8,
        title: "sunrise for <city>",
        fill: "sunrise for ",
        subtitle: "Sunrise time for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "sunset",
        min_chars: 3,
        title: "sunset",
        fill: "sunset",
        subtitle: "Local sunset time (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "sunset in",
        min_chars: 3,
        title: "sunset in <city>",
        fill: "sunset in ",
        subtitle: "Sunset time for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "sunset for",
        min_chars: 7,
        title: "sunset for <city>",
        fill: "sunset for ",
        subtitle: "Sunset time for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "golden hour",
        min_chars: 3,
        title: "golden hour",
        fill: "golden hour",
        subtitle: "Local golden hour windows (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "golden hour in",
        min_chars: 3,
        title: "golden hour in <city>",
        fill: "golden hour in ",
        subtitle: "Golden hour windows for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    Template {
        module: EvalModule::Sun,
        trigger: "golden hour for",
        min_chars: 12,
        title: "golden hour for <city>",
        fill: "golden hour for ",
        subtitle: "Golden hour windows for any city",
        live_preview: false,
        prefer_top: true,
        enabled: sun_on,
    },
    // Air quality and UV index (keyless Open-Meteo).
    Template {
        module: EvalModule::AirQuality,
        trigger: "aqi",
        min_chars: 2,
        title: "aqi",
        fill: "aqi",
        subtitle: "Local air quality index (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::AirQuality,
        trigger: "aqi in",
        min_chars: 2,
        title: "aqi in <city>",
        fill: "aqi in ",
        subtitle: "Air quality for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::AirQuality,
        trigger: "aqi for",
        min_chars: 4,
        title: "aqi for <city>",
        fill: "aqi for ",
        subtitle: "Air quality for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::AirQuality,
        trigger: "air quality",
        min_chars: 3,
        title: "air quality",
        fill: "air quality",
        subtitle: "Local air quality index (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::AirQuality,
        trigger: "air quality in",
        min_chars: 3,
        title: "air quality in <city>",
        fill: "air quality in ",
        subtitle: "Air quality for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::AirQuality,
        trigger: "air quality for",
        min_chars: 12,
        title: "air quality for <city>",
        fill: "air quality for ",
        subtitle: "Air quality for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv",
        min_chars: 2,
        title: "uv",
        fill: "uv",
        subtitle: "Local UV index (auto-located)",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv in",
        min_chars: 2,
        title: "uv in <city>",
        fill: "uv in ",
        subtitle: "UV index for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv for",
        min_chars: 4,
        title: "uv for <city>",
        fill: "uv for ",
        subtitle: "UV index for any city",
        live_preview: false,
        prefer_top: true,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv index in",
        min_chars: 10,
        title: "uv index in <city>",
        fill: "uv index in ",
        subtitle: "UV index for any city",
        live_preview: false,
        prefer_top: false,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv index for",
        min_chars: 11,
        title: "uv index for <city>",
        fill: "uv index for ",
        subtitle: "UV index for any city",
        live_preview: false,
        prefer_top: false,
        enabled: air_on,
    },
    Template {
        module: EvalModule::Uv,
        trigger: "uv index",
        min_chars: 2,
        title: "uv index",
        fill: "uv index",
        subtitle: "Local UV index (auto-located)",
        live_preview: false,
        prefer_top: false,
        enabled: air_on,
    },
    // Public holidays (keyless Nager.Date).
    Template {
        module: EvalModule::Holiday,
        trigger: "next bank holiday",
        min_chars: 3,
        title: "next bank holiday",
        fill: "next bank holiday",
        subtitle: "Your country's next public holiday",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "next bank holiday in",
        min_chars: 17,
        title: "next bank holiday in <country>",
        fill: "next bank holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "next public holiday in",
        min_chars: 19,
        title: "next public holiday in <country>",
        fill: "next public holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "next holiday in",
        min_chars: 13,
        title: "next holiday in <country>",
        fill: "next holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "public holidays in",
        min_chars: 13,
        title: "public holidays in <country>",
        fill: "public holidays in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "bank holidays in",
        min_chars: 11,
        title: "bank holidays in <country>",
        fill: "bank holidays in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "public holidays for",
        min_chars: 14,
        title: "public holidays for <country>",
        fill: "public holidays for ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "bank holidays for",
        min_chars: 12,
        title: "bank holidays for <country>",
        fill: "bank holidays for ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "holidays in",
        min_chars: 3,
        title: "holidays in <country>",
        fill: "holidays in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "holidays for",
        min_chars: 8,
        title: "holidays for <country>",
        fill: "holidays for ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "public holiday in",
        min_chars: 12,
        title: "public holiday in <country>",
        fill: "public holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "bank holiday in",
        min_chars: 10,
        title: "bank holiday in <country>",
        fill: "bank holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    Template {
        module: EvalModule::Holiday,
        trigger: "holiday in",
        min_chars: 8,
        title: "holiday in <country>",
        fill: "holiday in ",
        subtitle: "Upcoming public holidays by country",
        live_preview: false,
        prefer_top: true,
        enabled: holidays_on,
    },
    // DNS lookup (keyless Google Public DNS).
    Template {
        module: EvalModule::Dns,
        trigger: "dns",
        min_chars: 2,
        title: "dns <domain>",
        fill: "dns ",
        subtitle: "A record lookup via Google Public DNS",
        live_preview: false,
        prefer_top: true,
        enabled: dns_on,
    },
    // System status cards (battery, disks, uptime, local IP).
    Template {
        module: EvalModule::System,
        trigger: "battery",
        min_chars: 3,
        title: "battery",
        fill: "battery",
        subtitle: "Battery level, charging state, and time remaining",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::System,
        trigger: "disk",
        min_chars: 3,
        title: "disk",
        fill: "disk",
        subtitle: "List local drives with free and total space",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::System,
        trigger: "free space",
        min_chars: 3,
        title: "free space",
        fill: "free space",
        subtitle: "List local drives with free and total space",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::System,
        trigger: "uptime",
        min_chars: 3,
        title: "uptime",
        fill: "uptime",
        subtitle: "System uptime and boot time",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::System,
        trigger: "local ip",
        min_chars: 3,
        title: "local ip",
        fill: "local ip",
        subtitle: "Show your local IPv4 address",
        live_preview: false,
        prefer_top: false,
        enabled: always,
    },
    // Randomness & utility generators.
    Template {
        module: EvalModule::Generator,
        trigger: "passphrase",
        min_chars: 3,
        title: "passphrase [words]",
        fill: "passphrase",
        subtitle: "Random word passphrase (default 4 words, 2 to 12)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Generator,
        trigger: "dice",
        min_chars: 2,
        title: "dice [NdM]",
        fill: "dice",
        subtitle: "Roll dice (e.g. dice 2d6 or dice d20)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Generator,
        trigger: "coin",
        min_chars: 2,
        title: "coin flip",
        fill: "coin flip",
        subtitle: "Flip a coin: Heads or Tails",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Generator,
        trigger: "random",
        min_chars: 2,
        title: "random <min>-<max>",
        fill: "random ",
        subtitle: "Random whole number in a range (e.g. random 1-100)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Generator,
        trigger: "pick",
        min_chars: 2,
        title: "pick <option> <option> ...",
        fill: "pick ",
        subtitle: "Pick one option at random (e.g. pick tea coffee water)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    // Developer one-liners.
    Template {
        module: EvalModule::Dev,
        trigger: "inspect",
        min_chars: 3,
        title: "inspect <url>",
        fill: "inspect ",
        subtitle: "Break down a URL: scheme, host, path, and query params",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "base64",
        min_chars: 3,
        title: "base64 <text>",
        fill: "base64 ",
        subtitle: "Encode text as Base64 (base64 decode ... to decode)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "base64 decode",
        min_chars: 8,
        title: "base64 decode <text>",
        fill: "base64 decode ",
        subtitle: "Decode Base64 text to UTF-8",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "base64 encode",
        min_chars: 8,
        title: "base64 encode <text>",
        fill: "base64 encode ",
        subtitle: "Encode text as Base64",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "unbase64",
        min_chars: 3,
        title: "unbase64 <text>",
        fill: "unbase64 ",
        subtitle: "Decode Base64 text to UTF-8",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "urlencode",
        min_chars: 3,
        title: "urlencode <text>",
        fill: "urlencode ",
        subtitle: "Percent-encode text (urldecode ... to decode)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "url encode",
        min_chars: 5,
        title: "url encode <text>",
        fill: "url encode ",
        subtitle: "Percent-encode text",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "urldecode",
        min_chars: 3,
        title: "urldecode <text>",
        fill: "urldecode ",
        subtitle: "Percent-decode text",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "url decode",
        min_chars: 5,
        title: "url decode <text>",
        fill: "url decode ",
        subtitle: "Percent-decode text",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "jwt",
        min_chars: 3,
        title: "jwt <token>",
        fill: "jwt ",
        subtitle: "Decode JWT header + payload (signature not verified)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "json",
        min_chars: 3,
        title: "json <text>",
        fill: "json ",
        subtitle: "Pretty-print JSON (json minify ... to compact)",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "json minify",
        min_chars: 6,
        title: "json minify <text>",
        fill: "json minify ",
        subtitle: "Minify JSON by removing whitespace",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "unicode",
        min_chars: 3,
        title: "unicode <code or name>",
        fill: "unicode ",
        subtitle: "Unicode character, UTF-8 bytes, and HTML entities",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
    Template {
        module: EvalModule::Dev,
        trigger: "roman",
        min_chars: 3,
        title: "roman <number or numeral>",
        fill: "roman ",
        subtitle: "Convert between numbers and Roman numerals",
        live_preview: false,
        prefer_top: true,
        enabled: always,
    },
];

/// Return up to 2 pre-emptive eval command suggestions matching a partial or nearly typed query.
///
/// Incomplete prefixes and argument-taking keywords that are typed exactly (`time in`, `base64`)
/// still return a suggestion because they are waiting for input. Complete standalone keywords are
/// skipped when they exactly match, since `evaluate()` / `live::detect_intent()` handles them.
/// When no prefix matches, bounded omission/transposition typo matching catches near spellings.
#[cfg(test)]
pub fn suggest(raw_query: &str, ctx: &EngineContext<'_>) -> (Vec<EvalPrediction>, bool) {
    let suggestions = suggest_detailed(raw_query, ctx);
    (suggestions.predictions, suggestions.prefer_top)
}

/// Like [`suggest`], also reporting whether the matches came from typo tolerance.
#[cfg(test)]
pub fn suggest_detailed(raw_query: &str, ctx: &EngineContext<'_>) -> EvalSuggestions {
    suggest_detailed_with_typo(raw_query, ctx, true)
}

/// Like [`suggest_detailed`], allowing callers to skip the bounded typo search when a strong
/// local match already suppresses typo-origin hints.
pub fn suggest_detailed_with_typo(
    raw_query: &str,
    ctx: &EngineContext<'_>,
    allow_typo: bool,
) -> EvalSuggestions {
    let trimmed = raw_query.trim();
    if trimmed.is_empty() || trimmed.starts_with('=') {
        return EvalSuggestions {
            predictions: Vec::new(),
            prefer_top: false,
            typo: false,
        };
    }
    let lower = trimmed.to_ascii_lowercase();
    let query_chars = lower.chars().count();
    let mut matches: Vec<(&Template, f32)> = Vec::new();
    for tpl in TEMPLATES {
        if !(tpl.enabled)(ctx.config) {
            continue;
        }
        if query_chars < tpl.min_chars {
            continue;
        }
        let exact = lower == tpl.trigger || lower == tpl.fill.trim_end();
        if exact {
            // Standalone keywords are handled directly by the evaluator/live lookup. Keywords
            // whose fill ends with a space still need an argument, so keep suggesting them.
            if !tpl.fill.ends_with(' ') {
                continue;
            }
            let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
            matches.push((tpl, 1.0 + boost));
        } else if tpl.trigger.starts_with(&lower) {
            let ratio = query_chars as f32 / tpl.trigger.chars().count().max(1) as f32;
            let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
            matches.push((tpl, ratio + boost));
        }
    }
    // Keep argument-taking hints visible while the user is still typing the argument. Pick the
    // most specific matching template so `base64 decode xyz` does not also show generic `base64`.
    if matches.is_empty() {
        let mut partial: Vec<(&Template, usize)> = Vec::new();
        for tpl in TEMPLATES {
            if !(tpl.enabled)(ctx.config) || !tpl.fill.ends_with(' ') {
                continue;
            }
            let Some(rest) = lower.strip_prefix(tpl.fill) else {
                continue;
            };
            if rest.trim().is_empty() {
                continue;
            }
            partial.push((tpl, tpl.fill.chars().count()));
        }
        if let Some(max_len) = partial.iter().map(|(_, len)| *len).max() {
            for (tpl, len) in partial {
                if len == max_len {
                    let boost = if tpl.prefer_top { 0.1 } else { 0.0 };
                    matches.push((tpl, 1.0 + boost));
                }
            }
        }
    }
    // Typo tolerance only fills in when no prefix/exact-incomplete suggestion matched, and is
    // capped in query length so long argument text stays on exact/partial matching.
    let mut typo = false;
    if allow_typo && matches.is_empty() && (4..=28).contains(&query_chars) {
        for tpl in TEMPLATES {
            if !(tpl.enabled)(ctx.config) {
                continue;
            }
            if lower == tpl.trigger || lower == tpl.fill.trim_end() {
                continue;
            }
            let trigger_chars = tpl.trigger.chars().count();
            if trigger_chars < 4 {
                continue;
            }
            let max_len = query_chars.max(trigger_chars);
            let limit = if max_len >= 10 { 2 } else { 1 };
            if let Some(distance) = near_typo_distance(&lower, tpl.trigger, limit) {
                let similarity = 1.0 - distance as f32 / max_len as f32;
                let boost = if tpl.prefer_top { 0.05 } else { 0.0 };
                matches.push((tpl, similarity + boost));
                typo = true;
            }
        }
    }
    if matches.is_empty() {
        return EvalSuggestions {
            predictions: Vec::new(),
            prefer_top: false,
            typo: false,
        };
    }
    matches.sort_by(|a, b| b.1.total_cmp(&a.1));
    matches.truncate(2);
    let prefer_top = matches[0].0.prefer_top;
    let predictions = matches
        .into_iter()
        .map(|(tpl, score)| {
            let subtitle = if tpl.live_preview
                && let Some(preview) = crate::eval::evaluate(tpl.fill, ctx)
            {
                preview.formatted_output
            } else {
                tpl.subtitle.to_owned()
            };
            EvalPrediction {
                module: tpl.module,
                title: tpl.title.to_owned(),
                fill: tpl.fill.to_owned(),
                subtitle,
                score,
            }
        })
        .collect();
    EvalSuggestions {
        predictions,
        prefer_top,
        typo,
    }
}

/// Distance for likely typos only: vowel/whitespace/repeated-letter omissions or adjacent swaps,
/// starting with the same character as the trigger. Substitutions and inserted extra characters
/// are rejected so ordinary words do not hijack real search matches.
fn near_typo_distance(query: &str, trigger: &str, limit: usize) -> Option<usize> {
    let first_query = query.chars().next()?;
    let first_trigger = trigger.chars().next()?;
    if first_query != first_trigger {
        return None;
    }
    let query_len = query.chars().count();
    let trigger_len = trigger.chars().count();
    if query_len == 0 || query_len > trigger_len || trigger_len - query_len > limit {
        return None;
    }
    let first_word_len = trigger
        .split_whitespace()
        .next()
        .map_or(0, |word| word.chars().count());
    const STACK_CHARS: usize = 32;
    if query_len <= STACK_CHARS && trigger_len <= STACK_CHARS {
        let mut q = ['\0'; STACK_CHARS];
        let mut t = ['\0'; STACK_CHARS];
        for (slot, ch) in q.iter_mut().zip(query.chars()) {
            *slot = ch;
        }
        for (slot, ch) in t.iter_mut().zip(trigger.chars()) {
            *slot = ch;
        }
        near_typo_distance_small(&q[..query_len], &t[..trigger_len], first_word_len, limit)
    } else {
        let q: Vec<char> = query.chars().collect();
        let t: Vec<char> = trigger.chars().collect();
        near_typo_distance_large(&q, &t, first_word_len, limit)
    }
}

fn near_typo_distance_small(
    q: &[char],
    t: &[char],
    first_word_len: usize,
    limit: usize,
) -> Option<usize> {
    const N: usize = 33;
    let inf = limit + 1;
    let mut prev2 = [inf; N];
    let mut prev = [inf; N];
    let mut cur = [inf; N];
    prev[0] = 0;
    for i in 1..=q.len() {
        cur.fill(inf);
        for j in 1..=t.len() {
            let mut best = inf;
            if q[i - 1] == t[j - 1] {
                best = best.min(prev[j - 1]);
            }
            if first_word_len >= 4 && soft_omission(t, j - 1) {
                best = best.min(cur[j - 1].saturating_add(1));
            }
            if i >= 2 && j >= 2 && q[i - 1] == t[j - 2] && q[i - 2] == t[j - 1] {
                best = best.min(prev2[j - 2].saturating_add(1));
            }
            cur[j] = best.min(inf);
        }
        prev2 = prev;
        prev = cur;
    }
    let distance = prev[t.len()];
    (distance <= limit).then_some(distance)
}

fn near_typo_distance_large(
    q: &[char],
    t: &[char],
    first_word_len: usize,
    limit: usize,
) -> Option<usize> {
    let inf = limit + 1;
    let width = t.len() + 1;
    let mut prev2 = vec![inf; width];
    let mut prev = vec![inf; width];
    let mut cur = vec![inf; width];
    prev[0] = 0;
    for i in 1..=q.len() {
        cur.fill(inf);
        for j in 1..=t.len() {
            let mut best = inf;
            if q[i - 1] == t[j - 1] {
                best = best.min(prev[j - 1]);
            }
            if first_word_len >= 4 && soft_omission(t, j - 1) {
                best = best.min(cur[j - 1].saturating_add(1));
            }
            if i >= 2 && j >= 2 && q[i - 1] == t[j - 2] && q[i - 2] == t[j - 1] {
                best = best.min(prev2[j - 2].saturating_add(1));
            }
            cur[j] = best.min(inf);
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    let distance = prev[t.len()];
    (distance <= limit).then_some(distance)
}

fn soft_omission(chars: &[char], index: usize) -> bool {
    let ch = chars[index];
    ch.is_whitespace()
        || matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u')
        || (index > 0 && chars[index - 1] == ch)
        || (index + 1 < chars.len() && chars[index + 1] == ch)
}

/// Return related follow-up options to display directly underneath an active default `eval_card`
/// (e.g. `weather in <city>` below the local weather card on `wea` / `weather`).
pub fn related_for(
    active: &crate::eval::EvaluationResult,
    config: &EngineConfig,
) -> Vec<EvalPrediction> {
    let lower = active.raw_input.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    match active.module {
        EvalModule::Weather => {
            if config.enable_weather && !lower.contains(" in ") && !lower.contains(" for ") {
                let is_bare = matches!(
                    lower.as_str(),
                    "wea"
                        | "weat"
                        | "weath"
                        | "weathe"
                        | "weather"
                        | "fore"
                        | "forec"
                        | "foreca"
                        | "forecas"
                        | "forecast"
                );
                if is_bare {
                    out.push(EvalPrediction {
                        module: EvalModule::Weather,
                        title: "weather in <city>".to_owned(),
                        fill: "weather in ".to_owned(),
                        subtitle: "Live forecast for any city".to_owned(),
                        score: 1.0,
                    });
                }
            }
        }
        EvalModule::DateTime => match lower.as_str() {
            "time" | "now" | "tim" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time in <location>".to_owned(),
                    fill: "time in ".to_owned(),
                    subtitle: "Look up time in Tokyo, Minnesota, London…".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "time diff <city>".to_owned(),
                    fill: "time diff ".to_owned(),
                    subtitle: "Compare local time with another city".to_owned(),
                    score: 0.9,
                });
            }
            "today" | "tod" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "tomorrow".to_owned(),
                    fill: "tomorrow".to_owned(),
                    subtitle: "Tomorrow's date".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 0.9,
                });
            }
            "tomorrow" | "tom" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "days until <date>".to_owned(),
                    fill: "days until ".to_owned(),
                    subtitle: "Countdown (e.g. days until 31 Mar)".to_owned(),
                    score: 1.0,
                });
            }
            "yesterday" | "yes" => {
                out.push(EvalPrediction {
                    module: EvalModule::DateTime,
                    title: "today".to_owned(),
                    fill: "today".to_owned(),
                    subtitle: "Today's date".to_owned(),
                    score: 1.0,
                });
            }
            _ => {}
        },
        EvalModule::Color => {
            if config.enable_color_conversion
                && !lower.starts_with("contrast ")
                && !lower.contains(" to ")
                && !lower.contains(" in ")
            {
                let raw = active.raw_input.trim();
                out.push(EvalPrediction {
                    module: EvalModule::Color,
                    title: format!("contrast {raw} on #000"),
                    fill: format!("contrast {raw} on "),
                    subtitle: "Check WCAG 2.1 contrast ratio".to_owned(),
                    score: 1.0,
                });
                out.push(EvalPrediction {
                    module: EvalModule::Color,
                    title: format!("{raw} to oklch"),
                    fill: format!("{raw} to oklch"),
                    subtitle: "Convert to perceptually uniform OKLCH".to_owned(),
                    score: 0.9,
                });
            }
        }
        EvalModule::Sun => {
            if config.enable_sun {
                let related: &[(&str, &str)] = match lower.as_str() {
                    "sunrise" | "sun up" => &[
                        ("sunset", "Sunset time for your location"),
                        ("golden hour", "Golden hour windows for your location"),
                    ],
                    "sunset" | "sun down" => &[
                        ("sunrise", "Sunrise time for your location"),
                        ("golden hour", "Golden hour windows for your location"),
                    ],
                    "golden hour" => &[
                        ("sunrise", "Sunrise time for your location"),
                        ("sunset", "Sunset time for your location"),
                    ],
                    _ => &[],
                };
                for (index, (fill, subtitle)) in related.iter().enumerate() {
                    out.push(EvalPrediction {
                        module: EvalModule::Sun,
                        title: (*fill).to_owned(),
                        fill: (*fill).to_owned(),
                        subtitle: (*subtitle).to_owned(),
                        score: 1.0 - index as f32 * 0.1,
                    });
                }
            }
        }
        EvalModule::AirQuality => {
            if config.enable_air_quality && !lower.contains(" in ") && !lower.contains(" for ") {
                out.push(EvalPrediction {
                    module: EvalModule::Uv,
                    title: "uv".to_owned(),
                    fill: "uv".to_owned(),
                    subtitle: "Check the local UV index".to_owned(),
                    score: 1.0,
                });
            }
        }
        EvalModule::Uv => {
            if config.enable_air_quality && !lower.contains(" in ") && !lower.contains(" for ") {
                out.push(EvalPrediction {
                    module: EvalModule::AirQuality,
                    title: "aqi".to_owned(),
                    fill: "aqi".to_owned(),
                    subtitle: "Check the local air quality index".to_owned(),
                    score: 1.0,
                });
            }
        }
        EvalModule::Math
        | EvalModule::Unit
        | EvalModule::Currency
        | EvalModule::Travel
        | EvalModule::Generator
        | EvalModule::PublicIp
        | EvalModule::Holiday
        | EvalModule::Dns
        | EvalModule::System
        | EvalModule::Dev => {}
    }
    out.truncate(2);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{CurrencyRates, LocaleFormat};

    #[test]
    fn predicts_partial_eval_commands_and_respects_toggles() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };

        let (preds, top) = suggest("wea", &ctx);
        assert!(top);
        assert_eq!(preds[0].fill, "weather");
        assert!(preds.iter().any(|p| p.fill == "weather in "));

        // Complete keyword should not duplicate itself as a prediction.
        let (done, _) = suggest("weather", &ctx);
        assert!(done.iter().all(|p| p.fill != "weather"));

        // Toggling weather off removes weather predictions.
        let off_cfg = EngineConfig {
            enable_weather: false,
            ..Default::default()
        };
        let off_ctx = EngineContext {
            config: &off_cfg,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };
        assert!(suggest("wea", &off_ctx).0.is_empty());

        // Live preview fills subtitle for zero-arg date keywords.
        let (tod, _) = suggest("tod", &ctx);
        assert_eq!(tod[0].fill, "today");
        assert!(tod[0].subtitle.contains("2026"));

        // Contrast & math predictions.
        assert_eq!(suggest("con", &ctx).0[0].fill, "contrast ");
        assert_eq!(suggest("squ", &ctx).0[0].fill, "square root of ");

        // Related options below active default cards.
        let wx = crate::eval::EvaluationResult::new(
            EvalModule::Weather,
            "wea",
            "Dunstable, GB",
            "9°C · Overcast",
            "Dunstable: 9°C",
            None,
            Vec::new(),
        );
        let rel = related_for(&wx, &cfg);
        assert_eq!(rel.len(), 1);
        assert_eq!(rel[0].fill, "weather in ");

        // New live-data templates appear for partial prefixes.
        let (sun, _) = suggest("sunr", &ctx);
        assert!(sun.iter().any(|p| p.fill == "sunrise"));
        assert!(sun.iter().any(|p| p.fill == "sunrise in "));
        assert_eq!(suggest("gold", &ctx).0[0].fill, "golden hour");
        let (aqi, _) = suggest("aq", &ctx);
        assert_eq!(aqi[0].fill, "aqi");
        assert!(aqi.iter().any(|p| p.fill == "aqi in "));
        assert!(suggest("uv", &ctx).0.iter().any(|p| p.fill == "uv in "));
        assert_eq!(suggest("next bank", &ctx).0[0].fill, "next bank holiday");
        assert_eq!(suggest("holid", &ctx).0[0].fill, "holidays in ");
        assert_eq!(suggest("dn", &ctx).0[0].fill, "dns ");

        let off_live = EngineConfig {
            enable_sun: false,
            enable_air_quality: false,
            enable_holidays: false,
            enable_dns: false,
            ..Default::default()
        };
        let off_live_ctx = EngineContext {
            config: &off_live,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };
        assert!(suggest("sunr", &off_live_ctx).0.is_empty());
        assert!(suggest("aq", &off_live_ctx).0.is_empty());
        assert!(suggest("holid", &off_live_ctx).0.is_empty());
        assert!(suggest("dn", &off_live_ctx).0.is_empty());

        // Related options below active sun and air cards.
        let sun_card = crate::eval::EvaluationResult::new(
            EvalModule::Sun,
            "sunrise",
            "Tokyo, JP · sunrise · sunset 16:31",
            "06:47",
            "Tokyo, JP: sunrise 06:47",
            None,
            Vec::new(),
        );
        let sun_rel = related_for(&sun_card, &cfg);
        assert_eq!(sun_rel.len(), 2);
        assert_eq!(sun_rel[0].fill, "sunset");
        assert_eq!(sun_rel[1].fill, "golden hour");

        let aqi_card = crate::eval::EvaluationResult::new(
            EvalModule::AirQuality,
            "aqi",
            "London, GB · PM2.5 8.3 µg/m³",
            "33 · Good",
            "London, GB: US AQI 33 (Good)",
            None,
            Vec::new(),
        );
        let air_rel = related_for(&aqi_card, &cfg);
        assert_eq!(air_rel.len(), 1);
        assert_eq!(air_rel[0].fill, "uv");
        assert_eq!(air_rel[0].module, EvalModule::Uv);
    }

    #[test]
    fn suggests_exact_incomplete_commands_and_near_typos() {
        let cfg = EngineConfig::default();
        let rates = CurrencyRates::default();
        let locale = LocaleFormat::for_tag("en-GB");
        let ctx = EngineContext {
            config: &cfg,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };

        let (time_in, top) = suggest("time in", &ctx);
        assert!(top);
        assert_eq!(time_in[0].fill, "time in ");
        assert_eq!(time_in[0].title, "time in <city, state, or country>");

        // Argument-taking hints stay visible while the argument is being typed.
        let (partial, top) = suggest("time in mi", &ctx);
        assert!(top);
        assert_eq!(partial[0].fill, "time in ");
        assert_eq!(partial[0].title, "time in <city, state, or country>");
        let (decode_partial, _) = suggest("base64 decode aGVs", &ctx);
        assert_eq!(decode_partial.len(), 1);
        assert_eq!(decode_partial[0].fill, "base64 decode ");

        assert_eq!(suggest("base64", &ctx).0[0].fill, "base64 ");
        assert_eq!(suggest("base64 decode", &ctx).0[0].fill, "base64 decode ");
        assert_eq!(suggest("base64 encode", &ctx).0[0].fill, "base64 encode ");
        assert_eq!(suggest("base64 d", &ctx).0[0].fill, "base64 decode ");
        assert_eq!(suggest("unbase64", &ctx).0[0].fill, "unbase64 ");
        assert_eq!(suggest("url decode", &ctx).0[0].fill, "url decode ");
        assert_eq!(suggest("json minify", &ctx).0[0].fill, "json minify ");
        assert_eq!(suggest("dns", &ctx).0[0].fill, "dns ");
        assert_eq!(
            suggest("percentage difference between", &ctx).0[0].fill,
            "percentage difference between "
        );
        assert_eq!(
            suggest("what is the time in san franc", &ctx).0[0].fill,
            "what is the time in "
        );
        assert_eq!(suggest("age", &ctx).0[0].fill, "age ");
        assert_eq!(suggest("days s", &ctx).0[0].fill, "days since ");
        assert_eq!(suggest("workdays b", &ctx).0[0].fill, "workdays between ");
        assert_eq!(suggest("remind", &ctx).0[0].fill, "remind ");
        assert_eq!(suggest("remind daily", &ctx).0[0].fill, "remind daily ");
        assert_eq!(suggest("inspect", &ctx).0[0].fill, "inspect ");
        assert_eq!(suggest("pass", &ctx).0[0].fill, "passphrase");
        assert_eq!(suggest("dic", &ctx).0[0].fill, "dice");
        assert_eq!(suggest("coi", &ctx).0[0].fill, "coin flip");
        assert_eq!(suggest("random", &ctx).0[0].fill, "random ");
        assert_eq!(suggest("pick", &ctx).0[0].fill, "pick ");

        // Exact standalone commands stay owned by the evaluator and are not re-suggested.
        assert!(suggest("today", &ctx).0.is_empty());

        // Near spellings and adjacent swaps resolve to the closest command template.
        let (typo, _) = suggest("tiem in", &ctx);
        assert_eq!(typo[0].fill, "time in ");
        assert!(suggest_detailed("tiem in", &ctx).typo);
        assert!(!suggest_detailed("time in", &ctx).typo);
        let (weather_typo, _) = suggest("weathr", &ctx);
        assert_eq!(weather_typo[0].fill, "weather");
        let (tomorrow_typo, _) = suggest("tomorow", &ctx);
        assert_eq!(tomorrow_typo[0].fill, "tomorrow");
        let (whats_typo, _) = suggest("whats the time in", &ctx);
        assert_eq!(whats_typo[0].fill, "what is the time in ");
        let (json_typo, _) = suggest("jsno", &ctx);
        assert_eq!(json_typo[0].fill, "json ");

        // Ordinary words must not be hijacked by substitutions or inserted extra letters.
        for query in [
            "contract",
            "desk",
            "disc",
            "dish",
            "risk",
            "dusk",
            "unset",
            "jason",
            "leather",
            "woman",
            "buttery",
            "tiff",
            "time is",
            "api in",
            "free place",
            "distinct from",
            "todays",
            "yesterdays",
            "toddy",
            "tie in",
            "aq in",
            "url code",
        ] {
            assert!(
                suggest(query, &ctx).0.is_empty(),
                "ordinary query `{query}` must not typo-match a command"
            );
        }
        // These are ordinary prefixes of existing triggers (`contrast`, `roman`, `battery`), not
        // typo matches; prefix predictions predate typo tolerance and remain intentionally active.
        assert_eq!(suggest("contras", &ctx).0[0].fill, "contrast ");
        assert_eq!(suggest("roma", &ctx).0[0].fill, "roman ");
        assert_eq!(suggest("batter", &ctx).0[0].fill, "battery");

        // Disabled live sources remove their exact and typo hints too.
        let off_live = EngineConfig {
            enable_dns: false,
            enable_weather: false,
            ..Default::default()
        };
        let off_ctx = EngineContext {
            config: &off_live,
            now_unix: 1_767_268_800,
            currency: &rates,
            locale: &locale,
        };
        assert!(suggest("dns", &off_ctx).0.is_empty());
        assert!(suggest("weathr", &off_ctx).0.is_empty());
    }
}
