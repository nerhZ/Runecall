use super::*;

pub(super) fn emoji_search_output(input: &SearchInput<'_>, query: &str) -> SearchOutput {
    let picker = input.scope == Scope::Emoji;
    if picker && input.emoji_tab == crate::emoji::EmojiTab::Emoticons {
        let items = crate::kaomoji::query(input.emoticon_category, query);
        let hidden = &input.hidden;
        let pinned_list = &input.pinned;
        let mut candidates: Vec<(String, &crate::kaomoji::EmoticonItem, bool, usize)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for item in items {
            let row_id = format!("emoticon:{}", item.id);
            if hidden.iter().any(|h| h == &row_id) || !seen.insert(row_id.clone()) {
                continue;
            }
            let pin_pos = pinned_list.iter().position(|p| p == &row_id);
            candidates.push((
                row_id,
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
    let hidden = &input.hidden;
    let pinned_list = &input.pinned;

    let mut candidates: Vec<(String, &crate::emoji::EmojiItem, bool, usize)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for item in items {
        let resolved = if explicit_tone {
            item
        } else {
            crate::emoji::resolve_skin_tone(item, input.emoji_skin_tone)
        };
        let row_id = format!("emoji:{}", item.id);
        if hidden.iter().any(|hidden| hidden == &row_id) || !seen.insert(row_id.clone()) {
            continue;
        }
        let pin_pos = pinned_list.iter().position(|pinned| pinned == &row_id);
        candidates.push((
            row_id,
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
