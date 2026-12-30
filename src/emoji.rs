//! Complete offline emoji catalogue generated from Unicode emoji-test + CLDR annotations.

use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "emoji_data.rs"]
mod data;

pub use data::EMOJIS;

/// Grid column count shared by the picker view and keyboard navigation.
pub const GRID_COLUMNS: usize = 9;
/// One picker tile row height.
pub const GRID_TILE_HEIGHT: f32 = 64.0;
/// Emoticon / kaomoji grid column count (wider pills for multi-character faces).
pub const EMOTICON_GRID_COLUMNS: usize = 3;
/// One emoticon pill row height.
pub const EMOTICON_TILE_HEIGHT: f32 = 48.0;
/// Pinned/search section heading height.
pub const GRID_HEADER_HEIGHT: f32 = 28.0;
/// Rows moved by PageUp / PageDown.
pub const GRID_PAGE_ROWS: usize = 5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmojiTab {
    #[default]
    Emoji,
    Emoticons,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiGridHeader {
    Pinned,
    Results,
}

/// One virtual row in the emoji grid: either a section heading or a row of tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmojiGridRow {
    pub header: Option<EmojiGridHeader>,
    pub start: usize,
    pub count: usize,
}

pub fn grid_row_count(total: usize, pinned: usize, columns: usize) -> usize {
    let columns = columns.max(1);
    let pinned = pinned.min(total);
    let pinned_rows = if pinned > 0 {
        1 + pinned.div_ceil(columns)
    } else {
        0
    };
    let result_count = total - pinned;
    let result_rows = if result_count > 0 {
        1 + result_count.div_ceil(columns)
    } else {
        0
    };
    pinned_rows + result_rows
}

pub fn grid_row_at(
    total: usize,
    pinned: usize,
    columns: usize,
    row_index: usize,
) -> Option<EmojiGridRow> {
    let columns = columns.max(1);
    let pinned = pinned.min(total);
    let mut cursor = 0usize;
    if pinned > 0 {
        if row_index == cursor {
            return Some(EmojiGridRow {
                header: Some(EmojiGridHeader::Pinned),
                start: 0,
                count: 0,
            });
        }
        cursor += 1;
        let pinned_data_rows = pinned.div_ceil(columns);
        if row_index < cursor + pinned_data_rows {
            let start = (row_index - cursor) * columns;
            return Some(EmojiGridRow {
                header: None,
                start,
                count: (pinned - start).min(columns),
            });
        }
        cursor += pinned_data_rows;
    }
    let result_count = total - pinned;
    if result_count > 0 {
        if row_index == cursor {
            return Some(EmojiGridRow {
                header: Some(EmojiGridHeader::Results),
                start: pinned,
                count: 0,
            });
        }
        cursor += 1;
        let result_data_rows = result_count.div_ceil(columns);
        if row_index < cursor + result_data_rows {
            let start = pinned + (row_index - cursor) * columns;
            return Some(EmojiGridRow {
                header: None,
                start,
                count: (total - start).min(columns),
            });
        }
    }
    None
}

pub fn grid_rows(total: usize, pinned: usize, columns: usize) -> Vec<EmojiGridRow> {
    let columns = columns.max(1);
    let pinned = pinned.min(total);
    let mut rows = Vec::new();
    if pinned > 0 {
        rows.push(EmojiGridRow {
            header: Some(EmojiGridHeader::Pinned),
            start: 0,
            count: 0,
        });
        for start in (0..pinned).step_by(columns) {
            rows.push(EmojiGridRow {
                header: None,
                start,
                count: (pinned - start).min(columns),
            });
        }
    }
    if total > pinned {
        rows.push(EmojiGridRow {
            header: Some(EmojiGridHeader::Results),
            start: pinned,
            count: 0,
        });
        for start in (pinned..total).step_by(columns) {
            rows.push(EmojiGridRow {
                header: None,
                start,
                count: (total - start).min(columns),
            });
        }
    }
    rows
}

pub fn grid_row_for_index(rows: &[EmojiGridRow], index: usize) -> Option<usize> {
    rows.iter()
        .position(|row| row.header.is_none() && index >= row.start && index < row.start + row.count)
}

pub fn grid_cell_position(rows: &[EmojiGridRow], index: usize) -> Option<(usize, usize, usize)> {
    for (row_index, row) in rows.iter().enumerate() {
        if row.header.is_none() && index >= row.start && index < row.start + row.count {
            return Some((row_index, index - row.start, row.count));
        }
    }
    None
}

fn grid_vertical_target(
    rows: &[EmojiGridRow],
    current_row: usize,
    col: usize,
    delta: isize,
) -> Option<usize> {
    let mut steps = delta.unsigned_abs();
    let mut row_index = current_row;
    while steps > 0 {
        if delta > 0 {
            row_index += 1;
            if row_index >= rows.len() {
                break;
            }
        } else {
            if row_index == 0 {
                break;
            }
            row_index -= 1;
        }
        if rows[row_index].header.is_none() {
            steps -= 1;
        }
    }
    if row_index == current_row || row_index >= rows.len() || rows[row_index].header.is_some() {
        return None;
    }
    let row = rows[row_index];
    Some(row.start + col.min(row.count.saturating_sub(1)))
}

/// Move selection through the grid rows, skipping headers and clamping at edges.
pub fn move_grid_selection(
    selected: usize,
    len: usize,
    pinned: usize,
    columns: usize,
    label: &str,
) -> Option<(usize, usize)> {
    if len == 0 {
        return None;
    }
    let columns = columns.max(1);
    let selected = selected.min(len - 1);
    let rows = grid_rows(len, pinned, columns);
    let (row_index, col, _) = grid_cell_position(&rows, selected)?;
    let next = match label {
        "left" => selected.saturating_sub(1),
        "right" => (selected + 1).min(len - 1),
        "up" => grid_vertical_target(&rows, row_index, col, -1).unwrap_or(selected),
        "down" => grid_vertical_target(&rows, row_index, col, 1).unwrap_or(selected),
        "page_up" => {
            grid_vertical_target(&rows, row_index, col, -(GRID_PAGE_ROWS as isize)).unwrap_or(0)
        }
        "page_down" => {
            grid_vertical_target(&rows, row_index, col, GRID_PAGE_ROWS as isize).unwrap_or(len - 1)
        }
        "home" => 0,
        "end" => len - 1,
        _ => selected,
    };
    let row = grid_row_for_index(&rows, next)?;
    Some((next, row))
}

/// Toolbar dropdown open in the Emoji view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmojiDropdown {
    Category,
    Tone,
}

impl EmojiDropdown {
    pub const fn option_count(self) -> usize {
        match self {
            EmojiDropdown::Category => EmojiCategory::ALL_FILTERS.len(),
            EmojiDropdown::Tone => TONE_OPTIONS.len(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum EmojiCategory {
    #[default]
    All,
    SmileysPeople,
    AnimalsNature,
    FoodDrink,
    TravelPlaces,
    Activities,
    Objects,
    Symbols,
    Flags,
}

impl EmojiCategory {
    pub const ALL_FILTERS: [EmojiCategory; 9] = [
        EmojiCategory::All,
        EmojiCategory::SmileysPeople,
        EmojiCategory::AnimalsNature,
        EmojiCategory::FoodDrink,
        EmojiCategory::TravelPlaces,
        EmojiCategory::Activities,
        EmojiCategory::Objects,
        EmojiCategory::Symbols,
        EmojiCategory::Flags,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            EmojiCategory::All => "All Categories",
            EmojiCategory::SmileysPeople => "Smileys & People",
            EmojiCategory::AnimalsNature => "Animals & Nature",
            EmojiCategory::FoodDrink => "Food & Drink",
            EmojiCategory::TravelPlaces => "Travel & Places",
            EmojiCategory::Activities => "Activities",
            EmojiCategory::Objects => "Objects",
            EmojiCategory::Symbols => "Symbols",
            EmojiCategory::Flags => "Flags",
        }
    }

    pub const fn index(self) -> usize {
        match self {
            EmojiCategory::All => 0,
            EmojiCategory::SmileysPeople => 1,
            EmojiCategory::AnimalsNature => 2,
            EmojiCategory::FoodDrink => 3,
            EmojiCategory::TravelPlaces => 4,
            EmojiCategory::Activities => 5,
            EmojiCategory::Objects => 6,
            EmojiCategory::Symbols => 7,
            EmojiCategory::Flags => 8,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => EmojiCategory::SmileysPeople,
            2 => EmojiCategory::AnimalsNature,
            3 => EmojiCategory::FoodDrink,
            4 => EmojiCategory::TravelPlaces,
            5 => EmojiCategory::Activities,
            6 => EmojiCategory::Objects,
            7 => EmojiCategory::Symbols,
            8 => EmojiCategory::Flags,
            _ => EmojiCategory::All,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct EmojiItem {
    pub ch: &'static str,
    pub id: &'static str,
    pub name: &'static str,
    pub name_lower: &'static str,
    pub keywords: &'static str,
    pub search: &'static str,
    pub category: EmojiCategory,
    /// ID of the untinted base sequence; equal to `id` for base entries.
    pub base_id: &'static str,
    /// 1..5 when every skin-tone modifier matches one tone, otherwise 0.
    pub tone: u8,
    pub has_skin_tone: bool,
}

pub const TONE_OPTIONS: [u8; 6] = [0, 1, 2, 3, 4, 5];

pub const fn tone_label(tone: u8) -> &'static str {
    match tone {
        1 => "Light",
        2 => "Medium-Light",
        3 => "Medium",
        4 => "Medium-Dark",
        5 => "Dark",
        _ => "Default",
    }
}

fn by_id() -> &'static HashMap<&'static str, &'static EmojiItem> {
    static MAP: OnceLock<HashMap<&'static str, &'static EmojiItem>> = OnceLock::new();
    MAP.get_or_init(|| EMOJIS.iter().map(|item| (item.id, item)).collect())
}

fn by_tone() -> &'static HashMap<(&'static str, u8), &'static EmojiItem> {
    static MAP: OnceLock<HashMap<(&'static str, u8), &'static EmojiItem>> = OnceLock::new();
    MAP.get_or_init(|| {
        EMOJIS
            .iter()
            .filter(|item| item.has_skin_tone && item.tone != 0)
            .map(|item| ((item.base_id, item.tone), item))
            .collect()
    })
}

pub fn item_by_id(id: &str) -> Option<&'static EmojiItem> {
    by_id().get(id).copied()
}

/// Pick the preferred skin-tone variant for a base (or already complete) emoji.
pub fn resolve_skin_tone(item: &'static EmojiItem, tone: u8) -> &'static EmojiItem {
    if item.has_skin_tone {
        return item;
    }
    if tone == 0 {
        return item;
    }
    by_tone().get(&(item.id, tone)).copied().unwrap_or(item)
}

pub fn mentions_skin_tone(query: &str) -> bool {
    let lower = query.to_ascii_lowercase();
    if lower.contains("skin") || lower.contains("tone") || lower.contains("fitzpatrick") {
        return true;
    }
    lower.split_whitespace().any(|token| {
        matches!(
            token,
            "light" | "medium" | "medium-light" | "medium-dark" | "dark"
        )
    })
}

const FLAG_NAME_PREFIX: &str = "flag: ";
const INITIALISM_SKIP_WORDS: [&str; 11] = [
    "a", "an", "and", "at", "for", "in", "of", "on", "the", "to", "with",
];

fn decode_flag_letter(part: &str) -> Option<u8> {
    let value = u32::from_str_radix(part, 16).ok()?;
    let letter = value.checked_sub(0x1f1e6)?;
    (letter < 26).then(|| b'a' + letter as u8)
}

/// Match a two-letter country code encoded by a regional-indicator flag sequence.
fn flag_country_code_matches(id: &str, query: &str) -> bool {
    let mut bytes = query.bytes();
    let (Some(first), Some(second), None) = (bytes.next(), bytes.next(), bytes.next()) else {
        return false;
    };
    if !first.is_ascii_lowercase() || !second.is_ascii_lowercase() {
        return false;
    }
    let mut parts = id.split('-');
    let (Some(a), Some(b), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    decode_flag_letter(a) == Some(first) && decode_flag_letter(b) == Some(second)
}

/// Build an initialism from a multi-word flag name, skipping connectors and keeping
/// hyphenated place names (for example `Guinea-Bissau`) as single words.
fn flag_name_initialism(name_lower: &str) -> Option<String> {
    let core = name_lower.strip_prefix(FLAG_NAME_PREFIX)?;
    let mut initials = String::new();
    let mut words = 0usize;
    for raw in
        core.split(|c: char| c.is_whitespace() || matches!(c, ',' | '&' | '(' | ')' | '/' | '.'))
    {
        let word = raw.trim_matches(|c: char| !c.is_alphanumeric());
        if word.is_empty() || INITIALISM_SKIP_WORDS.contains(&word) {
            continue;
        }
        if let Some(ch) = word.chars().next() {
            initials.push(ch);
            words += 1;
        }
    }
    (words >= 2).then_some(initials)
}

fn compact_flag_abbreviation(token: &str) -> Option<String> {
    let compact: String = token.chars().filter(|c| c.is_alphanumeric()).collect();
    ((2..=6).contains(&compact.len()) && compact.chars().all(|c| c.is_ascii_lowercase()))
        .then_some(compact)
}

fn flag_abbreviation_matches(item: &EmojiItem, initialism: Option<&str>, token: &str) -> bool {
    if item.category != EmojiCategory::Flags {
        return false;
    }
    let Some(compact) = compact_flag_abbreviation(token) else {
        return false;
    };
    flag_country_code_matches(item.id, &compact) || initialism == Some(compact.as_str())
}

fn contains_word(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut start = 0;
    while let Some(pos) = haystack[start..].find(needle) {
        let at = start + pos;
        let before = haystack[..at].chars().next_back();
        let after = haystack[at + needle.len()..].chars().next();
        if !before.is_some_and(|c| c.is_alphanumeric())
            && !after.is_some_and(|c| c.is_alphanumeric())
        {
            return true;
        }
        start = at + needle.len();
        if start >= haystack.len() {
            break;
        }
    }
    false
}

/// Search/filter the full catalogue. Tone variants are collapsed unless the query explicitly
/// mentions skin tone or `include_tone_variants` is set.
pub fn query(
    category: EmojiCategory,
    needle: &str,
    include_tone_variants: bool,
) -> Vec<&'static EmojiItem> {
    let raw = needle.trim();
    let q = raw.to_ascii_lowercase();
    let tokens: Vec<&str> = q.split_whitespace().collect();
    let include_tones = include_tone_variants || mentions_skin_tone(&q);
    let abbr_query = compact_flag_abbreviation(&q);
    let single_token = tokens.len() == 1;
    let mut scored: Vec<(u8, usize, &'static EmojiItem)> = Vec::new();

    for (index, item) in EMOJIS.iter().enumerate() {
        if category != EmojiCategory::All && item.category != category {
            continue;
        }
        if !include_tones && item.has_skin_tone {
            continue;
        }
        let flag_initialism = (item.category == EmojiCategory::Flags)
            .then(|| flag_name_initialism(item.name_lower))
            .flatten();
        let code_match = abbr_query.as_deref().is_some_and(|abbr| {
            item.category == EmojiCategory::Flags && flag_country_code_matches(item.id, abbr)
        });
        let initialism_match = abbr_query
            .as_deref()
            .is_some_and(|abbr| flag_initialism.as_deref() == Some(abbr));
        let short_initialism =
            initialism_match && abbr_query.as_deref().is_some_and(|a| a.len() == 2);
        let long_initialism = initialism_match && !short_initialism;
        let name_word_match = single_token && contains_word(item.name_lower, &q);
        let search_word_match = single_token && contains_word(item.search, &q);
        let score = if q.is_empty() || item.ch == raw || item.name_lower == q {
            0
        } else if item.name_lower.starts_with(&q) {
            1
        } else if code_match {
            2
        } else if name_word_match {
            3
        } else if short_initialism {
            4
        } else if search_word_match {
            5
        } else if long_initialism {
            6
        } else if item.name_lower.contains(&q) {
            7
        } else if !tokens.is_empty() && tokens.iter().all(|t| item.name_lower.contains(t)) {
            8
        } else if !tokens.is_empty() && tokens.iter().all(|t| item.search.contains(t)) {
            9
        } else if !tokens.is_empty()
            && tokens.iter().all(|t| {
                item.name_lower.contains(t)
                    || item.search.contains(t)
                    || flag_abbreviation_matches(item, flag_initialism.as_deref(), t)
            })
        {
            10
        } else {
            continue;
        };
        scored.push((score, index, item));
    }

    if q.is_empty() {
        scored.sort_unstable_by_key(|(_, index, _)| *index);
    } else {
        scored.sort_by_key(|(score, index, _)| (*score, *index));
    }
    scored.into_iter().map(|(_, _, item)| item).collect()
}

/// Return matching emoji/symbol entries ordered by exact/prefix match quality.
#[cfg(test)]
pub fn search(needle: &str) -> Vec<&'static EmojiItem> {
    query(EmojiCategory::All, needle, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn emoji_search_matches_name_and_keywords() {
        assert_eq!(search("rocket")[0].ch, "🚀");
        assert!(search("ship").iter().any(|e| e.ch == "🚀"));
        assert!(search("gbp").iter().any(|e| e.name == "Pound Sign"));
        assert!(search("").len() > 100);
    }

    #[test]
    fn flag_search_matches_initialisms_and_country_codes() {
        assert_eq!(search("uk")[0].id, "1f1ec-1f1e7");
        assert_eq!(search("UK")[0].id, "1f1ec-1f1e7");
        assert_eq!(search("u.k.")[0].id, "1f1ec-1f1e7");
        assert_eq!(search("gb")[0].id, "1f1ec-1f1e7");
        assert_eq!(search("us")[0].name, "Flag: United States");
        assert_eq!(search("uae")[0].name, "Flag: United Arab Emirates");
        assert_eq!(search("usvi")[0].name, "Flag: U.S. Virgin Islands");
        assert!(
            search("tt")
                .iter()
                .any(|e| e.name == "Flag: Trinidad & Tobago")
        );
        assert!(search("fr").iter().any(|e| e.name == "Flag: France"));
        assert!(
            search("flag uk")
                .iter()
                .any(|e| e.name == "Flag: United Kingdom")
        );

        let car = search("car");
        let flag_pos = car
            .iter()
            .position(|e| e.name == "Flag: Central African Republic")
            .expect("CAR initialism resolves");
        let car_pos = car
            .iter()
            .position(|e| e.name == "Automobile")
            .expect("keyword match stays present");
        assert!(
            car_pos < flag_pos,
            "initialisms rank after whole-word keyword matches"
        );
        assert!(
            !search("gb").iter().any(|e| e.name == "Flag: Guinea-Bissau"),
            "hyphenated names stay one word"
        );
    }

    #[test]
    fn catalogue_covers_every_fully_qualified_unicode_sequence() {
        let source = include_str!("../data/emoji/emoji-test.txt");
        let mut expected = HashSet::new();
        let mut group = "";
        for line in source.lines() {
            if let Some(rest) = line.strip_prefix("# group: ") {
                group = rest.trim();
                continue;
            }
            if line.starts_with('#') || !line.contains(';') {
                continue;
            }
            let (codes, rest) = line.split_once(';').unwrap();
            let status = rest.split_once('#').map(|(s, _)| s).unwrap_or(rest).trim();
            if status == "fully-qualified" && group != "Component" {
                let id = codes
                    .split_whitespace()
                    .map(|code| code.to_ascii_lowercase())
                    .collect::<Vec<_>>()
                    .join("-");
                expected.insert(id);
            }
        }
        for id in &expected {
            assert!(
                item_by_id(id).is_some(),
                "missing fully-qualified Unicode emoji sequence {id}"
            );
        }
        assert_eq!(
            EMOJIS
                .iter()
                .filter(|item| expected.contains(item.id))
                .count(),
            expected.len()
        );
        let mut ids = HashSet::new();
        for item in EMOJIS {
            assert!(
                ids.insert(item.id),
                "duplicate emoji sequence id {}",
                item.id
            );
        }
    }

    #[test]
    fn grid_navigation_clamps_at_last_row_without_panicking() {
        // 4 items in 3 columns: results header at row 0, two data rows at rows 1 and 2.
        assert_eq!(move_grid_selection(3, 4, 0, 3, "down"), Some((3, 2)));
        assert_eq!(move_grid_selection(3, 4, 0, 3, "page_down"), Some((3, 2)));
        assert_eq!(move_grid_selection(0, 4, 0, 3, "page_down"), Some((3, 2)));
        assert_eq!(move_grid_selection(0, 4, 0, 3, "down"), Some((3, 2)));
    }

    #[test]
    fn grid_row_at_and_count_match_grid_rows() {
        for columns in [0, 1, 3, 9] {
            for total in [0, 1, 3, 9, 10, 20] {
                for pinned in [0, 1, 3, 9, total, total + 2] {
                    let expected = grid_rows(total, pinned, columns);
                    assert_eq!(
                        grid_row_count(total, pinned, columns),
                        expected.len(),
                        "count mismatch for total={total}, pinned={pinned}, columns={columns}"
                    );
                    for (index, row) in expected.iter().copied().enumerate() {
                        assert_eq!(
                            grid_row_at(total, pinned, columns, index),
                            Some(row),
                            "row mismatch at index={index} for total={total}, pinned={pinned}, columns={columns}"
                        );
                    }
                    assert_eq!(grid_row_at(total, pinned, columns, expected.len()), None);
                }
            }
        }
    }

    #[test]
    fn category_filters_and_skin_tone_variants_work() {
        let smileys = query(EmojiCategory::SmileysPeople, "", false);
        assert!(!smileys.is_empty());
        assert!(
            smileys
                .iter()
                .all(|item| item.category == EmojiCategory::SmileysPeople)
        );
        assert!(smileys.iter().all(|item| !item.has_skin_tone));

        let default_wave = query(EmojiCategory::SmileysPeople, "waving hand", false)
            .into_iter()
            .find(|item| item.id == "1f44b")
            .expect("default wave");
        assert!(!default_wave.has_skin_tone);
        let dark = resolve_skin_tone(default_wave, 5);
        assert!(dark.has_skin_tone);
        assert_eq!(dark.tone, 5);
        assert_ne!(dark.id, default_wave.id);

        let tone_matches = query(EmojiCategory::All, "waving hand dark skin", false);
        assert!(tone_matches.iter().any(|item| item.id == dark.id));
    }
}
