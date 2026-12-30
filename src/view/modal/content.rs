use super::*;

pub(super) fn dependency_dialog(prompt: &crate::model::DependencyPrompt) -> El {
    let has_command = prompt.command.is_some();
    let mut tools_row = row().w_full().gap(6.0).flex_wrap();
    for tool in &prompt.tools {
        tools_row = tools_row.child(
            row()
                .h(23.0)
                .px(8.0)
                .radius(6.0)
                .center()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint())
                .child(
                    text(tool.clone())
                        .font(theme::style(10.5, 600.0))
                        .color(theme::ink()),
                ),
        );
    }

    let intro = if has_command {
        format!(
            "{} can't run on Linux until these tools are installed. Install them, then try again.",
            prompt.feature
        )
    } else {
        format!(
            "{} can't run on Linux until these tools are installed. Install them with your package manager, then try again.",
            prompt.feature
        )
    };

    let mut body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::accent(), 0.18))
                        .border(1.0, theme::alpha(theme::accent(), 0.44))
                        .center()
                        .child(
                            text("!")
                                .font(theme::style(15.0, 760.0))
                                .color(theme::accent_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Install missing dependencies")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(prompt.feature.clone())
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(
            text(intro)
                .font(theme::style(12.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            text("MISSING TOOLS")
                .font(theme::style(9.0, 700.0))
                .color(theme::faint()),
        )
        .child(tools_row);

    if let Some(command) = &prompt.command {
        let cmd_len = command.len();
        body = body
            .child(
                text("INSTALL COMMAND")
                    .font(theme::style(9.0, 700.0))
                    .color(theme::faint()),
            )
            .child(
                col()
                    .key("dependency-command-box")
                    .w_full()
                    .padding(12.0)
                    .radius(10.0)
                    .fill(theme::inset_tint())
                    .border(1.0, theme::border_faint())
                    .child(
                        text(command.clone())
                            .font(theme::style(11.5, 480.0).lh(17.0))
                            .span_family(0..cmd_len, SpanFamily::Mono)
                            .color(theme::ink())
                            .wrap(),
                    ),
            );
    }

    let copy_label = if prompt.copied {
        "Copied"
    } else {
        "Copy command"
    };
    let copy_button = row()
        .key("dependency-copy")
        .role("button")
        .label(copy_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(if prompt.copied {
            theme::alpha(theme::green(), 0.22)
        } else {
            theme::alpha(theme::prompt_green(), 0.18)
        })
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.28))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .autofocus()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.copy_dependency_command(tx))
        .child(
            text(copy_label)
                .font(theme::style(12.5, 600.0))
                .color(if prompt.copied {
                    theme::green_soft()
                } else {
                    theme::ink()
                }),
        );

    let mut close_button = row()
        .key("dependency-close")
        .role("button")
        .label("Close")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::veil(0.06))
        .border(1.0, theme::border_soft())
        .hover_fill(theme::veil(0.11))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return();
    if !has_command {
        // Without a detected package manager the only action is closing the modal.
        close_button = close_button.autofocus().default_button();
    }
    let close_button = close_button
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .child(
            text("Close")
                .font(theme::style(12.5, 600.0))
                .color(theme::ink()),
        );

    let mut actions = row().w_full().gap(8.0).center_y();
    if let Some(error) = &prompt.copy_error {
        actions = actions.child(
            text(format!("Could not copy: {error}"))
                .font(theme::style(10.5, 520.0))
                .color(theme::rose())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    } else if prompt.copied {
        actions = actions.child(
            text("Copied to clipboard")
                .font(theme::style(10.5, 540.0))
                .color(theme::green_soft())
                .grow(1.0),
        );
    } else {
        actions = actions.child(el().grow(1.0));
    }
    if has_command {
        actions = actions.child(copy_button);
    }
    actions = actions.child(close_button);
    body = body.child(actions);

    let mut footer_bar = row()
        .key("dependency-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill());
    if has_command {
        footer_bar = footer_bar
            .child(footer_hint_choices(&["Enter", "Ctrl+C"], "Copy command"))
            .child(footer_hint_choices(&["Tab", "Shift+Tab"], "Move"))
            .child(footer_hint("Esc", "Close"));
    } else {
        footer_bar = footer_bar.child(footer_hint_choices(&["Enter", "Esc"], "Close"));
    }

    let dialog = col()
        .key("dependency-dialog")
        .role("dialog")
        .label("Install missing dependencies")
        .directional_focus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_dependency_modal_shortcut(ev, tx)
        })
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}

pub(super) fn patch_notes_dialog() -> El {
    use crate::patch_notes::PatchNotesBlock;

    let entries = crate::patch_notes::all();
    let current_version = crate::patch_notes::normalize_version(crate::model::APP_VERSION);
    let mut list = col().w_full().gap(10.0);
    if entries.is_empty() {
        list = list.child(
            text("No patch notes yet.")
                .font(theme::style(12.0, 480.0))
                .color(theme::muted()),
        );
    } else {
        for (index, entry) in entries.iter().enumerate() {
            let normalized = crate::patch_notes::normalize_version(&entry.version);
            let is_current = normalized == current_version;
            let version_label = if entry.is_unreleased() {
                "Unreleased".to_owned()
            } else {
                format!("v{normalized}")
            };
            let mut header = row().w_full().gap(8.0).center_y().child(
                text(version_label)
                    .font(theme::style(13.0, 680.0))
                    .color(theme::ink()),
            );
            if is_current {
                header = header.child(alias_badge("CURRENT"));
            } else if index == 0 {
                header = header.child(alias_badge("LATEST"));
            }
            let mut section = col()
                .key(format!("patch-notes-version-{}", normalized.to_lowercase()))
                .w_full()
                .gap(4.0)
                .child(header);
            for block in &entry.blocks {
                match block {
                    PatchNotesBlock::Heading(heading) => {
                        section = section.child(
                            text(heading.to_uppercase())
                                .font(theme::style(9.0, 700.0))
                                .color(theme::faint())
                                .pt(2.0),
                        );
                    }
                    PatchNotesBlock::Bullet(line) => {
                        section = section.child(
                            row()
                                .w_full()
                                .gap(7.0)
                                .child(
                                    text("•")
                                        .font(theme::style(11.0, 700.0))
                                        .color(theme::accent_soft()),
                                )
                                .child(
                                    text(line.clone())
                                        .font(theme::style(11.5, 470.0))
                                        .color(theme::ink())
                                        .wrap()
                                        .grow(1.0)
                                        .min_w(0.0),
                                ),
                        );
                    }
                    PatchNotesBlock::Paragraph(paragraph) => {
                        section = section.child(
                            text(paragraph.clone())
                                .font(theme::style(11.5, 450.0))
                                .color(theme::muted())
                                .wrap(),
                        );
                    }
                }
            }
            if index + 1 < entries.len() {
                section = section.child(el().w_full().h(1.0).fill(theme::border_faint()).mt(4.0));
            }
            list = list.child(section);
        }
    }

    let notes_box = col()
        .key("patch-notes-box")
        .w_full()
        .h(300.0)
        .padding(12.0)
        .radius(10.0)
        .clip_rounded(10.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .child(
            col()
                .key("patch-notes-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_margin(SCROLL_END_PAD)
                .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                    let resync_target = !matches!(pos.source, rune::ScrollSource::Programmatic);
                    s.scroll
                        .patch_notes
                        .update(pos.offset[1], pos.max[1], resync_target);
                    tx.live_only();
                })
                .child(col().w_full().pb(SCROLL_END_PAD).child(list)),
        );

    let dialog_body = col()
        .w_full()
        .gap(12.0)
        .px(20.0)
        .pt(20.0)
        .pb(16.0)
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::green(), 0.16))
                        .border(1.0, theme::alpha(theme::green(), 0.42))
                        .center()
                        .child(
                            text("NEW")
                                .font(theme::style(9.5, 720.0))
                                .color(theme::green_soft()),
                        ),
                )
                .child(
                    col()
                        .gap(1.0)
                        .child(
                            text("Patch notes")
                                .font(theme::style(17.0, 650.0))
                                .color(theme::ink()),
                        )
                        .child(
                            text(format!("Runecall v{}", crate::model::APP_VERSION))
                                .font(theme::style(10.5, 450.0))
                                .color(theme::faint()),
                        ),
                ),
        )
        .child(notes_box);

    let footer_bar = row()
        .key("patch-notes-footer")
        .w_full()
        .h(FOOTER_HEIGHT)
        .px(14.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(footer_hint_choices(&["Enter", "Esc"], "Close"))
        .child(footer_hint("↑↓", "Scroll"));

    let dialog = col()
        .key("patch-notes-dialog")
        .role("dialog")
        .label("Patch notes")
        .focusable(true)
        .autofocus()
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_patch_notes_key(ev, tx))
        .w(500.0)
        .radius(16.0)
        .clip_rounded(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(dialog_body)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
        .child(footer_bar);

    el().key("modal-scrim")
        .pin(
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
            Some(PANEL_INSET),
        )
        .radius(CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}
