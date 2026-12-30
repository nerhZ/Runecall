//! Clipboard history storage and retention policy.
//!
//! The native worker captures clipboard text and images; this module owns the in-memory list,
//! deduplication, caps, typed entries, and atomic JSON persistence. All data stays local.

use std::collections::HashSet;
use std::collections::hash_map::RandomState;
use std::fs;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::model::{ClipEntry, classify_text};

/// Most recent non-pinned entries retained on disk.
pub const MAX_ENTRIES: usize = 200;
/// Entries older than this are dropped the next time the list is written or loaded.
pub const MAX_AGE_SECS: u64 = 30 * 24 * 60 * 60;
/// Individual clips longer than this are skipped to keep search and persistence bounded.
pub const MAX_CLIP_CHARS: usize = 16_000;
/// Only this prefix of an entry is searched (the full text is still copied and previewed).
pub const MAX_SEARCH_CHARS: usize = 4_000;
/// Non-pinned images retained in history. Pinned images are exempt.
pub const MAX_IMAGES: usize = 60;
/// Upper bound on files captured from a single `CF_HDROP` clipboard copy.
pub const MAX_FILES_CAPTURED: usize = 64;

const FILE_VERSION: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpsertOutcome {
    Added(String),
    /// Identical content was already stored; the existing entry moved to the top.
    Deduped(String),
    SkippedEmpty,
    SkippedTooLarge,
}

#[derive(Clone, Debug, Default)]
pub struct ClipboardData {
    pub entries: Vec<ClipEntry>,
}

#[derive(Debug)]
pub struct ClipboardStore {
    inner: RwLock<ClipboardData>,
    /// Bumped on every `write()` so `snapshot_arc()` only clones when entries change.
    version: AtomicU64,
    snapshot_cache: RwLock<Option<(u64, std::sync::Arc<Vec<ClipEntry>>)>>,
    /// Pinned IDs mirrored from local prefs so worker writes never trim a pin.
    pinned: RwLock<Vec<String>>,
    /// False when startup failed to parse `clipboard.json` (or saw a newer version), preventing
    /// automatic writes and orphan-image cleanup from destroying unreadable history.
    persist_enabled: AtomicBool,
}

impl Default for ClipboardStore {
    fn default() -> Self {
        Self {
            inner: RwLock::new(ClipboardData::default()),
            version: AtomicU64::new(0),
            snapshot_cache: RwLock::new(None),
            pinned: RwLock::new(Vec::new()),
            persist_enabled: AtomicBool::new(true),
        }
    }
}

static CLIP_SEQUENCE: AtomicU64 = AtomicU64::new(1);

fn process_nonce() -> u64 {
    static NONCE: OnceLock<u64> = OnceLock::new();
    *NONCE.get_or_init(|| {
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u32(std::process::id());
        hasher.finish()
    })
}

/// Opaque unique id for a freshly captured clip (unique across restarts and clock jumps).
pub fn new_clip_id(now_millis: u128) -> String {
    let seq = CLIP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let nonce = (process_nonce() & 0xFFFF_FFFF) as u32;
    format!("clip-{now_millis:x}-{nonce:x}-{seq:x}")
}

/// Validate that a persisted clipboard image name is a single safe filename component
/// (no directory separators, drive prefixes, or `..` traversal).
pub fn is_safe_image_filename(name: &str) -> bool {
    if name.is_empty() || name.contains(['/', '\\', ':', '\0']) {
        return false;
    }
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

fn normalized_source_app(source_app: Option<String>) -> Option<String> {
    source_app
        .map(|app| app.trim().to_owned())
        .filter(|app| !app.is_empty())
}

fn normalized_file_list(files: Vec<String>) -> Vec<String> {
    files
        .into_iter()
        .map(|path| path.trim().to_owned())
        .filter(|path| !path.is_empty())
        .take(MAX_FILES_CAPTURED)
        .collect()
}

impl ClipboardStore {
    pub fn new(entries: Vec<ClipEntry>) -> Self {
        Self {
            inner: RwLock::new(ClipboardData { entries }),
            version: AtomicU64::new(0),
            snapshot_cache: RwLock::new(None),
            pinned: RwLock::new(Vec::new()),
            persist_enabled: AtomicBool::new(true),
        }
    }

    pub fn set_persist_enabled(&self, enabled: bool) {
        self.persist_enabled.store(enabled, Ordering::Release);
    }

    pub fn is_persist_enabled(&self) -> bool {
        self.persist_enabled.load(Ordering::Acquire)
    }

    /// Mirror the current pinned IDs into the store. Pruning in worker writes respects them.
    pub fn set_pinned(&self, ids: &[String]) {
        *self.pinned.write().unwrap_or_else(|e| e.into_inner()) = ids.to_vec();
    }

    fn pinned_ids(&self) -> Vec<String> {
        self.pinned
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn read(&self) -> std::sync::RwLockReadGuard<'_, ClipboardData> {
        self.inner.read().unwrap_or_else(|e| e.into_inner())
    }

    pub fn write(&self) -> std::sync::RwLockWriteGuard<'_, ClipboardData> {
        let guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        self.version.fetch_add(1, Ordering::Release);
        guard
    }

    /// Return a cached `Arc` of current clipboard entries, cloning only after a `write()`.
    pub fn snapshot_arc(&self) -> std::sync::Arc<Vec<ClipEntry>> {
        let data = self.read();
        let version = self.version.load(Ordering::Acquire);
        if let Some((cached_ver, arc)) = self
            .snapshot_cache
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            && *cached_ver == version
        {
            return std::sync::Arc::clone(arc);
        }
        let arc = std::sync::Arc::new(data.entries.clone());
        *self
            .snapshot_cache
            .write()
            .unwrap_or_else(|e| e.into_inner()) = Some((version, std::sync::Arc::clone(&arc)));
        arc
    }

    pub fn len(&self) -> usize {
        self.read().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn replace_all(&self, entries: Vec<ClipEntry>) {
        self.write().entries = entries;
    }

    /// Apply the age and count limits. Pinned entries are exempt. Entries are newest-first.
    #[cfg(test)]
    pub fn prune(&self, now: u64) {
        let pinned = self.pinned_ids();
        let mut data = self.write();
        prune_entries_with_pins(&mut data.entries, now, &pinned);
    }

    /// Prune with pinned IDs exempt from age and count trimming.
    pub fn prune_with_pins(&self, now: u64, pinned: &[String]) {
        let mut data = self.write();
        prune_entries_with_pins(&mut data.entries, now, pinned);
    }

    pub fn clear(&self) -> usize {
        {
            let mut data = self.write();
            let count = data.entries.len();
            data.entries.clear();
            count
        }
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

    /// Insert a text clip at the top. Identical text is deduplicated by moving the existing entry up.
    #[cfg(test)]
    pub fn upsert(&self, id: String, text: String, copied_at: u64) -> UpsertOutcome {
        self.upsert_with_source(id, text, copied_at, None)
    }

    /// Insert a text clip with its owning application label (when known).
    pub fn upsert_with_source(
        &self,
        id: String,
        text: String,
        copied_at: u64,
        source_app: Option<String>,
    ) -> UpsertOutcome {
        if text.trim().is_empty() {
            return UpsertOutcome::SkippedEmpty;
        }
        let source_app = normalized_source_app(source_app);
        let chars = text.chars().count();
        if chars > MAX_CLIP_CHARS {
            return UpsertOutcome::SkippedTooLarge;
        }
        let pinned = self.pinned_ids();
        let mut data = self.write();
        if let Some(index) = data
            .entries
            .iter()
            .position(|entry| !entry.is_image() && !entry.is_files() && entry.text == text)
        {
            let mut entry = data.entries.remove(index);
            entry.copied_at = copied_at;
            entry.lines = text.lines().count().max(1) as u32;
            entry.chars = chars;
            entry.kind = classify_text(&text);
            if source_app.is_some() {
                entry.source_app = source_app;
            }
            let existing_id = entry.id.clone();
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Deduped(existing_id)
        } else {
            let entry =
                ClipEntry::from_text(id.clone(), text, copied_at).with_source_app(source_app);
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Added(id)
        }
    }

    /// Insert a captured `CF_HDROP` file/folder clip. Dedupes by the normalised path list.
    #[cfg(test)]
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn upsert_files(&self, id: String, files: Vec<String>, copied_at: u64) -> UpsertOutcome {
        self.upsert_files_with_source(id, files, copied_at, None)
    }

    /// Insert a captured `CF_HDROP` file/folder clip with its owning application label.
    pub fn upsert_files_with_source(
        &self,
        id: String,
        files: Vec<String>,
        copied_at: u64,
        source_app: Option<String>,
    ) -> UpsertOutcome {
        let files = normalized_file_list(files);
        if files.is_empty() {
            return UpsertOutcome::SkippedEmpty;
        }
        let source_app = normalized_source_app(source_app);
        let key = file_list_key(&files);
        let pinned = self.pinned_ids();
        let mut data = self.write();
        if let Some(index) = data
            .entries
            .iter()
            .position(|entry| entry.is_files() && file_list_key(&entry.files) == key)
        {
            let mut entry = data.entries.remove(index);
            entry.copied_at = copied_at;
            entry.text = files.join("\n");
            entry.lines = files.len().max(1) as u32;
            entry.chars = entry.text.chars().count();
            entry.files = files;
            if source_app.is_some() {
                entry.source_app = source_app;
            }
            let existing_id = entry.id.clone();
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Deduped(existing_id)
        } else {
            let entry =
                ClipEntry::from_files(id.clone(), files, copied_at).with_source_app(source_app);
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Added(id)
        }
    }

    /// Insert a captured image clip. Dedupes by the content-addressed image file name.
    #[cfg(test)]
    pub fn upsert_image(
        &self,
        id: String,
        image_file: String,
        width: u32,
        height: u32,
        copied_at: u64,
    ) -> UpsertOutcome {
        self.upsert_image_with_source(id, image_file, width, height, copied_at, None)
    }

    /// Insert a captured image clip with its owning application label (when known).
    pub fn upsert_image_with_source(
        &self,
        id: String,
        image_file: String,
        width: u32,
        height: u32,
        copied_at: u64,
        source_app: Option<String>,
    ) -> UpsertOutcome {
        let source_app = normalized_source_app(source_app);
        let pinned = self.pinned_ids();
        let mut data = self.write();
        if let Some(index) = data
            .entries
            .iter()
            .position(|entry| entry.is_image() && entry.image_file.as_deref() == Some(&image_file))
        {
            let mut entry = data.entries.remove(index);
            entry.copied_at = copied_at;
            if source_app.is_some() {
                entry.source_app = source_app;
            }
            let existing_id = entry.id.clone();
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Deduped(existing_id)
        } else {
            let entry = ClipEntry::from_image(id.clone(), image_file, width, height, copied_at)
                .with_source_app(source_app);
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, copied_at, &pinned);
            UpsertOutcome::Added(id)
        }
    }

    /// Store OCR text for an image entry. Returns true when the entry changed.
    pub fn set_ocr_text(&self, id: &str, text: String) -> bool {
        let mut data = self.write();
        let Some(entry) = data
            .entries
            .iter_mut()
            .find(|entry| entry.id == id && entry.is_image())
        else {
            return false;
        };
        let version_changed = entry.ocr_version != crate::model::OCR_PIPELINE_VERSION;
        if entry.ocr_text.as_deref() == Some(text.as_str()) && !version_changed {
            return false;
        }
        entry.ocr_text = Some(text);
        entry.ocr_version = crate::model::OCR_PIPELINE_VERSION;
        true
    }

    /// Remove all stored OCR text (used when the OCR setting is turned off).
    pub fn clear_ocr_text(&self) -> bool {
        let mut data = self.write();
        let mut changed = false;
        for entry in &mut data.entries {
            if entry.is_image() && (entry.ocr_text.take().is_some() || entry.ocr_version != 0) {
                entry.ocr_version = 0;
                changed = true;
            }
        }
        changed
    }

    /// Move an existing entry back to the top (used when copying it again).
    pub fn promote(&self, id: &str, now: u64) -> bool {
        let pinned = self.pinned_ids();
        let mut data = self.write();
        if let Some(index) = data.entries.iter().position(|entry| entry.id == id) {
            let mut entry = data.entries.remove(index);
            entry.copied_at = now;
            data.entries.insert(0, entry);
            prune_entries_with_pins(&mut data.entries, now, &pinned);
            true
        } else {
            false
        }
    }
}

/// Prune non-pinned entries by age/size/count. Pinned entries always survive regardless of age
/// or the 200-entry cap.
fn normalized_file_key(path: &str) -> String {
    let mut raw = path.trim().replace('/', "\\");
    while raw.len() > 3 && raw.ends_with('\\') {
        raw.pop();
    }
    if cfg!(windows) {
        raw.to_ascii_lowercase()
    } else {
        raw
    }
}

fn file_list_key(files: &[String]) -> Vec<String> {
    files.iter().map(|path| normalized_file_key(path)).collect()
}

pub fn prune_entries_with_pins(entries: &mut Vec<ClipEntry>, now: u64, pinned: &[String]) {
    let pinned_set: HashSet<&str> = pinned.iter().map(String::as_str).collect();
    let is_pinned =
        |entry: &ClipEntry| !pinned_set.is_empty() && pinned_set.contains(entry.id.as_str());
    let mut kept_non_pinned = 0usize;
    entries.retain(|entry| {
        let structurally_valid = if entry.is_image() {
            entry.image_file.is_some()
        } else if entry.is_files() {
            !entry.files.is_empty()
        } else {
            entry.chars <= MAX_CLIP_CHARS && !entry.text.trim().is_empty()
        };
        if !structurally_valid {
            return false;
        }
        // Pinned entries are exempt from age, count, and image-cap trimming, but broken rows are
        // still removed so the clipboard UI never renders a corrupt pinned entry.
        if is_pinned(entry) {
            return true;
        }
        let valid = now.saturating_sub(entry.copied_at) <= MAX_AGE_SECS;
        if !valid || kept_non_pinned >= MAX_ENTRIES {
            return false;
        }
        kept_non_pinned += 1;
        true
    });
    // Cap non-pinned images oldest-first; pinned images never count toward the cap.
    let mut kept_images = 0usize;
    entries.retain(|entry| {
        if entry.is_image() && !is_pinned(entry) {
            if kept_images >= MAX_IMAGES {
                return false;
            }
            kept_images += 1;
        }
        true
    });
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

/// Load history from disk. Version 1 text-only files migrate transparently to typed entries.
/// A missing file is an empty history; corrupt JSON is an error and leaves the file untouched.
#[cfg(test)]
pub fn load_file(path: &Path, now: u64) -> Result<Vec<ClipEntry>, String> {
    load_file_with_pins(path, now, &[])
}

/// Load history from disk while exempting `pinned` IDs from age, count, and image-cap trimming.
pub fn load_file_with_pins(
    path: &Path,
    now: u64,
    pinned: &[String],
) -> Result<Vec<ClipEntry>, String> {
    let raw = match crate::secure_store::read_json_to_string(path)? {
        Some(raw) => raw,
        None => return Ok(Vec::new()),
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
    // Recompute derived metadata defensively, validate image filenames, and migrate text kinds.
    for entry in &mut file.entries {
        if let Some(name) = entry.image_file.as_deref()
            && !is_safe_image_filename(name)
        {
            entry.image_file = None;
            entry.image_width = None;
            entry.image_height = None;
        }
        if entry.is_image() {
            if entry.image_file.is_some() {
                entry.lines = 0;
                entry.chars = 0;
                entry.files.clear();
            } else {
                entry.kind = classify_text(&entry.text);
                entry.lines = entry.text.lines().count().max(1) as u32;
                entry.chars = entry.text.chars().count();
                entry.files.clear();
                entry.ocr_text = None;
                entry.ocr_version = 0;
            }
        } else if entry.is_files() {
            // Trim/cap persisted paths and keep the derived text and counters consistent.
            let files = normalized_file_list(std::mem::take(&mut entry.files));
            entry.image_file = None;
            entry.image_width = None;
            entry.image_height = None;
            entry.ocr_text = None;
            entry.ocr_version = 0;
            if !files.is_empty() {
                entry.kind = crate::model::ClipKind::Files;
                entry.text = files.join("\n");
                entry.lines = files.len().max(1) as u32;
                entry.chars = entry.text.chars().count();
                entry.files = files;
            } else {
                entry.kind = classify_text(&entry.text);
                entry.lines = entry.text.lines().count().max(1) as u32;
                entry.chars = entry.text.chars().count();
            }
        } else {
            // Clear any stray image metadata from pre-fix text-over-image collisions.
            entry.image_file = None;
            entry.image_width = None;
            entry.image_height = None;
            entry.files.clear();
            entry.ocr_text = None;
            entry.ocr_version = 0;
            // Older files have no `kind`; recompute from content so URLs/colours become typed.
            entry.kind = classify_text(&entry.text);
            entry.lines = entry.text.lines().count().max(1) as u32;
            entry.chars = entry.text.chars().count();
        }
    }
    prune_entries_with_pins(&mut file.entries, now, pinned);
    Ok(file.entries)
}

#[derive(Serialize)]
struct ClipboardFileRef<'a> {
    version: u32,
    entries: &'a [ClipEntry],
}

/// Atomically write typed history as compact encrypted JSON without cloning `entries`.
pub fn save_file(path: &Path, entries: &[ClipEntry]) -> Result<(), String> {
    let payload = ClipboardFileRef {
        version: FILE_VERSION,
        entries,
    };
    let json = serde_json::to_vec(&payload)
        .map_err(|err| format!("Could not encode clipboard history: {err}"))?;
    crate::secure_store::write_encrypted(path, &json)
}

/// Folder holding content-addressed clipboard image PNGs next to `clipboard.json`.
pub fn images_dir_for(clipboard_path: &Path) -> std::path::PathBuf {
    clipboard_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("clipboard-images")
}

/// Delete image files under `images_dir` that no entry references. Only files named `img-*.png`
/// are touched, so unrelated files are never removed.
#[cfg(test)]
pub fn cleanup_orphan_images(images_dir: &Path, entries: &[ClipEntry]) -> Result<usize, String> {
    cleanup_orphan_images_with_status(images_dir, entries).map(|(removed, _)| removed)
}

/// Variant of orphan cleanup that also reports whether any individual `remove_file` call failed,
/// so background workers can retry on a later persist.
pub fn cleanup_orphan_images_with_status(
    images_dir: &Path,
    entries: &[ClipEntry],
) -> Result<(usize, bool), String> {
    let referenced: HashSet<&str> = entries
        .iter()
        .filter_map(|e| e.image_file.as_deref())
        .collect();
    let read = match fs::read_dir(images_dir) {
        Ok(read) => read,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok((0, false)),
        Err(err) => return Err(format!("Could not read {}: {err}", images_dir.display())),
    };
    let mut removed = 0usize;
    let mut had_error = false;
    for entry in read.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("img-") && name.ends_with(".png")) {
            continue;
        }
        if !referenced.contains(name.as_ref()) {
            match fs::remove_file(entry.path()) {
                Ok(()) => removed += 1,
                Err(_) => had_error = true,
            }
        }
    }
    Ok((removed, had_error))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ClipKind;

    fn clip(id: &str, text: &str, at: u64) -> ClipEntry {
        ClipEntry::from_text(id.to_owned(), text.to_owned(), at)
    }

    #[test]
    fn upsert_rejects_empty_and_oversized() {
        let store = ClipboardStore::new(Vec::new());
        assert_eq!(
            store.upsert("a".into(), "  \n\t ".into(), 100),
            UpsertOutcome::SkippedEmpty
        );
        let huge = "x".repeat(MAX_CLIP_CHARS + 1);
        assert_eq!(
            store.upsert("b".into(), huge, 100),
            UpsertOutcome::SkippedTooLarge
        );
        assert!(store.is_empty());
        let exact = "x".repeat(MAX_CLIP_CHARS);
        assert_eq!(
            store.upsert("c".into(), exact, 100),
            UpsertOutcome::Added("c".into())
        );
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
    fn pinned_entries_are_exempt_from_age_and_count_trimming() {
        let now = 1_000_000_000u64;
        let mut entries: Vec<ClipEntry> = (0..(MAX_ENTRIES + 5))
            .map(|i| clip(&format!("id{i}"), &format!("text {i}"), now - i as u64))
            .collect();
        entries.push(clip("pinned-old", "keep me", now - MAX_AGE_SECS - 50));
        entries.push(clip("pinned-new", "keep me too", now - MAX_AGE_SECS - 10));
        let pinned = vec!["pinned-old".to_owned(), "pinned-new".to_owned()];
        prune_entries_with_pins(&mut entries, now, &pinned);
        assert!(entries.iter().any(|e| e.id == "pinned-old"));
        assert!(entries.iter().any(|e| e.id == "pinned-new"));
        let non_pinned = entries.iter().filter(|e| !pinned.contains(&e.id)).count();
        assert_eq!(
            non_pinned, MAX_ENTRIES,
            "pins do not consume the non-pinned cap"
        );
    }

    #[test]
    fn image_cap_keeps_newest_and_pins_are_exempt() {
        let now = 1_000_000_000u64;
        let mut entries: Vec<ClipEntry> = (0..(MAX_IMAGES + 4))
            .map(|i| {
                ClipEntry::from_image(
                    format!("img{i}"),
                    format!("img-{i}.png"),
                    1,
                    1,
                    now - i as u64,
                )
            })
            .collect();
        entries.push(ClipEntry::from_image(
            "img-pinned".into(),
            "img-pinned.png".into(),
            1,
            1,
            now - MAX_AGE_SECS - 100,
        ));
        let pinned = vec!["img-pinned".to_owned()];
        prune_entries_with_pins(&mut entries, now, &pinned);
        assert!(entries.iter().any(|e| e.id == "img-pinned"));
        let non_pinned = entries.iter().filter(|e| e.id != "img-pinned").count();
        assert_eq!(non_pinned, MAX_IMAGES);
        assert!(entries.iter().any(|e| e.id == "img0"), "newest kept");
        assert!(
            !entries.iter().any(|e| e.id == "img63"),
            "oldest dropped past MAX_IMAGES"
        );
    }

    #[test]
    fn load_file_with_pins_preserves_old_pins_and_text_never_corrupts_images() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let now = 1_000_000_000u64;
        let old_pin = clip("pin-old", "keep forever", now - MAX_AGE_SECS - 999);
        let old_normal = clip("old-normal", "expire me", now - MAX_AGE_SECS - 999);
        save_file(&path, &[old_pin, old_normal]).unwrap();
        let loaded = load_file_with_pins(&path, now, &["pin-old".to_owned()]).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "pin-old");

        let store = ClipboardStore::new(Vec::new());
        store.upsert_image("img-1".into(), "img-abc.png".into(), 96, 64, now);
        let placeholder = store.read().entries[0].text.clone();
        let outcome = store.upsert("txt-1".into(), placeholder, now + 1);
        assert_eq!(outcome, UpsertOutcome::Added("txt-1".into()));
        let entries = store.read();
        assert_eq!(entries.entries.len(), 2);
        assert!(
            entries
                .entries
                .iter()
                .any(|e| e.id == "img-1" && e.is_image())
        );

        assert!(is_safe_image_filename("img-abc.png"));
        assert!(!is_safe_image_filename("../secret.png"));
        assert!(!is_safe_image_filename("sub/img.png"));
        assert!(!is_safe_image_filename("C:\\img.png"));
    }

    #[test]
    fn mirrored_pins_survive_worker_upserts_and_pruning() {
        let store = ClipboardStore::new(Vec::new());
        store.set_pinned(&["pinned".to_owned()]);
        store.upsert("pinned".into(), "pinned text".into(), 1);
        for i in 0..(MAX_ENTRIES + 5) {
            store.upsert(format!("id{i}"), format!("text {i}"), 100 + i as u64);
        }
        assert!(
            store.read().entries.iter().any(|e| e.id == "pinned"),
            "worker writes respect mirrored pins"
        );
        assert_eq!(store.read().entries.len(), MAX_ENTRIES + 1);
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
    fn typed_text_entries_are_classified_and_images_upsert_dedupe() {
        let store = ClipboardStore::new(Vec::new());
        store.upsert("url".into(), "https://example.com".into(), 100);
        store.upsert("colour".into(), "#ff8800".into(), 100);
        assert_eq!(store.read().entries[0].kind, ClipKind::Color);
        assert_eq!(store.read().entries[1].kind, ClipKind::Url);

        assert_eq!(
            store.upsert_image("img1".into(), "img-abc.png".into(), 640, 480, 110),
            UpsertOutcome::Added("img1".into())
        );
        assert_eq!(
            store.upsert_image("img2".into(), "img-abc.png".into(), 640, 480, 120),
            UpsertOutcome::Deduped("img1".into())
        );
        let entries = store.read();
        assert_eq!(entries.entries[0].kind, ClipKind::Image);
        assert_eq!(entries.entries[0].id, "img1");
        assert_eq!(entries.entries[0].copied_at, 120);
        assert_eq!(entries.entries.len(), 3);
    }

    #[test]
    fn persist_roundtrip_and_corrupt_file_handling() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("clipboard.json");
        let now = 2_000_000_000u64;
        assert_eq!(load_file(&path, now).unwrap(), Vec::<ClipEntry>::new());
        let entries = vec![
            ClipEntry::from_image("img".into(), "img-a.png".into(), 10, 20, now - 5),
            clip("b", "second", now - 20),
            clip("a", "first\nline", now - 10),
        ];
        save_file(&path, &entries).unwrap();
        let loaded = load_file(&path, now).unwrap();
        assert_eq!(loaded, entries);
        assert!(loaded[2].text.contains('\n'));
        let encrypted = fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&encrypted));
        assert!(
            !encrypted
                .windows(b"first".len())
                .any(|window| window == b"first"),
            "plaintext must not appear in the encrypted file"
        );
        let raw = crate::secure_store::read_to_string(&path).unwrap().unwrap();
        assert!(raw.contains("\"version\":3"));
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
    fn source_app_and_persisted_file_lists_are_trimmed_and_consistent() {
        let store = ClipboardStore::new(Vec::new());
        store.upsert_with_source("a".into(), "hello".into(), 100, Some("   ".into()));
        assert_eq!(store.read().entries[0].source_app, None);
        store.upsert_with_source("a".into(), "hello".into(), 110, Some("  Notes  ".into()));
        assert_eq!(store.read().entries[0].source_app.as_deref(), Some("Notes"));
        store.upsert_with_source("a".into(), "hello".into(), 120, Some(" \t ".into()));
        assert_eq!(
            store.read().entries[0].source_app.as_deref(),
            Some("Notes"),
            "whitespace-only source app must not erase a known one on dedupe"
        );
        store.upsert_files_with_source(
            "f1".into(),
            vec!["  C:\\one.txt  ".into(), "   ".into(), "C:\\two.txt".into()],
            130,
            Some("   ".into()),
        );
        let entry = store.read().entries[0].clone();
        assert_eq!(
            entry.files,
            vec!["C:\\one.txt".to_owned(), "C:\\two.txt".to_owned()]
        );
        assert_eq!(entry.text, "C:\\one.txt\nC:\\two.txt");
        assert_eq!(entry.source_app, None);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let now = 1_000_000_000u64;
        let mut raw = ClipEntry::from_files(
            "files".into(),
            vec!["  C:\\a.txt  ".into(), "  ".into(), "C:\\b.txt".into()],
            now,
        );
        raw.text = "stale text".into();
        save_file(&path, &[raw]).unwrap();
        let loaded = load_file(&path, now).unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(
            loaded[0].files,
            vec!["C:\\a.txt".to_owned(), "C:\\b.txt".to_owned()]
        );
        assert_eq!(loaded[0].text, "C:\\a.txt\nC:\\b.txt");
        assert_eq!(loaded[0].chars, "C:\\a.txt\nC:\\b.txt".chars().count());
        assert_eq!(loaded[0].lines, 2);
    }

    #[test]
    fn version_one_file_migrates_to_typed_entries() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let now = 2_000_000_000u64;
        let v1 = format!(
            r#"{{"version":1,"entries":[{{"id":"a","text":"https://example.com","copied_at":{},"lines":1,"chars":19}},{{"id":"b","text":"plain","copied_at":{},"lines":1,"chars":5}}]}}"#,
            now - 5,
            now - 10
        );
        fs::write(&path, v1).unwrap();
        let loaded = load_file(&path, now).unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].kind, ClipKind::Url);
        assert_eq!(loaded[1].kind, ClipKind::Text);
        // Saving writes the new schema (encrypted at rest).
        save_file(&path, &loaded).unwrap();
        let raw = crate::secure_store::read_to_string(&path).unwrap().unwrap();
        assert!(raw.contains("\"version\":3"));
        assert!(raw.contains("\"kind\":\"url\""));
    }

    #[cfg(windows)]
    #[test]
    fn file_entries_dedupe_and_ocr_text_roundtrip_through_store() {
        let store = ClipboardStore::new(Vec::new());
        assert_eq!(
            store.upsert_files("f0".into(), vec!["  ".into()], 1),
            UpsertOutcome::SkippedEmpty
        );
        assert_eq!(
            store.upsert_files(
                "f1".into(),
                vec![r"C:\Temp\One.txt".into(), r"C:\Temp\Two.txt".into()],
                100
            ),
            UpsertOutcome::Added("f1".into())
        );
        assert_eq!(
            store.upsert_files(
                "f2".into(),
                vec!["c:/temp/one.txt".into(), r"C:\Temp\Two.txt\".into()],
                120
            ),
            UpsertOutcome::Deduped("f1".into())
        );
        let entries = store.read().entries.clone();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].kind, ClipKind::Files);
        assert_eq!(entries[0].copied_at, 120);
        assert_eq!(entries[0].files.len(), 2);

        assert_eq!(
            store.upsert_image("img".into(), "img-a.png".into(), 4, 3, 130),
            UpsertOutcome::Added("img".into())
        );
        assert!(store.set_ocr_text("img", "Hello OCR".into()));
        assert!(!store.set_ocr_text("img", "Hello OCR".into()));
        assert_eq!(
            store.read().entries[0].ocr_text.as_deref(),
            Some("Hello OCR")
        );
        assert_eq!(
            store.read().entries[0].ocr_version,
            crate::model::OCR_PIPELINE_VERSION
        );
        assert!(store.clear_ocr_text());
        assert!(store.read().entries[0].ocr_text.is_none());
        assert_eq!(store.read().entries[0].ocr_version, 0);
        assert!(!store.clear_ocr_text());
    }

    #[test]
    fn legacy_ocr_entries_default_to_version_zero() {
        let entry: ClipEntry = serde_json::from_str(
            r#"{"id":"img","kind":"image","text":"Image","copied_at":1,"ocr_text":"Old OCR"}"#,
        )
        .unwrap();
        assert_eq!(entry.ocr_text.as_deref(), Some("Old OCR"));
        assert_eq!(entry.ocr_version, 0);
    }

    #[test]
    fn file_entries_are_pruned_only_when_empty_or_expired() {
        let now = 1_000_000_000u64;
        let mut files = ClipEntry::from_files("f".into(), vec![r"C:\one.txt".into()], now - 10);
        let mut empty = files.clone();
        empty.id = "empty".into();
        empty.files.clear();
        files.chars = MAX_CLIP_CHARS + 50;
        let mut entries = vec![files, empty];
        prune_entries_with_pins(&mut entries, now, &[]);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, "f");
    }

    #[test]
    fn file_and_ocr_entries_roundtrip_encrypted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let now = 2_000_000_000u64;
        let entries = vec![
            ClipEntry::from_files(
                "files".into(),
                vec![r"C:\Temp\one.txt".into(), r"C:\Temp\folder".into()],
                now - 5,
            ),
            ClipEntry::from_image("img".into(), "img-a.png".into(), 10, 20, now - 10)
                .with_ocr_text(Some("Extracted invoice text".into())),
        ];
        save_file(&path, &entries).unwrap();
        let loaded = load_file(&path, now).unwrap();
        assert_eq!(loaded, entries);
        assert_eq!(loaded[0].kind, ClipKind::Files);
        assert_eq!(loaded[0].files.len(), 2);
        assert_eq!(
            loaded[1].ocr_text.as_deref(),
            Some("Extracted invoice text")
        );
        assert_eq!(loaded[1].ocr_version, crate::model::OCR_PIPELINE_VERSION);
        let raw = fs::read(&path).unwrap();
        assert!(crate::secure_store::is_encrypted(&raw));
        assert!(
            !raw.windows(b"invoice".len())
                .any(|window| window == b"invoice")
        );
    }

    #[test]
    fn orphan_image_cleanup_only_removes_unreferenced_img_pngs() {
        let dir = tempfile::tempdir().unwrap();
        let images = dir.path().join("clipboard-images");
        fs::create_dir_all(&images).unwrap();
        fs::write(images.join("img-keep.png"), b"k").unwrap();
        fs::write(images.join("img-gone.png"), b"g").unwrap();
        fs::write(images.join("notes.txt"), b"n").unwrap();
        let entries = vec![ClipEntry::from_image(
            "i".into(),
            "img-keep.png".into(),
            1,
            1,
            1,
        )];
        let removed = cleanup_orphan_images(&images, &entries).unwrap();
        assert_eq!(removed, 1);
        assert!(images.join("img-keep.png").exists());
        assert!(images.join("notes.txt").exists());
        assert!(!images.join("img-gone.png").exists());
    }

    #[test]
    fn ids_from_the_same_millisecond_are_unique() {
        let a = new_clip_id(1234);
        let b = new_clip_id(1234);
        assert_ne!(a, b);
    }
}
