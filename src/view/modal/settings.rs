use super::*;

pub(super) fn backup_dialog(s: &AppState, mode: crate::model::BackupMode) -> El {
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

pub(super) fn view_keyword_dialog(s: &AppState, scope: Scope) -> El {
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

pub(super) fn alias_dialog(s: &AppState, item_label: &str) -> El {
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
