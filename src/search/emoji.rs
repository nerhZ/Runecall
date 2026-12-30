use super::*;

fn prefix_sets<'a>(
    input: &'a SearchInput<'_>,
    prefix: &str,
) -> (HashSet<&'a str>, HashMap<&'a str, usize>) {
    let hidden = input
        .hidden
        .iter()
        .filter_map(|id| id.strip_prefix(prefix))
        .collect();
    let mut pinned = HashMap::new();
    for (idx, id) in input.pinned.iter().enumerate() {
        if let Some(rest) = id.strip_prefix(prefix) {
            pinned.entry(rest).or_insert(idx);
        }
    }
    (hidden, pinned)
}

pub(super) fn emoji_search_output(input: &SearchInput<'_>, query: &str) -> SearchOutput {
    let picker = input.scope == Scope::Emoji;
    if picker && input.emoji_tab == crate::emoji::EmojiTab::Emoticons {
        let items = crate::kaomoji::query(input.emoticon_category, query);
        let (hidden_ids, pinned_pos) = prefix_sets(input, "emoticon:");
        let mut candidates: Vec<(String, &crate::kaomoji::EmoticonItem, bool, usize)> = Vec::new();
        let mut seen: HashSet<&'static str> = HashSet::new();
        for item in items {
            if (!hidden_ids.is_empty() && hidden_ids.contains(item.id)) || !seen.insert(item.id) {
                continue;
            }
            let pin_pos = pinned_pos.get(item.id).copied();
            candidates.push((
                format!("emoticon:{}", item.id),
                item,
                pin_pos.is_some(),
                pin_pos.unwrap_or(usize::MAX),
            ));
        }
        candidates.sort_by_key(|(_, _, pinned, pin_pos)| (!*pinned, *pin_pos));
        let rows = candidates
            .into_iter()
            .map(|(row_id, item, pinned, _)| {
                ResultRow::new(
                    row_id,
                    RowKind::Emoji,
                    format!("{}  {}", item.ch, item.name),
                    item.keywords,
                    Action::PasteEmoji {
                        ch: item.ch.to_owned(),
                        name: item.name.to_owned(),
                    },
                )
                .pinned(pinned)
                .in_section(Section::Top)
            })
            .collect();
        return SearchOutput {
            rows,
            calc_error: None,
        };
    }
    let category = if picker {
        input.emoji_category
    } else {
        crate::emoji::EmojiCategory::All
    };
    let explicit_tone = crate::emoji::mentions_skin_tone(query);
    let items = crate::emoji::query(category, query, picker && explicit_tone);
    let (hidden_ids, pinned_pos) = prefix_sets(input, "emoji:");

    let mut candidates: Vec<(String, &crate::emoji::EmojiItem, bool, usize)> = Vec::new();
    let mut seen: HashSet<&'static str> = HashSet::new();
    for item in items {
        let resolved = if explicit_tone {
            item
        } else {
            crate::emoji::resolve_skin_tone(item, input.emoji_skin_tone)
        };
        if (!hidden_ids.is_empty() && hidden_ids.contains(item.id)) || !seen.insert(item.id) {
            continue;
        }
        let pin_pos = pinned_pos.get(item.id).copied();
        candidates.push((
            format!("emoji:{}", item.id),
            resolved,
            pin_pos.is_some(),
            pin_pos.unwrap_or(usize::MAX),
        ));
    }
    candidates.sort_by_key(|(_, _, pinned, pin_pos)| (!*pinned, *pin_pos));
    let rows = candidates
        .into_iter()
        .take(if picker { usize::MAX } else { input.max_rows })
        .map(|(row_id, item, pinned, _)| {
            ResultRow::new(
                row_id,
                RowKind::Emoji,
                format!("{}  {}", item.ch, item.name),
                item.keywords,
                Action::PasteEmoji {
                    ch: item.ch.to_owned(),
                    name: item.name.to_owned(),
                },
            )
            .pinned(pinned)
            .in_section(Section::Top)
        })
        .collect();
    SearchOutput {
        rows,
        calc_error: None,
    }
}
