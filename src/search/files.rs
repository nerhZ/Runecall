use super::*;

pub(super) fn path_browse_output(
    input: &SearchInput<'_>,
    ids: &IdSets<'_>,
    listing: crate::path_browse::BrowseListing,
) -> SearchOutput {
    let mut rows = Vec::new();
    for entry in listing.entries {
        if rows.len() >= input.max_rows {
            break;
        }
        let id = crate::model::FileEntry::from_path(entry.path.clone()).id();
        if ids.is_hidden(&id) {
            continue;
        }
        let pinned = ids.is_pinned(&id);
        let subtitle = if entry.is_dir {
            "Folder".to_owned()
        } else {
            match entry.size {
                Some(size) => format!("File · {}", crate::path_browse::format_size(size)),
                None => "File".to_owned(),
            }
        };
        let action = if entry.is_dir {
            Action::BrowseFolder {
                path: entry.path.clone(),
            }
        } else {
            Action::OpenFile {
                path: entry.path.clone(),
            }
        };
        rows.push(
            ResultRow::new(id.clone(), RowKind::File, entry.name, subtitle, action)
                .pinned(pinned)
                .in_section(Section::Files)
                .with_alias(alias_for(input, &id)),
        );
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}

pub(super) fn file_search_output(input: &SearchInput<'_>, raw_query: &str) -> SearchOutput {
    let raw_needle = file_index::file_query_needle(raw_query).unwrap_or("");
    file_search_with_needle(input, raw_needle)
}

/// Case-insensitive ordering that avoids lowercase allocations for ASCII file names.
pub(super) fn cmp_name_case_insensitive(a: &str, b: &str) -> std::cmp::Ordering {
    if a.is_ascii() && b.is_ascii() {
        a.bytes()
            .map(|byte| byte.to_ascii_lowercase())
            .cmp(b.bytes().map(|byte| byte.to_ascii_lowercase()))
    } else {
        a.to_lowercase().cmp(&b.to_lowercase())
    }
}

#[derive(Clone, Copy)]
pub(super) struct FileMatch<'a> {
    index: usize,
    pinned: bool,
    score: f32,
    rank: u8,
    file: &'a FileEntry,
}

impl PartialEq for FileMatch<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == std::cmp::Ordering::Equal
    }
}

impl Eq for FileMatch<'_> {}

impl PartialOrd for FileMatch<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for FileMatch<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Greater means lower priority, so BinaryHeap keeps the current worst match on top.
        other
            .pinned
            .cmp(&self.pinned)
            .then_with(|| other.score.total_cmp(&self.score))
            .then_with(|| self.rank.cmp(&other.rank))
            .then_with(|| cmp_name_case_insensitive(&self.file.name, &other.file.name))
            .then_with(|| self.file.path.cmp(&other.file.path))
    }
}

pub(super) fn push_file_match<'a>(
    heap: &mut BinaryHeap<FileMatch<'a>>,
    max_rows: usize,
    candidate: FileMatch<'a>,
) {
    if max_rows == 0 {
        return;
    }
    if heap.len() < max_rows {
        heap.push(candidate);
        return;
    }
    if heap
        .peek()
        .is_some_and(|worst| candidate.cmp(worst) == std::cmp::Ordering::Less)
    {
        heap.pop();
        heap.push(candidate);
    }
}

pub(super) fn is_name_boundary(name_lower: &str, position: usize) -> bool {
    if position == 0 {
        return true;
    }
    if !name_lower.is_char_boundary(position) {
        return true;
    }
    name_lower[..position]
        .chars()
        .next_back()
        .is_none_or(|ch| !ch.is_alphanumeric())
}

pub(super) fn is_subsequence_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let mut needle = needle_lower.bytes();
        let mut want = needle.next().unwrap_or(0);
        for byte in haystack.bytes() {
            if byte == want {
                match needle.next() {
                    Some(next) => want = next,
                    None => return true,
                }
            }
        }
        false
    } else {
        let lower = haystack.to_lowercase();
        let hay = lower.as_bytes();
        let needle = needle_lower.as_bytes();
        let mut index = 0usize;
        for &byte in needle {
            while index < hay.len() && hay[index] != byte {
                index += 1;
            }
            if index >= hay.len() {
                return false;
            }
            index += 1;
        }
        true
    }
}

pub(super) fn direct_file_name_score(name_lower: &str, tokens: &[String]) -> Option<f32> {
    if tokens.is_empty() {
        return Some(0.0);
    }
    if tokens.len() == 1 {
        let token = tokens[0].as_str();
        let position = name_lower.find(token)?;
        if name_lower == token {
            return Some(1.0);
        }
        let stem = name_lower
            .rsplit_once('.')
            .map_or(name_lower, |(stem, _)| stem);
        if !stem.is_empty() && stem == token {
            return Some(0.98);
        }
        if position == 0 {
            return Some(0.95);
        }
        return Some(if is_name_boundary(name_lower, position) {
            0.85
        } else {
            0.72
        });
    }
    let mut all_on_boundaries = true;
    for token in tokens {
        let position = name_lower.find(token.as_str())?;
        if !is_name_boundary(name_lower, position) {
            all_on_boundaries = false;
        }
    }
    Some(if all_on_boundaries { 0.84 } else { 0.70 })
}

pub(super) fn direct_file_path_match(search_lower: &str, tokens: &[String]) -> bool {
    match tokens {
        [token] => search_lower.contains(token.as_str()),
        _ => tokens
            .iter()
            .all(|token| search_lower.contains(token.as_str())),
    }
}

pub(super) fn fuzzy_file_score(
    file: &FileEntry,
    name_lower: &str,
    compact_lower: &str,
    matcher: &mut Matcher,
) -> Option<f32> {
    // Fuzzy fallback only checks lowercased basenames behind a cheap subsequence gate, so sparse
    // typo queries never fuzzy-score million-file path strings.
    if !is_subsequence_ignore_case(name_lower, compact_lower) {
        return None;
    }
    let score = fuzzy_score(&file.name, compact_lower, matcher)?;
    let raw = score as f32;
    let mut score = (raw / (raw + 120.0)) * 0.50;
    if name_lower == compact_lower {
        score *= 1.5;
    } else if name_lower.starts_with(compact_lower) {
        score *= 1.2;
    }
    Some(score * file_index::file_search_weight_for_rank(file.rank))
}

pub(super) fn mtime_recency_factor(modified: u64, now: u64) -> f32 {
    if modified == 0 || now == 0 {
        return 0.0;
    }
    let age_days = now.saturating_sub(modified) as f64 / 86_400.0;
    0.5f64.powf(age_days / 30.0) as f32
}

pub(super) fn mtime_recency_boost(modified: u64, now: u64) -> f32 {
    1.0 + 0.45 * mtime_recency_factor(modified, now)
}

fn file_path_in_set(file: &FileEntry, set: &HashSet<&str>, scratch: &mut String) -> bool {
    if set.is_empty() {
        return false;
    }
    let path = file.path.to_string_lossy();
    if cfg!(windows) && path.contains('/') {
        scratch.clear();
        scratch.reserve(path.len());
        for ch in path.chars() {
            scratch.push(if ch == '/' { '\\' } else { ch });
        }
        set.contains(scratch.as_str())
    } else {
        set.contains(path.as_ref())
    }
}

pub(super) fn file_search_with_needle(input: &SearchInput<'_>, raw_needle: &str) -> SearchOutput {
    let needle_storage = compact_query(raw_needle);
    let needle: &str = &needle_storage;
    if input.files.is_empty() || input.max_rows == 0 {
        return SearchOutput::default();
    }
    let tokens: Vec<String> = raw_needle
        .split_whitespace()
        .map(str::to_lowercase)
        .collect();
    let compact_lower = tokens.join("");
    let mut matcher = Matcher::new(Config::DEFAULT);
    let mut heap: BinaryHeap<FileMatch<'_>> = BinaryHeap::with_capacity(input.max_rows + 1);
    let mut direct_count = 0usize;

    let file_usage_factors: HashMap<String, f32> = input
        .usage
        .entries
        .keys()
        .filter_map(|id| {
            let rest = id.strip_prefix("file:")?;
            let factor = input.usage.factor(id, input.now);
            if factor <= 0.0 {
                return None;
            }
            let normalized = if cfg!(windows) {
                rest.replace('/', "\\").to_lowercase()
            } else {
                rest.to_lowercase()
            };
            Some((normalized, factor))
        })
        .collect();
    let usage_boost = |file: &FileEntry| -> f32 {
        file_usage_factors
            .get(file.search.as_str())
            .map_or(1.0, |factor| 1.0 + 0.35 * factor)
    };

    let hidden_file_paths: HashSet<&str> = input
        .hidden
        .iter()
        .filter_map(|id| id.strip_prefix("file:"))
        .collect();
    let has_hidden = !hidden_file_paths.is_empty();
    let pinned_file_paths: HashSet<&str> = input
        .pinned
        .iter()
        .filter_map(|id| id.strip_prefix("file:"))
        .collect();
    let mut path_scratch = String::new();
    let pinned_indices: HashSet<usize> = if pinned_file_paths.is_empty() {
        HashSet::new()
    } else {
        input
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file_path_in_set(file, &pinned_file_paths, &mut path_scratch))
            .map(|(index, _)| index)
            .collect()
    };
    let has_pinned = !pinned_indices.is_empty();
    if tokens.is_empty() {
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if has_hidden && file_path_in_set(file, &hidden_file_paths, &mut path_scratch) {
                continue;
            }
            direct_count += 1;
            let pinned = pinned_indices.contains(&index);
            let score = file_usage_factors
                .get(file.search.as_str())
                .copied()
                .unwrap_or(0.0)
                + 0.25 * mtime_recency_factor(file.modified, input.now);
            push_file_match(
                &mut heap,
                input.max_rows,
                FileMatch {
                    index,
                    pinned,
                    score,
                    rank: file.rank,
                    file,
                },
            );
        }
    } else {
        // Pass 1: basename matches only. This is the common case and skips path scanning once
        // enough basename matches have filled the bounded result heap.
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if has_hidden && file_path_in_set(file, &hidden_file_paths, &mut path_scratch) {
                continue;
            }
            if let Some(base) = direct_file_name_score(file.lower_name(), &tokens) {
                direct_count += 1;
                let score = base
                    * file_index::file_search_weight_for_rank(file.rank)
                    * usage_boost(file)
                    * mtime_recency_boost(file.modified, input.now);
                let pinned = pinned_indices.contains(&index);
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
        // Pass 2: path-only matches rank below every basename match, so they are only needed
        // when the heap is not already full of basename hits.
        if direct_count < input.max_rows {
            let direct_indices: HashSet<usize> =
                heap.iter().map(|candidate| candidate.index).collect();
            for (index, file) in input.files.iter().enumerate() {
                if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                    return SearchOutput::default();
                }
                if direct_indices.contains(&index)
                    || (has_hidden && file_path_in_set(file, &hidden_file_paths, &mut path_scratch))
                {
                    continue;
                }
                if direct_file_path_match(&file.search, &tokens) {
                    direct_count += 1;
                    let score = 0.06
                        * file_index::file_search_weight_for_rank(file.rank)
                        * usage_boost(file)
                        * mtime_recency_boost(file.modified, input.now);
                    let pinned = pinned_indices.contains(&index);
                    push_file_match(
                        &mut heap,
                        input.max_rows,
                        FileMatch {
                            index,
                            pinned,
                            score,
                            rank: file.rank,
                            file,
                        },
                    );
                }
            }
        }
    }

    // Fuzzy matching is only a fallback for sparse/typo queries so common substring queries
    // never pay the full fuzzy cost across a multi-million-file index.
    if !tokens.is_empty() && direct_count < input.max_rows {
        let direct_indices: HashSet<usize> = heap.iter().map(|candidate| candidate.index).collect();
        for (index, file) in input.files.iter().enumerate() {
            if index & 0x1fff == 0 && input.cancel.is_some_and(|cancel| cancel.is_cancelled()) {
                return SearchOutput::default();
            }
            if direct_indices.contains(&index)
                || (has_hidden && file_path_in_set(file, &hidden_file_paths, &mut path_scratch))
            {
                continue;
            }
            let name_lower = file.lower_name();
            if let Some(score) = fuzzy_file_score(file, name_lower, &compact_lower, &mut matcher) {
                let score =
                    score * usage_boost(file) * mtime_recency_boost(file.modified, input.now);
                let pinned = pinned_indices.contains(&index);
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
    }

    // Pinned file rows outrank unpinned matches, so evaluate any pinned file skipped by the
    // basename threshold or path/fuzzy fallback passes above.
    if has_pinned && !tokens.is_empty() {
        for &index in &pinned_indices {
            if heap.iter().any(|candidate| candidate.index == index) {
                continue;
            }
            let Some(file) = input.files.get(index) else {
                continue;
            };
            if has_hidden && file_path_in_set(file, &hidden_file_paths, &mut path_scratch) {
                continue;
            }
            let name_lower = file.lower_name();
            let weight = file_index::file_search_weight_for_rank(file.rank)
                * usage_boost(file)
                * mtime_recency_boost(file.modified, input.now);
            let score = direct_file_name_score(name_lower, &tokens)
                .map(|base| base * weight)
                .or_else(|| direct_file_path_match(&file.search, &tokens).then_some(0.06 * weight))
                .or_else(|| {
                    fuzzy_file_score(file, name_lower, &compact_lower, &mut matcher).map(|score| {
                        score * usage_boost(file) * mtime_recency_boost(file.modified, input.now)
                    })
                });
            if let Some(score) = score {
                push_file_match(
                    &mut heap,
                    input.max_rows,
                    FileMatch {
                        index,
                        pinned: true,
                        score,
                        rank: file.rank,
                        file,
                    },
                );
            }
        }
    }

    let ranked = heap.into_sorted_vec();
    let mut rows: Vec<ResultRow> = ranked
        .into_iter()
        .map(|candidate| {
            let file = candidate.file;
            let parent = file
                .path
                .parent()
                .map(|path| path.display().to_string())
                .unwrap_or_default();
            let id = file.id();
            let mut row = ResultRow::new(
                id.clone(),
                RowKind::File,
                file.name.clone(),
                parent,
                Action::OpenFile {
                    path: file.path.clone(),
                },
            )
            .pinned(candidate.pinned)
            .in_section(Section::Files)
            .with_alias(alias_for(input, &id));
            if !needle.is_empty() {
                row.spans = highlight_spans(&file.name, needle, &mut matcher);
            }
            row
        })
        .collect();
    rows.truncate(input.max_rows);
    SearchOutput {
        rows,
        calc_error: None,
    }
}
