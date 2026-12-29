use super::*;

// ---- Modal -----------------------------------------------------------------------------------

fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
    let fill = if primary {
        theme::alpha(theme::rose(), 0.26)
    } else {
        theme::veil(0.06)
    };
    let border = if primary {
        theme::alpha(theme::rose(), 0.52)
    } else {
        theme::border_soft()
    };
    let hover = if primary {
        theme::alpha(theme::rose(), 0.34)
    } else {
        theme::veil(0.11)
    };
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if primary {
                    theme::dialog_primary_text()
                } else {
                    theme::ink()
                }),
        )
}

fn confirm_dialog(
    key: &'static str,
    title: &str,
    body: &str,
    confirm_key: &'static str,
    confirm_label: &'static str,
    on_confirm: fn(&mut AppState, &mut Tx),
) -> El {
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let confirm = dialog_button(confirm_key, confirm_label, true)
        .autofocus()
        .default_button()
        .on_press(on_confirm);
    let dialog = col()
        .key(key)
        .role("dialog")
        .label(title.to_owned())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(
                    el().size(30.0, 30.0)
                        .radius(9.0)
                        .fill(theme::alpha(theme::rose(), 0.2))
                        .border(1.0, theme::alpha(theme::rose(), 0.4))
                        .center()
                        .child(text("!").font(theme::style(15.0, 760.0)).color(theme::mix(
                            theme::rose(),
                            theme::ink(),
                            0.35,
                        ))),
                )
                .child(
                    text(title.to_owned())
                        .font(theme::style(17.0, 650.0))
                        .color(theme::ink()),
                ),
        )
        .child(
            text(body.to_owned())
                .font(theme::style(13.0, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(confirm),
        );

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

pub(super) fn modal_overlay(s: &AppState, glow: ActionGlowEnv) -> Option<El> {
    match &s.overlays.modal {
        Modal::None => None,
        Modal::ClearClipboard => {
            let count = s.clipboard.count;
            let noun = if count == 1 { "entry" } else { "entries" };
            Some(confirm_dialog(
                "clear-dialog",
                "Clear clipboard history?",
                &format!("Remove all {count} saved clipboard {noun}? This cannot be undone."),
                "modal-clear",
                "Clear history",
                |s, tx| s.confirm_clear_clipboard(tx),
            ))
        }
        Modal::KillProcess { pid, name } => Some(confirm_dialog(
            "kill-dialog",
            "Kill process?",
            &format!(
                "Terminate {name} (PID {pid})? Unsaved work in that window may be lost. Protected or elevated processes cannot be terminated."
            ),
            "modal-kill",
            "Kill process",
            |s, tx| s.confirm_kill_process(tx),
        )),
        Modal::ConfirmUninstall { name, target } => {
            let body = if matches!(target, crate::model::LaunchTarget::PackagedApp { .. }) {
                if cfg!(target_os = "linux") {
                    format!(
                        "Uninstall \"{name}\"? Flatpak will remove this packaged app for your account. Save your work and close the app first."
                    )
                } else {
                    format!(
                        "Uninstall \"{name}\"? Windows will remove the packaged app for your account. Save your work and close the app first."
                    )
                }
            } else {
                format!(
                    "Uninstall \"{name}\"? This launches the app's own uninstaller. Save your work and close the app first."
                )
            };
            Some(confirm_dialog(
                "uninstall-dialog",
                "Uninstall app?",
                &body,
                "modal-uninstall",
                "Uninstall",
                |s, tx| s.confirm_uninstall_app(tx),
            ))
        }
        Modal::ConfirmSystem(action) => Some(confirm_dialog(
            "system-dialog",
            action.title(),
            action.confirm_body(),
            "modal-system-confirm",
            action.confirm_label(),
            |s, tx| s.confirm_system_action(tx),
        )),
        Modal::SetAlias { label, .. } => Some(alias_dialog(s, label)),
        Modal::SetViewKeyword { scope } => Some(view_keyword_dialog(s, *scope)),
        Modal::RenameFile { name, .. } => Some(rename_dialog(s, name)),
        Modal::CreateEntry { parent, kind } => Some(create_entry_dialog(s, parent, *kind)),
        Modal::MoveFile { paths, name } => Some(move_dialog(s, paths.len(), name)),
        Modal::SaveImage { .. } => Some(save_image_dialog(s)),
        Modal::Backup { mode } => Some(backup_dialog(s, *mode)),
        Modal::ConfirmImportBackup { source } => Some(confirm_dialog(
            "import-dialog",
            "Import backup?",
            &format!(
                "Replace settings, commands, and aliases from {}? Clipboard history and timers are not changed.",
                source.display()
            ),
            "modal-import",
            "Import",
            |s, tx| s.confirm_import_backup(tx),
        )),
        Modal::ConfirmRecycle { paths, name } => {
            let body = if cfg!(target_os = "linux") {
                if paths.len() == 1 {
                    format!("Move \"{name}\" to the Bin? You can restore it later from the Bin.")
                } else {
                    format!(
                        "Move {} items to the Bin? You can restore them later from the Bin.",
                        paths.len()
                    )
                }
            } else if paths.len() == 1 {
                format!(
                    "Move \"{name}\" to the Recycle Bin? You can restore it later from the Recycle Bin."
                )
            } else {
                format!(
                    "Move {} items to the Recycle Bin? You can restore them later from the Recycle Bin.",
                    paths.len()
                )
            };
            let title = if cfg!(target_os = "linux") {
                "Move to Bin?"
            } else {
                "Move to Recycle Bin?"
            };
            let btn = if cfg!(target_os = "linux") {
                "Move to Bin"
            } else {
                "Move to Recycle Bin"
            };
            Some(confirm_dialog(
                "recycle-dialog",
                title,
                &body,
                "modal-recycle",
                btn,
                |s, tx| s.confirm_recycle_path(tx),
            ))
        }
        Modal::Onboarding => Some(crate::onboarding::dialog(s, glow)),
        Modal::PatchNotes => Some(patch_notes_dialog()),
        Modal::MissingDependencies(prompt) => Some(dependency_dialog(prompt)),
    }
}

fn dependency_dialog(prompt: &crate::model::DependencyPrompt) -> El {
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

fn patch_notes_dialog() -> El {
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

fn rename_dialog(s: &AppState, old_name: &str) -> El {
    let input = text_input(&s.overlays.rename_draft, theme::style(15.0, 500.0))
        .key("rename-input")
        .label(format!("Rename {old_name}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("New name", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.rename_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.overlays.rename_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_rename_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("rename-save")
        .role("button")
        .label("Rename")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_rename_file(tx))
        .child(
            text("Rename")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("rename-dialog")
        .role("dialog")
        .label(format!("Rename {old_name}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(400.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("file")).child(
                text(format!("Rename \"{old_name}\""))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.overlays.rename_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Include the extension if needed. Invalid filename characters and existing names are rejected."
            } else {
                "Include the extension if needed. Invalid Windows characters and existing names are rejected."
            })
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn create_entry_dialog(s: &AppState, parent: &std::path::Path, kind: NewEntryKind) -> El {
    let title = format!("New {}", kind.noun());
    let input = text_input(&s.overlays.create_draft, theme::style(15.0, 500.0))
        .key("create-input")
        .label(title.clone())
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(kind.default_name(), theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.create_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.overlays.create_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_create_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("create-save")
        .role("button")
        .label(format!("Create {}", kind.noun()))
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_create_entry(tx))
        .child(
            text("Create")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("create-dialog")
        .role("dialog")
        .label(format!("{title} in {}", parent.display()))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(alias_badge(kind.noun()))
                .child(
                    text(title)
                        .font(theme::style(15.0, 640.0))
                        .color(theme::ink())
                        .truncate(),
                ),
        )
        .child(
            text(parent.display().to_string())
                .font(theme::style(10.5, 450.0))
                .color(theme::faint())
                .truncate(),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.overlays.create_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if cfg!(target_os = "linux") {
                "Invalid filename characters and existing names are rejected."
            } else {
                "Invalid Windows characters and existing names are rejected."
            })
            .font(theme::style(11.5, 450.0))
            .color(theme::muted())
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn move_dialog(s: &AppState, count: usize, old_name: &str) -> El {
    let heading = if count == 1 {
        format!("Move \"{old_name}\"")
    } else {
        format!("Move {count} items")
    };
    let input = text_input(&s.overlays.move_draft, theme::style(14.0, 500.0))
        .key("move-input")
        .label(if count == 1 {
            format!("Move {old_name} to folder")
        } else {
            format!("Move {count} items to folder")
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination folder (e.g. C:\\Users\\you\\Documents)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.move_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.overlays.move_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_move_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("move-save")
        .role("button")
        .label("Move")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_move_path(tx))
        .child(
            text("Move")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("move-dialog")
        .role("dialog")
        .label(heading.clone())
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(440.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("move")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.overlays.move_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if count == 1 {
                "Enter an absolute destination folder. The item keeps its name and existing items are never overwritten."
            } else {
                "Enter an absolute destination folder. Items keep their names and existing items are never overwritten."
            })
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn save_image_dialog(s: &AppState) -> El {
    let input = text_input(&s.overlays.save_draft, theme::style(14.0, 500.0))
        .key("save-input")
        .label("Save image to file")
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            "Destination file (e.g. C:\\Users\\you\\Pictures\\runecall.png)",
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.save_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.overlays.save_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_save_image_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let save = row()
        .key("save-save")
        .role("button")
        .label("Save image")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_save_image(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("save-dialog")
        .role("dialog")
        .label("Save image")
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(460.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("img")).child(
                text("Save image")
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.overlays.save_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text("Enter an absolute file path. Existing files are never overwritten.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn backup_dialog(s: &AppState, mode: crate::model::BackupMode) -> El {
    use crate::model::BackupMode;
    let exporting = mode == BackupMode::Export;
    let heading = if exporting {
        "Export backup"
    } else {
        "Import backup"
    };
    let input = text_input(&s.overlays.backup_draft, theme::style(14.0, 500.0))
        .key("backup-input")
        .label(if exporting {
            "Export backup to file"
        } else {
            "Import backup from file"
        })
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(
            if exporting {
                "Destination file (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            } else {
                "Backup file path (e.g. C:\\Users\\you\\Documents\\runecall-backup.json)"
            },
            theme::muted(),
        )
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.backup_draft)
        .on_input_change(|s: &mut AppState, _tx: &mut Tx| s.overlays.backup_error = None)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_backup_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let submit_label = if exporting { "Export" } else { "Import" };
    let save = row()
        .key("backup-save")
        .role("button")
        .label(submit_label)
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_backup(tx))
        .child(
            text(submit_label)
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("backup-dialog")
        .role("dialog")
        .label(heading)
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(470.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(
            18.0,
            54.0,
            theme::shadow(),
        )
        .child(
            row().gap(8.0).center_y().child(alias_badge("cfg")).child(
                text(heading)
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .children(s.overlays.backup_error.as_ref().map(|error| {
            text(error.clone())
                .font(theme::style(11.5, 520.0))
                .color(theme::rose())
                .wrap()
        }))
        .child(
            text(if exporting {
                "Exports settings, commands, snippets, and aliases as JSON. Existing files are never overwritten."
            } else {
                "Imports settings, commands, snippets, and aliases from a Runecall backup JSON file. You will be asked to confirm before anything changes."
            })
            .font(theme::style(11.5, 450.0))
            .color(theme::muted())
            .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn view_keyword_dialog(s: &AppState, scope: Scope) -> El {
    let item_label = scope.view_title().unwrap_or(scope.label());
    let default_keyword = scope.view_keyword();
    let input = text_input(&s.overlays.view_keyword_draft, theme::style(15.0, 500.0))
        .key("view-keyword-input")
        .label(format!("Section keyword for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short keyword (e.g. sys)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.view_keyword_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_view_keyword_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let reset = dialog_button("view-keyword-clear", "Reset", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_view_keyword(tx));
    let save = row()
        .key("view-keyword-save")
        .role("button")
        .label("Save section keyword")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_view_keyword(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let help = if let Some(error) = &s.overlays.view_keyword_error {
        text(error.clone())
            .font(theme::style(11.5, 500.0))
            .color(theme::error_text())
            .wrap()
    } else {
        text(format!(
            "Used at the start of a query, for example `{} brightness`. Leave empty to reset to \"{default_keyword}\".",
            crate::model::view_keyword_for(scope, &s.local.view_keywords)
        ))
        .font(theme::style(11.5, 450.0))
        .color(theme::muted())
        .wrap()
    };
    let dialog = col()
        .key("view-keyword-dialog")
        .role("dialog")
        .label(format!("Change section keyword for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(396.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("key")).child(
                text(format!("Section keyword: {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(help)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(reset)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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

fn alias_dialog(s: &AppState, item_label: &str) -> El {
    let input = text_input(&s.overlays.alias_draft, theme::style(15.0, 500.0))
        .key("alias-input")
        .label(format!("Alias for {item_label}"))
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder("Short alias (e.g. v, term, cb)", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.overlays.alias_draft)
        .on_input_key(|s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx| {
            s.handle_alias_key(ev, tx)
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx));
    let cancel = dialog_button("modal-cancel", "Cancel", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx));
    let clear = dialog_button("alias-clear", "Clear", false)
        .on_press(|s: &mut AppState, tx: &mut Tx| s.clear_alias(tx));
    let save = row()
        .key("alias-save")
        .role("button")
        .label("Save alias")
        .focusable(true)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(theme::alpha(theme::prompt_green(), 0.18))
        .border(1.0, theme::alpha(theme::prompt_green(), 0.48))
        .hover_fill(theme::alpha(theme::prompt_green(), 0.26))
        .motion(spring_or_none(theme::CARD_MOTION))
        .press_on_return()
        .default_button()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.confirm_set_alias(tx))
        .child(
            text("Save")
                .font(theme::style(12.5, 600.0))
                .color(theme::green_soft()),
        );
    let dialog = col()
        .key("alias-dialog")
        .role("dialog")
        .label(format!("Set alias for {item_label}"))
        .modal_tx(true, |s: &mut AppState, tx: &mut Tx| s.cancel_modal(tx))
        .directional_focus()
        .w(376.0)
        .padding(20.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row().gap(8.0).center_y().child(alias_badge("alias")).child(
                text(format!("Alias for {item_label}"))
                    .font(theme::style(15.0, 640.0))
                    .color(theme::ink())
                    .truncate(),
            ),
        )
        .child(
            row()
                .w_full()
                .h(38.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .child(input),
        )
        .child(
            text("Leave empty to remove the alias. Typing it in All jumps this item to the top.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(clear)
                .child(el().grow(1.0))
                .child(cancel)
                .child(save),
        );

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
