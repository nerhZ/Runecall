use super::*;

pub(super) struct Candidate {
    pub(super) row: ResultRow,
    pub(super) score: f32,
    pub(super) rank: u8,
    pub(super) order: usize,
    pub(super) id: String,
}

pub(super) fn noexcept_pinned(input: &SearchInput<'_>, id: &str) -> bool {
    input.pinned.iter().any(|p| p == id)
}

/// Section ordering for query results. Dynamic rows are emitted first, then grouped.
pub(super) fn section_order(section: Section) -> u8 {
    match section {
        Section::Top => 0,
        Section::Generators => 1,
        Section::Timers => 2,
        Section::Pinned => 3,
        Section::Applications => 4,
        Section::ToolsAndViews => 5,
        Section::Commands => 6,
        Section::Actions => 8,
        Section::OpenWindows => 9,
        Section::Files => 10,
        Section::Fallbacks => 11,
        Section::Recent => 12,
        Section::Clipboard => 13,
    }
}

/// Match an explicit web search alias prefix followed by whitespace (`"web "`, `"search "`, `"g "`).
pub(super) fn parse_web_alias(query: &str) -> Option<&str> {
    let trimmed = query.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["web", "search", "g"] {
        if let Some(rest) = lower.strip_prefix(prefix)
            && rest.starts_with(char::is_whitespace)
            && trimmed.is_char_boundary(prefix.len())
        {
            return Some(&trimmed[prefix.len()..]);
        }
    }
    None
}

pub(super) fn is_exact_user_alias(
    id: &str,
    needle: &str,
    aliases: &BTreeMap<String, String>,
) -> bool {
    !needle.is_empty()
        && aliases
            .get(id)
            .is_some_and(|a| a.eq_ignore_ascii_case(needle))
}

/// Deliberate Top-result grades for a user alias. Exact matches retain the historical score;
/// prefixes and typo/fuzzy matches remain above ordinary local results without tying with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum UserAliasMatch {
    Fuzzy,
    Prefix,
    Exact,
}

impl UserAliasMatch {
    pub(super) fn score(self) -> f32 {
        match self {
            Self::Exact => 2_000.0,
            Self::Prefix => 1_700.0,
            Self::Fuzzy => 1_400.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum AliasFieldMatch {
    Typo,
    Fuzzy,
    Prefix,
    Exact,
}

/// Normalise only for approximate alias comparisons. Exact aliases still use the original
/// compact query above, so existing punctuation and whitespace semantics do not change.
pub(super) fn alias_search_text(text: &str) -> String {
    text.chars()
        .filter(|ch| ch.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Optimal-string-alignment distance (insert/delete/substitute plus adjacent transposition).
/// Inputs are bounded by the caller; three rows keep the per-alias comparison small.
pub(super) fn alias_typo_distance(query: &[char], target: &[char]) -> usize {
    let width = target.len() + 1;
    let mut previous_previous = vec![0; width];
    let mut previous: Vec<usize> = (0..width).collect();
    let mut current = vec![0; width];
    for (i, query_ch) in query.iter().enumerate() {
        let i = i + 1;
        current[0] = i;
        for (j, target_ch) in target.iter().enumerate() {
            let j = j + 1;
            let substitution = previous[j - 1] + usize::from(query_ch != target_ch);
            current[j] = substitution.min(previous[j] + 1).min(current[j - 1] + 1);
            if i >= 2 && j >= 2 && query[i - 1] == target[j - 2] && query[i - 2] == target[j - 1] {
                current[j] = current[j].min(previous_previous[j - 2] + 1);
            }
        }
        std::mem::swap(&mut previous_previous, &mut previous);
        std::mem::swap(&mut previous, &mut current);
    }
    previous[target.len()]
}

/// Match likely typos against a nearby prefix as well as the whole target. This covers both
/// `sptoify` -> `spotify` and the still-being-typed `sptoif` -> `spotif` without allowing a
/// short, unrelated query to become a match through a large suffix deletion.
pub(super) fn alias_typo_match(query: &str, target: &str) -> bool {
    let query: Vec<char> = query.chars().collect();
    let target: Vec<char> = target.chars().collect();
    let query_len = query.len();
    let target_len = target.len();
    if !(4..=64).contains(&query_len)
        || !(4..=64).contains(&target_len)
        || query.first() != target.first()
        || query_len > target_len + 1
    {
        return false;
    }
    let limit = match query_len {
        4 => 1,
        5..=8 => 2,
        _ => 3,
    };
    let min_prefix = query_len.saturating_sub(1).max(4);
    let max_prefix = (query_len + 1).min(target_len);
    (min_prefix..=max_prefix)
        .any(|prefix_len| alias_typo_distance(&query, &target[..prefix_len]) <= limit)
}

pub(super) fn alias_field_text_match(
    query: &str,
    target: &str,
    matcher: &mut Matcher,
) -> Option<AliasFieldMatch> {
    let target = alias_search_text(target);
    if query.is_empty() || target.is_empty() {
        return None;
    }
    if target == query {
        return Some(AliasFieldMatch::Exact);
    }
    if target.starts_with(query) && target.chars().count() > query.chars().count() {
        return Some(AliasFieldMatch::Prefix);
    }
    let query_chars: Vec<char> = query.chars().collect();
    let target_chars: Vec<char> = target.chars().collect();
    if query_chars.len() < 3
        || query_chars.len() > 64
        || target_chars.len() > 64
        || query_chars.first() != target_chars.first()
    {
        return None;
    }
    if matcher.fuzzy_match(&target, query).is_some() {
        return Some(AliasFieldMatch::Fuzzy);
    }
    alias_typo_match(query, &target).then_some(AliasFieldMatch::Typo)
}

/// Check the whole field and its individual words, so `Open Spotify` can still be relevant to
/// an alias extended through `spo` / `sptoif` without making every word in a subtitle eligible.
pub(super) fn alias_field_match(
    query: &str,
    target: &str,
    matcher: &mut Matcher,
) -> Option<AliasFieldMatch> {
    let mut best = alias_field_text_match(query, target, matcher);
    for word in target
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| word.chars().count() >= 4)
    {
        let candidate = alias_field_text_match(query, word, matcher);
        if candidate > best {
            best = candidate;
        }
    }
    best
}

/// Grade an alias string through its approximate search life. A query that merely extends a
/// short alias must also match the aliased item's fields; this is what prevents `spzzz` or
/// unrelated prose from inheriting the Top boost merely because it starts with `sp`. Exact
/// matching remains with the caller because custom aliases and plugin keywords have different
/// exact-route behavior.
pub(super) fn approximate_alias_match<'a>(
    raw_query: &str,
    needle: &str,
    alias: &str,
    target_fields: impl IntoIterator<Item = &'a str>,
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query = raw_query.trim();
    if query.is_empty() || query.split_whitespace().count() != 1 || needle.is_empty() {
        // compact_query removes whitespace for ordinary fuzzy search, but an alias boost must
        // never turn a multi-token query into an exact or approximate alias match.
        return None;
    }
    let alias = alias.trim();
    if alias.is_empty() {
        return None;
    }
    let query_normalized = alias_search_text(needle);
    let alias_normalized = alias_search_text(alias);
    if query_normalized.is_empty() || alias_normalized.is_empty() {
        return None;
    }
    let query_len = query_normalized.chars().count();
    let alias_len = alias_normalized.chars().count();
    let mut target_fields = target_fields.into_iter();
    if alias_normalized.starts_with(&query_normalized) && alias_len > query_len {
        if query_len > 1 {
            // Multiple characters are deliberate evidence that the user is typing the alias.
            return Some(UserAliasMatch::Prefix);
        }
        // One keystroke is too weak to pin an unrelated item. Keep the approximate alias alive
        // only when the target itself is relevant; exact aliases still take the early return.
        for field in target_fields.by_ref() {
            if alias_field_match(&query_normalized, field, matcher).is_some() {
                return Some(UserAliasMatch::Prefix);
            }
        }
        return None;
    }
    let alias_prefix = query_normalized.starts_with(&alias_normalized) && query_len > alias_len;
    let alias_typo = alias_typo_match(&query_normalized, &alias_normalized);
    if !alias_prefix && !(alias_typo && alias_len >= 4) {
        return None;
    }
    if alias_typo && !alias_prefix && alias_len >= 4 {
        // Longer aliases have enough signal to tolerate a typo on their own. Short aliases
        // always need the target-relevance check below.
        return Some(UserAliasMatch::Fuzzy);
    }
    let mut target_match = None;
    for field in target_fields {
        let candidate = alias_field_match(&query_normalized, field, matcher);
        if candidate > target_match {
            target_match = candidate;
        }
    }
    let target_match = target_match?;
    if alias_prefix {
        Some(
            if matches!(
                target_match,
                AliasFieldMatch::Prefix | AliasFieldMatch::Exact
            ) {
                UserAliasMatch::Prefix
            } else {
                UserAliasMatch::Fuzzy
            },
        )
    } else {
        alias_typo.then_some(UserAliasMatch::Fuzzy)
    }
}

/// Grade a persisted custom alias, retaining its original exact-match semantics.
pub(super) fn user_alias_match<'a>(
    input: &SearchInput<'_>,
    id: &str,
    raw_query: &str,
    needle: &str,
    target_fields: impl IntoIterator<Item = &'a str>,
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query = raw_query.trim();
    if query.is_empty() || query.split_whitespace().count() != 1 || needle.is_empty() {
        return None;
    }
    if is_exact_user_alias(id, needle, input.aliases) {
        return Some(UserAliasMatch::Exact);
    }
    let alias = input.aliases.get(id)?;
    approximate_alias_match(raw_query, needle, alias, target_fields, matcher)
}

/// Grade an effective plugin view keyword through the same approximate life as a custom alias.
/// Exact bare keywords still use the dedicated route prompt. Full-field plugin searches keep
/// their established ordinary section placement instead of gaining a new Top boost. Suppression
/// uses every search field, while relevance excludes the keyword's own field.
pub(super) fn plugin_keyword_alias_match(
    raw_query: &str,
    needle: &str,
    keyword: &str,
    suppression_fields: &[&str],
    relevance_fields: &[&str],
    matcher: &mut Matcher,
) -> Option<UserAliasMatch> {
    let query_normalized = alias_search_text(needle);
    if !query_normalized.is_empty()
        && suppression_fields
            .iter()
            .any(|field| alias_search_text(field) == query_normalized)
    {
        return None;
    }
    approximate_alias_match(
        raw_query,
        needle,
        keyword,
        relevance_fields.iter().copied(),
        matcher,
    )
}

pub(super) fn normalize_trigger_query(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for ch in text.trim().chars() {
        if matches!(ch, '\'' | '\u{2019}') {
            continue;
        }
        if ch.is_whitespace() {
            if !out.is_empty() {
                pending_space = true;
            }
            continue;
        }
        if pending_space {
            out.push(' ');
            pending_space = false;
        }
        for lower in ch.to_lowercase() {
            out.push(lower);
        }
    }
    out
}

/// Score an exact, compact exact, prefix, or omission/transposition typo match against a curated
/// command trigger phrase.
pub(super) fn trigger_phrase_score(
    query_norm: &str,
    query_chars: usize,
    trigger: &str,
    min_prefix_chars: usize,
) -> Option<f32> {
    if query_norm.is_empty() {
        return None;
    }
    let trigger_norm = normalize_trigger_query(trigger);
    if query_norm == trigger_norm {
        return Some(UserAliasMatch::Exact.score());
    }
    if !query_norm.contains(' ') && trigger_norm.contains(' ') {
        let trigger_compact: String = trigger_norm.chars().filter(|&ch| ch != ' ').collect();
        if query_norm == trigger_compact {
            return Some(UserAliasMatch::Exact.score());
        }
    }
    if query_chars >= min_prefix_chars && trigger_norm.starts_with(query_norm) {
        return Some(UserAliasMatch::Prefix.score());
    }
    if command_typo_match(query_norm, &trigger_norm) {
        return Some(UserAliasMatch::Fuzzy.score());
    }
    None
}

/// Conservative typo check shared by built-in views, built-in commands, and generator catalog
/// triggers: allows a single adjacent transposition or a single omitted character (no
/// substitutions or extra characters) for terms of length >= 5, so `emoij` -> `emoji`,
/// `fiels` -> `files`, `colros` -> `colors`, and `setings` -> `settings` match while `filez`,
/// `sleepy`, `styles`, `themed`, `updated`, `references`, and `systems` stay unpromoted.
pub(super) fn command_typo_match(query: &str, target: &str) -> bool {
    let q: Vec<char> = query.chars().collect();
    let t: Vec<char> = target.chars().collect();
    let q_len = q.len();
    let t_len = t.len();
    if q_len < 5 || t_len < 5 || q_len > 64 || t_len > 64 || q[0] != t[0] {
        return false;
    }
    if q_len == t_len {
        let mut diffs = Vec::new();
        for i in 0..q_len {
            if q[i] != t[i] {
                diffs.push(i);
                if diffs.len() > 2 {
                    return false;
                }
            }
        }
        return diffs.len() == 2
            && diffs[1] == diffs[0] + 1
            && q[diffs[0]] == t[diffs[1]]
            && q[diffs[1]] == t[diffs[0]];
    }
    if q_len + 1 != t_len {
        return false;
    }
    let mut i = 0usize;
    let mut j = 0usize;
    let mut skipped = false;
    while i < q_len && j < t_len {
        if q[i] == t[j] {
            i += 1;
            j += 1;
        } else if !skipped {
            skipped = true;
            j += 1;
        } else {
            return false;
        }
    }
    true
}

/// Canonical discovery terms for each built-in view (used for continuous prefix and
/// conservative typo matching without changing `route_view_prefix` auto-routing keywords).
fn view_discovery_terms(scope: Scope) -> &'static [&'static str] {
    match scope {
        Scope::Applications => &["apps", "application", "applications"],
        Scope::Clipboard => &["clip", "clipboard"],
        Scope::Windows => &["windows"],
        Scope::Emoji => &[
            "emoji",
            "emojis",
            "emoticon",
            "emoticons",
            "symbol",
            "symbols",
        ],
        Scope::System => &["system"],
        Scope::Commands => &["commands"],
        Scope::Files => &["file", "files"],
        Scope::All => &[],
    }
}

/// Grade a single-token query against a built-in view's effective keyword and canonical terms.
/// Exact `VIEW_KEYWORDS` matches are handled separately by `exact_view_keyword` (`route_prompt`).
pub(super) fn view_keyword_match(
    scope: Scope,
    raw_query: &str,
    needle: &str,
    view_keywords: &BTreeMap<String, String>,
) -> Option<UserAliasMatch> {
    let query = raw_query.trim();
    if query.is_empty() || query.split_whitespace().count() != 1 || needle.is_empty() {
        return None;
    }
    let q = alias_search_text(needle);
    if q.is_empty() {
        return None;
    }
    let q_len = q.chars().count();
    let terms = view_discovery_terms(scope);
    if terms.iter().any(|term| *term == q) {
        return Some(UserAliasMatch::Exact);
    }
    let primary = alias_search_text(&crate::model::view_keyword_for(scope, view_keywords));
    let extends_primary = !primary.is_empty()
        && q_len > primary.chars().count()
        && q.starts_with(&primary)
        && terms.iter().any(|term| term.starts_with(&q));
    if extends_primary || (q_len >= 3 && terms.iter().any(|term| term.starts_with(&q))) {
        return Some(UserAliasMatch::Prefix);
    }
    if terms.iter().any(|term| command_typo_match(&q, term)) {
        return Some(UserAliasMatch::Fuzzy);
    }
    None
}

pub(super) fn has_exact_route_prompt(input: &SearchInput<'_>, raw_query: &str) -> bool {
    if let Some(scope) = crate::model::exact_view_keyword(raw_query, input.view_keywords) {
        let view_id = format!("view:{}", scope.key());
        if !input.hidden.iter().any(|hidden| hidden == &view_id) {
            return true;
        }
    }
    if let Some((plugin, command, _keyword)) = crate::plugins::exact_plugin_keyword(
        raw_query,
        input.plugins,
        input.view_keywords,
        input.plugin_keywords,
    ) {
        let cmd_id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
        if !input.hidden.iter().any(|hidden| hidden == &cmd_id) {
            return true;
        }
    }
    false
}

pub(super) fn alias_for(input: &SearchInput<'_>, id: &str) -> Option<String> {
    input.aliases.get(id).cloned()
}

/// Identify an application whose name contains the word Settings.
pub(super) fn is_settings_app(app: &AppEntry) -> bool {
    app.name
        .split(|ch: char| !ch.is_alphanumeric())
        .any(|word| word.eq_ignore_ascii_case("Settings"))
}

pub(super) fn compact_query(query: &str) -> Cow<'_, str> {
    if query.chars().any(char::is_whitespace) {
        Cow::Owned(query.split_whitespace().collect())
    } else {
        Cow::Borrowed(query)
    }
}

pub(super) const NOISE_TERMS: &[&str] = &[
    "help",
    "uninstall",
    "uninstaller",
    "readme",
    "manual",
    "documentation",
    "releasenotes",
    "license",
    "licence",
    "website",
    "homepage",
    "ontheweb",
    "unins",
];

/// Noise shortcuts stay hidden unless the query explicitly asks for a noise kind.
pub(super) fn noise_allowed(_app: &AppEntry, needle: &str, include_noise: bool) -> bool {
    if include_noise {
        return true;
    }
    let lower = needle.to_lowercase();
    NOISE_TERMS.iter().any(|term| lower.contains(term))
}

pub(super) fn alphanumeric_tokens(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// Tool/variant shortcuts stay hidden on idle and broad queries (e.g. "64", "vs") and surface
/// only when the query specifically names them.
pub(super) fn tool_allowed(
    app: &AppEntry,
    raw_query: &str,
    query_tokens: &[String],
    has_strong_app_match: bool,
    include_noise: bool,
) -> bool {
    if include_noise {
        return true;
    }
    if query_tokens.is_empty() {
        return false;
    }
    let lower_query = raw_query.to_lowercase();
    let name_lower = app.name.to_lowercase();
    if name_lower.contains("private browsing") {
        return lower_query.contains("private");
    }
    let total_chars: usize = query_tokens.iter().map(|t| t.chars().count()).sum();
    if total_chars < 3 {
        return false;
    }
    let name_tokens = alphanumeric_tokens(&name_lower);
    if query_tokens.len() >= 2 {
        return total_chars >= 5
            && query_tokens
                .iter()
                .all(|qt| name_tokens.iter().any(|nt| nt.starts_with(qt)));
    }
    if has_strong_app_match {
        return false;
    }
    let q = &query_tokens[0];
    let q_len = q.chars().count();
    if q_len < 4 {
        return false;
    }
    name_tokens
        .iter()
        .any(|nt| nt == q || (q_len >= 5 && nt.starts_with(q)))
}

/// Build the curated idle state: Pinned, Recent, Open Windows, Commands, Applications.
/// Fixed first-row entry for a view keyword typed without trailing whitespace. Enter opens the
/// complete view instead of running a partial fuzzy match.
pub(super) fn view_prompt_row(scope: Scope, view_keywords: &BTreeMap<String, String>) -> ResultRow {
    ResultRow::new(
        format!("view-prompt:{}", scope.key()),
        RowKind::Action,
        scope.view_title().unwrap_or(scope.label()),
        format!("Open view - {}", scope.view_description().unwrap_or("")),
        Action::Builtin(BuiltinAction::SwitchScope(scope)),
    )
    .with_alias(Some(crate::model::view_keyword_for(scope, view_keywords)))
    .in_section(Section::Top)
}

/// Dashboard row that opens a first-class view.
pub(super) fn view_row(scope: Scope, view_keywords: &BTreeMap<String, String>) -> ResultRow {
    ResultRow::new(
        format!("view:{}", scope.key()),
        RowKind::Action,
        scope.view_title().unwrap_or(scope.label()),
        scope.view_description().unwrap_or(""),
        Action::Builtin(BuiltinAction::SwitchScope(scope)),
    )
    .with_alias(Some(crate::model::view_keyword_for(scope, view_keywords)))
    .in_section(Section::ToolsAndViews)
}

/// Result row for a plugin command.
pub(super) fn plugin_command_row(
    plugin: &DiscoveredPlugin,
    command: &CommandSpec,
    alias: Option<String>,
    section: Section,
) -> ResultRow {
    let plugin_id = plugin.manifest.id.as_str();
    let subtitle = command
        .subtitle
        .clone()
        .unwrap_or_else(|| format!("{} plugin", plugin.manifest.name));
    ResultRow::new(
        format!("plugin:{plugin_id}:{}", command.id),
        RowKind::Plugin,
        command.title.clone(),
        subtitle,
        Action::PluginCommand {
            plugin_id: plugin_id.to_owned(),
            command_id: command.id.clone(),
            mode: command.mode,
            title: command.title.clone(),
        },
    )
    .with_alias(alias)
    .in_section(section)
}

/// Fixed first-row entry for an exact bare plugin view keyword.
pub(super) fn plugin_prompt_row(
    plugin: &DiscoveredPlugin,
    command: &CommandSpec,
    keyword: String,
) -> ResultRow {
    let plugin_id = plugin.manifest.id.as_str();
    let subtitle = format!(
        "Open view - {}",
        command
            .subtitle
            .as_deref()
            .unwrap_or(plugin.manifest.name.as_str())
    );
    ResultRow::new(
        format!("plugin-prompt:{plugin_id}:{}", command.id),
        RowKind::Plugin,
        command.title.clone(),
        subtitle,
        Action::PluginCommand {
            plugin_id: plugin_id.to_owned(),
            command_id: command.id.clone(),
            mode: command.mode,
            title: command.title.clone(),
        },
    )
    .with_alias(Some(keyword))
    .in_section(Section::Top)
}

pub(super) fn recent_quicklink_row(
    command: &CommandEntry,
    link: &crate::model::Quicklink,
    clip_text: &str,
) -> ResultRow {
    if crate::quicklink::parse_pattern(&link.pattern)
        .ok()
        .is_some_and(|p| p.has_arguments())
    {
        let keyword = link.pattern.split_whitespace().next().unwrap_or("");
        ResultRow::new(
            command.id.clone(),
            RowKind::Quicklink,
            command.name.clone(),
            link.pattern.clone(),
            Action::CompleteQuery {
                query: format!("{keyword} "),
            },
        )
    } else {
        quicklink_row(command, link, "", clip_text)
    }
}

pub(super) fn is_recentable_builtin(action: &Action) -> bool {
    match action {
        Action::Builtin(
            BuiltinAction::SwitchScope(_)
            | BuiltinAction::Quit
            | BuiltinAction::ClearClipboard
            | BuiltinAction::ReloadCatalog,
        ) => false,
        Action::Builtin(BuiltinAction::System(sys)) => !sys.destructive(),
        _ => true,
    }
}
