use super::*;

pub(super) fn settings_keyword_rows(s: &AppState) -> Vec<El> {
    crate::model::VIEW_SCOPES
        .iter()
        .map(|&scope| {
            let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
            let edit_key = format!("hotkeys-keyword-edit-{}", scope.key());
            let opener = edit_key.clone();
            let secondary: Vec<&str> = crate::model::VIEW_KEYWORDS
                .iter()
                .filter(|&&(k, owner)| {
                    owner == scope && k != scope.view_keyword() && !k.eq_ignore_ascii_case(&keyword)
                })
                .map(|&(k, _)| k)
                .collect();
            let subtitle = if secondary.is_empty() {
                "Root keyword that opens this view.".to_owned()
            } else {
                format!("Root keyword; also accepts {}.", secondary.join(", "))
            };
            row()
                .key(format!("hotkeys-keyword-{}", scope.key()))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(&keyword))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(scope.view_title().unwrap_or(scope.label()))
                                .font(theme::style(13.5, 540.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(subtitle)
                                .font(theme::style(11.5, 450.0).lh(16.0))
                                .color(theme::muted())
                                .wrap(),
                        ),
                )
                .child(settings_action_button(
                    edit_key,
                    "Edit Keyword",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.open_view_keyword_modal(scope, Some(opener.clone()), tx);
                    },
                ))
        })
        .collect()
}

fn settings_alias_list_rows(
    s: &AppState,
    row_prefix: &'static str,
    edit_prefix: &'static str,
    removable: bool,
) -> Vec<El> {
    let aliases = s.managed_aliases();
    if aliases.is_empty() {
        return vec![
            text("No custom aliases yet. Highlight any app, command, snippet, or built-in and press Ctrl+K → Set Alias…")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ];
    }
    let mut rows = Vec::new();
    for (index, (id, alias, label)) in aliases.iter().enumerate() {
        let edit_key = format!("{edit_prefix}{index}");
        let edit_id = id.clone();
        let edit_label = label.clone();
        let opener = edit_key.clone();
        let mut actions = row().gap(8.0).center_y().child(settings_action_button(
            edit_key,
            "Edit Alias",
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.open_alias_modal_with_opener(
                    edit_id.clone(),
                    edit_label.clone(),
                    Some(opener.clone()),
                    tx,
                );
            },
        ));
        if removable {
            let remove_id = id.clone();
            actions = actions.child(settings_action_button(
                format!("alias-remove-{index}"),
                "Remove",
                false,
                move |s: &mut AppState, _tx: &mut Tx| s.remove_alias(&remove_id),
            ));
        }
        rows.push(
            row()
                .key(format!("{row_prefix}{index}"))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(alias))
                .child(
                    text(label.clone())
                        .font(theme::style(13.5, 540.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(actions),
        );
    }
    rows
}

pub(super) fn settings_aliases_tab(s: &AppState) -> El {
    let alias_rows = settings_alias_list_rows(s, "alias-row-", "alias-edit-", true);

    let items = s.managed_items();
    let mut managed_rows = Vec::new();
    if items.is_empty() {
        managed_rows.push(
            text("Nothing pinned or hidden yet. Press Ctrl+K on any row to Pin or Hide it.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (index, (id, label, pinned, hidden)) in items.iter().enumerate() {
            let id_clone = id.clone();
            let mut actions = row().gap(8.0).center_y();
            if *pinned {
                actions = actions.child(settings_action_button(
                    format!("manage-unpin-{index}"),
                    "Unpin",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| s.unpin_item(&id_clone, tx),
                ));
            }
            if *hidden {
                let id_clone = id.clone();
                actions = actions.child(settings_action_button(
                    format!("manage-unhide-{index}"),
                    "Unhide",
                    true,
                    move |s: &mut AppState, tx: &mut Tx| s.unhide_item(&id_clone, tx),
                ));
            }
            managed_rows.push(
                row()
                    .key(format!("managed-{index}"))
                    .role("listitem")
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(label.clone())
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text(format!(
                                    "{}{}{}",
                                    if *pinned { "Pinned" } else { "" },
                                    if *pinned && *hidden { " · " } else { "" },
                                    if *hidden { "Hidden" } else { "" }
                                ))
                                .font(theme::style(11.0, 550.0))
                                .color(theme::faint()),
                            ),
                    )
                    .child(actions),
            );
        }
    }

    col()
        .key("settings-aliases")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(160.0)
        .child(section_label("Custom aliases").key("aliases-label-custom"))
        .child(settings_card("aliases-custom-card", alias_rows))
        .child(section_label("Pinned & hidden").key("aliases-label-managed"))
        .child(settings_card("aliases-managed-card", managed_rows))
}
