use super::*;

pub(super) fn hidden_pinned_view(s: &AppState) -> El {
    let items = s.managed_items();
    let mut list = col().role("list").w_full().gap(4.0).directional_focus();
    if items.is_empty() {
        list = list
            .child(
                text("Nothing pinned or hidden yet")
                    .font(theme::style(13.0, 600.0))
                    .color(theme::ink())
                    .pt(12.0),
            )
            .child(
                text("Press Ctrl+K on any result to Pin or Hide it from results. Pinned clipboard entries stay exempt from retention limits.")
                    .font(theme::style(11.5, 450.0))
                    .color(theme::muted())
                    .wrap()
                    .max_w(520.0),
            );
    }
    for (index, (id, label, pinned, hidden)) in items.iter().enumerate() {
        let id_clone = id.clone();
        let mut actions = row().gap(6.0).center_y();
        if *pinned {
            actions = actions.child(
                small_button(format!("manage-unpin-{index}"), "Unpin", false)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.unpin_item(&id_clone, tx)),
            );
        }
        if *hidden {
            let id_clone = id.clone();
            actions = actions.child(
                small_button(format!("manage-unhide-{index}"), "Unhide", true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| s.unhide_item(&id_clone, tx)),
            );
        }
        list = list.child(
            row()
                .key(format!("managed-{index}"))
                .role("listitem")
                .w_full()
                .min_h(38.0)
                .px(10.0)
                .py(5.0)
                .gap(8.0)
                .radius(8.0)
                .fill(theme::veil(0.035))
                .border(1.0, theme::border_faint())
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(1.0)
                        .child(
                            text(label.clone())
                                .font(theme::style(12.5, 520.0))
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
                            .font(theme::style(10.0, 550.0))
                            .color(theme::faint()),
                        ),
                )
                .child(actions),
        );
    }

    col()
        .key("hidden-pinned-view")
        .w_full()
        .h_full()
        .padding(14.0)
        .pb(SCROLL_END_PAD)
        .gap(6.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .child(subview_title(
            SubView::HiddenPinned.title(),
            "hidden-pinned-back",
            None,
        ))
        .child(
            text("Hidden items are excluded from results; pinned items sort first. Restore anything here.")
                .font(theme::style(11.5, 450.0))
                .color(theme::muted())
                .wrap(),
        )
        .child(list)
}
