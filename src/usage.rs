//! Small local frecency ledger used to gently reorder launch results.
//!
//! Frecency is a multiplier on an existing match score, never a way to make an unrelated item
//! appear. Counts and last-used times are stored in `%LOCALAPPDATA%\rune-command\usage.json`.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

const RECENCY_HALF_LIFE_DAYS: f64 = 14.0;
const MAX_MULTIPLIER_BOOST: f32 = 0.12;
const COUNT_SATURATION: f64 = 25.0;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UsageEntry {
    pub count: u32,
    pub last_used: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Usage {
    pub entries: BTreeMap<String, UsageEntry>,
}

impl Usage {
    pub fn with_entries(entries: impl IntoIterator<Item = (String, u32, u64)>) -> Self {
        Self {
            entries: entries
                .into_iter()
                .map(|(id, count, last_used)| (id, UsageEntry { count, last_used }))
                .collect(),
        }
    }

    pub fn record(&mut self, id: &str, now: u64) {
        let entry = self.entries.entry(id.to_owned()).or_insert(UsageEntry {
            count: 0,
            last_used: now,
        });
        entry.count = entry.count.saturating_add(1).min(u32::MAX / 2);
        entry.last_used = entry.last_used.max(now);
    }

    #[cfg(test)]
    pub fn count(&self, id: &str) -> u32 {
        self.entries.get(id).map_or(0, |entry| entry.count)
    }

    fn recency(entry: &UsageEntry, now: u64) -> f64 {
        let age_secs = now.saturating_sub(entry.last_used) as f64;
        let age_days = age_secs / 86_400.0;
        0.5f64.powf(age_days / RECENCY_HALF_LIFE_DAYS)
    }

    /// Normalised 0..1 frecency factor. Multiplied by `MAX_MULTIPLIER_BOOST` in search.
    pub fn factor(&self, id: &str, now: u64) -> f32 {
        let Some(entry) = self.entries.get(id) else {
            return 0.0;
        };
        if entry.count == 0 {
            return 0.0;
        }
        let recency = Self::recency(entry, now);
        let count_factor =
            ((1.0 + f64::from(entry.count)).ln() / (1.0 + COUNT_SATURATION).ln()).clamp(0.0, 1.0);
        let factor = (0.35 + 0.65 * count_factor) * (0.45 + 0.55 * recency);
        factor.clamp(0.0, 1.0) as f32
    }

    /// Ranking weight for empty-query suggestions (counts dominate, recency decays by half-life).
    pub fn hotness(&self, id: &str, now: u64) -> f64 {
        let Some(entry) = self.entries.get(id) else {
            return 0.0;
        };
        if entry.count == 0 {
            return 0.0;
        }
        f64::from(entry.count).ln_1p() * (0.35 + 0.65 * Self::recency(entry, now))
    }

    /// Multiplier applied to a matched result's fuzzy score.
    pub fn boost(&self, id: &str, now: u64) -> f32 {
        1.0 + MAX_MULTIPLIER_BOOST * self.factor(id, now)
    }

    /// Drop entries that can no longer contribute and keep the file bounded.
    pub fn prune(&mut self, now: u64) {
        const MAX_TRACKED: usize = 500;
        self.entries.retain(|_, entry| entry.count > 0);
        if self.entries.len() > MAX_TRACKED {
            let mut ranked: Vec<(String, u64)> = self
                .entries
                .keys()
                .map(|id| (id.clone(), self.hotness(id, now).to_bits()))
                .collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let keep: std::collections::BTreeSet<String> = ranked
                .into_iter()
                .take(MAX_TRACKED)
                .map(|(id, _)| id)
                .collect();
            self.entries.retain(|id, _| keep.contains(id));
        }
    }

    pub fn load_file(path: &Path) -> Result<Self, String> {
        let raw = match fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(err) => return Err(format!("Could not read {}: {err}", path.display())),
        };
        let mut usage: Self = serde_json::from_str(&raw)
            .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
        usage.entries.retain(|_, entry| entry.count > 0);
        Ok(usage)
    }

    pub fn save_file(&self, path: &Path, now: u64) -> Result<(), String> {
        let mut pruned = self.clone();
        pruned.prune(now);
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)
                .map_err(|err| format!("Could not create {}: {err}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(&pruned)
            .map_err(|err| format!("Could not encode usage data: {err}"))?;
        let file_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("usage.json");
        let tmp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
        fs::write(&tmp, json).map_err(|err| format!("Could not write {}: {err}", tmp.display()))?;
        if let Err(err) = fs::rename(&tmp, path) {
            let _ = fs::remove_file(&tmp);
            return Err(format!("Could not replace {}: {err}", path.display()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 86_400;

    #[test]
    fn boost_only_grows_with_count_and_is_capped() {
        let mut usage = Usage::default();
        assert_eq!(usage.boost("cmd:a", NOW), 1.0);
        usage.record("cmd:a", NOW);
        let one = usage.boost("cmd:a", NOW);
        assert!(one > 1.0 && one <= 1.12);
        for _ in 0..10 {
            usage.record("cmd:a", NOW);
        }
        let many = usage.boost("cmd:a", NOW);
        assert!(many > one);
        for _ in 0..10_000 {
            usage.record("cmd:a", NOW);
        }
        assert!(usage.boost("cmd:a", NOW) <= 1.12 + 1e-6);
    }

    #[test]
    fn old_usage_decays_toward_the_floor() {
        let mut usage = Usage::default();
        for _ in 0..8 {
            usage.record("cmd:a", NOW);
        }
        let fresh = usage.factor("cmd:a", NOW);
        let month = usage.factor("cmd:a", NOW + 30 * DAY);
        let year = usage.factor("cmd:a", NOW + 365 * DAY);
        assert!(fresh > month && month > year);
        assert!(year > 0.0, "old favourites still carry a small signal");
        assert!(fresh <= 1.0);
    }

    #[test]
    fn hotness_prefers_frequent_recent_items() {
        let mut usage = Usage::default();
        for _ in 0..3 {
            usage.record("old", NOW);
        }
        for _ in 0..4 {
            usage.record("recent", NOW + 20 * DAY);
        }
        let now = NOW + 21 * DAY;
        assert!(usage.hotness("recent", now) > usage.hotness("old", now));
        assert_eq!(usage.hotness("missing", now), 0.0);
    }

    #[test]
    fn roundtrip_and_corrupt_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("usage.json");
        assert_eq!(Usage::load_file(&path).unwrap().entries.len(), 0);
        let mut usage = Usage::default();
        usage.record("app:a", NOW);
        usage.record("app:a", NOW + 1);
        usage.record("cmd:b", NOW + 2);
        usage.save_file(&path, NOW + 2).unwrap();
        let loaded = Usage::load_file(&path).unwrap();
        assert_eq!(loaded.count("app:a"), 2);
        assert_eq!(loaded.count("cmd:b"), 1);
        assert_eq!(loaded.entries["app:a"].last_used, NOW + 1);

        fs::write(&path, "not json").unwrap();
        assert!(
            Usage::load_file(&path)
                .unwrap_err()
                .contains("Could not parse")
        );
    }
}
