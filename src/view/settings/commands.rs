use super::*;

pub(super) fn settings_commands_tab(s: &AppState) -> El {
    use crate::app::LibAddMode;

    let add_bar = row().w_full().gap(8.0).flex_wrap().children([
        settings_action_button(
            "lib-add-cmd",
            "+ Command",
            s.settings_ui.library.mode == LibAddMode::Command,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Command, tx),
        ),
        settings_action_button(
            "lib-add-quicklink",
            "+ Quicklink",
            s.settings_ui.library.mode == LibAddMode::Quicklink,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Quicklink, tx),
        ),
        settings_action_button(
            "lib-add-snippet",
            "+ Snippet",
            s.settings_ui.library.mode == LibAddMode::Snippet,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Snippet, tx),
        ),
    ]);
    let mut body = col()
        .key("settings-commands")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(90.0)
        .child(settings_card(
            "lib-add-card",
            vec![add_bar.px(16.0).py(10.0)],
        ));

    if matches!(
        s.settings_ui.library.mode,
        LibAddMode::Command | LibAddMode::Quicklink | LibAddMode::Snippet
    ) {
        let mut form = col()
            .key("lib-form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                if let Some(key) = s.settings_ui.focus_request.take() {
                    tx.focus_when_shown(key, true);
                }
            });
        match s.settings_ui.library.mode {
            LibAddMode::Command => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Open GitHub",
                        &s.settings_ui.library.name,
                        |s| &mut s.settings_ui.library.name,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Local Path",
                        "https://github.com or C:/Tools/app.exe",
                        &s.settings_ui.library.target,
                        |s| &mut s.settings_ui.library.target,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Subtitle (optional)",
                        "Short description",
                        &s.settings_ui.library.extra,
                        |s| &mut s.settings_ui.library.extra,
                    ));
            }
            LibAddMode::Quicklink => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. GitHub Search",
                        &s.settings_ui.library.name,
                        |s| &mut s.settings_ui.library.name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword pattern",
                        "gh {query}",
                        &s.settings_ui.library.extra,
                        |s| &mut s.settings_ui.library.extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Path template ({query}, {clipboard})",
                        "https://github.com/search?q={query}",
                        &s.settings_ui.library.target,
                        |s| &mut s.settings_ui.library.target,
                    ));
            }
            LibAddMode::Snippet => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Email sign-off",
                        &s.settings_ui.library.name,
                        |s| &mut s.settings_ui.library.name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword or pattern (optional)",
                        ";sig or ;sig {name} {role}",
                        &s.settings_ui.library.extra,
                        |s| &mut s.settings_ui.library.extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "Text ({date}, {time}, {clipboard}, {uuid}, {random:8}, {datetime:iso}, {cursor})",
                        "Best, {name}{cursor}",
                        &s.settings_ui.library.target,
                        |s| &mut s.settings_ui.library.target,
                    ));
            }
            LibAddMode::FileRoot | LibAddMode::FileExclude | LibAddMode::None => {}
        }
        form = form.child(
            row()
                .w_full()
                .gap(8.0)
                .pt(2.0)
                .child(el().grow(1.0))
                .child(settings_action_button(
                    "lib-cancel",
                    "Cancel",
                    false,
                    |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::None, tx),
                ))
                .child(settings_action_button(
                    "lib-save",
                    "Save",
                    true,
                    |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                )),
        );
        body = body.child(settings_card("lib-form-card", vec![form]).mt(12.0));
    }

    let mut command_rows = Vec::new();
    if s.catalog.data.commands.is_empty() {
        command_rows.push(
            text("No custom commands or quicklinks yet.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, cmd) in s.catalog.data.commands.iter().enumerate() {
            let id = cmd.id.clone();
            let detail = if let Some(q) = &cmd.quicklink {
                format!("{}  {}", q.pattern, q.url_template)
            } else if let crate::model::LaunchTarget::Workflow(workflow) = &cmd.target {
                format!(
                    "Workflow · {} step{} · {}",
                    workflow.steps.len(),
                    if workflow.steps.len() == 1 { "" } else { "s" },
                    workflow
                        .steps
                        .iter()
                        .map(crate::model::WorkflowStep::summary)
                        .collect::<Vec<_>>()
                        .join("  ")
                )
            } else {
                cmd.subtitle.clone()
            };
            command_rows.push(
                row()
                    .key(format!("lib-cmd-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(cmd.name.clone())
                                    .font(theme::style(13.5, 560.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text(detail)
                                    .font(theme::style(11.0, 460.0))
                                    .color(theme::faint())
                                    .truncate(),
                            ),
                    )
                    .child(settings_action_button(
                        format!("lib-cmd-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_library_command(&id),
                    )),
            );
        }
    }

    let mut snippet_rows = Vec::new();
    if s.catalog.data.snippets.is_empty() {
        snippet_rows.push(
            text("No snippets yet. Add one above or press Ctrl+K and choose Save as Snippet on any clipboard entry.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, sn) in s.catalog.data.snippets.iter().enumerate() {
            let id = sn.id.clone();
            let mut title_row = row().gap(8.0).center_y().child(
                text(sn.name.clone())
                    .font(theme::style(13.5, 560.0))
                    .color(theme::ink())
                    .truncate(),
            );
            if let Some(kw) = &sn.keyword {
                title_row = title_row.child(alias_badge(kw));
            }
            snippet_rows.push(
                row()
                    .key(format!("lib-snip-{i}"))
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .child(
                        col().grow(1.0).min_w(0.0).gap(2.0).child(title_row).child(
                            text(sn.text.replace('\n', " "))
                                .font(theme::style(11.0, 460.0))
                                .color(theme::faint())
                                .truncate(),
                        ),
                    )
                    .child(settings_action_button(
                        format!("lib-snip-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_library_snippet(&id),
                    )),
            );
        }
    }

    body = body
        .child(section_label("Commands & quicklinks").key("commands-label-commands"))
        .child(settings_card("lib-commands-card", command_rows))
        .child(section_label("Snippets").key("commands-label-snippets"))
        .child(settings_card("lib-snippets-card", snippet_rows));
    body
}
