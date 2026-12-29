use super::*;

fn guide_alias_row(prefix: String, display: &str, desc: &'static str) -> El {
    row()
        .key(format!("guide-alias-{display}"))
        .role("button")
        .label(format!("Try {display}: {desc}"))
        .focusable(true)
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .gap(10.0)
        .radius(9.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.05))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.apply_query_prefix(&prefix, tx))
        .child(alias_badge(display))
        .child(
            text(desc)
                .font(theme::style(12.5, 480.0))
                .color(theme::ink())
                .grow(1.0)
                .truncate(),
        )
        .child(
            text("Try ↵")
                .font(theme::style(10.0, 560.0))
                .color(theme::faint()),
        )
}

fn guide_key_row(key: &str, desc: &'static str) -> El {
    row()
        .w_full()
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .center_y()
        .child(
            row().w(196.0).shrink_by(0.0).center_y().child(
                row()
                    .min_h(22.0)
                    .px(7.0)
                    .py(3.0)
                    .radius(6.0)
                    .center()
                    .fill(theme::surface_raised())
                    .border(1.0, theme::selection_border())
                    .child(
                        text(key.to_owned())
                            .font(theme::style(10.5, 650.0))
                            .color(theme::keycap_text()),
                    ),
            ),
        )
        .child(
            text(desc)
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .grow(1.0)
                .min_w(0.0)
                .wrap(),
        )
}

fn guide_example_tile(index: usize, example: &'static str, desc: &'static str) -> El {
    col()
        .key(format!("guide-example-{index}"))
        .role("button")
        .label(format!("Try {example} ({desc})"))
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(2.0)
        .justify_center()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.05))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| s.apply_query_prefix(example, tx))
        .child(
            text(example)
                .font(theme::style(11.5, 620.0))
                .color(theme::accent_soft()),
        )
        .child(
            text(desc)
                .font(theme::style(10.5, 480.0))
                .color(theme::faint())
                .wrap(),
        )
}

fn guide_example_grid(
    key: &'static str,
    start_index: usize,
    examples: &[(&'static str, &'static str)],
) -> El {
    let rows = examples
        .chunks(2)
        .enumerate()
        .map(|(row_index, chunk)| {
            let first = guide_example_tile(start_index + row_index * 2, chunk[0].0, chunk[0].1);
            let mut row_el = row().w_full().gap(0.0).center_y().child(first);
            if let Some(&(example, desc)) = chunk.get(1) {
                row_el = row_el
                    .child(el().w(1.0).h(36.0).fill(theme::border_faint()))
                    .child(guide_example_tile(
                        start_index + row_index * 2 + 1,
                        example,
                        desc,
                    ));
            } else {
                row_el = row_el.child(el().grow(1.0).min_w(0.0));
            }
            row_el
        })
        .collect();
    settings_card(key, rows)
}

pub(super) fn settings_guide_tab(s: &AppState) -> El {
    let hotkey = crate::config::hotkey_label(&s.settings.hotkey);
    let hotkey = if hotkey.is_empty() {
        "Alt+Space".to_owned()
    } else {
        hotkey
    };
    let shortcut_rows = vec![
        guide_key_row(&hotkey, "Toggle Runecall"),
        guide_key_row("↑↓ / Ctrl+N/P", "Move selection"),
        guide_key_row("Enter", "Open, switch, or paste the selected item"),
        guide_key_row("Alt+1..9", "Open the 1st to 9th result directly"),
        guide_key_row("Ctrl+Enter", "Copy only (no paste)"),
        guide_key_row("Ctrl+Space", "Select multiple files"),
        guide_key_row("Enter / Esc", "Confirm or cancel a dialogue"),
        guide_key_row("→ / Ctrl+K", "Open Actions and type to filter"),
        guide_key_row(
            "Keywords",
            "Type app, cb, win, em, sys, or cmd then Space to open a view",
        ),
        guide_key_row("Tab / Shift+Tab", "Switch controls and dialogue buttons"),
        guide_key_row("↑↓ / ←→", "Move between controls"),
        guide_key_row("Enter / Space", "Toggle or activate"),
        guide_key_row(
            "Ctrl+Tab / Ctrl+Shift+Tab",
            "Next / previous Settings section; open folder / parent folder",
        ),
        guide_key_row(
            "Alt+Up / Alt+Left / Alt+Right",
            "Path parent / Back / Forward",
        ),
        guide_key_row("Alt+Up / Alt+Down", "Previous / next section in results"),
        guide_key_row("Ctrl+T", "Filter clipboard type or emoji category"),
        guide_key_row("Ctrl+Y", "Filter emoji skin tone"),
        guide_key_row("Ctrl+Del", "Delete clipboard item"),
        guide_key_row("Ctrl+Shift+N", "New folder"),
        guide_key_row("Ctrl+Alt+N", "New file"),
        guide_key_row("Ctrl+,", "Open Settings"),
        guide_key_row("Ctrl+/", "Open the Settings Guide"),
        guide_key_row("Esc", "Back, close a panel, or hide Runecall"),
    ];

    let scope_row = |scope: Scope, desc: &'static str| {
        let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
        guide_alias_row(format!("{keyword} "), &keyword, desc)
    };
    let alias_rows = vec![
        scope_row(Scope::Clipboard, "Open Clipboard History"),
        scope_row(Scope::Files, "Open Files"),
        scope_row(Scope::Windows, "Open Switch Windows"),
        scope_row(
            Scope::Emoji,
            "Open Emoji & Symbols (Enter copies to clipboard)",
        ),
        scope_row(
            Scope::System,
            "Open System & Controls (all system commands & window snapping)",
        ),
        scope_row(Scope::Commands, "Open Commands & Snippets"),
        scope_row(Scope::Applications, "Open Applications"),
        guide_alias_row("snip ".to_owned(), "snip", "Filter to snippets only"),
        guide_alias_row(
            "calc ".to_owned(),
            "calc",
            "Browse recent calculator & converter history",
        ),
        guide_alias_row(
            "web ".to_owned(),
            "web",
            "Search the web in your default browser (also g / search)",
        ),
    ];
    let calculator_examples = [
        ("=2+2", "Explicit calc"),
        ("10 km to mi", "Unit convert"),
        ("100 usd to gbp", "Currency"),
        ("#7c88ff to rgb", "Colour convert"),
        ("14:30 utc to jst", "Time zone"),
        ("now to unix", "Timestamp"),
    ];
    let tool_examples = [
        ("timer 15m tea", "Timer"),
        ("brightness", "Brightness"),
        ("volume 30", "Volume"),
        ("output devices", "Audio devices"),
        ("now playing", "Media"),
        ("screenshot text", "Text from Screen"),
        ("pick colour", "Eyedropper"),
        ("all colours", "Colour palette"),
        ("gen", "Generators"),
    ];
    let replay_row = row()
        .key("guide-replay-onboarding")
        .role("button")
        .label("Replay the welcome tour")
        .focusable(true)
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(12.0)
        .radius(9.0)
        .center_y()
        .hover_fill(theme::veil(0.045))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
        .on_press(|s: &mut AppState, tx: &mut Tx| s.replay_onboarding(tx))
        .child(crate::ui_icons::icon(
            "book-open",
            18.0,
            theme::accent_soft(),
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Replay welcome tour")
                        .font(theme::style(13.5, 540.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text("Walk through the eight-slide Runecall tour again.")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(
            text("Open tour →")
                .font(theme::style(11.5, 600.0))
                .color(theme::accent_soft()),
        );
    let aliases_heading = row()
        .key("guide-label-aliases")
        .w_full()
        .gap(8.0)
        .pt(22.0)
        .pb(8.0)
        .px(2.0)
        .center_y()
        .child(
            text("View & section aliases (Enter to try)")
                .font(theme::style(13.5, 650.0))
                .color(theme::ink())
                .grow(1.0),
        )
        .child(settings_action_button(
            "guide-open-hotkeys",
            "Edit aliases & hotkeys",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_settings_tab(crate::model::SettingsTab::Hotkeys, tx)
            },
        ));
    let inner = col()
        .w_full()
        .gap(1.0)
        .growth(GrowthSpec::default())
        .virtualize(80.0)
        .child(section_label("Getting started").key("guide-label-getting-started"))
        .child(settings_card("guide-replay-card", vec![replay_row]))
        .child(aliases_heading)
        .child(settings_card("guide-aliases-card", alias_rows))
        .child(section_label("Keyboard shortcuts").key("guide-label-shortcuts"))
        .child(settings_card("guide-keyboard-card", shortcut_rows))
        .child(
            section_label("Calculator & converters (Enter to try)").key("guide-label-calculators"),
        )
        .child(guide_example_grid(
            "guide-examples-calculators-card",
            0,
            &calculator_examples,
        ))
        .child(section_label("Quick commands & tools (Enter to try)").key("guide-label-tools"))
        .child(guide_example_grid(
            "guide-examples-tools-card",
            6,
            &tool_examples,
        ));
    col().key("settings-guide").w_full().child(inner)
}
