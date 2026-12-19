//! Named scratchpad notes with DPAPI-encrypted local persistence.

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const MAX_NOTES: usize = 100;
pub const MAX_TITLE_CHARS: usize = 160;
pub const MAX_BODY_CHARS: usize = 5_000;
pub const MAX_TOTAL_CHARS: usize = 500_000;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteEntry {
    pub id: String,
    pub title: String,
    pub body: String,
    pub created_at: u64,
    pub updated_at: u64,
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NoteStore {
    pub version: u32,
    pub active_id: Option<String>,
    pub next_id: u64,
    pub notes: Vec<NoteEntry>,
}

impl Default for NoteStore {
    fn default() -> Self {
        Self {
            version: 1,
            active_id: None,
            next_id: 1,
            notes: Vec::new(),
        }
    }
}

impl NoteStore {
    pub fn load_file(path: &Path) -> Result<Self, String> {
        let raw = match crate::secure_store::read_to_string(path)? {
            Some(raw) => raw,
            None => return Ok(Self::default()),
        };
        let mut store: Self = serde_json::from_str(&raw)
            .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
        if store.version > 1 {
            return Err(format!(
                "{} was written by a newer version (file v{})",
                path.display(),
                store.version
            ));
        }
        store.version = 1;
        store.notes.truncate(MAX_NOTES);
        let mut seen_ids = std::collections::HashSet::new();
        store
            .notes
            .retain(|note| !note.id.trim().is_empty() && seen_ids.insert(note.id.clone()));
        let max_existing = store
            .notes
            .iter()
            .filter_map(|note| note.id.strip_prefix("note-")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0);
        store.next_id = store.next_id.max(max_existing.saturating_add(1)).max(1);
        store.enforce_limits();
        if store
            .active_id
            .as_deref()
            .is_none_or(|id| !store.notes.iter().any(|note| note.id == id))
        {
            store.active_id = store
                .notes
                .iter()
                .max_by_key(|note| note.updated_at)
                .map(|note| note.id.clone());
        }
        Ok(store)
    }

    pub fn save_file(&self, path: &Path) -> Result<(), String> {
        let mut clean = self.clone();
        clean.version = 1;
        clean.notes.truncate(MAX_NOTES);
        clean.enforce_limits();
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|err| format!("Could not encode notes: {err}"))?;
        crate::secure_store::write_encrypted(path, json.as_bytes())
    }

    fn enforce_limits(&mut self) {
        let mut remaining = MAX_TOTAL_CHARS;
        for note in &mut self.notes {
            let title_room = remaining.min(MAX_TITLE_CHARS);
            note.title = note.title.chars().take(title_room).collect();
            let used_title = note.title.chars().count();
            remaining = remaining.saturating_sub(used_title);
            let body_room = remaining.min(MAX_BODY_CHARS);
            note.body = note.body.chars().take(body_room).collect();
            remaining = remaining.saturating_sub(note.body.chars().count());
        }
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

    pub fn create_note(&mut self, now: u64) -> Option<NoteEntry> {
        if self.notes.len() >= MAX_NOTES {
            return None;
        }
        let mut chosen = None;
        for _ in 0..=MAX_NOTES {
            let candidate = format!("note-{}", self.next_id);
            self.next_id = self.next_id.saturating_add(1);
            if !self.notes.iter().any(|note| note.id == candidate) {
                chosen = Some(candidate);
                break;
            }
            if self.next_id == u64::MAX {
                break;
            }
        }
        let id = chosen?;
        let note = NoteEntry {
            id: id.clone(),
            title: String::new(),
            body: String::new(),
            created_at: now,
            updated_at: now,
        };
        self.notes.insert(0, note.clone());
        self.active_id = Some(id);
        Some(note)
    }

    pub fn update_active(&mut self, title: &str, body: &str, now: u64) -> bool {
        let Some(active_id) = self.active_id.clone() else {
            return false;
        };
        let other_chars: usize = self
            .notes
            .iter()
            .filter(|note| note.id != active_id)
            .map(|note| note.title.chars().count() + note.body.chars().count())
            .sum();
        let title: String = title.chars().take(MAX_TITLE_CHARS).collect();
        let title_chars = title.chars().count();
        let room = MAX_TOTAL_CHARS
            .saturating_sub(other_chars)
            .saturating_sub(title_chars)
            .min(MAX_BODY_CHARS);
        let body: String = body.chars().take(room).collect();
        let Some(note) = self.notes.iter_mut().find(|note| note.id == active_id) else {
            return false;
        };
        if note.title == title && note.body == body {
            return false;
        }
        note.title = title;
        note.body = body;
        note.updated_at = now;
        true
    }

    pub fn delete_note(&mut self, id: &str) -> Option<NoteEntry> {
        let pos = self.notes.iter().position(|note| note.id == id)?;
        let removed = self.notes.remove(pos);
        if self.active_id.as_deref() == Some(id) {
            self.active_id = self
                .notes
                .get(pos)
                .or_else(|| self.notes.get(pos.saturating_sub(1)))
                .map(|note| note.id.clone());
        }
        Some(removed)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_rename_filter_delete_and_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let mut store = NoteStore::default();
        let first = store.create_note(100).unwrap();
        assert!(store.update_active("Groceries", "oat milk\nlemons", 110));
        let second = store.create_note(120).unwrap();
        assert!(store.update_active("Ideas", "build a launcher", 130));
        assert_eq!(store.notes.len(), 2);
        assert_eq!(store.active_id.as_deref(), Some(second.id.as_str()));
        assert_eq!(store.filter_indices("lemons"), vec![1]);
        assert_eq!(store.filter_indices("BUILD"), vec![0]);
        assert_eq!(store.filter_indices("").len(), 2);

        assert!(store.set_active(&first.id));
        assert_eq!(store.active().unwrap().title, "Groceries");
        assert!(store.update_active("Groceries!", "oat milk", 140));
        assert!(store.delete_note(&first.id).is_some());
        assert_eq!(store.active_id.as_deref(), Some(second.id.as_str()));

        store.save_file(&path).unwrap();
        let raw = std::fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&raw));
        let loaded = NoteStore::load_file(&path).unwrap();
        assert_eq!(loaded, store);
    }

    #[test]
    fn enforces_limits_and_rejects_corrupt_or_newer_files() {
        let mut store = NoteStore::default();
        store.create_note(1).unwrap();
        let long = "x".repeat(MAX_BODY_CHARS + 20);
        assert!(store.update_active("title", &long, 2));
        assert_eq!(store.active().unwrap().body.chars().count(), MAX_BODY_CHARS);
        for i in 1..MAX_NOTES {
            store.create_note(10 + i as u64).unwrap();
        }
        assert!(store.create_note(999).is_none());

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        store.save_file(&path).unwrap();
        assert!(NoteStore::load_file(&path).is_ok());
        let mut newer = store.clone();
        newer.version = 7;
        crate::secure_store::write_encrypted(
            &path,
            serde_json::to_string(&newer).unwrap().as_bytes(),
        )
        .unwrap();
        assert!(NoteStore::load_file(&path).unwrap_err().contains("newer"));
        std::fs::write(&path, "broken").unwrap();
        assert!(NoteStore::load_file(&path).unwrap_err().contains("parse"));
    }

    #[test]
    fn reload_uses_max_suffix_and_total_budget_caps_titles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let store = NoteStore {
            version: 1,
            active_id: Some("note-9".into()),
            next_id: 1,
            notes: vec![NoteEntry {
                id: "note-9".into(),
                title: "Nine".into(),
                body: "body".into(),
                created_at: 1,
                updated_at: 1,
            }],
        };
        store.save_file(&path).unwrap();
        let mut loaded = NoteStore::load_file(&path).unwrap();
        assert!(loaded.next_id >= 10, "next_id must advance past note-9");
        let created = loaded.create_note(2).unwrap();
        assert_eq!(created.id, "note-10");

        // Exhausted IDs must not spin forever.
        let mut exhausted = NoteStore {
            version: 1,
            active_id: Some(format!("note-{}", u64::MAX)),
            next_id: u64::MAX,
            notes: vec![NoteEntry {
                id: format!("note-{}", u64::MAX),
                ..Default::default()
            }],
        };
        assert!(exhausted.create_note(5).is_none());

        // Duplicate and empty IDs are dropped on load, and Unicode filtering is case-insensitive.
        let dirty = NoteStore {
            version: 1,
            active_id: Some("note-2".into()),
            next_id: 1,
            notes: vec![
                NoteEntry {
                    id: "note-1".into(),
                    title: "CAFÉ".into(),
                    body: "first".into(),
                    created_at: 1,
                    updated_at: 1,
                },
                NoteEntry {
                    id: "note-1".into(),
                    title: "duplicate".into(),
                    body: "second".into(),
                    created_at: 2,
                    updated_at: 2,
                },
                NoteEntry {
                    id: "".into(),
                    title: "nameless".into(),
                    body: String::new(),
                    created_at: 3,
                    updated_at: 3,
                },
                NoteEntry {
                    id: "note-2".into(),
                    title: "Other".into(),
                    body: String::new(),
                    created_at: 4,
                    updated_at: 4,
                },
            ],
        };
        let dirty_path = dir.path().join("dirty.json");
        dirty.save_file(&dirty_path).unwrap();
        let mut loaded = NoteStore::load_file(&dirty_path).unwrap();
        assert_eq!(
            loaded
                .notes
                .iter()
                .map(|note| note.id.as_str())
                .collect::<Vec<_>>(),
            vec!["note-1", "note-2"]
        );
        assert!(loaded.next_id >= 3);
        assert_eq!(loaded.filter_indices("café"), vec![0]);
        assert!(loaded.create_note(10).is_some());

        // Titles are included in the total character budget.
        let mut capped = NoteStore::default();
        for i in 0..4u64 {
            capped.create_note(i).unwrap();
        }
        for note in &mut capped.notes {
            note.title = "t".repeat(MAX_TITLE_CHARS);
            note.body = "b".repeat(MAX_BODY_CHARS);
        }
        capped.save_file(&dir.path().join("capped.json")).unwrap();
        let capped = NoteStore::load_file(&dir.path().join("capped.json")).unwrap();
        let total: usize = capped
            .notes
            .iter()
            .map(|note| note.title.chars().count() + note.body.chars().count())
            .sum();
        assert!(total <= MAX_TOTAL_CHARS, "total was {total}");
    }
}
