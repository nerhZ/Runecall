use super::*;

pub(super) fn dialog_button(key: &'static str, label: &'static str, primary: bool) -> El {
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

pub(super) fn confirm_dialog(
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
