//! Persisted 90-day evaluation history (`eval_history.json`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::eval::{EvalModule, EvaluationResult};

/// 90 days (3 months) retention window in seconds.
pub const RETENTION_SECS: u64 = 90 * 86_400;
/// Soft safety cap so pathological usage cannot create an unbounded JSON file.
const MAX_ENTRIES: usize = 1_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvalHistoryEntry {
    pub id: String,
    pub module: EvalModule,
    pub raw_input: String,
    pub normalized_expression: String,
    pub formatted_output: String,
    pub copy_value: String,
    pub evaluated_at: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EvalHistory {
    pub version: u32,
    pub entries: Vec<EvalHistoryEntry>,
}

impl EvalHistory {
    pub fn record(&mut self, result: &EvaluationResult, now_unix: u64) {
        let raw = result.raw_input.trim();
        let val = result.formatted_output.trim();
        if raw.is_empty() || val.is_empty() || !result.is_history_eligible() {
            return;
        }
        self.prune(now_unix);
        self.entries
            .retain(|e| !e.raw_input.eq_ignore_ascii_case(raw));
        let entry = EvalHistoryEntry {
            id: format!("evalhist:{}:{now_unix}", self.entries.len() + 1),
            module: result.module,
            raw_input: raw.to_owned(),
            normalized_expression: result.normalized_expression.clone(),
            formatted_output: result.formatted_output.clone(),
            copy_value: result.copy_value.clone(),
            evaluated_at: now_unix,
        };
        self.entries.insert(0, entry);
        self.entries.truncate(MAX_ENTRIES);
    }

    pub fn record_raw(
        &mut self,
        module: EvalModule,
        raw_input: &str,
        normalized_expression: &str,
        formatted_output: &str,
        copy_value: &str,
        now_unix: u64,
    ) {
        let raw = raw_input.trim();
        if raw.is_empty() || formatted_output.trim().is_empty() || copy_value.trim().is_empty() {
            return;
        }
        self.prune(now_unix);
        self.entries
            .retain(|e| !e.raw_input.eq_ignore_ascii_case(raw));
        self.entries.insert(
            0,
            EvalHistoryEntry {
                id: format!("evalhist:{now_unix}:{}", raw.len()),
                module,
                raw_input: raw.to_owned(),
                normalized_expression: normalized_expression.to_owned(),
                formatted_output: formatted_output.to_owned(),
                copy_value: copy_value.to_owned(),
                evaluated_at: now_unix,
            },
        );
        self.entries.truncate(MAX_ENTRIES);
    }

    pub fn prune(&mut self, now_unix: u64) {
        let cutoff = now_unix.saturating_sub(RETENTION_SECS);
        self.entries.retain(|e| e.evaluated_at >= cutoff);
    }

    pub fn remove(&mut self, raw_input: &str) {
        self.entries.retain(|e| e.raw_input != raw_input);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

pub fn load_file(path: &Path, now_unix: u64) -> Result<EvalHistory, String> {
    let raw = match crate::secure_store::read_json_to_string(path)? {
        Some(raw) => raw,
        None => return Ok(EvalHistory::default()),
    };
    let mut history: EvalHistory = serde_json::from_str(&raw)
        .map_err(|err| format!("Could not parse {}: {err}", path.display()))?;
    if history.version > 1 {
        return Err(format!(
            "{} was written by a newer version (file v{})",
            path.display(),
            history.version
        ));
    }
    history.version = 1;
    history.prune(now_unix);
    Ok(history)
}

pub fn save_file(path: &Path, history: &EvalHistory, now_unix: u64) -> Result<(), String> {
    let mut clean = history.clone();
    clean.version = 1;
    clean.prune(now_unix);
    let json = serde_json::to_string_pretty(&clean)
        .map_err(|err| format!("Could not encode evaluation history: {err}"))?;
    crate::secure_store::write_encrypted(path, json.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_entries_older_than_90_days_and_dedups() {
        let now = 1_800_000_000;
        let mut h = EvalHistory::default();
        h.record_raw(
            EvalModule::Math,
            "2+2",
            "2+2",
            "4",
            "4",
            now - RETENTION_SECS - 10,
        );
        h.record_raw(EvalModule::Math, "3+3", "3+3", "6", "6", now - 60);
        h.record_raw(EvalModule::Math, "3+3", "3+3", "6", "6", now);
        assert_eq!(h.entries.len(), 1);
        assert_eq!(h.entries[0].raw_input, "3+3");
        assert_eq!(h.entries[0].evaluated_at, now);
    }

    #[test]
    fn passwords_and_error_results_are_never_recorded() {
        let mut h = EvalHistory::default();
        let password = EvaluationResult::new(
            EvalModule::Generator,
            "password",
            "Password (20)",
            "secret-password",
            "secret-password",
            None,
            Vec::new(),
        )
        .without_history();
        h.record(&password, 1_800_000_000);
        let error = EvaluationResult::new(
            EvalModule::Generator,
            "cron bad",
            "Generator",
            "Invalid cron expression",
            "",
            None,
            Vec::new(),
        );
        h.record(&error, 1_800_000_000);
        h.record_raw(
            EvalModule::Generator,
            "password",
            "Password",
            "secret",
            "",
            1_800_000_000,
        );
        assert!(h.entries.is_empty());
        assert!(!password.is_history_eligible());

        let ordinary =
            EvaluationResult::new(EvalModule::Math, "2+2", "2+2", "4", "4", None, Vec::new());
        assert!(ordinary.is_history_eligible());
        h.record(&ordinary, 1_800_000_000);
        assert_eq!(h.entries.len(), 1);
    }
}
