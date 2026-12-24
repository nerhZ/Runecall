//! First-run animated walkthrough: six slides with progress dots, keyboard navigation, and a
//! reduced-motion-safe static presentation.

use rune::{Color, El, Spring, Transition, Tx, col, el, row, text};

use crate::app::AppState;
use crate::theme;

pub const SLIDE_COUNT: usize = 6;

pub struct SlideCopy {
    pub title: &'static str,
    pub body: &'static str,
}

pub const SLIDES: [SlideCopy; SLIDE_COUNT] = [
    SlideCopy {
        title: "Welcome to Runecall",
        body: "A keyboard-first command deck for apps, files, clipboard, calculations, and quick actions. Summon it anywhere, type what you need, and press Enter.",
    },
    SlideCopy {
        title: "Just start typing",
        body: "Search apps and files, calculate or convert units inline, and reach clipboard history from one query. Use f for indexed files, cb for Clipboard History, and Enter to open or paste.",
    },
    SlideCopy {
        title: "Jump straight to a view",
        body: "Type a keyword then Space to open its full view: app, cb, win, note, em, sys, or cmd. Bare keywords show an Open view row. Esc or the header breadcrumb returns to the dashboard.",
    },
    SlideCopy {
        title: "Clipboard and actions",
        body: "Press Ctrl+K or Right for the Action Panel on any result: copy, paste plain text, pin, hide, transform, or set an alias. Clipboard History keeps text, links, images, and files with a live preview and Ctrl+T type filters.",
    },
    SlideCopy {
        title: "Emoji, notes, and quick tools",
        body: "Open Emoji with em to search every emoji, pick categories and skin tones, then copy or paste instantly. Notes lists Markdown files with read-only zoom and copy. Timers, brightness, volume, media, colour tools, and more are one phrase away.",
    },
    SlideCopy {
        title: "Make it yours",
        body: "Open Settings with Alt+S or Ctrl+, to rebind hotkeys, edit section aliases, choose themes, configure file search, manage apps and commands, and review pinned or hidden items. The Guide (Ctrl+/) is always there, including a replay of this tour.",
    },
];

fn reduced(s: &AppState) -> bool {
    s.settings.reduced_motion
}

fn slide_transition(s: &AppState) -> Transition {
    if reduced(s) {
        return Transition::none();
    }
    let (dx, dy) = match s.onboarding_direction {
        1 => (18.0, 0.0),
        -1 => (-18.0, 0.0),
        _ => (0.0, 8.0),
    };
    Transition::asymmetric(
        Transition::offset(dx, dy).combined(Transition::opacity()),
        Transition::none(),
    )
    .springs(theme::TAB_ENTER_SPRINGS)
}

fn pulse(el: El, s: &AppState) -> El {
    if reduced(s) {
        el
    } else {
        el.live_scale(&s.onboarding_pulse)
    }
}

fn caret(s: &AppState) -> El {
    let el = el().w(1.5).h(17.0).radius(0.75).fill(theme::accent());
    if reduced(s) {
        el
    } else {
        el.live_opacity(&s.onboarding_caret)
    }
}

fn keycap(label: &str, accent: Color) -> El {
    row()
        .h(26.0)
        .px(9.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(theme::surface_raised())
        .border(1.0, theme::alpha(accent, 0.42))
        .child(
            text(label.to_owned())
                .font(theme::style(11.0, 650.0))
                .color(accent),
        )
}

fn chip(label: &str, accent: Color) -> El {
    row()
        .h(24.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .shrink_by(0.0)
        .fill(theme::alpha(accent, 0.10))
        .border(1.0, theme::alpha(accent, 0.30))
        .child(
            text(label.to_owned())
                .font(theme::style(10.5, 560.0))
                .color(accent),
        )
}

fn hint_row(hints: &[(&str, &str)]) -> El {
    let mut out = row().w_full().gap(8.0).center_y().flex_wrap();
    for (key, label) in hints {
        out = out.child(keycap(key, theme::accent_soft())).child(
            text((*label).to_owned())
                .font(theme::style(11.0, 500.0))
                .color(theme::muted()),
        );
    }
    out.min_h(30.0)
}

fn illustration(content: El) -> El {
    col()
        .key("onboarding-illustration")
        .w_full()
        .h(196.0)
        .px(16.0)
        .py(12.0)
        .radius(14.0)
        .clip_rounded(14.0)
        .fill(theme::inset_tint())
        .border(1.0, theme::border_faint())
        .justify_center()
        .child(content)
}

fn mock_command_bar(s: &AppState, query: &str) -> El {
    row()
        .w_full()
        .h(32.0)
        .px(10.0)
        .gap(8.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::selection_border())
        .child(
            text("›")
                .font(theme::style(13.0, 700.0))
                .color(theme::prompt_green()),
        )
        .child(
            text(query.to_owned())
                .font(theme::style(12.0, 540.0))
                .color(theme::ink()),
        )
        .child(caret(s))
}

fn slide_welcome_art(s: &AppState) -> El {
    let hotkey = crate::config::hotkey_label(&s.settings.hotkey);
    let hotkey = if hotkey.is_empty() {
        "Alt+Space".to_owned()
    } else {
        hotkey
    };
    let tested = s.onboarding_hotkey_ok;
    let brand = pulse(
        col()
            .size(68.0, 68.0)
            .radius(18.0)
            .center()
            .fill(theme::surface_raised())
            .border(
                1.0,
                if tested {
                    theme::alpha(theme::green(), 0.55)
                } else {
                    theme::alpha(theme::accent(), 0.45)
                },
            )
            .child(
                text(if tested { "✓" } else { ">" })
                    .font(theme::style(26.0, 760.0))
                    .color(if tested {
                        theme::green_soft()
                    } else {
                        theme::accent_soft()
                    }),
            ),
        s,
    );
    row()
        .w_full()
        .gap(20.0)
        .center_y()
        .child(brand)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(10.0)
                .child(
                    row().gap(8.0).center_y().child(
                        keycap(&hotkey, theme::accent_soft()),
                    )
                    .child(
                        text("summon or hide Runecall anywhere".to_owned())
                            .font(theme::style(11.5, 500.0))
                            .color(theme::muted()),
                    ),
                )
                .child(
                    text("Type naturally, then press Enter. Runecall stays out of your way until you call it.".to_owned())
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                )
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(
                            el().size(6.0, 6.0).radius(3.0).fill(if tested {
                                theme::green()
                            } else {
                                theme::accent()
                            }),
                        )
                        .child(
                            text(if tested {
                                "Hotkey works".to_owned()
                            } else {
                                "Try your hotkey below".to_owned()
                            })
                            .font(theme::style(10.5, 560.0))
                            .color(if tested {
                                theme::green_soft()
                            } else {
                                theme::faint()
                            }),
                        ),
                ),
        )
}

fn slide_type_art(s: &AppState) -> El {
    let eval_card = row()
        .w_full()
        .gap(10.0)
        .px(12.0)
        .py(8.0)
        .radius(9.0)
        .center_y()
        .fill(theme::alpha(theme::accent(), 0.10))
        .border(1.0, theme::alpha(theme::accent(), 0.30))
        .child(
            text("6.21 mi".to_owned())
                .font(theme::style(14.0, 700.0))
                .color(theme::accent_soft()),
        )
        .child(
            text("10 km to mi".to_owned())
                .font(theme::style(11.0, 480.0))
                .color(theme::muted())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(pulse(keycap("Enter", theme::accent_soft()), s));
    let app_card = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .px(10.0)
        .py(7.0)
        .radius(8.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(crate::ui_icons::icon("terminal", 15.0, theme::green_soft()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text("Terminal".to_owned())
                        .font(theme::style(11.5, 580.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text("Application".to_owned())
                        .font(theme::style(9.5, 460.0))
                        .color(theme::faint()),
                ),
        );
    let file_card = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .px(10.0)
        .py(7.0)
        .radius(8.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(crate::ui_icons::icon("folder", 15.0, theme::muted()))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text("report.pdf".to_owned())
                        .font(theme::style(11.5, 580.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text("f report".to_owned())
                        .font(theme::style(9.5, 460.0))
                        .color(theme::faint())
                        .truncate(),
                ),
        );
    col()
        .w_full()
        .gap(8.0)
        .child(mock_command_bar(s, "10 km to mi"))
        .child(eval_card)
        .child(row().w_full().gap(8.0).child(app_card).child(file_card))
}

fn slide_views_art(s: &AppState) -> El {
    let keywords = ["app", "cb", "win", "note", "em", "sys", "cmd"];
    let mut chips = row().w_full().gap(5.0).center_y();
    for keyword in keywords {
        let active = keyword == "em";
        let el = chip(
            keyword,
            if active {
                theme::accent_soft()
            } else {
                theme::muted()
            },
        );
        chips = chips.child(if active { pulse(el, s) } else { el });
    }
    let emojis = [
        ("1f680", "Rocket"),
        ("1f496", "Heart"),
        ("1f389", "Party"),
        ("1f44d", "Thumbs up"),
        ("1f525", "Fire"),
        ("2728", "Sparkles"),
    ];
    let mut grid = row().w_full().gap(8.0).center_y();
    for (index, (id, label)) in emojis.into_iter().enumerate() {
        let ch = crate::emoji::item_by_id(id)
            .map(|item| item.ch)
            .unwrap_or("✦");
        let selected = index == 0;
        let tile = row()
            .grow(1.0)
            .min_w(0.0)
            .h(38.0)
            .radius(9.0)
            .center()
            .fill(if selected {
                theme::selection_tint()
            } else {
                theme::surface_raised()
            })
            .border(
                1.5,
                if selected {
                    theme::accent_soft()
                } else {
                    theme::border_faint()
                },
            )
            .child(text(ch).font(theme::style(21.0, 400.0)).color(theme::ink()));
        let tile = if selected { pulse(tile, s) } else { tile };
        grid = grid.child(tile.label(label));
    }
    col()
        .w_full()
        .gap(8.0)
        .child(mock_command_bar(s, "em "))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    row()
                        .h(24.0)
                        .px(8.0)
                        .gap(5.0)
                        .radius(6.0)
                        .center()
                        .shrink_by(0.0)
                        .fill(theme::alpha(theme::green(), 0.10))
                        .border(1.0, theme::alpha(theme::green(), 0.28))
                        .child(
                            text("←".to_owned())
                                .font(theme::style(11.0, 650.0))
                                .color(theme::green_soft()),
                        )
                        .child(
                            text("Emoji & Symbols".to_owned())
                                .font(theme::style(10.5, 560.0))
                                .color(theme::green_soft()),
                        ),
                )
                .child(
                    text("Pinned".to_owned())
                        .font(theme::style(9.5, 620.0))
                        .color(theme::faint()),
                ),
        )
        .child(grid)
        .child(chips)
}

fn slide_actions_art(s: &AppState) -> El {
    let mut clip_rows = col().w(184.0).shrink_by(0.0).gap(5.0);
    for (color, title) in [
        (theme::green_soft(), "git rebase -i HEAD~3"),
        (theme::accent_soft(), "https://github.com"),
        (theme::muted(), "Screenshot.png"),
    ] {
        clip_rows = clip_rows.child(
            row()
                .w_full()
                .h(27.0)
                .px(8.0)
                .gap(7.0)
                .radius(7.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::border_faint())
                .child(el().size(5.0, 5.0).radius(2.5).fill(color))
                .child(
                    text(title.to_owned())
                        .font(theme::style(10.0, 500.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        );
    }
    let preview = col()
        .grow(1.0)
        .min_w(0.0)
        .h(125.0)
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .radius(9.0)
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(
            text("TEXT".to_owned())
                .font(theme::style(8.5, 700.0))
                .color(theme::faint()),
        )
        .child(
            text("git rebase -i HEAD~3".to_owned())
                .font(theme::style(10.5, 560.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(el().w_full().h(4.0).radius(2.0).fill(theme::veil(0.08)))
        .child(el().w(120.0).h(4.0).radius(2.0).fill(theme::veil(0.06)))
        .child(el().w(88.0).h(4.0).radius(2.0).fill(theme::veil(0.06)));
    let mut actions = col().gap(4.0);
    let action_labels = [
        "Copy",
        "Paste Plain Text",
        "Pin",
        "Hide from Results",
        "Set Alias…",
    ];
    for (index, label) in action_labels.into_iter().enumerate() {
        let selected = index == 0;
        let item = row()
            .w_full()
            .h(22.0)
            .px(7.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .fill(if selected {
                theme::alpha(theme::accent(), 0.14)
            } else {
                Color::TRANSPARENT
            })
            .child(
                text(label.to_owned())
                    .font(theme::style(10.0, if selected { 620.0 } else { 500.0 }))
                    .color(if selected {
                        theme::accent_soft()
                    } else {
                        theme::muted()
                    })
                    .truncate(),
            );
        actions = actions.child(if selected { pulse(item, s) } else { item });
    }
    let panel = col()
        .w(156.0)
        .shrink_by(0.0)
        .gap(3.0)
        .px(7.0)
        .py(6.0)
        .radius(10.0)
        .fill(theme::surface_raised())
        .border(1.0, theme::alpha(theme::accent(), 0.36))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text("ACTIONS".to_owned())
                        .font(theme::style(8.5, 700.0))
                        .color(theme::faint())
                        .grow(1.0),
                )
                .child(keycap("Ctrl+K", theme::accent_soft())),
        )
        .child(actions);
    row()
        .w_full()
        .gap(9.0)
        .center_y()
        .child(clip_rows)
        .child(preview)
        .child(panel)
}

fn slide_emoji_notes_art(s: &AppState) -> El {
    let ids = [
        "1f600", "1f680", "1f496", "1f389", "1f44d", "1f525", "2728", "1f3af", "1f9e9", "1f31f",
    ];
    let mut grid = col().grow(1.0).min_w(0.0).gap(6.0);
    for row_index in 0..2 {
        let mut grid_row = row().w_full().gap(6.0).center_y();
        for col_index in 0..5 {
            let index = row_index * 5 + col_index;
            let ch = crate::emoji::item_by_id(ids[index])
                .map(|item| item.ch)
                .unwrap_or("✦");
            let selected = index == 1;
            let tile = row()
                .grow(1.0)
                .min_w(0.0)
                .h(36.0)
                .radius(8.0)
                .center()
                .fill(if selected {
                    theme::selection_tint()
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.5,
                    if selected {
                        theme::accent_soft()
                    } else {
                        theme::border_faint()
                    },
                )
                .child(text(ch).font(theme::style(20.0, 400.0)).color(theme::ink()));
            let tile = if selected { pulse(tile, s) } else { tile };
            grid_row = grid_row.child(tile);
        }
        grid = grid.child(grid_row);
    }
    let note = col()
        .w(190.0)
        .shrink_by(0.0)
        .h(128.0)
        .px(11.0)
        .py(9.0)
        .gap(6.0)
        .radius(10.0)
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(crate::ui_icons::icon("notes", 14.0, theme::green_soft()))
                .child(
                    text("Release notes.md".to_owned())
                        .font(theme::style(10.5, 620.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                ),
        )
        .child(
            text("Release notes".to_owned())
                .font(theme::style(12.0, 680.0))
                .color(theme::ink())
                .truncate(),
        )
        .child(el().w(132.0).h(4.0).radius(2.0).fill(theme::veil(0.09)))
        .child(el().w(158.0).h(4.0).radius(2.0).fill(theme::veil(0.07)))
        .child(
            row()
                .w_full()
                .h(26.0)
                .px(7.0)
                .radius(6.0)
                .center_y()
                .fill(theme::inset_tint())
                .child(
                    text("cargo test --quiet".to_owned())
                        .font(theme::style(8.5, 500.0))
                        .color(theme::muted())
                        .truncate(),
                ),
        )
        .child(
            row().gap(5.0).center_y().child(
                text("Read-only · Enter to zoom".to_owned())
                    .font(theme::style(9.0, 470.0))
                    .color(theme::faint()),
            ),
        );
    col()
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text("Pinned".to_owned())
                        .font(theme::style(9.5, 620.0))
                        .color(theme::faint()),
                )
                .child(chip("Emoji & Symbols", theme::accent_soft()))
                .child(chip("Medium", theme::muted())),
        )
        .child(row().w_full().gap(12.0).center_y().child(grid).child(note))
}

fn slide_settings_art(s: &AppState) -> El {
    let tabs = [
        "General",
        "Appearance",
        "Hotkeys",
        "Evaluation",
        "Applications",
        "Files",
        "Guide",
    ];
    let mut sidebar = col().w(148.0).shrink_by(0.0).gap(2.0).px(8.0).py(4.0);
    for label in tabs.into_iter() {
        let active = label == "Hotkeys";
        let item = row()
            .w_full()
            .h(18.0)
            .px(7.0)
            .gap(6.0)
            .radius(6.0)
            .center_y()
            .fill(if active {
                theme::tab_active_fill()
            } else {
                Color::TRANSPARENT
            })
            .child(el().size(5.0, 5.0).radius(2.5).fill(if active {
                theme::accent()
            } else {
                theme::faint()
            }))
            .child(
                text(label.to_owned())
                    .font(theme::style(10.0, if active { 640.0 } else { 500.0 }))
                    .color(if active { theme::ink() } else { theme::muted() })
                    .truncate(),
            );
        sidebar = sidebar.child(if active { pulse(item, s) } else { item });
    }
    let content = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(7.0)
        .px(12.0)
        .py(10.0)
        .radius(10.0)
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text("Hotkeys".to_owned())
                        .font(theme::style(14.0, 680.0))
                        .color(theme::ink())
                        .grow(1.0),
                )
                .child(keycap("Alt+S", theme::accent_soft())),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .px(8.0)
                .py(6.0)
                .radius(7.0)
                .center_y()
                .fill(theme::inset_tint())
                .child(
                    text("Toggle Runecall".to_owned())
                        .font(theme::style(10.5, 560.0))
                        .color(theme::ink())
                        .grow(1.0),
                )
                .child(keycap("Alt+Space", theme::accent_soft())),
        )
        .child(
            row()
                .w_full()
                .gap(6.0)
                .px(8.0)
                .py(6.0)
                .radius(7.0)
                .center_y()
                .fill(theme::inset_tint())
                .child(
                    text("Section aliases".to_owned())
                        .font(theme::style(10.5, 560.0))
                        .color(theme::ink())
                        .grow(1.0),
                )
                .child(chip("cb", theme::green_soft()))
                .child(chip("win", theme::green_soft()))
                .child(chip("em", theme::green_soft())),
        )
        .child(
            row().w_full().gap(6.0).center_y().child(
                text("Replay this tour anytime from Guide".to_owned())
                    .font(theme::style(9.5, 470.0))
                    .color(theme::faint())
                    .truncate(),
            ),
        );
    row().w_full().gap(10.0).center_y().child(
        col()
            .w_full()
            .h(164.0)
            .radius(11.0)
            .clip_rounded(11.0)
            .fill(theme::inset_tint())
            .border(1.0, theme::border_faint())
            .child(row().w_full().gap(0.0).child(sidebar).child(content)),
    )
}

fn slide_art(s: &AppState, index: usize) -> El {
    let content = match index {
        0 => slide_welcome_art(s),
        1 => slide_type_art(s),
        2 => slide_views_art(s),
        3 => slide_actions_art(s),
        4 => slide_emoji_notes_art(s),
        _ => slide_settings_art(s),
    };
    illustration(content)
}

fn hotkey_test_card(s: &AppState) -> El {
    let hotkey = crate::config::hotkey_label(&s.settings.hotkey);
    let tested = s.onboarding_hotkey_ok;
    let accent = if tested {
        theme::green()
    } else {
        theme::accent()
    };
    row()
        .key("onboarding-hotkey-test")
        .w_full()
        .gap(10.0)
        .center_y()
        .padding(10.0)
        .radius(10.0)
        .fill(theme::alpha(accent, 0.08))
        .border(1.0, theme::alpha(accent, 0.34))
        .child(keycap(&hotkey, theme::accent_soft()))
        .child(
            text(if tested {
                "Hotkey works".to_owned()
            } else {
                format!("Press {hotkey} to test it now")
            })
            .font(theme::style(11.5, 560.0))
            .color(if tested {
                theme::green_soft()
            } else {
                theme::ink()
            })
            .grow(1.0)
            .min_w(0.0)
            .truncate(),
        )
        .child(
            text(if tested { "✓" } else { "•" })
                .font(theme::style(14.0, 760.0))
                .color(if tested {
                    theme::green_soft()
                } else {
                    theme::accent_soft()
                }),
        )
}

fn slide_extra(s: &AppState, index: usize) -> El {
    match index {
        0 => hotkey_test_card(s),
        1 => hint_row(&[
            ("f", "Files"),
            ("cb", "Clipboard History"),
            ("Enter", "Open or paste"),
        ]),
        2 => hint_row(&[("Space", "Open view"), ("Esc", "Back to dashboard")]),
        3 => hint_row(&[
            ("Ctrl+K", "Actions"),
            ("Ctrl+Enter", "Copy only"),
            ("Ctrl+T", "Clipboard filter"),
        ]),
        4 => hint_row(&[
            ("Enter", "Copy emoji"),
            ("Ctrl+Shift+V", "Paste emoji"),
            ("Ctrl+Shift+P", "Pin"),
        ]),
        _ => hint_row(&[("Alt+S", "Settings"), ("Ctrl+/", "Guide & replay")]),
    }
}

fn onboarding_button(
    key: &'static str,
    label: &'static str,
    primary: bool,
    disabled: bool,
    reduced: bool,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let fill = if disabled {
        Color::TRANSPARENT
    } else if primary {
        theme::alpha(theme::prompt_green(), 0.18)
    } else {
        theme::veil(0.05)
    };
    let border = if disabled {
        theme::alpha(theme::border_soft(), 0.45)
    } else if primary {
        theme::alpha(theme::prompt_green(), 0.48)
    } else {
        theme::border_soft()
    };
    let hover = if primary {
        theme::alpha(theme::prompt_green(), 0.26)
    } else {
        theme::veil(0.11)
    };
    let mut button = row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(false)
        .h(32.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .shrink_by(0.0)
        .fill(fill)
        .border(1.0, border)
        .disabled(disabled)
        .motion(if reduced {
            Spring::NONE
        } else {
            theme::CARD_MOTION
        })
        .press_on_return()
        .on_press(action)
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if disabled {
                    theme::faint()
                } else if primary {
                    theme::green_soft()
                } else {
                    theme::ink()
                }),
        );
    if !disabled {
        button = button.hover_fill(hover);
    }
    button
}

fn progress_dots(s: &AppState) -> El {
    let current = s.onboarding_slide.min(SLIDE_COUNT - 1);
    let mut dots = row()
        .key("onboarding-dots")
        .role("tablist")
        .label(format!("Slide {} of {SLIDE_COUNT}", current + 1))
        .gap(1.0)
        .center_y();
    for index in 0..SLIDE_COUNT {
        let active = index == current;
        let visited = index < current;
        let dot = el()
            .key(format!("onboarding-dot-fill-{index}-{active}"))
            .size(
                if active { 9.0 } else { 6.0 },
                if active { 9.0 } else { 6.0 },
            )
            .radius(if active { 4.5 } else { 3.0 })
            .fill(if active {
                theme::accent()
            } else if visited {
                theme::alpha(theme::accent(), 0.48)
            } else {
                theme::veil(0.16)
            });
        let dot = if reduced(s) || !active {
            dot
        } else {
            dot.transition(
                Transition::asymmetric(
                    Transition::scale(0.6)
                        .allow_small_scale()
                        .combined(Transition::opacity()),
                    Transition::none(),
                )
                .springs(theme::ENTER_SPRINGS),
            )
        };
        dots = dots.child(
            row()
                .key(format!("onboarding-dot-{index}"))
                .role("button")
                .label(format!("Go to slide {} of {SLIDE_COUNT}", index + 1))
                .focusable(false)
                .h(24.0)
                .px(3.0)
                .center()
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.onboarding_jump(index, tx))
                .child(dot),
        );
    }
    dots
}

pub fn dialog(s: &AppState) -> El {
    let index = s.onboarding_slide.min(SLIDE_COUNT - 1);
    let copy = &SLIDES[index];
    let last = index + 1 >= SLIDE_COUNT;
    let back_disabled = index == 0;
    let dots = progress_dots(s);
    let back = onboarding_button(
        "onboarding-back",
        "Back",
        false,
        back_disabled,
        reduced(s),
        |s, tx| s.onboarding_back(tx),
    );
    let skip = onboarding_button(
        "onboarding-skip",
        "Skip",
        false,
        false,
        reduced(s),
        |s, tx| s.dismiss_onboarding(tx),
    );
    let next = onboarding_button(
        "onboarding-next",
        if last { "Get started" } else { "Next" },
        true,
        false,
        reduced(s),
        |s, tx| s.onboarding_next(tx),
    );
    let slide = col()
        .key(format!("onboarding-slide-{index}"))
        .w_full()
        .gap(12.0)
        .transition(slide_transition(s))
        .child(slide_art(s, index))
        .child(
            col()
                .w_full()
                .gap(5.0)
                .child(
                    text(copy.title.to_owned())
                        .font(theme::style(18.5, 680.0))
                        .color(theme::ink()),
                )
                .child(
                    text(copy.body.to_owned())
                        .font(theme::style(12.0, 460.0).lh(17.5))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(slide_extra(s, index));

    let hint = if last {
        "← → navigate · Enter get started · Esc skip"
    } else {
        "← → navigate · Enter next · Esc skip"
    };
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(dots)
        .child(
            text(hint.to_owned())
                .font(theme::style(10.0, 470.0))
                .color(theme::faint())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(back)
        .child(skip)
        .child(next);

    let dialog = col()
        .key("onboarding-dialog")
        .role("dialog")
        .label(format!("Welcome to Runecall: {}", copy.title))
        .focusable(true)
        .modal_tx(false, |s: &mut AppState, tx: &mut Tx| {
            s.dismiss_onboarding(tx)
        })
        .directional_focus()
        .w(620.0)
        .padding(22.0)
        .gap(12.0)
        .radius(16.0)
        .fill(theme::dialog_fill())
        .border(1.0, theme::border_soft())
        .shadow(18.0, 54.0, theme::shadow())
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(6.0)
                        .center()
                        .fill(theme::alpha(theme::prompt_green(), 0.14))
                        .border(1.0, theme::alpha(theme::prompt_green(), 0.30))
                        .child(
                            text(format!("{} / {SLIDE_COUNT}", index + 1))
                                .font(theme::style(10.0, 680.0))
                                .color(theme::green_soft()),
                        ),
                )
                .child(
                    text("Runecall tour".to_owned())
                        .font(theme::style(11.5, 560.0))
                        .color(theme::muted())
                        .grow(1.0),
                )
                .child(
                    text("Esc".to_owned())
                        .font(theme::style(9.5, 650.0))
                        .color(theme::faint()),
                ),
        )
        .child(slide)
        .child(footer);

    el().key("modal-scrim")
        .pin(
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
            Some(theme::PANEL_INSET),
        )
        .radius(theme::CARD_RADIUS)
        .continuous_corners()
        .backdrop_blur(8.0)
        .fill(theme::scrim())
        .center()
        .child(dialog)
}
