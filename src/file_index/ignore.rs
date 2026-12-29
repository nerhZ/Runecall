use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use super::paths::*;

/// .gitignore is discovered in every directory (pre-existing behavior); .runeignore is
/// read only at each search root and governs that root's whole subtree.
pub(crate) const GITIGNORE_FILE: &str = ".gitignore";
pub(crate) const RUNEIGNORE_FILE: &str = ".runeignore";

/// Ignore file names that classify as ignore-file events for the watcher and change planner
/// (case-insensitive). Discovery itself is narrower: see `IgnoreStack::from_dir`.
pub(crate) const IGNORE_FILE_NAMES: &[&str] = &[GITIGNORE_FILE, RUNEIGNORE_FILE];

/// Whether a file name is one of the ignore files (case-insensitive, matching the existing
/// platform case behavior for ignore file discovery).
pub(crate) fn is_ignore_file_name(name: &std::ffi::OsStr) -> bool {
    IGNORE_FILE_NAMES
        .iter()
        .any(|candidate| name.eq_ignore_ascii_case(*candidate))
}

pub(super) const MAX_IGNORE_FILE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug)]
pub(super) struct IgnoreRule {
    pub(super) pattern: String,
    pub(super) negated: bool,
    pub(super) dir_only: bool,
    pub(super) anchored: bool,
}

#[derive(Clone, Debug)]
pub(super) struct IgnoreStack {
    base_dir: String,
    rules: Arc<[IgnoreRule]>,
    parent: Option<Arc<IgnoreStack>>,
}

/// Built-in exclusions applied at any depth below every scanned root. They form the
/// lowest-priority ignore layer, so per-directory ignore files (including negations) override
/// them wherever the directory-pruning model allows. `include_system` and privileged scans
/// bypass this layer entirely.
pub(super) const DEFAULT_IGNORE_RULES: &str = "\
# User documents, images, media, data, and archives remain searchable.
# Configuration files (JSON and XML remain searchable as data formats)
*.toml
*.yaml
*.yml
*.ini
*.cfg
*.conf
*.config
*.properties
*.env
# Python environments and build artifacts
.venv/
venv/
__pycache__/
*.py[cod]
*.egg-info/
build/
dist/
.pytest_cache/
.mypy_cache/
.ruff_cache/
# Version control, editors, and OS noise
.git/
.github/
.vscode/
.idea/
.DS_Store
*.log
";

pub(super) static DEFAULT_RULES: OnceLock<Arc<[IgnoreRule]>> = OnceLock::new();

pub(super) fn default_ignore_rules() -> &'static Arc<[IgnoreRule]> {
    DEFAULT_RULES.get_or_init(|| Arc::from(parse_ignore_rules(DEFAULT_IGNORE_RULES)))
}

/// The built-in defaults as the bottom ignore layer for one scanned root. The rule list is
/// shared across roots and scans; only the small stack node is allocated per root.
pub(super) fn default_ignore_stack(root: &Path) -> Option<Arc<IgnoreStack>> {
    let rules = default_ignore_rules();
    if rules.is_empty() {
        return None;
    }
    Some(Arc::new(IgnoreStack {
        base_dir: normalize_ignore_path(root),
        rules: Arc::clone(rules),
        parent: None,
    }))
}

pub(super) fn normalize_ignore_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if ch == '\\' {
            '/'
        } else if cfg!(windows) {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        out.push(ch);
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

pub(super) fn normalize_ignore_pattern(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if ch == '\\' {
            '/'
        } else if cfg!(windows) {
            ch.to_ascii_lowercase()
        } else {
            ch
        };
        out.push(ch);
    }
    out
}

pub(super) fn parse_ignore_rules(contents: &str) -> Vec<IgnoreRule> {
    let mut rules = Vec::new();
    for raw_line in contents.lines() {
        let line = raw_line.trim_end_matches(['\r', '\n']);
        let trimmed = line.trim_end();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut s = trimmed;
        let mut negated = false;
        if let Some(rest) = s.strip_prefix('!') {
            negated = true;
            s = rest;
        } else if let Some(rest) = s.strip_prefix(r"\#").or_else(|| s.strip_prefix(r"\!")) {
            s = rest;
        }
        if s.is_empty() {
            continue;
        }
        let dir_only = s.ends_with('/');
        if dir_only {
            s = s.trim_end_matches('/');
        }
        if s.is_empty() {
            continue;
        }
        let norm = normalize_ignore_pattern(s);
        let anchored = norm.contains('/');
        let pattern = norm.strip_prefix('/').unwrap_or(&norm).to_owned();
        if pattern.is_empty() {
            continue;
        }
        rules.push(IgnoreRule {
            pattern,
            negated,
            dir_only,
            anchored,
        });
    }
    rules
}

/// Backtracking star stack for `glob_match`. Patterns rarely contain more than a handful of
/// `*` so the common case never touches the heap; pathological patterns overflow to a Vec.
pub(super) struct StarStack {
    inline: [(usize, usize, bool); 8],
    overflow: Vec<(usize, usize, bool)>,
    depth: usize,
}

impl StarStack {
    fn new() -> Self {
        Self {
            inline: [(0, 0, false); 8],
            overflow: Vec::new(),
            depth: 0,
        }
    }

    fn push(&mut self, entry: (usize, usize, bool)) {
        if self.depth < self.inline.len() {
            self.inline[self.depth] = entry;
        } else {
            self.overflow.push(entry);
        }
        self.depth += 1;
    }

    fn pop(&mut self) -> Option<(usize, usize, bool)> {
        if self.depth == 0 {
            return None;
        }
        self.depth -= 1;
        if self.depth < self.inline.len() {
            Some(self.inline[self.depth])
        } else {
            self.overflow.pop()
        }
    }
}

/// Step budget for one glob match. Loop iterations and character-class bytes scanned both
/// charge it, so a single pathological rule cannot multiply work per indexed entry without
/// bound (ignore files up to 64 KiB are accepted, so an uncharged class scan could otherwise
/// cost text_len × class_len per match call).
pub(super) const MAX_GLOB_STEPS: usize = 8192;

/// Outcome of matching a `[...]` character class against one text byte.
pub(super) enum ClassMatch {
    /// Well-formed class matched; the pattern resumes at the contained index.
    Matched(usize),
    /// Well-formed class did not match the byte (also returned when the step budget runs out
    /// mid-scan, which only happens for pathological classes far larger than any real one).
    NoMatch,
    /// Unterminated class: the `[` compares as a literal byte.
    Literal,
}

/// Match the `[...]` class opening at `open` (pattern[open] == b'[') against byte `c`.
/// Supports ranges (`a-z`), negation (`[!...]` / `[^...]`), and a literal `]` as the first
/// class character. Classes never match `/`, mirroring `?`. Allocation-free; every scanned
/// byte charges the caller's step budget so re-scans during backtracking stay bounded.
pub(super) fn class_match(p: &[u8], open: usize, c: u8, steps: &mut usize) -> ClassMatch {
    let mut i = open + 1;
    let negated = matches!(p.get(i), Some(b'!') | Some(b'^'));
    if negated {
        i += 1;
    }
    let mut first = true;
    let mut matched = false;
    while let Some(&b) = p.get(i) {
        *steps += 1;
        if *steps > MAX_GLOB_STEPS {
            return ClassMatch::NoMatch;
        }
        if b == b']' && !first {
            return if matched != negated {
                ClassMatch::Matched(i + 1)
            } else {
                ClassMatch::NoMatch
            };
        }
        first = false;
        // Range `lo-hi`; a `-` directly before the closing `]` stays a literal.
        if p.get(i + 1) == Some(&b'-')
            && let Some(&hi) = p.get(i + 2)
            && hi != b']'
        {
            if b <= c && c <= hi {
                matched = true;
            }
            i += 3;
            continue;
        }
        if b == c {
            matched = true;
        }
        i += 1;
    }
    ClassMatch::Literal
}

pub(super) fn glob_match(pattern: &str, text: &str) -> bool {
    let p = pattern.as_bytes();
    let t = text.as_bytes();
    let mut pi = 0usize;
    let mut ti = 0usize;
    let mut stars = StarStack::new();
    let mut steps = 0usize;
    loop {
        steps += 1;
        if steps > MAX_GLOB_STEPS {
            return false;
        }
        if ti < t.len() && pi < p.len() && p[pi] == b'*' {
            if pi + 1 < p.len() && p[pi + 1] == b'*' {
                let mut next = pi + 2;
                if next < p.len() && p[next] == b'/' {
                    next += 1;
                }
                stars.push((next, ti, true));
                pi = next;
            } else {
                stars.push((pi + 1, ti, false));
                pi += 1;
            }
            continue;
        }
        if ti < t.len() && pi < p.len() {
            if p[pi] == b'[' && t[ti] != b'/' {
                match class_match(p, pi, t[ti], &mut steps) {
                    ClassMatch::Matched(next) => {
                        pi = next;
                        ti += 1;
                        continue;
                    }
                    ClassMatch::NoMatch => {}
                    ClassMatch::Literal => {
                        if t[ti] == b'[' {
                            pi += 1;
                            ti += 1;
                            continue;
                        }
                    }
                }
            } else if p[pi] == t[ti] || (p[pi] == b'?' && t[ti] != b'/') {
                pi += 1;
                ti += 1;
                continue;
            }
        }
        if ti == t.len() {
            while pi < p.len() && p[pi] == b'*' {
                if pi + 1 < p.len() && p[pi + 1] == b'*' {
                    pi += 2;
                    if pi < p.len() && p[pi] == b'/' {
                        pi += 1;
                    }
                } else {
                    pi += 1;
                }
            }
            if pi == p.len() {
                return true;
            }
        }
        let mut backtracked = false;
        while let Some((sp, mut st, any)) = stars.pop() {
            if st < t.len() && (any || t[st] != b'/') {
                st += 1;
                stars.push((sp, st, any));
                pi = sp;
                ti = st;
                backtracked = true;
                break;
            }
        }
        if !backtracked {
            return false;
        }
    }
}

impl IgnoreStack {
    /// Build the ignore chain for one directory. `.gitignore` is read in every directory;
    /// `.runeignore` only when `dir` is a search root (`is_root`), chaining above `.gitignore`
    /// so the root's Runecall-specific rules win. Nested `.runeignore` files have no effect.
    pub(super) fn from_dir(
        dir: &Path,
        parent: Option<Arc<IgnoreStack>>,
        is_root: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let stack = Self::from_named_file(dir, GITIGNORE_FILE, parent);
        if is_root {
            Self::from_named_file(dir, RUNEIGNORE_FILE, stack)
        } else {
            stack
        }
    }

    fn from_named_file(
        dir: &Path,
        file_name: &str,
        parent: Option<Arc<IgnoreStack>>,
    ) -> Option<Arc<IgnoreStack>> {
        let ignore_path = dir.join(file_name);
        let Ok(meta) = fs::symlink_metadata(&ignore_path) else {
            return parent;
        };
        if !meta.is_file() || meta.len() > MAX_IGNORE_FILE_BYTES {
            return parent;
        }
        let Ok(contents) = fs::read_to_string(&ignore_path) else {
            return parent;
        };
        let rules = parse_ignore_rules(&contents);
        if rules.is_empty() {
            return parent;
        }
        Some(Arc::new(Self {
            base_dir: normalize_ignore_path(dir),
            rules: Arc::from(rules),
            parent,
        }))
    }

    pub(super) fn from_entries(
        dir: &Path,
        entries: &[fs::DirEntry],
        parent: Option<Arc<IgnoreStack>>,
        is_root: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let has_gitignore = entries
            .iter()
            .any(|entry| entry.file_name().eq_ignore_ascii_case(GITIGNORE_FILE));
        let has_runeignore = is_root
            && entries
                .iter()
                .any(|entry| entry.file_name().eq_ignore_ascii_case(RUNEIGNORE_FILE));
        if !has_gitignore && !has_runeignore {
            return parent;
        }
        Self::from_dir(dir, parent, is_root)
    }

    pub(super) fn for_ancestor_chain(
        dir: &Path,
        root_keys: &[String],
        include_system: bool,
    ) -> Option<Arc<IgnoreStack>> {
        let mut best_chain: Option<Vec<PathBuf>> = None;
        for root_key in root_keys {
            let mut chain = Vec::new();
            let mut current = Some(dir);
            while let Some(part) = current {
                chain.push(part.to_path_buf());
                if normalized_path_key(part) == *root_key {
                    best_chain = Some(chain);
                    break;
                }
                current = part.parent();
            }
            if best_chain.is_some() {
                break;
            }
        }
        let chain = best_chain?;
        let mut stack: Option<Arc<IgnoreStack>> = None;
        for (idx, ancestor) in chain.into_iter().rev().enumerate() {
            if idx == 0 && !include_system {
                // The built-in defaults form the lowest-priority layer at the chain root.
                stack = default_ignore_stack(&ancestor);
            }
            // Any chain element that is itself a search root also contributes its
            // `.runeignore` (overlapping roots); `.gitignore` is read everywhere.
            let is_root = root_keys.contains(&normalized_path_key(&ancestor));
            stack = Self::from_dir(&ancestor, stack, is_root);
        }
        stack
    }

    pub(super) fn is_ignored(&self, path: &Path, is_dir: bool) -> bool {
        let norm_path = normalize_ignore_path(path);
        let basename = norm_path.rsplit('/').next().unwrap_or(norm_path.as_str());
        let mut ignored = false;
        self.eval_chain(&norm_path, basename, is_dir, &mut ignored);
        ignored
    }

    /// Evaluate the chain outermost-first so the last matching rule wins, recursing through
    /// parents instead of collecting a layer list so the hot path stays allocation-light.
    fn eval_chain(&self, norm_path: &str, basename: &str, is_dir: bool, ignored: &mut bool) {
        if let Some(parent) = self.parent.as_deref() {
            parent.eval_chain(norm_path, basename, is_dir, ignored);
        }
        let rel = if self.base_dir == "/" {
            norm_path.strip_prefix('/').unwrap_or(norm_path)
        } else {
            let Some(rest) = norm_path
                .strip_prefix(self.base_dir.as_str())
                .and_then(|rest| rest.strip_prefix('/'))
            else {
                return;
            };
            rest
        };
        apply_rules(&self.rules, rel, basename, is_dir, ignored);
    }
}

/// Apply one rule list to a path already relativized to the rule base. `rel` feeds anchored
/// rules and `basename` feeds the rest; the last matching rule wins through `ignored`.
pub(super) fn apply_rules(
    rules: &[IgnoreRule],
    rel: &str,
    basename: &str,
    is_dir: bool,
    ignored: &mut bool,
) {
    for rule in rules {
        if rule.dir_only && !is_dir {
            continue;
        }
        let matched = if rule.anchored {
            glob_match(&rule.pattern, rel)
        } else {
            glob_match(&rule.pattern, basename)
        };
        if matched {
            *ignored = !rule.negated;
        }
    }
}
