//! Embedded patch notes parsed from CHANGELOG.md.

use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PatchNotesBlock {
    Heading(String),
    Bullet(String),
    Paragraph(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatchNotesEntry {
    pub version: String,
    pub blocks: Vec<PatchNotesBlock>,
}

impl PatchNotesEntry {
    pub fn is_unreleased(&self) -> bool {
        self.version.eq_ignore_ascii_case("unreleased")
    }
}

/// `CHANGELOG.md` with the first `## Unreleased` heading stamped as the current package version
/// by `build.rs`.
pub const CHANGELOG_TEXT: &str = include_str!(concat!(env!("OUT_DIR"), "/patch_notes.md"));

/// Normalise a version label for lookups (`v0.4.0` and `0.4.0` match).
pub fn normalize_version(raw: &str) -> String {
    raw.trim().trim_start_matches('v').to_owned()
}

fn clean_inline(text: &str) -> String {
    text.replace("**", "").replace('`', "")
}

pub fn parse_changelog(input: &str) -> Vec<PatchNotesEntry> {
    let mut entries: Vec<PatchNotesEntry> = Vec::new();
    let mut current: Option<PatchNotesEntry> = None;
    let mut paragraph = String::new();

    let flush_paragraph = |entry: &mut PatchNotesEntry, paragraph: &mut String| {
        let text = clean_inline(paragraph.trim());
        if !text.is_empty() {
            entry.blocks.push(PatchNotesBlock::Paragraph(text));
        }
        paragraph.clear();
    };

    for raw_line in input.lines() {
        let line = raw_line.trim_end();
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("## ") {
            if let Some(mut entry) = current.take() {
                flush_paragraph(&mut entry, &mut paragraph);
                entries.push(entry);
            }
            let version = rest
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            if !version.is_empty() {
                current = Some(PatchNotesEntry {
                    version,
                    blocks: Vec::new(),
                });
            }
            paragraph.clear();
            continue;
        }
        let Some(entry) = current.as_mut() else {
            continue;
        };
        if trimmed.is_empty() {
            flush_paragraph(entry, &mut paragraph);
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("### ") {
            flush_paragraph(entry, &mut paragraph);
            let heading = clean_inline(rest.trim());
            if !heading.is_empty() {
                entry.blocks.push(PatchNotesBlock::Heading(heading));
            }
            continue;
        }
        if let Some(rest) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
        {
            flush_paragraph(entry, &mut paragraph);
            let text = clean_inline(rest.trim());
            if !text.is_empty() {
                entry.blocks.push(PatchNotesBlock::Bullet(text));
            }
            continue;
        }
        if trimmed.starts_with("# ") {
            continue;
        }
        if !paragraph.is_empty() {
            paragraph.push(' ');
        }
        paragraph.push_str(trimmed);
    }
    if let Some(mut entry) = current.take() {
        flush_paragraph(&mut entry, &mut paragraph);
        entries.push(entry);
    }
    entries
}

pub fn all() -> &'static [PatchNotesEntry] {
    static ENTRIES: OnceLock<Vec<PatchNotesEntry>> = OnceLock::new();
    ENTRIES
        .get_or_init(|| parse_changelog(CHANGELOG_TEXT))
        .as_slice()
}

pub fn for_version(version: &str) -> Option<&'static PatchNotesEntry> {
    let target = normalize_version(version);
    all()
        .iter()
        .find(|entry| normalize_version(&entry.version) == target)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions_sections_bullets_and_paragraphs() {
        let parsed = parse_changelog(
            "# Changelog\n\n## Unreleased\n\n### Added\n- First item\n* **Second** `item`\n\nParagraph line one\ncontinues here.\n\n## v0.4.0\n\n- Older item\n",
        );
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].version, "Unreleased");
        assert!(parsed[0].is_unreleased());
        assert_eq!(
            parsed[0].blocks,
            vec![
                PatchNotesBlock::Heading("Added".into()),
                PatchNotesBlock::Bullet("First item".into()),
                PatchNotesBlock::Bullet("Second item".into()),
                PatchNotesBlock::Paragraph("Paragraph line one continues here.".into()),
            ]
        );
        assert_eq!(
            parse_changelog("## Unreleased\n\n- **Bold** `code`\n")[0].blocks,
            vec![PatchNotesBlock::Bullet("Bold code".into())]
        );
        assert_eq!(parsed[1].version, "v0.4.0");
        assert_eq!(
            parsed[1].blocks,
            vec![PatchNotesBlock::Bullet("Older item".into())]
        );
        assert_eq!(normalize_version(" v0.4.0 "), "0.4.0");
    }

    #[test]
    fn embedded_changelog_has_user_facing_entries_and_lookup() {
        let entries = all();
        assert!(!entries.is_empty());
        assert!(entries.iter().any(|entry| !entry.blocks.is_empty()));
        assert!(
            entries.iter().all(|entry| !entry.is_unreleased()),
            "build.rs should stamp Unreleased in the embedded changelog"
        );
        let mut seen = std::collections::HashSet::new();
        for entry in entries {
            let normalized = normalize_version(&entry.version).to_ascii_lowercase();
            assert!(
                seen.insert(normalized.clone()),
                "embedded changelog has duplicate version section {normalized}"
            );
        }
        let current = for_version(crate::model::APP_VERSION);
        assert!(
            current.is_some(),
            "build.rs should stamp Unreleased as APP_VERSION {}",
            crate::model::APP_VERSION
        );
        assert!(for_version("v0.4.0").is_some());
        assert!(for_version("not-a-version").is_none());
    }
}
