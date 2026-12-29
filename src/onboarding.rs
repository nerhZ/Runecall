//! First-run animated walkthrough: eight slides with progress dots, keyboard navigation, and a
//! reduced-motion-safe static presentation.

use rune::{Color, El, Spring, Transition, Tx, col, el, row, text};

use crate::app::AppState;
use crate::theme;

pub const SLIDE_COUNT: usize = 8;
/// Bump when onboarding changes materially so both new and upgrading users see it once.
pub const CURRENT_ONBOARDING_VERSION: u32 = 3;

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
        title: "The Actions button works everywhere",
        body: "Almost every row in Runecall has extra actions behind the glowing Actions button. Press →, Ctrl+K, or click Actions on any app, file, clipboard item, window, or calculation to see what you can do next - no shortcuts to memorize.",
    },
    SlideCopy {
        title: "Plugins bring their own hotkeys",
        body: "Install plugins from the marketplace, such as Spotify, Steam, or Obsidian, and each plugin command can be assigned its own summoning hotkey. Assign Alt+S to Spotify Search and summon it from anywhere, or type its sp keyword.",
    },
    SlideCopy {
        title: "Just start typing",
        body: "Search apps and files, calculate or convert units inline, and reach clipboard history from one query. Use f (with a space) for indexed files, cb for Clipboard History, and Enter to open or paste.",
    },
    SlideCopy {
        title: "Jump straight to a view",
        body: "Type a keyword then Space to open its full view: app, cb, f, win, em, sys, or cmd. Bare keywords show an Open view row. Esc or the header breadcrumb returns to the dashboard.",
    },
    SlideCopy {
        title: "Clipboard and actions",
        body: "Press → or Ctrl+K (or click Actions) for the overlay Action Drawer on any result: copy, paste plain text, pin, transform, or set an alias. Clipboard History gives you a clean 2-column preview with Ctrl+T type filters.",
    },
    SlideCopy {
        title: "Emoji and quick tools",
        body: "Open Emoji with em to search every emoji, pick categories and skin tones, then copy or paste instantly. Timers, brightness, volume, media, colour tools, and more are one phrase away.",
    },
    SlideCopy {
        title: "Make it yours",
        body: "Open Settings with Ctrl+, to rebind hotkeys, edit section aliases, choose themes, configure file search, manage apps and commands, and review pinned or hidden items. The Guide (Ctrl+/) is always there, including a replay of this tour.",
    },
];

fn reduced(s: &AppState) -> bool {
    s.settings.reduced_motion
}

fn slide_transition(s: &AppState) -> Transition {
    if reduced(s) {
        return Transition::none();
    }
    let (dx, dy) = match s.onboarding.direction {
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
        el.live_scale(&s.onboarding.pulse)
    }
}

fn caret(s: &AppState) -> El {
    let el = el().w(1.5).h(17.0).radius(0.75).fill(theme::accent());
    if reduced(s) {
        el
    } else {
        el.live_opacity(&s.onboarding.caret)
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
    let tested = s.onboarding.hotkey_ok;
    let dot_color = if tested {
        theme::green()
    } else {
        theme::accent()
    };
    let brand = pulse(
        el().size(70.0, 70.0)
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
                    .font(theme::style(28.0, 760.0))
                    .color(if tested {
                        theme::green_soft()
                    } else {
                        theme::accent_soft()
                    }),
            )
            .child(
                el().pin(None, Some(10.0), Some(10.0), None)
                    .size(8.0, 8.0)
                    .radius(4.0)
                    .fill(dot_color),
            ),
        s,
    );
    let mut caps = row().w_full().gap(6.0).center_y().flex_wrap();
    for label in ["Apps", "Files", "Clipboard", "Eval", "Actions"] {
        caps = caps.child(chip(
            label,
            if label == "Actions" {
                theme::accent_soft()
            } else {
                theme::muted()
            },
        ));
    }
    row()
        .w_full()
        .gap(20.0)
        .center_y()
        .child(brand)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(11.0)
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(keycap(&hotkey, theme::accent_soft()))
                        .child(
                            text("summon or hide Runecall anywhere".to_owned())
                                .font(theme::style(12.0, 520.0))
                                .color(theme::ink()),
                        ),
                )
                .child(
                    text("Type naturally, then press Enter. Runecall stays out of your way until you call it.".to_owned())
                        .font(theme::style(11.5, 460.0).lh(16.5))
                        .color(theme::muted())
                        .wrap(),
                )
                .child(caps),
        )
}

fn slide_type_art(s: &AppState) -> El {
    let row_cue = pulse(
        row()
            .h(20.0)
            .px(5.5)
            .radius(5.0)
            .center()
            .shrink_by(0.0)
            .fill(theme::alpha(theme::accent(), 0.16))
            .border(1.0, theme::alpha(theme::accent(), 0.50))
            .child(
                text("→")
                    .font(theme::style(9.5, 700.0))
                    .color(theme::selected_ink()),
            ),
        s,
    );
    let eval_card = row()
        .w_full()
        .h(54.0)
        .px(11.0)
        .gap(10.0)
        .radius(10.0)
        .center_y()
        .fill(theme::alpha(theme::accent(), 0.08))
        .border(1.0, theme::alpha(theme::accent(), 0.36))
        .child(el().w(2.5).h(26.0).radius(1.25).fill(theme::accent()))
        .child(
            el().size(28.0, 28.0)
                .radius(8.0)
                .center()
                .fill(theme::alpha(theme::accent(), 0.14))
                .border(1.0, theme::alpha(theme::accent(), 0.36))
                .child(
                    text("=")
                        .font(theme::style(14.5, 760.0))
                        .color(theme::accent_soft()),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text("UNITS".to_owned())
                        .font(theme::style(8.5, 700.0))
                        .color(theme::faint()),
                )
                .child(
                    text("10 km to mi".to_owned())
                        .font(theme::style(12.0, 520.0))
                        .color(theme::ink())
                        .truncate(),
                ),
        )
        .child(el().w(1.0).h(26.0).fill(theme::border_faint()))
        .child(
            col()
                .gap(1.0)
                .child(
                    text("RESULT".to_owned())
                        .font(theme::style(8.5, 700.0))
                        .color(theme::faint()),
                )
                .child(
                    text("6.21 mi".to_owned())
                        .font(theme::style(17.5, 700.0))
                        .color(theme::selected_ink()),
                ),
        )
        .child(row_cue);
    let app_card = row()
        .grow(1.0)
        .min_w(0.0)
        .gap(8.0)
        .px(10.0)
        .py(8.0)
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
        .py(8.0)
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
        .gap(9.0)
        .child(mock_command_bar(s, "10 km to mi"))
        .child(eval_card)
        .child(row().w_full().gap(8.0).child(app_card).child(file_card))
}

fn slide_views_art(s: &AppState) -> El {
    let breadcrumb_bar = row()
        .w_full()
        .h(34.0)
        .px(8.0)
        .gap(8.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::selection_border())
        .child(
            row()
                .h(24.0)
                .px(7.0)
                .gap(5.0)
                .radius(6.0)
                .center_y()
                .shrink_by(0.0)
                .fill(theme::inset_tint())
                .border(1.0, theme::selection_border())
                .child(
                    text("←".to_owned())
                        .font(theme::style(10.5, 650.0))
                        .color(theme::accent_soft()),
                )
                .child(crate::ui_icons::icon("clipboard", 12.0, theme::ink()))
                .child(
                    text("Clipboard".to_owned())
                        .font(theme::style(10.5, 620.0))
                        .color(theme::ink()),
                )
                .child(
                    row()
                        .h(14.0)
                        .px(4.0)
                        .radius(3.5)
                        .center()
                        .fill(theme::alpha(theme::green(), 0.12))
                        .border(1.0, theme::alpha(theme::green(), 0.30))
                        .child(
                            text("cb".to_owned())
                                .font(theme::style(8.5, 700.0))
                                .color(theme::green_soft()),
                        ),
                ),
        )
        .child(
            text("Search clipboard history...".to_owned())
                .font(theme::style(11.5, 450.0))
                .color(theme::faint())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(caret(s));

    let view_rows = [
        ("clipboard", "Clipboard History", "cb", true),
        ("windows", "Switch Windows", "win", false),
        ("smile", "Emoji & Symbols", "em", false),
    ];
    let mut list = col().w_full().gap(4.0);
    for (icon_name, title, alias, selected) in view_rows {
        let item = row()
            .w_full()
            .h(22.0)
            .px(8.0)
            .gap(8.0)
            .radius(6.0)
            .center_y()
            .fill(if selected {
                theme::selection_tint()
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if selected {
                    theme::selection_border()
                } else {
                    theme::border_faint()
                },
            )
            .child(el().w(2.0).h(12.0).radius(1.0).fill(if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            }))
            .child(crate::ui_icons::icon(
                icon_name,
                13.0,
                if selected {
                    theme::green_soft()
                } else {
                    theme::muted()
                },
            ))
            .child(
                text(title.to_owned())
                    .font(theme::style(10.5, if selected { 620.0 } else { 520.0 }))
                    .color(if selected {
                        theme::selected_ink()
                    } else {
                        theme::ink()
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                row()
                    .h(14.0)
                    .px(4.5)
                    .radius(3.5)
                    .center()
                    .fill(theme::alpha(theme::green(), 0.12))
                    .border(1.0, theme::alpha(theme::green(), 0.30))
                    .child(
                        text(alias.to_owned())
                            .font(theme::style(8.5, 700.0))
                            .color(theme::green_soft()),
                    ),
            )
            .child(
                text("View".to_owned())
                    .font(theme::style(9.0, 520.0))
                    .color(theme::faint()),
            );
        list = list.child(if selected { pulse(item, s) } else { item });
    }

    let keywords = ["app", "cb", "win", "em", "sys", "cmd"];
    let mut chips = row().w_full().gap(5.0).center_y();
    for keyword in keywords {
        let active = keyword == "cb";
        chips = chips.child(chip(
            keyword,
            if active {
                theme::accent_soft()
            } else {
                theme::muted()
            },
        ));
    }

    col()
        .w_full()
        .gap(7.0)
        .child(breadcrumb_bar)
        .child(list)
        .child(chips)
}

fn slide_actions_art(s: &AppState) -> El {
    let mut clip_rows = col().w(188.0).shrink_by(0.0).gap(4.0);
    for (index, (color, title)) in [
        (theme::green_soft(), "git rebase -i HEAD~3"),
        (theme::accent_soft(), "https://github.com"),
        (theme::muted(), "Screenshot.png"),
    ]
    .into_iter()
    .enumerate()
    {
        let selected = index == 0;
        let mut r = row()
            .w_full()
            .h(27.0)
            .px(7.0)
            .gap(6.0)
            .radius(7.0)
            .center_y()
            .fill(if selected {
                theme::selection_tint()
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if selected {
                    theme::selection_border()
                } else {
                    theme::border_faint()
                },
            )
            .child(el().w(2.0).h(13.0).radius(1.0).fill(if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            }))
            .child(el().size(5.0, 5.0).radius(2.5).fill(color))
            .child(
                text(title.to_owned())
                    .font(theme::style(9.5, if selected { 600.0 } else { 500.0 }))
                    .color(if selected {
                        theme::selected_ink()
                    } else {
                        theme::ink()
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if selected {
            r = r.child(
                row()
                    .h(16.0)
                    .px(4.5)
                    .radius(4.0)
                    .center()
                    .shrink_by(0.0)
                    .fill(theme::alpha(theme::accent(), 0.16))
                    .border(1.0, theme::alpha(theme::accent(), 0.48))
                    .child(
                        text("→".to_owned())
                            .font(theme::style(8.5, 700.0))
                            .color(theme::selected_ink()),
                    ),
            );
        }
        clip_rows = clip_rows.child(r);
    }

    let preview = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .px(10.0)
        .py(8.0)
        .gap(6.0)
        .fill(theme::inset_tint())
        .child(
            text("TEXT · just now".to_owned())
                .font(theme::style(8.5, 700.0))
                .color(theme::green_soft()),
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

    let mut actions = col().gap(2.0);
    let action_labels = [
        ("Paste", "Enter"),
        ("Copy", "Ctrl+Enter"),
        ("Paste Plain Text", ""),
        ("Save as Snippet", ""),
        ("Copy as UPPERCASE", ""),
    ];
    for (index, (label, shortcut)) in action_labels.into_iter().enumerate() {
        let selected = index == 0;
        let mut item = row()
            .w_full()
            .h(19.0)
            .px(6.0)
            .gap(4.0)
            .radius(5.0)
            .center_y()
            .fill(if selected {
                theme::alpha(theme::accent(), 0.14)
            } else {
                Color::TRANSPARENT
            })
            .child(el().w(1.5).h(10.0).radius(0.75).fill(if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            }))
            .child(
                text(label.to_owned())
                    .font(theme::style(9.0, if selected { 620.0 } else { 500.0 }))
                    .color(if selected {
                        theme::selected_ink()
                    } else {
                        theme::muted()
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if !shortcut.is_empty() {
            item = item.child(
                text(shortcut.to_owned())
                    .font(theme::style(7.5, 600.0))
                    .color(if selected {
                        theme::accent_soft()
                    } else {
                        theme::faint()
                    }),
            );
        }
        actions = actions.child(item);
    }

    let drawer = col()
        .w(170.0)
        .h_full()
        .px(8.0)
        .py(6.0)
        .gap(3.0)
        .fill(Color {
            a: 1.0,
            ..theme::dialog_fill()
        })
        .border(1.0, theme::border_soft())
        .child(
            row()
                .w_full()
                .gap(4.0)
                .center_y()
                .child(
                    text("$".to_owned())
                        .font(theme::style(8.5, 700.0))
                        .color(theme::prompt_green()),
                )
                .child(
                    text("ACTIONS".to_owned())
                        .font(theme::style(8.0, 700.0))
                        .color(theme::faint())
                        .grow(1.0),
                )
                .child(
                    text("← / Esc".to_owned())
                        .font(theme::style(7.5, 620.0))
                        .color(theme::muted()),
                ),
        )
        .child(actions);

    let drawer_overlay = row()
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .child(
            el().grow(1.0)
                .h_full()
                .fill(theme::alpha(theme::scrim(), 0.45)),
        )
        .child(drawer);

    let main_area = row()
        .w_full()
        .h(128.0)
        .child(
            col()
                .w(204.0)
                .h_full()
                .px(8.0)
                .py(8.0)
                .justify_center()
                .child(clip_rows),
        )
        .child(el().w(1.0).h_full().fill(theme::border_faint()))
        .child(preview)
        .child(drawer_overlay);

    let actions_cta = pulse(
        row()
            .h(19.0)
            .px(7.0)
            .gap(4.0)
            .radius(5.0)
            .center_y()
            .shrink_by(0.0)
            .fill(theme::alpha(theme::accent(), 0.18))
            .border(1.0, theme::alpha(theme::accent(), 0.56))
            .shadow(0.0, 6.0, theme::alpha(theme::accent(), 0.28))
            .child(
                text("Actions".to_owned())
                    .font(theme::style(9.0, 700.0))
                    .color(if theme::theme_is_light() {
                        theme::ink()
                    } else {
                        theme::selected_ink()
                    }),
            )
            .child(
                text("· 11".to_owned())
                    .font(theme::style(8.5, 600.0))
                    .color(theme::accent_soft()),
            )
            .child(text("→".to_owned()).font(theme::style(8.5, 700.0)).color(
                if theme::theme_is_light() {
                    theme::ink()
                } else {
                    theme::selected_ink()
                },
            )),
        s,
    );

    let mini_footer = row()
        .w_full()
        .h(28.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .fill(theme::footer_fill())
        .child(
            text("Enter Paste  ·  Ctrl+T Filter".to_owned())
                .font(theme::style(9.0, 500.0))
                .color(theme::muted())
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text("Esc Back".to_owned())
                .font(theme::style(9.0, 500.0))
                .color(theme::faint()),
        )
        .child(actions_cta);

    col()
        .w_full()
        .radius(11.0)
        .clip_rounded(11.0)
        .fill(theme::panel_solid())
        .border(1.0, theme::border_faint())
        .child(main_area)
        .child(el().h(1.0).w_full().fill(theme::border_faint()))
        .child(mini_footer)
}

fn slide_emoji_art(s: &AppState) -> El {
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
                .h(40.0)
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
                .child(text(ch).font(theme::style(21.0, 400.0)).color(theme::ink()));
            let tile = if selected { pulse(tile, s) } else { tile };
            grid_row = grid_row.child(tile);
        }
        grid = grid.child(grid_row);
    }
    let emoji_pane = col()
        .grow(1.0)
        .min_w(0.0)
        .h(128.0)
        .gap(8.0)
        .justify_center()
        .child(grid)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    text("🚀  Rocket".to_owned())
                        .font(theme::style(10.0, 560.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(
                    text("Enter Copy · Ctrl+Shift+P Pin".to_owned())
                        .font(theme::style(8.5, 480.0))
                        .color(theme::faint()),
                ),
        );
    let emoji_toolbar = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .child(
            text("1,952 emoji".to_owned())
                .font(theme::style(9.5, 520.0))
                .color(theme::faint())
                .grow(1.0),
        )
        .child(
            row()
                .h(22.0)
                .px(7.0)
                .gap(4.0)
                .radius(6.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::border_faint())
                .child(text("👋".to_owned()).font(theme::style(11.0, 400.0)))
                .child(
                    text("Default  v".to_owned())
                        .font(theme::style(9.5, 560.0))
                        .color(theme::ink()),
                ),
        )
        .child(
            row()
                .h(22.0)
                .px(7.0)
                .gap(4.0)
                .radius(6.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::border_faint())
                .child(crate::ui_icons::icon("grid", 11.0, theme::muted()))
                .child(
                    text("All Categories  v".to_owned())
                        .font(theme::style(9.5, 560.0))
                        .color(theme::ink()),
                ),
        );
    col()
        .w_full()
        .gap(8.0)
        .child(emoji_toolbar)
        .child(emoji_pane)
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
    let mut sidebar = col().w(136.0).shrink_by(0.0).gap(2.0).pr(10.0);
    for label in tabs.into_iter() {
        let active = label == "Hotkeys";
        let item = row()
            .w_full()
            .h(20.0)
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
                .child(keycap("Ctrl+,", theme::accent_soft())),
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
            text("Replay this tour anytime from Guide".to_owned())
                .font(theme::style(9.5, 470.0))
                .color(theme::faint())
                .truncate(),
        );
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(sidebar)
        .child(el().w(1.0).h(146.0).fill(theme::border_faint()))
        .child(content)
}

fn action_scope_card(icon: &'static str, title: &'static str, actions: &'static str) -> El {
    row()
        .grow(1.0)
        .min_w(0.0)
        .h(46.0)
        .px(10.0)
        .gap(9.0)
        .radius(9.0)
        .center_y()
        .fill(theme::surface_raised())
        .border(1.0, theme::border_faint())
        .child(
            el().size(26.0, 26.0)
                .radius(7.0)
                .shrink_by(0.0)
                .center()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_faint())
                .child(crate::ui_icons::icon(icon, 14.0, theme::green_soft())),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(title.to_owned())
                        .font(theme::style(11.5, 620.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(actions.to_owned())
                        .font(theme::style(9.5, 460.0))
                        .color(theme::muted())
                        .truncate(),
                ),
        )
}

fn slide_action_button_art(s: &AppState, glow: crate::view::ActionGlowEnv) -> El {
    let light = theme::theme_is_light();
    let label_fg = if light {
        theme::ink()
    } else {
        theme::selected_ink()
    };
    let accent_fg = if light {
        theme::accent()
    } else {
        theme::accent_soft()
    };
    let glow_layer = crate::view::action_glow_layer_with_key(glow, "onboarding-actions-glow", 9.0);
    let shader_active = glow_layer.is_some() && (rune::is_headless() || glow.ready);
    let border_w = if shader_active { 1.0 } else { 1.5 };
    let border_alpha = if shader_active {
        if light { 0.36 } else { 0.40 }
    } else if light {
        0.65
    } else {
        0.72
    };
    let hero_btn = pulse(
        row()
            .key("onboarding-hero-actions")
            .h(36.0)
            .px(14.0)
            .gap(8.0)
            .radius(9.0)
            .center_y()
            .shrink_by(0.0)
            .fill(theme::alpha(
                theme::accent(),
                if light { 0.14 } else { 0.16 },
            ))
            .border(border_w, theme::alpha(theme::accent(), border_alpha))
            .shadow(
                0.0,
                10.0,
                theme::alpha(theme::accent(), if light { 0.16 } else { 0.28 }),
            )
            .children(glow_layer)
            .child(
                text("Actions".to_owned())
                    .font(theme::style(13.5, 700.0))
                    .color(label_fg),
            )
            .child(
                text("· 12".to_owned())
                    .font(theme::style(12.5, 620.0))
                    .color(accent_fg),
            )
            .child(
                row()
                    .h(21.0)
                    .px(6.5)
                    .radius(5.0)
                    .center()
                    .fill(theme::alpha(
                        theme::accent(),
                        if light { 0.22 } else { 0.28 },
                    ))
                    .border(1.0, theme::alpha(theme::accent(), 0.56))
                    .child(
                        text("→".to_owned())
                            .font(theme::style(11.0, 720.0))
                            .color(label_fg),
                    ),
            ),
        s,
    );
    let hero = row()
        .w_full()
        .h(58.0)
        .px(14.0)
        .gap(14.0)
        .radius(11.0)
        .center_y()
        .fill(theme::alpha(theme::accent(), 0.06))
        .border(1.0, theme::alpha(theme::accent(), 0.22))
        .child(hero_btn)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    row()
                        .gap(6.0)
                        .center_y()
                        .child(keycap("→", theme::accent_soft()))
                        .child(
                            text("or".to_owned())
                                .font(theme::style(10.5, 500.0))
                                .color(theme::faint()),
                        )
                        .child(keycap("Ctrl+K", theme::accent_soft())),
                )
                .child(
                    text("Same trigger on every result".to_owned())
                        .font(theme::style(10.5, 500.0))
                        .color(theme::muted())
                        .truncate(),
                ),
        );
    col()
        .w_full()
        .gap(8.0)
        .child(hero)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(action_scope_card(
                    "folder",
                    "Files",
                    "Open Location · Exclude · Rename",
                ))
                .child(action_scope_card(
                    "grid",
                    "Apps",
                    "Run as Admin · Pin · Set Alias",
                )),
        )
        .child(
            row()
                .w_full()
                .gap(8.0)
                .child(action_scope_card(
                    "clipboard",
                    "Clipboard",
                    "Paste Plain · Transform",
                ))
                .child(action_scope_card(
                    "sliders",
                    "Math & Links",
                    "Copy · Open Maps · Swap Units",
                )),
        )
}

fn slide_plugins_art(s: &AppState) -> El {
    let header = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text("Plugins".to_owned())
                .font(theme::style(14.0, 680.0))
                .color(theme::ink())
                .grow(1.0),
        )
        .child(chip("Marketplace", theme::accent_soft()));

    let commands = [
        ("music", "Spotify Search", "sp", Some("Alt+S"), true),
        ("plug", "Spotify Connect", "con", None, false),
        ("pause", "Play/Pause", "", Some("Alt+P"), false),
    ];
    let mut list = col().w_full().gap(5.0);
    for (icon_name, title, keyword, hotkey, selected) in commands {
        let mut item = row()
            .w_full()
            .h(32.0)
            .px(9.0)
            .gap(8.0)
            .radius(8.0)
            .center_y()
            .fill(if selected {
                theme::selection_tint()
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if selected {
                    theme::selection_border()
                } else {
                    theme::border_faint()
                },
            )
            .child(el().w(2.0).h(14.0).radius(1.0).fill(if selected {
                theme::accent()
            } else {
                Color::TRANSPARENT
            }))
            .child(crate::ui_icons::icon(
                icon_name,
                13.0,
                if selected {
                    theme::green_soft()
                } else {
                    theme::muted()
                },
            ))
            .child(
                text(title.to_owned())
                    .font(theme::style(10.5, if selected { 620.0 } else { 520.0 }))
                    .color(if selected {
                        theme::selected_ink()
                    } else {
                        theme::ink()
                    })
                    .grow(1.0)
                    .min_w(0.0)
                    .truncate(),
            );
        if !keyword.is_empty() {
            item = item.child(chip(keyword, theme::green_soft()));
        }
        if let Some(hotkey) = hotkey {
            item = item.child(keycap(hotkey, theme::accent_soft()));
        }
        list = list.child(if selected { pulse(item, s) } else { item });
    }

    col().w_full().gap(7.0).child(header).child(list).child(
        text("Each plugin command can be assigned its own summoning hotkey".to_owned())
            .font(theme::style(9.5, 470.0))
            .color(theme::faint())
            .truncate(),
    )
}

fn slide_art(s: &AppState, index: usize, glow: crate::view::ActionGlowEnv) -> El {
    let content = match index {
        0 => slide_welcome_art(s),
        1 => slide_action_button_art(s, glow),
        2 => slide_plugins_art(s),
        3 => slide_type_art(s),
        4 => slide_views_art(s),
        5 => slide_actions_art(s),
        6 => slide_emoji_art(s),
        _ => slide_settings_art(s),
    };
    illustration(content)
}

fn hotkey_test_card(s: &AppState) -> El {
    let hotkey = crate::config::hotkey_label(&s.settings.hotkey);
    let tested = s.onboarding.hotkey_ok;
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
            ("→", "Open Actions"),
            ("Ctrl+K", "Toggle Actions"),
            ("Type", "Filter actions"),
        ]),
        2 => hint_row(&[
            ("Alt+S", "Summon Spotify Search"),
            ("sp", "Spotify keyword"),
            ("plugin", "Marketplace"),
        ]),
        3 => hint_row(&[
            ("f", "Files"),
            ("cb", "Clipboard History"),
            ("Enter", "Open or paste"),
        ]),
        4 => hint_row(&[("Space", "Open view"), ("Esc", "Back to dashboard")]),
        5 => hint_row(&[
            ("→ / Ctrl+K", "Actions"),
            ("Ctrl+Enter", "Copy only"),
            ("Ctrl+T", "Clipboard filter"),
        ]),
        6 => hint_row(&[
            ("Enter", "Copy emoji"),
            ("Ctrl+Shift+V", "Paste emoji"),
            ("Ctrl+Shift+P", "Pin"),
        ]),
        _ => hint_row(&[("Ctrl+,", "Settings"), ("Ctrl+/", "Guide & replay")]),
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
    let current = s.onboarding.slide.min(SLIDE_COUNT - 1);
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

pub fn dialog(s: &AppState, glow: crate::view::ActionGlowEnv) -> El {
    let index = s.onboarding.slide.min(SLIDE_COUNT - 1);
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
        .child(slide_art(s, index, glow))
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
