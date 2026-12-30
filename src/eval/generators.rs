//! Generators and utilities: UUID, passwords, passphrases, dice, coins, random ranges, picks,
//! lorem ipsum, hashes, cron previews, and IPv4 CIDR maths.

use std::net::Ipv4Addr;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, TimeZone};
use md5::Md5;
use sha2::{Digest, Sha256};

use crate::eval::{EngineContext, EvalModule, EvaluationResult, ResultAction};

/// One row in the `gen` command catalogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GeneratorCatalogEntry {
    pub title: &'static str,
    pub subtitle: &'static str,
    /// Text placed in the query field when the catalogue row is accepted.
    pub fill: &'static str,
    pub keywords: &'static str,
}

pub const CATALOG: &[GeneratorCatalogEntry] = &[
    GeneratorCatalogEntry {
        title: "UUID v4",
        subtitle: "Random UUID - press Enter to generate",
        fill: "uuid",
        keywords: "uuid guid random v4 identifier",
    },
    GeneratorCatalogEntry {
        title: "UUID v7",
        subtitle: "Time-ordered UUID - press Enter to generate",
        fill: "uuid v7",
        keywords: "uuid guid time ordered v7 identifier",
    },
    GeneratorCatalogEntry {
        title: "Password",
        subtitle: "Strong random password - add a length, for example password 24",
        fill: "password ",
        keywords: "password passcode secret random passphrase",
    },
    GeneratorCatalogEntry {
        title: "Passphrase",
        subtitle: "Random word passphrase - add a word count, for example passphrase 5",
        fill: "passphrase ",
        keywords: "passphrase words dice coin flip pick random",
    },
    GeneratorCatalogEntry {
        title: "Dice roll",
        subtitle: "Roll dice - for example dice 2d6 or dice d20",
        fill: "dice ",
        keywords: "dice roll d6 d20 random",
    },
    GeneratorCatalogEntry {
        title: "Coin flip",
        subtitle: "Heads or tails",
        fill: "coin flip",
        keywords: "coin flip heads tails random",
    },
    GeneratorCatalogEntry {
        title: "Random number",
        subtitle: "Whole number in a range - for example random 1-100",
        fill: "random ",
        keywords: "random number range integer between",
    },
    GeneratorCatalogEntry {
        title: "Pick one",
        subtitle: "Pick an option at random - for example pick tea coffee water",
        fill: "pick ",
        keywords: "pick choose option random list",
    },
    GeneratorCatalogEntry {
        title: "Lorem ipsum",
        subtitle: "Placeholder paragraphs - add a count, for example lorem 3",
        fill: "lorem ",
        keywords: "lorem ipsum placeholder dummy text paragraphs",
    },
    GeneratorCatalogEntry {
        title: "Hash SHA-256",
        subtitle: "SHA-256 digest - type hash sha256 followed by text",
        fill: "hash sha256 ",
        keywords: "hash sha256 sha-256 digest checksum",
    },
    GeneratorCatalogEntry {
        title: "Hash MD5",
        subtitle: "MD5 digest - type hash md5 followed by text",
        fill: "hash md5 ",
        keywords: "hash md5 digest checksum",
    },
    GeneratorCatalogEntry {
        title: "Cron preview",
        subtitle: "Next local runs for a cron expression, for example */15 * * * *",
        fill: "cron ",
        keywords: "cron schedule expression timer recurring",
    },
    GeneratorCatalogEntry {
        title: "IPv4 CIDR",
        subtitle: "Subnet network, broadcast, mask, and host range, for example 192.168.1.10/24",
        fill: "cidr ",
        keywords: "cidr subnet ipv4 network mask host range ip",
    },
];

/// Recognise exact `gen`, `generator`, or `generators` (optionally with a filter after a space).
pub fn exact_catalog_rest(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["generators", "generator", "gen"] {
        if lower == prefix {
            return Some("");
        }
        if let Some(rest) = lower.strip_prefix(prefix)
            && rest.starts_with(char::is_whitespace)
            && trimmed.is_char_boundary(prefix.len())
        {
            return Some(trimmed[prefix.len()..].trim());
        }
    }
    None
}

/// Recognise exact `gen`, `generator`, or `generators` (optionally with a filter after a space),
/// or bare-only intermediate prefixes (`gene`, `gener`, `genera`, `generat`, `generato`).
/// Intermediate prefixes intentionally reject trailing filters so ordinary multi-word searches
/// like `gene pool` stay unhijacked.
pub fn catalog_rest(query: &str) -> Option<&str> {
    if let Some(rest) = exact_catalog_rest(query) {
        return Some(rest);
    }
    let lower = query.trim_start().to_ascii_lowercase();
    if lower.len() >= 4 && "generators".starts_with(&lower) {
        return Some("");
    }
    None
}

fn generator_result(
    raw_input: &str,
    normalized: impl Into<String>,
    formatted: impl Into<String>,
    copy: impl Into<String>,
    regenerate: bool,
) -> EvaluationResult {
    let mut actions = Vec::new();
    if regenerate {
        actions.push(ResultAction::Regenerate);
    }
    EvaluationResult::new(
        EvalModule::Generator,
        raw_input,
        normalized,
        formatted,
        copy,
        None,
        actions,
    )
}

fn error_result(raw_input: &str, message: impl Into<String>) -> EvaluationResult {
    let message = message.into();
    EvaluationResult::new(
        EvalModule::Generator,
        raw_input,
        "Generator",
        message.clone(),
        String::new(),
        None,
        Vec::new(),
    )
    .without_history()
}

fn random_bytes(len: usize) -> Result<Vec<u8>, String> {
    let mut buf = vec![0u8; len];
    crate::platform::secure_random(&mut buf)?;
    Ok(buf)
}

pub(crate) fn random_below(bound: usize) -> Result<usize, String> {
    if bound <= 1 {
        return Ok(0);
    }
    if bound <= 256 {
        let limit = 256 - (256 % bound);
        loop {
            let mut b = [0u8; 1];
            crate::platform::secure_random(&mut b)?;
            let value = usize::from(b[0]);
            if value < limit {
                return Ok(value % bound);
            }
        }
    }
    let bound_u64 = u64::try_from(bound)
        .map_err(|_| "random range is too large for this platform".to_owned())?;
    let zone = u64::MAX - (u64::MAX % bound_u64);
    loop {
        let mut bytes = [0u8; 8];
        crate::platform::secure_random(&mut bytes)?;
        let value = u64::from_le_bytes(bytes);
        if value < zone
            && let Ok(picked) = usize::try_from(value % bound_u64)
        {
            return Ok(picked);
        }
    }
}

fn format_uuid(bytes: [u8; 16]) -> String {
    let hex =
        |slice: &[u8]| -> String { slice.iter().map(|b| format!("{b:02x}")).collect::<String>() };
    let mut out = String::with_capacity(36);
    out.push_str(&hex(&bytes[0..4]));
    out.push('-');
    out.push_str(&hex(&bytes[4..6]));
    out.push('-');
    out.push_str(&hex(&bytes[6..8]));
    out.push('-');
    out.push_str(&hex(&bytes[8..10]));
    out.push('-');
    out.push_str(&hex(&bytes[10..16]));
    out
}

fn uuid_v4() -> Result<String, String> {
    let mut bytes = random_bytes(16)?;
    let arr: &mut [u8; 16] = bytes.as_mut_slice().try_into().unwrap();
    arr[6] = (arr[6] & 0x0f) | 0x40;
    arr[8] = (arr[8] & 0x3f) | 0x80;
    Ok(format_uuid(*arr))
}

/// Generate a random UUID v4 using OS randomness (shared with snippet placeholders).
pub(crate) fn generate_uuid_v4() -> Result<String, String> {
    uuid_v4()
}

const ALPHANUMERIC: &[u8; 62] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";

/// Generate `len` random alphanumeric characters using OS randomness without modulo bias.
pub(crate) fn random_alphanumeric(len: usize) -> Result<String, String> {
    if len > 256 {
        return Err("random length is limited to 256 characters".to_owned());
    }
    let mut out = String::with_capacity(len);
    for _ in 0..len {
        let index = random_below(ALPHANUMERIC.len())?;
        out.push(ALPHANUMERIC[index] as char);
    }
    Ok(out)
}

static UUID_V7_STATE: Mutex<Option<(u64, u16)>> = Mutex::new(None);

fn uuid_v7(_now_unix: u64) -> Result<String, String> {
    const MAX_MS: u64 = 0x0000_FFFF_FFFF_FFFF;
    let wall_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| (d.as_millis() as u64) & MAX_MS)
        .unwrap_or(0);
    let (millis, counter) = {
        let mut guard = UUID_V7_STATE.lock().unwrap_or_else(|e| e.into_inner());
        let next = match *guard {
            None => (wall_ms, 0u16),
            Some((last_ms, _)) if wall_ms > last_ms => (wall_ms, 0),
            Some((last_ms, last_counter)) if last_counter < 0x0fff => (last_ms, last_counter + 1),
            Some((last_ms, _)) => (last_ms.saturating_add(1).min(MAX_MS), 0),
        };
        *guard = Some(next);
        next
    };
    let mut bytes = [0u8; 16];
    let ts = millis.to_be_bytes();
    bytes[0..6].copy_from_slice(&ts[2..8]);
    let mut rand = random_bytes(10)?;
    bytes[6] = 0x70 | (((counter >> 8) & 0x0f) as u8);
    bytes[7] = (counter & 0xff) as u8;
    bytes[8] = 0x80 | (rand[2] & 0x3f);
    bytes[9..16].copy_from_slice(&rand[3..10]);
    rand.fill(0);
    Ok(format_uuid(bytes))
}

fn parse_uuid(query: &str) -> Option<Result<&'static str, String>> {
    let trimmed = query.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower == "uuid" {
        return Some(Ok("v4"));
    }
    let rest = lower.strip_prefix("uuid ")?;
    let version = rest.trim();
    match version {
        "v4" | "4" | "v4 random" | "random" => Some(Ok("v4")),
        "v7" | "7" | "v7 time" | "time" => Some(Ok("v7")),
        other => Some(Err(format!(
            "Unknown UUID version \"{other}\". Try uuid, uuid v4, or uuid v7."
        ))),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PasswordOptions {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
}

impl Default for PasswordOptions {
    fn default() -> Self {
        Self {
            length: 20,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: false,
        }
    }
}

pub fn parse_password(query: &str) -> Option<Result<PasswordOptions, String>> {
    let trimmed = query.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower != "password" && !lower.starts_with("password ") {
        return None;
    }
    let mut options = PasswordOptions::default();
    let rest = lower.strip_prefix("password").unwrap_or("").trim();
    for token in rest.split_whitespace() {
        if let Ok(length) = token.parse::<usize>() {
            options.length = length;
            continue;
        }
        let flag = if let Some(flag) = token.strip_prefix("--") {
            flag
        } else if let Some(flag) = token.strip_prefix('-') {
            if flag
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic())
            {
                flag
            } else {
                token
            }
        } else {
            token
        };
        match flag {
            "no-symbols" | "nosymbols" => options.symbols = false,
            "no-digits" | "nodigits" => options.digits = false,
            "no-uppercase" | "nouppercase" => options.uppercase = false,
            "no-lowercase" | "nolowercase" => options.lowercase = false,
            "no-ambiguous" | "noambiguous" => options.exclude_ambiguous = true,
            "letters" => {
                options.lowercase = true;
                options.uppercase = true;
                options.digits = false;
                options.symbols = false;
            }
            "lowercase" => {
                options.lowercase = true;
                options.uppercase = false;
                options.digits = false;
                options.symbols = false;
            }
            "uppercase" => {
                options.lowercase = false;
                options.uppercase = true;
                options.digits = false;
                options.symbols = false;
            }
            other => {
                return Some(Err(format!(
                    "Unknown password option \"{other}\". Try a length and flags like --no-symbols or --no-ambiguous."
                )));
            }
        }
    }
    if !(4..=128).contains(&options.length) {
        return Some(Err("Password length must be between 4 and 128.".to_owned()));
    }
    if !(options.lowercase || options.uppercase || options.digits || options.symbols) {
        return Some(Err("Enable at least one character set.".to_owned()));
    }
    Some(Ok(options))
}

fn password_sets(options: &PasswordOptions) -> Vec<Vec<char>> {
    let ambiguous = "Il1O0o";
    let keep = |chars: &str| -> Vec<char> {
        chars
            .chars()
            .filter(|c| !options.exclude_ambiguous || !ambiguous.contains(*c))
            .collect()
    };
    let mut sets = Vec::new();
    if options.lowercase {
        sets.push(keep("abcdefghijklmnopqrstuvwxyz"));
    }
    if options.uppercase {
        sets.push(keep("ABCDEFGHIJKLMNOPQRSTUVWXYZ"));
    }
    if options.digits {
        sets.push(keep("0123456789"));
    }
    if options.symbols {
        sets.push(keep("!@#$%^&*()-_=+[]{};:,.?"));
    }
    sets.retain(|set| !set.is_empty());
    sets
}

pub fn generate_password(options: &PasswordOptions) -> Result<String, String> {
    let sets = password_sets(options);
    if sets.is_empty() {
        return Err("Enable at least one character set.".to_owned());
    }
    let everything: Vec<char> = sets.iter().flatten().copied().collect();
    let mut chars = Vec::with_capacity(options.length);
    for set in &sets {
        if chars.len() >= options.length {
            break;
        }
        let idx = random_below(set.len())?;
        chars.push(set[idx]);
    }
    while chars.len() < options.length {
        let idx = random_below(everything.len())?;
        chars.push(everything[idx]);
    }
    // Fisher-Yates shuffle with an unbiased index.
    for i in (1..chars.len()).rev() {
        let j = random_below(i + 1)?;
        chars.swap(i, j);
    }
    Ok(chars.into_iter().collect())
}

// ---- Passphrases, dice, coins, random ranges, and picks ------------------------------------

fn parse_passphrase(query: &str) -> Option<Result<usize, String>> {
    let lower = query.trim().to_ascii_lowercase();
    if lower == "passphrase" {
        return Some(Ok(4));
    }
    let rest = lower.strip_prefix("passphrase ")?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(Ok(4));
    }
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.len() != 1 {
        return Some(Err(
            "Use passphrase or passphrase 5 (2 to 12 words).".to_owned()
        ));
    }
    match tokens[0].parse::<usize>() {
        Ok(count) if (2..=12).contains(&count) => Some(Ok(count)),
        Ok(_) => Some(Err(
            "Passphrase word count must be between 2 and 12.".to_owned()
        )),
        Err(_) => Some(Err(
            "Use passphrase or passphrase 5 (2 to 12 words).".to_owned()
        )),
    }
}

fn generate_passphrase(words: usize) -> Result<String, String> {
    let list = crate::eval::wordlist::WORDS;
    if list.is_empty() {
        return Err("Passphrase word list is unavailable.".to_owned());
    }
    let mut picked = Vec::with_capacity(words);
    for _ in 0..words {
        let index = random_below(list.len())?;
        picked.push(list[index]);
    }
    Ok(picked.join("-"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiceRoll {
    pub count: usize,
    pub sides: usize,
}

fn parse_dice(query: &str) -> Option<Result<DiceRoll, String>> {
    let lower = query.trim().to_ascii_lowercase();
    if lower == "dice" || lower == "roll dice" {
        return Some(Ok(DiceRoll { count: 1, sides: 6 }));
    }
    let rest = lower.strip_prefix("dice ")?;
    let spec = rest.trim();
    if spec.is_empty() {
        return Some(Ok(DiceRoll { count: 1, sides: 6 }));
    }
    let (count_s, sides_s) = if let Some((count, sides)) = spec.split_once('d') {
        (if count.is_empty() { "1" } else { count }, sides)
    } else {
        ("1", spec)
    };
    let count = match count_s.parse::<usize>() {
        Ok(count) if (1..=20).contains(&count) => count,
        _ => return Some(Err("Dice count must be between 1 and 20.".to_owned())),
    };
    let sides = match sides_s.parse::<usize>() {
        Ok(sides) if (2..=1000).contains(&sides) => sides,
        _ => {
            return Some(Err(
                "Dice sides must be between 2 and 1000 (try dice 2d6 or dice d20).".to_owned(),
            ));
        }
    };
    Some(Ok(DiceRoll { count, sides }))
}

fn roll_dice(roll: DiceRoll) -> Result<(Vec<usize>, usize), String> {
    let mut values = Vec::with_capacity(roll.count);
    let mut total = 0usize;
    for _ in 0..roll.count {
        let value = random_below(roll.sides)? + 1;
        values.push(value);
        total = total.saturating_add(value);
    }
    Ok((values, total))
}

fn parse_coin(query: &str) -> bool {
    matches!(
        query.trim().to_ascii_lowercase().as_str(),
        "coin flip" | "flip a coin" | "flip coin" | "coin"
    )
}

fn flip_coin() -> Result<&'static str, String> {
    Ok(if random_below(2)? == 0 {
        "Heads"
    } else {
        "Tails"
    })
}

fn parse_random(query: &str) -> Option<Result<(i64, i64), String>> {
    let lower = query.trim().to_ascii_lowercase();
    if lower == "random" {
        return Some(Err("Use random 1-100.".to_owned()));
    }
    let rest = lower.strip_prefix("random ")?;
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(Err("Use random 1-100.".to_owned()));
    }
    let parsed = if let Some((min_s, max_s)) = rest.split_once("..") {
        min_s
            .trim()
            .parse::<i64>()
            .ok()
            .zip(max_s.trim().parse::<i64>().ok())
    } else if let Some((min_s, max_s)) = rest.split_once(" to ") {
        min_s
            .trim()
            .parse::<i64>()
            .ok()
            .zip(max_s.trim().parse::<i64>().ok())
    } else if let Some((min, tail)) = take_signed_int(rest) {
        let tail = tail.trim_start();
        if tail.is_empty() {
            if min > 0 { Some((1, min)) } else { None }
        } else if let Some(max_part) = tail.strip_prefix('-') {
            take_signed_int(max_part)
                .and_then(|(max, trailing)| trailing.trim().is_empty().then_some((min, max)))
        } else {
            None
        }
    } else {
        None
    };
    let Some((min, max)) = parsed else {
        return Some(Err("Use a range like random 1-100.".to_owned()));
    };
    if min > max {
        return Some(Err(format!(
            "Random range minimum ({min}) must not exceed maximum ({max})."
        )));
    }
    let span = (max as i128 - min as i128 + 1) as u128;
    if span > 1_000_000_001 {
        return Some(Err(
            "Random range is limited to 1,000,000,001 values.".to_owned()
        ));
    }
    Some(Ok((min, max)))
}

fn take_signed_int(input: &str) -> Option<(i64, &str)> {
    let s = input.trim_start();
    let bytes = s.as_bytes();
    let mut index = 0usize;
    if matches!(bytes.first(), Some(b'-' | b'+')) {
        index = 1;
    }
    let digits_start = index;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
    }
    if index == digits_start {
        return None;
    }
    let value = s[..index].parse::<i64>().ok()?;
    Some((value, &s[index..]))
}

fn generate_random_range(min: i64, max: i64) -> Result<i64, String> {
    let span = (max as i128 - min as i128 + 1) as u128;
    let span = usize::try_from(span)
        .map_err(|_| "Random range is too large for this platform.".to_owned())?;
    let offset = random_below(span)? as i128;
    i64::try_from(min as i128 + offset).map_err(|_| "Random result is out of range.".to_owned())
}

fn parse_pick(query: &str) -> Option<Result<Vec<String>, String>> {
    let trimmed = query.trim();
    if trimmed.eq_ignore_ascii_case("pick") {
        return Some(Err(
            "Give at least two options, for example pick tea coffee water.".to_owned(),
        ));
    }
    let head = trimmed.get(..5)?;
    if !head.eq_ignore_ascii_case("pick ") {
        return None;
    }
    let rest = trimmed[5..].trim();
    if rest.is_empty() {
        return Some(Err(
            "Give at least two options, for example pick tea coffee water.".to_owned(),
        ));
    }
    let items: Vec<String> = rest
        .split(|ch: char| ch.is_whitespace() || ch == ',')
        .filter(|item| !item.is_empty())
        .map(str::to_owned)
        .collect();
    if items.len() < 2 {
        return Some(Err(
            "Give at least two options, for example pick tea coffee water.".to_owned(),
        ));
    }
    if items.len() > 32 {
        return Some(Err("Pick supports at most 32 options.".to_owned()));
    }
    if items.iter().any(|item| item.chars().count() > 40) {
        return Some(Err(
            "Each pick option is limited to 40 characters.".to_owned()
        ));
    }
    Some(Ok(items))
}

fn pick_one(items: &[String]) -> Result<&str, String> {
    let index = random_below(items.len())?;
    Ok(items[index].as_str())
}

fn parse_lorem(query: &str) -> Option<Result<usize, String>> {
    let lower = query.trim().to_ascii_lowercase();
    if lower == "lorem" || lower == "lorem ipsum" {
        return Some(Ok(1));
    }
    let rest = lower.strip_prefix("lorem ")?;
    let count = rest.trim().parse::<usize>().ok()?;
    if !(1..=10).contains(&count) {
        return Some(Err(
            "Lorem count must be between 1 and 10 paragraphs.".to_owned()
        ));
    }
    Some(Ok(count))
}

const LOREM_WORDS: &[&str] = &[
    "lorem",
    "ipsum",
    "dolor",
    "sit",
    "amet",
    "consectetur",
    "adipiscing",
    "elit",
    "sed",
    "do",
    "eiusmod",
    "tempor",
    "incididunt",
    "ut",
    "labore",
    "et",
    "dolore",
    "magna",
    "aliqua",
    "enim",
    "ad",
    "minim",
    "veniam",
    "quis",
    "nostrud",
    "exercitation",
    "ullamco",
    "laboris",
    "nisi",
    "aliquip",
    "ex",
    "ea",
    "commodo",
    "consequat",
    "duis",
    "aute",
    "irure",
    "in",
    "reprehenderit",
    "voluptate",
    "velit",
    "esse",
    "cillum",
    "eu",
    "fugiat",
    "nulla",
    "pariatur",
    "excepteur",
    "sint",
    "occaecat",
    "cupidatat",
    "non",
    "proident",
    "sunt",
    "culpa",
    "qui",
    "officia",
    "deserunt",
    "mollit",
    "anim",
    "id",
    "est",
    "laborum",
];

pub fn generate_lorem(paragraphs: usize) -> Result<String, String> {
    let mut out = Vec::with_capacity(paragraphs);
    for p in 0..paragraphs {
        let sentences = 3 + random_below(3)?;
        let mut parts = Vec::with_capacity(sentences);
        for s in 0..sentences {
            if p == 0 && s == 0 {
                parts.push("Lorem ipsum dolor sit amet, consectetur adipiscing elit.".to_owned());
                continue;
            }
            let words = 8 + random_below(8)?;
            let mut sentence = String::new();
            for w in 0..words {
                let word = LOREM_WORDS[random_below(LOREM_WORDS.len())?];
                if w > 0 {
                    sentence.push(' ');
                }
                if w == 0 {
                    let mut chars = word.chars();
                    if let Some(first) = chars.next() {
                        sentence.extend(first.to_uppercase());
                        sentence.push_str(chars.as_str());
                    }
                } else {
                    sentence.push_str(word);
                }
            }
            sentence.push('.');
            parts.push(sentence);
        }
        out.push(parts.join(" "));
    }
    Ok(out.join("\n\n"))
}

fn parse_hash(query: &str) -> Option<Result<(&'static str, &str), String>> {
    let trimmed = query.trim();
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("hash ") {
        let offset = trimmed.len() - rest.len();
        trimmed[offset..].trim()
    } else if lower.starts_with("sha256 ") {
        return Some(Ok(("sha256", trimmed[7..].trim())));
    } else if lower.starts_with("md5 ") {
        return Some(Ok(("md5", trimmed[4..].trim())));
    } else if lower == "hash" || lower == "sha256" || lower == "md5" {
        return Some(Ok(("", "")));
    } else {
        return None;
    };
    let split = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let (algo, payload) = rest.split_at(split);
    let payload = payload.trim_start();
    let algo_lower = algo.to_ascii_lowercase();
    let normalized = match algo_lower.as_str() {
        "sha256" | "sha-256" => "sha256",
        "md5" => "md5",
        "" => return Some(Ok(("", ""))),
        other => {
            return Some(Err(format!(
                "Unknown hash algorithm \"{other}\". Try hash sha256 or hash md5."
            )));
        }
    };
    Some(Ok((normalized, payload)))
}

fn hash_result(raw: &str, algo: &str, payload: &str) -> EvaluationResult {
    if algo.is_empty() {
        return error_result(raw, "Type hash sha256 <text> or hash md5 <text>.");
    }
    if payload.is_empty() {
        return error_result(raw, "Type text to hash after the algorithm name.");
    }
    let label = if algo == "sha256" { "SHA-256" } else { "MD5" };
    let digest = if algo == "sha256" {
        format!("{:x}", Sha256::digest(payload.as_bytes()))
    } else {
        format!("{:x}", Md5::digest(payload.as_bytes()))
    };
    generator_result(
        raw,
        format!("{label}(\"{payload}\")"),
        digest.clone(),
        digest,
        false,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CronSpec {
    minute: [bool; 60],
    hour: [bool; 24],
    dom: [bool; 32],
    month: [bool; 13],
    dow: [bool; 8],
    dom_any: bool,
    dow_any: bool,
}

pub fn parse_cron(expr: &str) -> Result<CronSpec, String> {
    let trimmed = expr.trim().trim_matches('"').trim_matches('\'').trim();
    let expanded = match trimmed.to_ascii_lowercase().as_str() {
        "@hourly" => "0 * * * *".to_owned(),
        "@daily" | "@midnight" => "0 0 * * *".to_owned(),
        "@weekly" => "0 0 * * 0".to_owned(),
        "@monthly" => "0 0 1 * *".to_owned(),
        "@yearly" | "@annually" => "0 0 1 1 *".to_owned(),
        _ => trimmed.to_owned(),
    };
    let fields: Vec<&str> = expanded.split_whitespace().collect();
    if fields.len() != 5 {
        return Err("Cron expressions need 5 fields: minute hour day month weekday.".to_owned());
    }
    let mut spec = CronSpec {
        minute: [false; 60],
        hour: [false; 24],
        dom: [false; 32],
        month: [false; 13],
        dow: [false; 8],
        dom_any: fields[2].trim() == "*",
        dow_any: fields[4].trim() == "*",
    };
    parse_cron_field(fields[0], 0, 59, None, &mut spec.minute)?;
    parse_cron_field(fields[1], 0, 23, None, &mut spec.hour)?;
    parse_cron_field(fields[2], 1, 31, None, &mut spec.dom)?;
    parse_cron_field(fields[3], 1, 12, Some(MONTH_NAMES), &mut spec.month)?;
    parse_cron_field(fields[4], 0, 7, Some(DOW_NAMES), &mut spec.dow)?;
    // Sunday can be written as 7 or 0.
    if spec.dow[7] {
        spec.dow[0] = true;
        spec.dow[7] = false;
    }
    Ok(spec)
}

const MONTH_NAMES: &[&str] = &[
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const DOW_NAMES: &[&str] = &["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

fn parse_cron_field(
    field: &str,
    min: u32,
    max: u32,
    names: Option<&[&str]>,
    out: &mut [bool],
) -> Result<(), String> {
    // Month/day names map to their 1-based/0-based numeric value.
    let value_of = |raw: &str| -> Result<u32, String> {
        if let Some(names) = names {
            let lower = raw.to_ascii_lowercase();
            if let Some(idx) = names.iter().position(|n| *n == lower) {
                return Ok(if names.len() == 12 {
                    idx as u32 + 1
                } else {
                    idx as u32
                });
            }
        }
        let value: u32 = raw
            .parse()
            .map_err(|_| format!("Invalid cron value \"{raw}\""))?;
        if value < min || value > max {
            return Err(format!("Cron value {value} is outside {min}-{max}"));
        }
        Ok(value)
    };
    for part in field.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err("Empty cron list item.".to_owned());
        }
        let (range_part, step) = if let Some((left, right)) = part.split_once('/') {
            let step: u32 = right
                .parse()
                .map_err(|_| format!("Invalid cron step \"{right}\""))?;
            if step == 0 {
                return Err("Cron step cannot be zero.".to_owned());
            }
            (left, step)
        } else {
            (part, 1)
        };
        let (start, end) = if range_part == "*" {
            (min, max)
        } else if let Some((a, b)) = range_part.split_once('-') {
            (value_of(a.trim())?, value_of(b.trim())?)
        } else {
            let val = value_of(range_part)?;
            if part.contains('/') {
                (val, max)
            } else {
                (val, val)
            }
        };
        if start > end {
            return Err(format!("Cron range start {start} is after end {end}"));
        }
        let mut value = start;
        while value <= end {
            let index = value as usize;
            if index < out.len() {
                out[index] = true;
            }
            let Some(next) = value.checked_add(step) else {
                break;
            };
            value = next;
        }
    }
    Ok(())
}

impl CronSpec {
    fn matches_date(&self, dt: &NaiveDateTime) -> bool {
        let dom = dt.day() as usize;
        let month = dt.month() as usize;
        let dow = dt.weekday().num_days_from_sunday() as usize;
        if !self.month[month] {
            return false;
        }
        match (self.dom_any, self.dow_any) {
            (true, true) => true,
            (false, true) => self.dom[dom],
            (true, false) => self.dow[dow],
            (false, false) => self.dom[dom] || self.dow[dow],
        }
    }
}

pub fn next_runs(spec: &CronSpec, from_unix: u64, count: usize) -> Vec<DateTime<Local>> {
    let Some(start) = Local.timestamp_opt(from_unix as i64, 0).single() else {
        return Vec::new();
    };
    let minutes: Vec<u32> = (0..60u32).filter(|&i| spec.minute[i as usize]).collect();
    let hours: Vec<u32> = (0..24u32).filter(|&i| spec.hour[i as usize]).collect();
    if minutes.is_empty() || hours.is_empty() || count == 0 {
        return Vec::new();
    }
    let start_naive = start.naive_local();
    let start_date = start_naive.date();
    let from_i64 = from_unix.min(i64::MAX as u64) as i64;
    let mut out = Vec::new();
    // Five years of days is cheap; only matching hours/minutes are materialised.
    for day_offset in 0..=(366 * 5 + 1) {
        let Some(date) = start_date.checked_add_signed(Duration::days(day_offset)) else {
            break;
        };
        let Some(day_anchor) = date.and_hms_opt(0, 0, 0) else {
            break;
        };
        if !spec.matches_date(&day_anchor) {
            continue;
        }
        for &hour in &hours {
            for &minute in &minutes {
                let Some(naive) = date.and_hms_opt(hour, minute, 0) else {
                    continue;
                };
                let Some(candidate) = Local.from_local_datetime(&naive).earliest() else {
                    continue;
                };
                if candidate.timestamp() <= from_i64 {
                    continue;
                }
                out.push(candidate);
                if out.len() >= count {
                    return out;
                }
            }
        }
    }
    out
}

fn looks_like_windows_cidr(text: &str) -> bool {
    if text.chars().any(char::is_whitespace) || text.matches('/').count() != 1 {
        return false;
    }
    let Some((ip_part, prefix_part)) = text.split_once('/') else {
        return false;
    };
    let octets: Vec<&str> = ip_part.split('.').collect();
    octets.len() == 4
        && octets.iter().all(|part| {
            !part.is_empty() && part.len() <= 3 && part.bytes().all(|byte| byte.is_ascii_digit())
        })
        && !prefix_part.is_empty()
        && prefix_part.len() <= 2
        && prefix_part.bytes().all(|byte| byte.is_ascii_digit())
}

fn parse_cidr(query: &str) -> Option<Result<(Ipv4Addr, u8), String>> {
    let trimmed = query.trim();
    let lower = trimmed.to_ascii_lowercase();
    if matches!(lower.as_str(), "cidr" | "subnet" | "ipv4") {
        return Some(Err("Write a CIDR like 192.168.1.10/24.".to_owned()));
    }
    let candidate =
        if lower.starts_with("cidr ") || lower.starts_with("subnet ") || lower.starts_with("ipv4 ")
        {
            let rest = trimmed.split_once(char::is_whitespace)?.1.trim();
            if rest.is_empty() {
                return Some(Err("Write a CIDR like 192.168.1.10/24.".to_owned()));
            }
            rest
        } else if looks_like_windows_cidr(trimmed) {
            trimmed
        } else {
            return None;
        };
    let (ip_part, prefix_part) = match candidate.split_once('/') {
        Some(pair) => pair,
        None => return Some(Err("Write a CIDR like 192.168.1.10/24.".to_owned())),
    };
    let Ok(ip) = ip_part.trim().parse::<Ipv4Addr>() else {
        return Some(Err(format!("Invalid IPv4 address \"{}\".", ip_part.trim())));
    };
    let Ok(prefix) = prefix_part.trim().parse::<u8>() else {
        return Some(Err("CIDR prefix must be between 0 and 32.".to_owned()));
    };
    if prefix > 32 {
        return Some(Err("CIDR prefix must be between 0 and 32.".to_owned()));
    }
    Some(Ok((ip, prefix)))
}

fn cidr_result(raw: &str, ip: Ipv4Addr, prefix: u8) -> EvaluationResult {
    let addr = u32::from(ip);
    let mask = if prefix == 0 {
        0u32
    } else {
        u32::MAX << (32 - u32::from(prefix))
    };
    let wildcard = !mask;
    let network = addr & mask;
    let broadcast = network | wildcard;
    let total = 1u64 << (32 - u32::from(prefix));
    let usable = if prefix >= 31 { 0 } else { total - 2 };
    let network_ip = Ipv4Addr::from(network);
    let broadcast_ip = Ipv4Addr::from(broadcast);
    let mask_ip = Ipv4Addr::from(mask);
    let wildcard_ip = Ipv4Addr::from(wildcard);
    let host_range = if usable > 0 {
        format!(
            "{} - {}",
            Ipv4Addr::from(network + 1),
            Ipv4Addr::from(broadcast - 1)
        )
    } else {
        "None".to_owned()
    };
    let summary = format!(
        "{network_ip}/{prefix} - {} usable {}",
        crate::model::format_count(usable as usize),
        if usable == 1 { "host" } else { "hosts" }
    );
    let details = format!(
        "CIDR: {ip}/{prefix}\nNetwork: {network_ip}\nBroadcast: {broadcast_ip}\nNetmask: {mask_ip}\nWildcard: {wildcard_ip}\nHost range: {host_range}\nUsable hosts: {}",
        crate::model::format_count(usable as usize)
    );
    generator_result(raw, format!("{ip}/{prefix}"), summary, details, false)
}

pub fn evaluate(input: &str, ctx: &EngineContext<'_>) -> Option<EvaluationResult> {
    if let Some(parsed) = parse_uuid(input) {
        return Some(match parsed {
            Ok("v7") => match uuid_v7(ctx.now_unix) {
                Ok(id) => generator_result(input, "UUID v7 (time ordered)", id.clone(), id, true),
                Err(err) => error_result(input, err),
            },
            Ok(_) => match uuid_v4() {
                Ok(id) => generator_result(input, "UUID v4 (random)", id.clone(), id, true),
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_password(input) {
        return Some(match parsed {
            Ok(options) => match generate_password(&options) {
                Ok(password) => generator_result(
                    input,
                    format!("Password ({})", options.length),
                    password.clone(),
                    password,
                    true,
                )
                .without_history(),
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_passphrase(input) {
        return Some(match parsed {
            Ok(words) => match generate_passphrase(words) {
                Ok(phrase) => generator_result(
                    input,
                    format!(
                        "Passphrase ({words} {})",
                        if words == 1 { "word" } else { "words" }
                    ),
                    phrase.clone(),
                    phrase,
                    true,
                )
                .without_history(),
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_dice(input) {
        return Some(match parsed {
            Ok(roll) => match roll_dice(roll) {
                Ok((values, total)) => {
                    let label = if roll.count == 1 {
                        format!("Dice d{} · {}", roll.sides, values[0])
                    } else {
                        format!(
                            "Dice {}d{} · {}",
                            roll.count,
                            roll.sides,
                            values
                                .iter()
                                .map(ToString::to_string)
                                .collect::<Vec<_>>()
                                .join(" + ")
                        )
                    };
                    generator_result(input, label, total.to_string(), total.to_string(), true)
                }
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if parse_coin(input) {
        return Some(match flip_coin() {
            Ok(result) => generator_result(input, "Coin flip", result, result, true),
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_random(input) {
        return Some(match parsed {
            Ok((min, max)) => match generate_random_range(min, max) {
                Ok(value) => {
                    let text = value.to_string();
                    generator_result(
                        input,
                        format!("Random {min}-{max}"),
                        text.clone(),
                        text,
                        true,
                    )
                }
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_pick(input) {
        return Some(match parsed {
            Ok(items) => match pick_one(&items) {
                Ok(chosen) => generator_result(
                    input,
                    format!("Pick one of {} · {}", items.len(), items.join(" / ")),
                    chosen.to_owned(),
                    chosen.to_owned(),
                    true,
                ),
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_lorem(input) {
        return Some(match parsed {
            Ok(paragraphs) => match generate_lorem(paragraphs) {
                Ok(text) => generator_result(
                    input,
                    format!(
                        "Lorem ipsum ({paragraphs} {})",
                        if paragraphs == 1 {
                            "paragraph"
                        } else {
                            "paragraphs"
                        }
                    ),
                    "Lorem ipsum".to_owned(),
                    text,
                    true,
                ),
                Err(err) => error_result(input, err),
            },
            Err(err) => error_result(input, err),
        });
    }
    if let Some(parsed) = parse_hash(input) {
        return Some(match parsed {
            Ok((algo, payload)) => hash_result(input, algo, payload),
            Err(err) => error_result(input, err),
        });
    }
    if input.trim().to_ascii_lowercase().starts_with("cron") {
        let trimmed = input.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower == "cron" {
            return Some(error_result(
                input,
                "Type cron \"*/15 * * * *\" to preview the next runs.",
            ));
        }
        if let Some(rest) = lower.strip_prefix("cron ") {
            let expr = trimmed[trimmed.len() - rest.len()..].trim();
            return Some(match parse_cron(expr) {
                Ok(spec) => {
                    let runs = next_runs(&spec, ctx.now_unix, 5);
                    if runs.is_empty() {
                        error_result(input, "No upcoming runs found for this schedule.")
                    } else {
                        let lines: Vec<String> = runs
                            .iter()
                            .map(|dt| dt.format("%a, %b %d %Y %H:%M").to_string())
                            .collect();
                        let first = lines[0].clone();
                        let copy = format!(
                            "Next runs (local):\n{}",
                            lines
                                .iter()
                                .enumerate()
                                .map(|(i, l)| format!("{}. {l}", i + 1))
                                .collect::<Vec<_>>()
                                .join("\n")
                        );
                        generator_result(input, expr.to_owned(), first, copy, false)
                    }
                }
                Err(err) => error_result(input, format!("Invalid cron expression: {err}")),
            });
        }
    }
    if let Some(parsed) = parse_cidr(input) {
        return Some(match parsed {
            Ok((ip, prefix)) => cidr_result(input, ip, prefix),
            Err(err) => error_result(input, err),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eval::{CurrencyRates, EngineConfig, EngineContext, LocaleFormat};
    use chrono::Timelike;

    fn ctx(_now: u64) -> (EngineConfig, CurrencyRates, LocaleFormat) {
        (
            EngineConfig::default(),
            CurrencyRates::default(),
            LocaleFormat::default(),
        )
    }

    fn run<'a>(
        query: &str,
        cfg: &'a EngineConfig,
        cur: &'a CurrencyRates,
        loc: &'a LocaleFormat,
        now: u64,
    ) -> EvaluationResult {
        let context = EngineContext {
            config: cfg,
            now_unix: now,
            currency: cur,
            locale: loc,
        };
        evaluate(query, &context).expect("generator result")
    }

    #[test]
    fn uuid_v4_and_v7_have_rfc_shape_and_distinct_version_bits() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        let v4 = run("uuid", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(v4.copy_value.len(), 36);
        assert_eq!(&v4.copy_value[14..15], "4");
        assert!(matches!(&v4.copy_value[19..20], "8" | "9" | "a" | "b"));
        assert!(v4.actions.contains(&ResultAction::Regenerate));
        let v7 = run("uuid v7", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(&v7.copy_value[14..15], "7");
        assert!(matches!(&v7.copy_value[19..20], "8" | "9" | "a" | "b"));
        // Two v4 values differ.
        let again = run("uuid", &cfg, &cur, &loc, 1_800_000_000);
        assert_ne!(v4.copy_value, again.copy_value);
    }

    #[test]
    fn password_respects_lengths_classes_and_rejects_bad_options() {
        let opts = parse_password("password 32 --no-symbols").unwrap().unwrap();
        assert_eq!(opts.length, 32);
        assert!(!opts.symbols);
        let pass = generate_password(&opts).unwrap();
        assert_eq!(pass.chars().count(), 32);
        assert!(pass.chars().any(|c| c.is_ascii_lowercase()));
        assert!(pass.chars().any(|c| c.is_ascii_uppercase()));
        assert!(pass.chars().any(|c| c.is_ascii_digit()));
        assert!(!pass.chars().any(|c| "!@#$%^&*()-_=+[]{};:,.?".contains(c)));
        assert!(parse_password("password 3").unwrap().is_err());
        assert!(parse_password("password 24 --bogus").unwrap().is_err());
        assert!(parse_password("password 24 -bogus").unwrap().is_err());
        assert!(parse_password("password -20").unwrap().is_err());
        let single_dash = parse_password("password 24 -no-symbols").unwrap().unwrap();
        assert!(!single_dash.symbols);
        assert!(single_dash.lowercase && single_dash.uppercase && single_dash.digits);

        let letters = parse_password("password 24 letters").unwrap().unwrap();
        assert!(letters.lowercase && letters.uppercase);
        assert!(!letters.digits && !letters.symbols);
        let lower = parse_password("password 24 lowercase").unwrap().unwrap();
        assert!(lower.lowercase && !lower.uppercase && !lower.digits && !lower.symbols);
        let upper = parse_password("password 24 uppercase").unwrap().unwrap();
        assert!(upper.uppercase && !upper.lowercase && !upper.digits && !upper.symbols);
        assert!(
            parse_password("password 24 ambiguous").unwrap().is_err(),
            "ambiguous alias must not silently enable filtering"
        );
        let lower_pw = generate_password(&lower).unwrap();
        assert!(lower_pw.chars().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn random_below_handles_bounds_beyond_u32() {
        let value = random_below(usize::MAX).unwrap();
        assert!(value < usize::MAX);
        if usize::BITS > 32 {
            let large = (u32::MAX as usize) + 100;
            for _ in 0..4 {
                assert!(random_below(large).unwrap() < large);
            }
        }
    }

    #[test]
    fn hashes_match_known_vectors_and_cidr_math_is_correct() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        let sha = run("hash sha256 hello", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(
            sha.copy_value,
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
        let md5 = run("hash md5 hello", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(md5.copy_value, "5d41402abc4b2a76b9719d911017c592");
        let cidr = run("192.168.1.10/24", &cfg, &cur, &loc, 1_800_000_000);
        assert!(cidr.formatted_output.contains("192.168.1.0/24"));
        assert!(cidr.copy_value.contains("Network: 192.168.1.0"));
        assert!(cidr.copy_value.contains("Broadcast: 192.168.1.255"));
        assert!(cidr.copy_value.contains("Netmask: 255.255.255.0"));
        assert!(
            cidr.copy_value
                .contains("Host range: 192.168.1.1 - 192.168.1.254")
        );
        assert!(cidr.copy_value.contains("Usable hosts: 254"));
    }

    #[test]
    fn lorem_and_cron_produce_useful_output() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        let lorem = run("lorem 3", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(lorem.copy_value.matches("\n\n").count(), 2);
        assert!(lorem.copy_value.starts_with("Lorem ipsum dolor sit amet"));
        let spec = parse_cron("*/15 * * * *").unwrap();
        let runs = next_runs(&spec, 1_800_000_000, 5);
        assert_eq!(runs.len(), 5);
        assert_eq!((runs[1] - runs[0]).num_minutes(), 15);
        let cron = run("cron \"*/15 * * * *\"", &cfg, &cur, &loc, 1_800_000_000);
        assert!(cron.copy_value.contains("Next runs (local):"));
        assert!(parse_cron("bad cron").is_err());

        // @hourly is the top of every hour, not every minute.
        let hourly = parse_cron("@hourly").unwrap();
        let hourly_runs = next_runs(&hourly, 1_800_000_000, 3);
        assert_eq!(hourly_runs.len(), 3);
        assert!(hourly_runs.iter().all(|run| run.minute() == 0));
        assert_eq!((hourly_runs[1] - hourly_runs[0]).num_minutes(), 60);

        // Huge steps must not overflow or wrap.
        let huge = parse_cron("1/4294967295 * * * *").unwrap();
        assert_eq!(next_runs(&huge, 1_800_000_000, 2).len(), 2);
        let empty = parse_cron("0 0 31 2 *").unwrap();
        assert!(next_runs(&empty, 1_800_000_000, 3).is_empty());
    }

    #[test]
    fn cidr_ignores_urls_and_bare_prefixes_prompt_for_usage() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        for url in [
            "https://en.m.wikipedia.org/wiki/Rust",
            "https://192.168.1.1/",
            "C:/dev/a.b.c.d/file",
        ] {
            assert!(
                evaluate(
                    url,
                    &EngineContext {
                        config: &cfg,
                        now_unix: 1_800_000_000,
                        currency: &cur,
                        locale: &loc,
                    }
                )
                .is_none(),
                "URL {url} must not be treated as CIDR input"
            );
        }
        let bare = run("cidr", &cfg, &cur, &loc, 1_800_000_000);
        assert!(bare.formatted_output.contains("Write a CIDR"));
    }

    #[test]
    fn uuid_v7_values_are_monotonic_within_a_clock_tick() {
        let first = uuid_v7(0).unwrap();
        let second = uuid_v7(0).unwrap();
        assert_eq!(&first[14..15], "7");
        assert_eq!(&second[14..15], "7");
        assert!(first < second, "{first} should sort before {second}");
    }

    #[test]
    fn passphrase_uses_embedded_words_and_stays_out_of_history() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        let default = run("passphrase", &cfg, &cur, &loc, 1_800_000_000);
        let words: Vec<&str> = default.copy_value.split('-').collect();
        assert_eq!(words.len(), 4);
        assert!(
            words
                .iter()
                .all(|word| crate::eval::wordlist::WORDS.contains(word))
        );
        assert!(!default.is_history_eligible());
        assert!(default.actions.contains(&ResultAction::Regenerate));

        let six = run("passphrase 6", &cfg, &cur, &loc, 1_800_000_000);
        assert_eq!(six.copy_value.split('-').count(), 6);
        assert!(six.normalized_expression.contains("6 words"));

        assert!(
            run("passphrase 1", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("2 and 12")
        );
        assert!(
            run("passphrase 99", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("2 and 12")
        );
        assert!(
            run("passphrase four", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("passphrase 5")
        );
    }

    #[test]
    fn dice_coin_random_and_pick_generate_expected_shapes() {
        let (cfg, cur, loc) = ctx(1_800_000_000);
        for query in ["dice", "dice d6", "dice 1d6"] {
            let result = run(query, &cfg, &cur, &loc, 0);
            let total: usize = result.copy_value.parse().unwrap();
            assert!((1..=6).contains(&total), "{query}: {total}");
            assert!(result.actions.contains(&ResultAction::Regenerate));
        }
        let two = run("dice 2d6", &cfg, &cur, &loc, 0);
        let total: usize = two.copy_value.parse().unwrap();
        assert!((2..=12).contains(&total), "2d6 total {total}");
        assert!(two.normalized_expression.starts_with("Dice 2d6 · "));
        let d20 = run("dice d20", &cfg, &cur, &loc, 0);
        let total: usize = d20.copy_value.parse().unwrap();
        assert!((1..=20).contains(&total));
        assert!(
            run("dice 0d6", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("1 and 20")
        );
        assert!(
            run("dice 21d6", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("1 and 20")
        );
        assert!(
            run("dice 2d1", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("2 and 1000")
        );
        assert!(
            run("dice 2d1001", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("2 and 1000")
        );

        for query in ["coin flip", "flip a coin", "coin"] {
            let result = run(query, &cfg, &cur, &loc, 0);
            assert!(matches!(
                result.formatted_output.as_str(),
                "Heads" | "Tails"
            ));
            assert!(result.actions.contains(&ResultAction::Regenerate));
        }

        for _ in 0..8 {
            let result = run("random 1-100", &cfg, &cur, &loc, 0);
            let value: i64 = result.formatted_output.parse().unwrap();
            assert!((1..=100).contains(&value));
            assert!(result.actions.contains(&ResultAction::Regenerate));
        }
        assert_eq!(run("random 5-5", &cfg, &cur, &loc, 0).formatted_output, "5");
        assert_eq!(
            run("random 5..5", &cfg, &cur, &loc, 0).formatted_output,
            "5"
        );
        assert_eq!(
            run("random 5 to 5", &cfg, &cur, &loc, 0).formatted_output,
            "5"
        );
        let single = run("random 20", &cfg, &cur, &loc, 0);
        let value: i64 = single.formatted_output.parse().unwrap();
        assert!((1..=20).contains(&value));
        for _ in 0..8 {
            let neg = run("random -10-10", &cfg, &cur, &loc, 0);
            let value: i64 = neg.formatted_output.parse().unwrap();
            assert!((-10..=10).contains(&value));
        }
        assert!(
            run("random 100-1", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("must not exceed")
        );
        assert!(
            run("random 1-999999999999", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("limited")
        );
        assert!(
            run("random abc", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("Use a range")
        );
        assert!(
            run("random", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("random 1-100")
        );

        let options = ["tea", "coffee", "water"];
        for _ in 0..8 {
            let picked = run("pick tea coffee water", &cfg, &cur, &loc, 0);
            assert!(options.contains(&picked.formatted_output.as_str()));
            assert!(picked.actions.contains(&ResultAction::Regenerate));
        }
        let commas = run("pick tea, coffee, water", &cfg, &cur, &loc, 0);
        assert!(options.contains(&commas.formatted_output.as_str()));
        assert!(
            run("pick tea", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("at least two")
        );
        assert!(
            run("pick", &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("at least two")
        );
        let many = format!(
            "pick {}",
            (0..33)
                .map(|i| format!("o{i}"))
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert!(
            run(&many, &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("at most 32")
        );
        let long = format!("pick {} b", "a".repeat(41));
        assert!(
            run(&long, &cfg, &cur, &loc, 0)
                .formatted_output
                .contains("40 characters")
        );
    }
}
