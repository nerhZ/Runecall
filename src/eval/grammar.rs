//! Shared grammars for incomplete evaluation-command hints.
//!
//! Modules describe what a valid left side and target prefix look like; this module handles
//! connector splitting, validation order, and shared `EvalHint` construction.

use super::{EvalHint, EvalModule, IncompleteConversion};

/// True when `typed` prefixes at least one candidate.
pub(crate) fn prefix_matches<'a>(
    typed: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> bool {
    candidates
        .into_iter()
        .any(|candidate| candidate.starts_with(typed))
}

/// Split a `|`-delimited alias group.
pub(crate) fn aliases(raw: &str) -> impl Iterator<Item = &str> {
    raw.split('|')
}

/// True when `value` exactly matches one alias in a `|`-delimited group.
pub(crate) fn alias_matches(raw: &str, value: &str) -> bool {
    aliases(raw).any(|alias| alias == value)
}

/// True when `typed` prefixes one alias in a `|`-delimited group.
pub(crate) fn alias_prefix_matches(raw: &str, typed: &str) -> bool {
    aliases(raw).any(|alias| alias.starts_with(typed))
}

/// Declarative grammar for a conversion command whose target argument is still being typed.
pub(crate) struct ConversionSpec {
    pub module: EvalModule,
    pub key: &'static str,
    pub placeholder: &'static str,
    pub subtitle: &'static str,
    /// Restrict to `to` and require a target (suffix commands such as `1994 to ro`).
    pub to_only: bool,
    pub left_valid: fn(&str) -> bool,
    pub target_prefix: fn(&str) -> bool,
}

impl ConversionSpec {
    pub(crate) fn hint_from_split(&self, split: &IncompleteConversion<'_>) -> Option<EvalHint> {
        if (self.to_only && (split.connector != "to" || split.right.is_empty()))
            || !(self.left_valid)(split.left)
        {
            return None;
        }
        if !split.right.is_empty() && !(self.target_prefix)(split.right) {
            return None;
        }
        Some(EvalHint {
            module: self.module,
            key: self.key,
            title: format!("{} {}", split.prefix, self.placeholder),
            subtitle: self.subtitle.to_owned(),
            fill: split.fill(),
        })
    }

    #[cfg(test)]
    pub(crate) fn hint(&self, input: &str) -> Option<EvalHint> {
        let split = super::split_incomplete_conversion(input)?;
        self.hint_from_split(&split)
    }
}
