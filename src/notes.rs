//! Read-only notes backed by ordinary Markdown/text files in a dedicated folder.
//!
//! Each note is one `.md` file: the file name is the title and the file contents are the body.
//! Notes are never edited in-app; trusted external editors and file manager actions work on the
//! same folder.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::Deserialize;

pub const MAX_NOTES: usize = 500;
/// Upper bound read from one note file so a huge file cannot stall the UI or search.
pub const MAX_NOTE_BYTES: usize = 512 * 1024;
const MAX_STEM_CHARS: usize = 80;
const NOTE_EXTENSIONS: &[&str] = &["md", "markdown", "txt"];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteEntry {
    /// File name inside the notes folder, such as `Release checklist.md`.
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: u64,
    pub updated_at: u64,
    pub truncated: bool,
}

impl NoteEntry {
    pub fn display_title(&self) -> String {
        let trimmed = self.title.trim();
        if trimmed.is_empty() {
            "Untitled note".to_owned()
        } else {
            trimmed.to_owned()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteStore {
    pub dir: Option<PathBuf>,
    pub active_id: Option<String>,
    pub notes: Vec<NoteEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LegacyNoteStore {
    version: u32,
    notes: Vec<LegacyNoteEntry>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct LegacyNoteEntry {
    title: String,
    body: String,
}

impl NoteStore {
    /// Load the notes folder, migrating a legacy encrypted `notes.json` once when the folder
    /// does not exist yet. The legacy file is left untouched as a backup.
    pub fn load_or_migrate(dir: &Path, legacy_file: Option<&Path>) -> Result<Self, String> {
        if !dir.exists() {
            if let Some(legacy) = legacy_file {
                migrate_legacy_file(legacy, dir)?;
            } else {
                fs::create_dir_all(dir)
                    .map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
            }
        }
        Self::load_dir(dir)
    }

    pub fn load_dir(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir)
            .map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
        let mut store = Self {
            dir: Some(dir.to_path_buf()),
            ..Self::default()
        };
        store.refresh()?;
        Ok(store)
    }

    /// Rescan the notes folder. External edits, additions, and removals are picked up here.
    pub fn refresh(&mut self) -> Result<(), String> {
        let Some(dir) = self.dir.clone() else {
            return Ok(());
        };
        let read_dir =
            fs::read_dir(&dir).map_err(|err| format!("Could not read {}: {err}", dir.display()))?;
        let mut notes: Vec<(NoteEntry, Option<std::time::SystemTime>)> = Vec::new();
        for entry in read_dir.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || !is_note_file(&name) {
                continue;
            }
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let modified = metadata.modified().ok();
            let updated_at = modified.map(unix_secs).unwrap_or(0);
            let created_at = metadata.created().ok().map(unix_secs).unwrap_or(updated_at);
            let (body, truncated) = read_bounded_text(&path);
            let title = Path::new(&name)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone());
            notes.push((
                NoteEntry {
                    id: name,
                    title,
                    body,
                    created_at,
                    updated_at,
                    truncated,
                },
                modified,
            ));
        }
        notes.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.updated_at.cmp(&b.0.updated_at))
                .then_with(|| a.0.title.to_lowercase().cmp(&b.0.title.to_lowercase()))
                .then_with(|| a.0.id.cmp(&b.0.id))
        });
        notes.truncate(MAX_NOTES);
        let notes: Vec<NoteEntry> = notes.into_iter().map(|(note, _)| note).collect();
        let active_still_exists = self
            .active_id
            .as_deref()
            .is_some_and(|id| notes.iter().any(|note| note.id == id));
        if !active_still_exists {
            self.active_id = notes.first().map(|note| note.id.clone());
        }
        self.notes = notes;
        Ok(())
    }

    pub fn directory(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn note_path(&self, id: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(id))
    }

    pub fn read_full_contents(&self, id: &str) -> Result<String, String> {
        let Some(path) = self.note_path(id) else {
            return Err("No notes folder is configured".to_owned());
        };
        fs::read_to_string(&path).map_err(|err| format!("Could not read {}: {err}", path.display()))
    }

    pub fn active(&self) -> Option<&NoteEntry> {
        let id = self.active_id.as_deref()?;
        self.notes.iter().find(|note| note.id == id)
    }

    pub fn active_index(&self) -> Option<usize> {
        let id = self.active_id.as_deref()?;
        self.notes.iter().position(|note| note.id == id)
    }

    pub fn set_active(&mut self, id: &str) -> bool {
        if self.notes.iter().any(|note| note.id == id) {
            self.active_id = Some(id.to_owned());
            true
        } else {
            false
        }
    }

    /// Write a new note file with the given title and raw body contents, then rescan.
    pub fn create_file(&mut self, title: &str, body: &str) -> Result<NoteEntry, String> {
        let Some(dir) = self.dir.clone() else {
            return Err("No notes folder is configured".to_owned());
        };
        fs::create_dir_all(&dir)
            .map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
        let path = write_new_note_file(&dir, title, body)?;
        let id = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.refresh()?;
        if self.notes.iter().any(|note| note.id == id) {
            self.active_id = Some(id.clone());
            if let Some(note) = self.notes.iter().find(|note| note.id == id) {
                return Ok(note.clone());
            }
        }
        Err(format!("Saved {} but could not reload it", path.display()))
    }

    pub fn filter_indices(&self, filter: &str) -> Vec<usize> {
        let tokens: Vec<String> = filter
            .split_whitespace()
            .map(|t| t.to_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        self.notes
            .iter()
            .enumerate()
            .filter(|(_, note)| {
                if tokens.is_empty() {
                    return true;
                }
                let haystack = format!("{}\n{}", note.title, note.body).to_lowercase();
                tokens.iter().all(|token| haystack.contains(token))
            })
            .map(|(index, _)| index)
            .collect()
    }
}

/// Export every note from a legacy encrypted `notes.json` into its own file. Does nothing when
/// the notes folder already exists so an emptied folder is never re-populated.
pub fn migrate_legacy_file(legacy: &Path, dir: &Path) -> Result<usize, String> {
    if dir.exists() {
        return Ok(0);
    }
    let raw = crate::secure_store::read_json_to_string(legacy)?;
    let notes = match raw {
        Some(raw) => {
            let store = serde_json::from_str::<LegacyNoteStore>(&raw)
                .map_err(|err| format!("Could not parse {}: {err}", legacy.display()))?;
            if store.version > 1 {
                return Err(format!(
                    "{} was written by a newer version (file v{})",
                    legacy.display(),
                    store.version
                ));
            }
            store.notes
        }
        None => Vec::new(),
    };
    let parent = dir
        .parent()
        .ok_or_else(|| format!("Could not find a parent folder for {}", dir.display()))?;
    fs::create_dir_all(parent)
        .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "notes".to_owned());
    let tmp = parent.join(format!(".{name}.migrating-{}", std::process::id()));
    if tmp.exists() {
        let _ = fs::remove_dir_all(&tmp);
    }
    fs::create_dir_all(&tmp).map_err(|err| format!("Could not create {}: {err}", tmp.display()))?;
    let mut written = 0usize;
    for note in notes.iter().take(MAX_NOTES) {
        let title = note.title.trim();
        let title = if title.is_empty() {
            "Untitled note"
        } else {
            title
        };
        let body = if note.body.trim().is_empty() && !title.is_empty() {
            title
        } else {
            note.body.as_str()
        };
        if let Err(err) = write_new_note_file(&tmp, title, body) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(err);
        }
        written += 1;
    }
    if let Err(err) = fs::rename(&tmp, dir) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(format!(
            "Could not finish migrating notes to {}: {err}",
            dir.display()
        ));
    }
    Ok(written)
}

fn write_new_note_file(dir: &Path, title: &str, body: &str) -> Result<PathBuf, String> {
    let stem = sanitize_file_stem(title);
    for n in 1..=9999u32 {
        let name = if n == 1 {
            format!("{stem}.md")
        } else {
            format!("{stem} ({n}).md")
        };
        let path = dir.join(&name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(body.as_bytes())
                    .map_err(|err| format!("Could not write {}: {err}", path.display()))?;
                return Ok(path);
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!("Could not create {}: {err}", path.display()));
            }
        }
    }
    Err(format!(
        "Could not find an unused file name for “{title}” in {}",
        dir.display()
    ))
}

fn is_note_file(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            NOTE_EXTENSIONS
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(ext))
        })
}

fn read_bounded_text(path: &Path) -> (String, bool) {
    let Ok(file) = fs::File::open(path) else {
        return (String::new(), false);
    };
    let mut bytes = Vec::new();
    if file
        .take((MAX_NOTE_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .is_err()
    {
        return (String::new(), false);
    }
    let truncated = bytes.len() > MAX_NOTE_BYTES;
    if truncated {
        bytes.truncate(MAX_NOTE_BYTES);
    }
    let mut body = String::from_utf8_lossy(&bytes).into_owned();
    if truncated {
        while !body.is_char_boundary(body.len()) {
            body.pop();
        }
        body.push_str("\n\n[File truncated: showing the first 512 KB]");
    }
    (body, truncated)
}

fn unix_secs(time: std::time::SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

fn sanitize_file_stem(raw: &str) -> String {
    let mut cleaned = String::new();
    for ch in raw.chars().take(MAX_STEM_CHARS * 2) {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let collapsed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let trimmed = collapsed.trim_matches(['.', ' ']);
    let mut stem: String = if trimmed.is_empty() {
        "Note".to_owned()
    } else {
        trimmed.chars().take(MAX_STEM_CHARS).collect()
    };
    stem = stem.trim_end_matches(['.', ' ']).to_owned();
    if stem.is_empty() {
        stem = "Note".to_owned();
    }
    if is_reserved_device_name(&stem) {
        format!("Note {stem}")
    } else {
        stem
    }
}

fn is_reserved_device_name(stem: &str) -> bool {
    let upper = stem.to_ascii_uppercase();
    let base = upper.split('.').next().unwrap_or(upper.as_str()).trim_end();
    matches!(
        base,
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_files_sorts_newest_and_filters() {
        let dir = tempfile::tempdir().unwrap();
        let notes_dir = dir.path().join("notes");
        std::fs::create_dir_all(&notes_dir).unwrap();
        std::fs::write(notes_dir.join("Groceries.md"), "oat milk\nlemons").unwrap();
        std::fs::write(notes_dir.join("Ideas.txt"), "build a launcher").unwrap();
        std::fs::write(notes_dir.join("ignore.json"), "{}").unwrap();
        std::fs::write(notes_dir.join("CAFÉ.md"), "CAFÉ body").unwrap();

        let mut store = NoteStore::load_dir(&notes_dir).unwrap();
        assert_eq!(store.notes.len(), 3);
        assert!(store.notes.iter().all(|note| note.id != "ignore.json"));
        let groceries = store
            .notes
            .iter()
            .find(|note| note.id == "Groceries.md")
            .unwrap();
        assert_eq!(groceries.title, "Groceries");
        assert_eq!(groceries.body, "oat milk\nlemons");
        assert!(!groceries.truncated);
        assert_eq!(
            store.filter_indices("lemons"),
            vec![
                store
                    .notes
                    .iter()
                    .position(|n| n.id == "Groceries.md")
                    .unwrap()
            ]
        );
        assert_eq!(store.filter_indices("CAFÉ").len(), 1);

        // Creating a file writes the raw body with no title prefix and picks unique names.
        let created = store.create_file("Groceries", "second list").unwrap();
        assert_eq!(created.id, "Groceries (2).md");
        assert_eq!(created.title, "Groceries (2)");
        assert_eq!(created.body, "second list");
        assert_eq!(
            std::fs::read_to_string(notes_dir.join("Groceries (2).md")).unwrap(),
            "second list"
        );
        assert_eq!(store.active().unwrap().id, "Groceries (2).md");

        // External additions and removals show up after refresh.
        std::fs::remove_file(notes_dir.join("Ideas.txt")).unwrap();
        std::fs::write(notes_dir.join("Later.md"), "changed outside").unwrap();
        store.refresh().unwrap();
        assert_eq!(store.notes.len(), 4);
        assert!(store.notes.iter().any(|note| note.id == "Later.md"));
    }

    #[test]
    fn sanitizes_titles_and_caps_large_files() {
        assert_eq!(sanitize_file_stem("  a/b:c?  "), "a b c");
        assert_eq!(sanitize_file_stem("..."), "Note");
        assert_eq!(sanitize_file_stem("CON"), "Note CON");
        assert_eq!(sanitize_file_stem(""), "Note");

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Big.md");
        let big = "x".repeat(MAX_NOTE_BYTES + 100);
        std::fs::write(&path, big).unwrap();
        let store = NoteStore::load_dir(dir.path()).unwrap();
        assert!(store.notes[0].truncated);
        assert!(store.notes[0].body.contains("truncated"));
        assert!(store.notes[0].body.len() < MAX_NOTE_BYTES + 100);
        let full = store.read_full_contents("Big.md").unwrap();
        assert_eq!(full.len(), MAX_NOTE_BYTES + 100);
    }

    #[test]
    fn migrates_legacy_notes_file_once_without_rewriting_backup() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("notes.json");
        let notes_dir = dir.path().join("notes");
        let json = r#"{"version":1,"notes":[
            {"id":"note-1","title":"Groceries","body":"oat milk\nlemons"},
            {"id":"note-2","title":"","body":"body only"},
            {"id":"note-3","title":"Title only","body":""}
        ]}"#;
        crate::secure_store::write_encrypted(&legacy, json.as_bytes()).unwrap();

        let migrated = NoteStore::load_or_migrate(&notes_dir, Some(&legacy)).unwrap();
        assert_eq!(migrated.notes.len(), 3);
        let groceries = std::fs::read_to_string(notes_dir.join("Groceries.md")).unwrap();
        assert_eq!(groceries, "oat milk\nlemons");
        assert!(notes_dir.join("Untitled note.md").exists());
        assert_eq!(
            std::fs::read_to_string(notes_dir.join("Title only.md")).unwrap(),
            "Title only"
        );
        assert!(legacy.exists(), "legacy notes.json stays as a backup");
        assert_eq!(migrated.directory(), Some(notes_dir.as_path()));

        // Emptying the folder must not trigger a second migration.
        for entry in std::fs::read_dir(&notes_dir).unwrap().flatten() {
            std::fs::remove_file(entry.path()).unwrap();
        }
        let reloaded = NoteStore::load_or_migrate(&notes_dir, Some(&legacy)).unwrap();
        assert!(reloaded.notes.is_empty());
    }

    #[test]
    fn corrupt_legacy_file_is_reported_and_left_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("notes.json");
        let notes_dir = dir.path().join("notes");
        std::fs::write(&legacy, "broken").unwrap();
        let err = NoteStore::load_or_migrate(&notes_dir, Some(&legacy)).unwrap_err();
        assert!(err.contains("Could not parse"));
        assert!(!notes_dir.exists());
        assert_eq!(std::fs::read_to_string(&legacy).unwrap(), "broken");

        let newer = dir.path().join("newer.json");
        std::fs::write(&newer, r#"{"version":2,"notes":[]}"#).unwrap();
        let err = NoteStore::load_or_migrate(&notes_dir, Some(&newer)).unwrap_err();
        assert!(err.contains("newer"));
        assert!(!notes_dir.exists());
    }
}
