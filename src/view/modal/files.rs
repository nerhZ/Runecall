use super::*;

pub(super) fn rename_dialog(s: &AppState, old_name: &str) -> El {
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

pub(super) fn create_entry_dialog(
    s: &AppState,
    parent: &std::path::Path,
    kind: NewEntryKind,
) -> El {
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

pub(super) fn move_dialog(s: &AppState, count: usize, old_name: &str) -> El {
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

pub(super) fn save_image_dialog(s: &AppState) -> El {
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
