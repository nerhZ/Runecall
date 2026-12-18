//! Clipboard history storage and retention policy.
//!
//! The worker in `platform::real` captures clipboard text; this module owns the in-memory list,
//! deduplication, caps, and atomic JSON persistence. All text stays on the local machine.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::RwLock;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::model::ClipEntry;

/// Most recent entries retained on disk.
pub const MAX_ENTRIES: usize = 200;
/// Entries older than this are dropped the next time the list is written or loaded.
pub const MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
/// Individual clips longer than this are skipped to keep search and persistence bounded.
pub const MAX_CLIP_CHARS: usize = 16_000;
/// Only this prefix of an entry is searched (the full text is still copied and previewed).
pub const MAX_SEARCH_CHARS: usize = 4_000;

const FILE_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpsertOutcome {
    Added(String),
    /// Identical text was already stored; the existing entry moved to the top.
    Deduped(String),
    SkippedEmpty,
    SkippedTooLarge,
}

impl UpsertOutcome {
    pub fn id(&self) -> Option<&str> {
        match self {
            UpsertOutcome::Added(id) | UpsertOutcome::Deduped(id) => Some(id),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardData {
    pub entries: Vec<ClipEntry>,
}

#[derive(Debug, Default)]
pub struct ClipboardStore {
    inner: RwLock<ClipboardData>,
}

static CLIP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// Opaque unique id for a freshly captured clip.
pub fn new_clip_id(now_millis: u128) -> String {
    let seq = CLIP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("clip-{now_millis:x}-{seq:x}")
}

impl ClipboardStore {
    pub fn new(entries: Vec<ClipEntry>) -> Self {
        Self { inner: RwLock::new(ClipboardData { entries }) }
    }

    pub fn read(&self) -> std::sync::RwLockReadGuard<'_, ClipboardData> {
        self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn write(&self) -> std::sync::RwLockWriteGuard<'_, ClipboardData> {
        self.inner.write().unwrap_or_else(|e| e.into_inner())
    }

    pub fn len(&self) -> usize {
        self.read().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn snapshot(&self) -> Vec<ClipEntry> {
        self.read().entries.clone()
    }

    pub fn replace_all(&self, entries: Vec<ClipEntry>) {
        self.write().entries = entries;
    }

    /// Apply the age and count limits. Entries are kept newest-first.
    pub fn prune(&self, now: u64) {
        let mut data = self.write();
        prune_entries(&mut data.entries, now);
    }

    pub fn clear(&self) -> usize {
        let removed = {
            let mut data = self.write();
            let count = data.entries.len();
            data.entries.clear();
            count
        };
        removed
    }

    pub fn remove(&self, id: &str) -> bool {
        let mut data = self.write();
        if let Some(index) = data.entries.iter().position(|entry| entry.id == id) {
            data.entries.remove(index);
            true
        } else {
            false
        }
    }

    /// Insert a clip at the top. Identical text is deduplicated by moving the existing entry up.
    pub fn upsert(&self, id: String, text: String, copied_at: u64) -> UpsertOutcome {
        if text.trim().is_empty() {
            return UpsertOutcome::SkippedEmpty;
        }
        let chars = text.chars().count();
        if chars > MAX_CLIP_CHARS {
            return UpsertOutcome::SkippedTooLarge;
        }
        let mut data = self.write();
        if let Some(index) = data.entries.iter().position(|entry| entry.text == text) {
            let mut entry = data.entries.remove(index);
            entry.copied_at = copied_at;
            entry.lines = text.lines().count().max(1) as u32;
            entry.chars = chars;
            let existing_id = entry.id.clone();
            data.entries.insert(0, entry);
            prune_entries(&mut data.entries, copied_at);
            UpsertOutcome::Deduped(existing_id)
        } else {
            let entry = ClipEntry::from_text(id.clone(), text, copied_at);
            data.entries.insert(0, entry);
            prune_entries(&mut data.entries, copied_at);
            UpsertOutcome::Added(id)
        }
    }

    /// Move an existing entry back to the top (used when copying it again).
    pub fn promote(&self, id: &str, now: u64) -> bool {
        let mut data = self.write();
        if let Some(index) = data.entries.iter().position(|entry| entry.id == id) {
            let mut entry = data.entries.remove(index);
            entry.copied_at = now;
            data.entries.insert(0, entry);
            prune_entries(&mut data.entries, now);
            true
        } else {
            false
        }
    }
}

pub fn prune_entries(entries: &mut Vec<ClipEntry>, now: u64) {
    entries.retain(|entry| {
        entry.chars <= MAX_CLIP_CHARS
            && !entry.text.trim().is_empty()
            && now.saturating_sub(entry.copied_at) <= MAX_AGE_SECS
    });
    entries.truncate(MAX_ENTRIES);
}

#[derive(Debug, Serialize, Deserialize)]
struct ClipboardFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    entries: Vec<ClipEntry>,
}

fn default_version() -> u32 {
    FILE_VERSION
}

/// Load history from disk. A missing file is an empty history; corrupt JSON is an error and
/// leaves the existing file untouched.
pub fn load_file(path: &Path, now: u64) -> Result<Vec<ClipEntry>, String> {
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
    };
    let mut file: ClipboardFile = serde_json::from_str(&raw)
        .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
    if file.version > FILE_VERSION {
        return Err(format!(
            "{} was written by a newer version (file v{}, supported v{FILE_VERSION})",
            path.display(),
            file.version
        ));
    }
    // Recompute derived metadata defensively.
    for entry in &mut file.entries {
        entry.lines = entry.text.lines().count().max(1) as u32;
        entry.chars = entry.text.chars().count();
    }
    prune_entries(&mut file.entries, now);
    Ok(file.entries)
}

/// Atomically write history as pretty JSON. The temporary file lives beside the target so the
/// final rename stays on the same volume.
pub fn save_file(path: &Path, entries: &[ClipEntry]) -> Result<(), String> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)
            .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
    }
    let payload = ClipboardFile { version: FILE_VERSION, entries: entries.to_vec() };
    let json = serde_json::to_string_pretty(&payload)
        .map_err(|err| format!("Could not encode clipboard history: {err}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("clipboard.json");
    let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    fs::write(&tmp, json).map_err(|err| format!("Could not write {}: {err}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("Could not replace {}: {err}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(id: &str, text: &str, at: u64) -> ClipEntry {
        ClipEntry::from_text(id.to_owned(), text.to_owned(), at)
    }

    #[test]
    fn upsert_rejects_empty_and_oversized() {
        let store = ClipboardStore::new(Vec::new());
        assert_eq!(store.upsert("a".into(), "  \n\t ".into(), 100), UpsertOutcome::SkippedEmpty);
        let huge = "x".repeat(MAX_CLIP_CHARS + 1);
        assert_eq!(store.upsert("b".into(), huge, 100), UpsertOutcome::SkippedTooLarge);
        assert!(store.is_empty());
        let exact = "x".repeat(MAX_CLIP_CHARS);
        assert_eq!(store.upsert("c".into(), exact, 100), UpsertOutcome::Added("c".into()));
        assert_eq!(store.len(), 1);
    }

    #[test]
    fn duplicate_text_moves_existing_entry_to_top_and_keeps_id() {
        let store = ClipboardStore::new(Vec::new());
        store.upsert("one".into(), "first".into(), 100);
        store.upsert("two".into(), "second".into(), 110);
        store.upsert("three".into(), "third".into(), 120);
        assert_eq!(store.read().entries[0].id, "three");

        let outcome = store.upsert("new-id".into(), "first".into(), 130);
        assert_eq!(outcome, UpsertOutcome::Deduped("one".into()));
        let data = store.read();
        let ids: Vec<&str> = data.entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["one", "three", "two"]);
        assert_eq!(data.entries[0].copied_at, 130);
        assert_eq!(data.entries.len(), 3);
    }

    #[test]
    fn cap_and_age_trim_newest_first() {
        let now = 1_000_000_000u64;
        let mut entries: Vec<ClipEntry> = (0..(MAX_ENTRIES + 25))
            .map(|i| clip(&format!("id{i}"), &format!("text {i}"), now - i as u64))
            .collect();
        let old = clip("old", "expired", now - MAX_AGE_SECS - 1);
        entries.push(old);
        let store = ClipboardStore::new(entries);
        store.prune(now);
        let data = store.read();
        assert_eq!(data.entries.len(), MAX_ENTRIES);
        assert!(data.entries.iter().all(|e| e.id != "old"));
        assert_eq!(data.entries[0].id, "id0");
    }

    #[test]
    fn remove_promote_clear() {
        let store = ClipboardStore::new(Vec::new());
        store.upsert("a".into(), "alpha".into(), 100);
        store.upsert("b".into(), "beta".into(), 110);
        store.upsert("c".into(), "gamma".into(), 120);
        assert!(store.promote("a", 130));
        assert_eq!(store.read().entries[0].id, "a");
        assert_eq!(store.read().entries[0].copied_at, 130);
        assert!(store.remove("b"));
        assert!(!store.remove("missing"));
        assert_eq!(store.len(), 2);
        assert_eq!(store.clear(), 2);
        assert!(store.is_empty());
    }

    #[test]
    fn persist_roundtrip_and_corrupt_file_handling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("clipboard.json");
        let now = 2_000_000_000u64;
        assert_eq!(load_file(&path, now).unwrap(), Vec::<ClipEntry>::new());
        let entries = vec![clip("b", "second", now - 20), clip("a", "first\nline", now - 10)];
        save_file(&path, &entries).unwrap();
        let loaded = load_file(&path, now).unwrap();
        assert_eq!(loaded, entries);
        assert!(loaded[1].text.contains('\n'));
        let leftovers: Vec<_> = fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "atomic write leaves no temp file");

        fs::write(&path, "{ not json").unwrap();
        let err = load_file(&path, now).unwrap_err();
        assert!(err.contains("Could not parse"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ not json");
    }

    #[test]
    fn ids_from_the_same_millisecond_are_unique() {
        let a = new_clip_id(1234);
        let b = new_clip_id(1234);
        assert_ne!(a, b);
    }
}
