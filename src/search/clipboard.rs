use super::*;

pub(super) fn clipboard_list_output(
    input: &SearchInput<'_>,
    paused: bool,
    has_clips: bool,
) -> SearchOutput {
    let mut rows: Vec<ResultRow> = input
        .clipboard
        .iter()
        .filter(|c| !input.hidden.iter().any(|h| h == &c.id) && input.clip_filter.matches(c.kind))
        .map(|clip| clip_row(clip, input.now).with_alias(alias_for(input, &clip.id)))
        .collect();
    for row in &mut rows {
        row.pinned = input.pinned.iter().any(|p| p == &row.id);
        row.section = Section::Clipboard;
    }
    // Pinned clipboard entries sort first, preserving recency inside each group, before truncating.
    rows.sort_by_key(|row| std::cmp::Reverse(row.pinned));
    rows.truncate(input.max_rows);
    if input.max_rows > 0
        && let Some(next) = input.paste_stack.first()
    {
        let remaining = input.paste_stack.len();
        let row = ResultRow::new(
            "paste-stack-next",
            RowKind::Action,
            format!("Paste Stack · {remaining} left"),
            format!(
                "Next: {} - Enter pastes and removes it",
                crate::paste_stack::preview(next, 52)
            ),
            Action::PasteStackNext,
        )
        .in_section(Section::Clipboard);
        if rows.len() >= input.max_rows {
            rows.truncate(input.max_rows - 1);
        }
        rows.insert(0, row);
    }
    if rows.is_empty()
        && paused
        && let Some(builtin) = builtin_candidates(true, has_clips)
            .iter()
            .find(|b| b.action == BuiltinAction::ToggleClipboard)
    {
        rows.push(builtin.row.clone().in_section(Section::Actions));
    }
    SearchOutput {
        rows,
        calc_error: None,
    }
}
