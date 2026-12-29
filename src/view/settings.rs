use super::*;

mod plugins;

use plugins::{settings_plugin_subtabs, settings_plugins_tab};

/// Small Settings action button. Focus stays on the button after keyboard activation so arrows
/// and Tab keep working inside Settings.
fn settings_action_button(
    key: impl Into<String>,
    label: impl Into<String>,
    primary: bool,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let fill = if primary {
        theme::alpha(theme::green(), 0.12)
    } else {
        theme::veil(0.045)
    };
    let border = if primary {
        theme::alpha(theme::green(), 0.38)
    } else {
        theme::border_soft()
    };
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(34.0)
        .px(14.0)
        .radius(9.0)
        .shrink_by(0.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if primary {
            theme::alpha(theme::iris(), 0.3)
        } else {
            theme::veil(0.11)
        })
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .on_press(action)
        .child(text_glow(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(theme::ink()),
        ))
}

pub(super) fn small_button(key: impl Into<String>, label: impl Into<String>, primary: bool) -> El {
    let key = key.into();
    let label = label.into();
    let fill = if primary {
        theme::alpha(theme::green(), 0.12)
    } else {
        theme::veil(0.045)
    };
    let border = if primary {
        theme::alpha(theme::green(), 0.38)
    } else {
        theme::border_soft()
    };
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(29.0)
        .px(11.0)
        .radius(7.0)
        .shrink_by(0.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .hover_fill(if primary {
            theme::alpha(theme::iris(), 0.3)
        } else {
            theme::veil(0.11)
        })
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(text_glow(
            text(label)
                .font(theme::style(11.5, 600.0))
                .color(theme::ink()),
        ))
}

pub(super) fn subview_title(title: &str, back_key: &'static str, extra: Option<El>) -> El {
    let mut title_row = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text_glow(
            text(title.to_owned())
                .font(theme::style(16.0, 680.0))
                .color(theme::ink()),
        ))
        .child(el().grow(1.0));
    if let Some(extra) = extra {
        title_row = title_row.child(extra);
    }
    title_row.child(small_button(back_key, "Back", false).on_press(
        |s: &mut AppState, tx: &mut Tx| {
            s.close_subview(tx);
        },
    ))
}

const SETTINGS_SIDEBAR_WIDTH: f32 = 248.0;
const SETTINGS_CONTENT_MAX_WIDTH: f32 = 920.0;
const SETTINGS_CONTENT_PAD_X: f32 = 34.0;
const SETTINGS_CONTENT_PAD_TOP: f32 = 6.0;
const SETTINGS_CONTENT_PAD_BOTTOM: f32 = 36.0;

fn stat_row(label: &str, value: String) -> El {
    row()
        .w_full()
        .gap(16.0)
        .min_h(48.0)
        .px(16.0)
        .py(10.0)
        .center_y()
        .child(
            text(label.to_owned())
                .font(theme::style(13.0, 500.0))
                .color(theme::muted()),
        )
        .child(el().grow(1.0))
        .child(
            text(value)
                .font(theme::style(13.0, 550.0))
                .color(theme::ink())
                .max_w(470.0)
                .truncate(),
        )
}

fn section_label(label: &str) -> El {
    text(label.to_owned())
        .font(theme::style(13.5, 650.0))
        .color(theme::ink())
        .pt(22.0)
        .pb(8.0)
        .px(2.0)
}

fn settings_separator() -> El {
    row()
        .w_full()
        .px(16.0)
        .child(el().w_full().h(1.0).fill(theme::border_faint()))
}

fn settings_separated_block(key: &'static str, row: El) -> El {
    col()
        .key(key)
        .w_full()
        .gap(0.0)
        .child(row)
        .child(settings_separator())
}

fn settings_row_blocks(prefix: &str, rows: Vec<El>) -> Vec<El> {
    let last = rows.len().saturating_sub(1);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let mut block = col()
                .key(format!("{prefix}-row-{index}"))
                .w_full()
                .gap(0.0)
                .child(row);
            if index < last {
                block = block.child(settings_separator());
            }
            block
        })
        .collect()
}

fn settings_card(key: &'static str, children: Vec<El>) -> El {
    let mut separated: Vec<El> = Vec::with_capacity(children.len() * 2);
    for (index, child) in children.into_iter().enumerate() {
        if index > 0 {
            separated.push(settings_separator());
        }
        separated.push(child);
    }
    col()
        .key(key)
        .w_full()
        .padding(8.0)
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .children(separated)
}

fn settings_toggle_row(
    key: impl Into<String>,
    label: impl Into<String>,
    subtitle: impl Into<String>,
    enabled: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let subtitle = subtitle.into();
    row()
        .key(key)
        .role("switch")
        .label(format!("{label}, {}", if enabled { "on" } else { "off" }))
        .focusable(true)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(on_press)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(label)
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text(subtitle)
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(
            row()
                .h(26.0)
                .px(10.0)
                .radius(7.0)
                .center()
                .fill(if enabled {
                    theme::alpha(theme::prompt_green(), 0.16)
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.0,
                    if enabled {
                        theme::alpha(theme::prompt_green(), 0.42)
                    } else {
                        theme::border_soft()
                    },
                )
                .child(
                    text(if enabled { "On" } else { "Off" })
                        .font(theme::style(11.0, 660.0))
                        .color(if enabled {
                            theme::green_soft()
                        } else {
                            theme::muted()
                        }),
                ),
        )
}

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

fn settings_tab_description(tab: crate::model::SettingsTab) -> &'static str {
    use crate::model::SettingsTab;
    match tab {
        SettingsTab::General => {
            "Startup, search, clipboard capture, window behaviour, and maintenance actions."
        }
        SettingsTab::Appearance => {
            "Choose a complete theme and tune the launcher panel opacity and text scale."
        }
        SettingsTab::Hotkeys => "Record global shortcuts and edit section aliases.",
        SettingsTab::Evaluation => {
            "Control syntax highlighting, live lookups, and the defaults used by the evaluation engine."
        }
        SettingsTab::Applications => {
            "Search installed applications and manage their aliases, global shortcuts, and search visibility."
        }
        SettingsTab::Files => "Choose which files and folders Runecall indexes for f search.",
        SettingsTab::Commands => "Manage custom commands, quicklinks, and snippets.",
        SettingsTab::Plugins => {
            "Manage installed plugins, keywords, summon hotkeys, preferences, and marketplace."
        }
        SettingsTab::Guide => "Quick reference for views, shortcuts, keywords, and examples.",
        SettingsTab::Aliases => "Review custom aliases plus the items you pinned or hid.",
        SettingsTab::Diagnostics => {
            "Inspect indexes and locations, review issues, or open local files."
        }
    }
}

fn settings_tab_icon(tab: crate::model::SettingsTab, color: Color) -> El {
    use crate::model::SettingsTab;
    let key = match tab {
        SettingsTab::General => "sliders",
        SettingsTab::Appearance => "palette",
        SettingsTab::Hotkeys => "keyboard",
        SettingsTab::Evaluation => "calculator",
        SettingsTab::Applications => "grid",
        SettingsTab::Files => "folder",
        SettingsTab::Commands => "terminal",
        SettingsTab::Plugins => "plug",
        SettingsTab::Guide => "book-open",
        SettingsTab::Aliases => "tags",
        SettingsTab::Diagnostics => "activity",
    };
    crate::ui_icons::icon(key, 18.0, color)
}

fn settings_nav_item(s: &AppState, tab: crate::model::SettingsTab) -> El {
    let active = s.settings_tab == tab;
    let tab_key = format!("settings-tab-{}", tab.key());
    row()
        .key(tab_key)
        .role("tab")
        .label(format!("{} settings", tab.label()))
        .focusable(true)
        .focus_selected(active)
        .a11y_selected(active)
        .w_full()
        .h(38.0)
        .px(10.0)
        .gap(11.0)
        .center_y()
        .radius(10.0)
        .fill(if active {
            theme::tab_active_fill()
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if active {
                theme::tab_active_border()
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(if active {
            theme::tab_active_fill()
        } else {
            theme::veil(0.06)
        })
        .focus_fill(theme::alpha(theme::accent(), 0.14))
        .focus_border(theme::alpha(theme::accent(), 0.62))
        .no_focus_ring()
        .no_window_drag()
        .motion(spring_or_none(theme::TAB_MOTION))
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            s.settings_pending_focus = None;
            s.set_settings_tab(tab);
            s.ensure_marketplace_loaded(tx);
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        })
        .child(
            row()
                .size(26.0, 26.0)
                .radius(8.0)
                .center()
                .fill(if active {
                    theme::alpha(theme::accent(), 0.18)
                } else {
                    theme::veil(0.05)
                })
                .border(
                    1.0,
                    if active {
                        theme::alpha(theme::accent(), 0.32)
                    } else {
                        theme::border_faint()
                    },
                )
                .child(settings_tab_icon(
                    tab,
                    if active {
                        theme::accent_soft()
                    } else {
                        theme::muted()
                    },
                )),
        )
        .child(
            text(tab.sidebar_label())
                .font(theme::style(13.5, if active { 620.0 } else { 520.0 }))
                .color(if active { theme::ink() } else { theme::muted() })
                .grow(1.0)
                .truncate(),
        )
}

fn settings_sidebar_group_label(label: &'static str) -> El {
    text(label)
        .font(theme::style(9.5, 720.0))
        .color(theme::faint())
        .pt(12.0)
        .pb(4.0)
        .px(10.0)
}

fn settings_sidebar(s: &AppState) -> El {
    use crate::model::SettingsTab;
    let logo = crate::tray::logo_pixels();
    let brand = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .px(2.0)
        .pb(14.0)
        .child(el().key("settings-logo").size(44.0, 44.0).pixels(&logo))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text("Runecall")
                        .font(theme::style(15.5, 680.0))
                        .color(theme::ink()),
                )
                .child(
                    text(format!("Settings · v{}", crate::model::APP_VERSION))
                        .font(theme::style(10.0, 500.0))
                        .color(theme::faint()),
                ),
        );

    let mut nav = col()
        .role("tablist")
        .label("Settings sections")
        .w_full()
        .gap(2.0);
    nav = nav
        .child(settings_sidebar_group_label("CORE"))
        .child(settings_nav_item(s, SettingsTab::General))
        .child(settings_nav_item(s, SettingsTab::Appearance))
        .child(settings_nav_item(s, SettingsTab::Hotkeys))
        .child(settings_nav_item(s, SettingsTab::Evaluation))
        .child(settings_sidebar_group_label("WORKSPACE"))
        .child(settings_nav_item(s, SettingsTab::Applications))
        .child(settings_nav_item(s, SettingsTab::Files))
        .child(settings_nav_item(s, SettingsTab::Commands))
        .child(settings_nav_item(s, SettingsTab::Plugins))
        .child(settings_nav_item(s, SettingsTab::Guide))
        .child(settings_nav_item(s, SettingsTab::Aliases))
        .child(settings_sidebar_group_label("SYSTEM"))
        .child(settings_nav_item(s, SettingsTab::Diagnostics));

    let patch_notes = row()
        .key("settings-patch-notes")
        .role("button")
        .label("Open patch notes")
        .focusable(true)
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(10.0)
        .center_y()
        .radius(10.0)
        .fill(theme::veil(0.03))
        .border(1.0, theme::border_faint())
        .hover_fill(theme::veil(0.07))
        .focus_fill(theme::alpha(theme::accent(), 0.12))
        .focus_border(theme::alpha(theme::accent(), 0.58))
        .no_focus_ring()
        .no_window_drag()
        .on_press(|s: &mut AppState, tx: &mut Tx| s.open_patch_notes(tx))
        .child(
            text("What's new")
                .font(theme::style(12.5, 560.0))
                .color(theme::ink())
                .grow(1.0)
                .truncate(),
        );

    let nav_scroll = col()
        .key("settings-sidebar-nav-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .no_window_drag()
        .scroll(ScrollSpec::default())
        .child(nav);

    col()
        .key("settings-sidebar")
        .w(SETTINGS_SIDEBAR_WIDTH)
        .h_full()
        .padding(20.0)
        .gap(4.0)
        .fill(theme::settings_sidebar_bg())
        .window_drag()
        .child(brand)
        .child(nav_scroll)
        .child(patch_notes)
        .child(
            text("Esc returns to Runecall · Ctrl+Tab switches sections")
                .font(theme::style(10.0, 480.0).lh(14.0))
                .color(theme::muted())
                .key("settings-sidebar-hint")
                .px(2.0)
                .pt(6.0)
                .wrap(),
        )
}

fn settings_window_button(
    key: &'static str,
    label: &'static str,
    icon_key: &'static str,
    action: fn(&mut AppState, &mut Tx),
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .h(32.0)
        .w(36.0)
        .radius(9.0)
        .center()
        .fill(theme::veil(0.04))
        .border(1.0, theme::border_faint())
        .hover_fill(theme::alpha(theme::rose(), 0.18))
        .focus_fill(theme::alpha(theme::rose(), 0.20))
        .focus_border(theme::alpha(theme::rose(), 0.58))
        .no_focus_ring()
        .no_window_drag()
        .on_press(action)
        .child(crate::ui_icons::icon(
            icon_key,
            14.0,
            theme::mix(theme::muted(), theme::rose(), 0.25),
        ))
}

fn settings_window_controls() -> El {
    row()
        .key("settings-window-controls")
        .gap(2.0)
        .center_y()
        .no_window_drag()
        .child(settings_window_button(
            "settings-close",
            "Close",
            "x",
            |s, tx| s.close_settings_window(tx),
        ))
}
fn settings_tab_content(s: &AppState) -> El {
    use crate::model::SettingsTab;
    match s.settings_tab {
        SettingsTab::General => settings_general_tab(s),
        SettingsTab::Appearance => settings_appearance_tab(s),
        SettingsTab::Hotkeys => settings_hotkeys_tab(s),
        SettingsTab::Evaluation => settings_evaluation_tab(s),
        SettingsTab::Applications => settings_applications_tab(s),
        SettingsTab::Files => settings_files_tab(s),
        SettingsTab::Commands => settings_commands_tab(s),
        SettingsTab::Plugins => settings_plugins_tab(s),
        SettingsTab::Guide => settings_guide_tab(s),
        SettingsTab::Aliases => settings_aliases_tab(s),
        SettingsTab::Diagnostics => settings_diagnostics_tab(s),
    }
}

/// Standalone Settings window view. Shares `AppState` with the launcher but owns its own tree,
/// focus, and sidebar navigation.
pub fn settings_window_view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let _motion_guard = MotionGuard::enter(s.settings.reduced_motion);
    cx.press_on_return();
    cx.focus_ring(2.0, 1.0, theme::accent());

    let content = settings_tab_content(s);
    let scroll = scroll_fade_wrap(
        "settings-fade-wrap",
        col()
            .key("settings-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(4.0)
            .scroll(ScrollSpec::default())
            .scroll_margin(SCROLL_END_PAD)
            .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
                if !s.update_settings_scroll(pos.offset[1], pos.max[1]) {
                    tx.live_only();
                }
            })
            .child(
                row()
                    .w_full()
                    .justify_center()
                    .px(SETTINGS_CONTENT_PAD_X)
                    .pt(SETTINGS_CONTENT_PAD_TOP)
                    .pb(SETTINGS_CONTENT_PAD_BOTTOM)
                    .child(
                        el().key(format!("settings-tab-body-{}", s.settings_tab.key()))
                            .w_full()
                            .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                            .directional_focus()
                            .transition(tab_enter_anim(0.0, 3.0))
                            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                                if tx
                                    .window_key()
                                    .is_none_or(|key| key == crate::settings_window::KEY)
                                    && let Some(key) = s.settings_pending_focus.take()
                                {
                                    tx.focus_when_shown(key, true);
                                }
                            })
                            .child(content),
                    ),
            ),
        s.settings_fades,
        0.06,
        0.06,
    );

    let maximized = cx.is_maximized() || cx.is_full_screen();
    let mut pane = col()
        .key("settings-pane")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(0.0)
        .child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pt(24.0)
                .pb(18.0)
                .child(
                    row()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .gap(16.0)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(5.0)
                                .window_drag()
                                .child(
                                    text(s.settings_tab.label())
                                        .font(theme::style(26.0, 680.0))
                                        .color(theme::ink()),
                                )
                                .child(
                                    text(settings_tab_description(s.settings_tab))
                                        .font(theme::style(12.5, 450.0).lh(17.0))
                                        .color(theme::muted())
                                        .wrap(),
                                ),
                        )
                        .child(settings_window_controls()),
                ),
        );
    if s.settings_tab == crate::model::SettingsTab::Plugins {
        pane = pane.child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pb(10.0)
                .child(
                    row()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .child(settings_plugin_subtabs(s)),
                ),
        );
    }
    pane = pane.child(
        col()
            .key("settings-content")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(0.0)
            .child(scroll),
    );
    if let Some(notice) = notice_strip(s.settings_notice.as_ref()) {
        pane = pane.child(
            row()
                .w_full()
                .justify_center()
                .px(SETTINGS_CONTENT_PAD_X)
                .pb(10.0)
                .child(
                    col()
                        .w_full()
                        .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                        .child(notice),
                ),
        );
    }

    let radius = if maximized { 0.0 } else { theme::CARD_RADIUS };
    let panel = row()
        .w_full()
        .h_full()
        .child(settings_sidebar(s))
        .child(
            el().key("settings-divider")
                .w(1.0)
                .h_full()
                .fill(theme::border_faint()),
        )
        .child(pane);
    let card = col()
        .key("settings-card")
        .w_full()
        .h_full()
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(theme::settings_window_bg())
        .border(if maximized { 0.0 } else { 1.0 }, theme::border_soft())
        .child(panel);

    let mut root = el()
        .key("settings-window-root")
        .w_full()
        .h_full()
        .on_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| s.handle_settings_key(ev, tx))
        .on_mount(|s: &mut AppState, tx: &mut Tx| {
            if tx
                .window_key()
                .is_none_or(|key| key == crate::settings_window::KEY)
                && let Some(key) = s.settings_pending_focus.take()
            {
                tx.focus_when_shown(key, true);
            }
        })
        .child(card);
    let glow_env = action_glow_env(cx);
    if s.render_settings_modal()
        && let Some(modal) = modal_overlay(s, glow_env)
    {
        root = root.child(modal);
    }
    root
}

fn settings_hotkey_row(
    s: &AppState,
    key: impl Into<String>,
    target: crate::model::HotkeyTarget,
    label: &str,
    subtitle: &str,
    current_chord: &str,
) -> El {
    let key = key.into();
    let record_key = format!("{key}-record");
    let clear_key = format!("{key}-clear");
    let allow_clear = !matches!(target, crate::model::HotkeyTarget::Main);
    let recording = s.recording_hotkey.as_ref() == Some(&target);
    let display = if recording {
        "Press shortcut…".to_owned()
    } else if current_chord.is_empty() {
        "Not set".to_owned()
    } else {
        crate::config::hotkey_label(current_chord)
    };
    let mut controls = row().gap(8.0).center_y();
    if allow_clear && !current_chord.is_empty() && !recording {
        let clear_target = target.clone();
        controls = controls.child(settings_action_button(
            clear_key,
            "Clear",
            false,
            move |s: &mut AppState, tx: &mut Tx| s.clear_recorded_hotkey(clear_target.clone(), tx),
        ));
    }
    let record_target = target.clone();
    controls = controls.child(
        row()
            .key(record_key)
            .role("button")
            .label(if recording {
                format!("Cancel recording {label} hotkey")
            } else {
                format!("Change {label} hotkey (currently {display})")
            })
            .focusable(true)
            .h(32.0)
            .px(12.0)
            .radius(9.0)
            .center()
            .fill(if recording {
                theme::alpha(theme::accent(), 0.16)
            } else {
                theme::surface_raised()
            })
            .border(
                1.0,
                if recording {
                    theme::alpha(theme::accent(), 0.55)
                } else {
                    theme::selection_border()
                },
            )
            .hover_fill(if recording {
                theme::alpha(theme::accent(), 0.24)
            } else {
                theme::veil(0.09)
            })
            .focus_border(theme::alpha(theme::accent(), 0.78))
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                if s.recording_hotkey.as_ref() == Some(&record_target) {
                    s.cancel_recording_hotkey(tx);
                } else {
                    s.start_recording_hotkey(record_target.clone(), tx);
                }
            })
            .child(
                text(display)
                    .font(theme::style(12.0, 620.0))
                    .color(if recording {
                        theme::accent_soft()
                    } else if current_chord.is_empty() {
                        theme::faint()
                    } else {
                        theme::ink()
                    }),
            ),
    );

    row()
        .key(key)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(
            1.0,
            if recording {
                theme::alpha(theme::accent(), 0.36)
            } else {
                Color::TRANSPARENT
            },
        )
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.08))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(label.to_owned())
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(subtitle.to_owned())
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
        )
        .child(controls)
}

fn settings_eval_field(
    key: &'static str,
    label: &'static str,
    placeholder: impl Into<String>,
    edit: &rune::TextEdit,
    on_edit: impl Fn(&mut AppState) -> &mut rune::TextEdit + 'static,
) -> El {
    row()
        .w_full()
        .min_h(58.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.08))
        .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
        .child(
            text(label)
                .font(theme::style(13.0, 560.0))
                .color(theme::ink())
                .w(190.0),
        )
        .child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .h(32.0)
                .px(10.0)
                .radius(8.0)
                .center_y()
                .fill(theme::surface_raised())
                .border(1.0, theme::selection_border())
                .child(
                    text_input(edit, theme::style(12.5, 460.0))
                        .key(key)
                        .label(label)
                        .single_line()
                        .grow(1.0)
                        .color(theme::ink())
                        .placeholder(placeholder, theme::faint())
                        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                        .on_edit(on_edit)
                        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
                            if ev.key == Key::Escape {
                                s.handle_settings_escape(tx);
                                true
                            } else {
                                false
                            }
                        })
                        .on_submit(|s: &mut AppState, _tx: &mut Tx| s.apply_eval_settings()),
                ),
        )
}

fn settings_evaluation_tab(s: &AppState) -> El {
    let e = &s.settings.evaluation;
    let ctrl_label = match e.ctrl_enter_action {
        crate::eval::EvalCtrlEnter::Paste => "Paste into app",
        crate::eval::EvalCtrlEnter::PutInSearchBar => "Put in search bar",
    };
    let rows = vec![
        settings_toggle_row(
            "eval-opt-highlight",
            "Syntax highlighting",
            "Colour tokens in the search bar and evaluation card",
            e.syntax_highlighting,
            |s, _| s.toggle_eval_flag("highlight"),
        ),
        settings_toggle_row(
            "eval-opt-color",
            "Colours & WCAG contrast",
            "Parse hex, rgb, hsl, hwb, lab, lch, oklch, named colours and contrast queries",
            e.enable_color_conversion,
            |s, _| s.toggle_eval_flag("color"),
        ),
        settings_toggle_row(
            "eval-opt-weather",
            "Weather (Open-Meteo)",
            "Keyless live weather; bare weather uses your location",
            e.enable_weather,
            |s, _| s.toggle_eval_flag("weather"),
        ),
        settings_toggle_row(
            "eval-opt-travel",
            "Travel time (OSRM)",
            "Keyless driving ETA with Maps action",
            e.enable_travel_time,
            |s, _| s.toggle_eval_flag("travel"),
        ),
        settings_toggle_row(
            "eval-opt-public-ip",
            "Public IP (ipify)",
            "Keyless public IP lookup with Refresh action",
            e.enable_public_ip,
            |s, _| s.toggle_eval_flag("public_ip"),
        ),
        settings_toggle_row(
            "eval-opt-sun",
            "Sunrise, sunset & golden hour (Open-Meteo)",
            "Keyless daylight times; bare sunrise, sunset and golden hour use your location",
            e.enable_sun,
            |s, _| s.toggle_eval_flag("sun"),
        ),
        settings_toggle_row(
            "eval-opt-air",
            "Air quality & UV (Open-Meteo)",
            "Keyless AQI and UV index; bare aqi and uv use your location",
            e.enable_air_quality,
            |s, _| s.toggle_eval_flag("air_quality"),
        ),
        settings_toggle_row(
            "eval-opt-holidays",
            "Public holidays (Nager.Date)",
            "Keyless next bank holiday and holidays <country> lookups",
            e.enable_holidays,
            |s, _| s.toggle_eval_flag("holidays"),
        ),
        settings_toggle_row(
            "eval-opt-dns",
            "DNS lookup (Google DoH)",
            "Keyless dns <domain> and mx <domain> record lookups",
            e.enable_dns,
            |s, _| s.toggle_eval_flag("dns"),
        ),
        row()
            .key("eval-opt-ctrl-enter-row")
            .w_full()
            .min_h(60.0)
            .px(16.0)
            .py(10.0)
            .gap(14.0)
            .radius(10.0)
            .center_y()
            .fill(Color::TRANSPARENT)
            .border(1.0, Color::TRANSPARENT)
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        text("Ctrl+Enter action")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Default secondary action on evaluation results")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted()),
                    ),
            )
            .child(settings_action_button(
                "eval-opt-ctrl-enter",
                ctrl_label,
                false,
                |s: &mut AppState, _tx: &mut Tx| s.toggle_eval_flag("ctrl_enter"),
            )),
        settings_eval_field(
            "eval-rem-base",
            "CSS rem base (px)",
            "16",
            &s.rem_base_draft,
            |s| &mut s.rem_base_draft,
        ),
        settings_eval_field(
            "eval-currency",
            "Default currency",
            format!("Auto ({})", s.locale.currency_code),
            &s.eval_currency_draft,
            |s| &mut s.eval_currency_draft,
        ),
        settings_eval_field(
            "eval-locale",
            "Locale override",
            format!("Auto ({})", s.locale.tag),
            &s.eval_locale_draft,
            |s| &mut s.eval_locale_draft,
        ),
        settings_eval_field(
            "eval-tz",
            "Default time zone",
            "Auto (system time zone)",
            &s.eval_tz_draft,
            |s| &mut s.eval_tz_draft,
        ),
        settings_eval_field(
            "eval-location",
            "Default location",
            "Auto (IP geolocation)",
            &s.eval_location_draft,
            |s| &mut s.eval_location_draft,
        ),
        row()
            .key("eval-actions")
            .w_full()
            .gap(8.0)
            .px(16.0)
            .py(12.0)
            .flex_wrap()
            .child(settings_action_button(
                "eval-save",
                "Save Settings",
                true,
                |s: &mut AppState, _tx: &mut Tx| s.apply_eval_settings(),
            ))
            .child(settings_action_button(
                "eval-refresh-fx",
                "Refresh Rates Now",
                false,
                |s: &mut AppState, tx: &mut Tx| s.force_refresh_currencies(tx),
            ))
            .child(settings_action_button(
                "eval-open-history",
                "View History (90d)",
                false,
                |s: &mut AppState, tx: &mut Tx| {
                    s.open_subview(SubView::EvalHistory, tx);
                },
            )),
    ];
    let inner = col()
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(66.0)
        .children(settings_row_blocks("eval", rows));
    col()
        .key("settings-evaluation")
        .w_full()
        .gap(0.0)
        .child(section_label("Features & defaults"))
        .child(settings_card("eval-card", vec![inner]))
}
fn settings_appearance_tab(s: &AppState) -> El {
    use crate::theme::ThemePreset;
    let current = ThemePreset::from_key(&s.settings.theme);
    let light_theme = theme::theme_is_light();
    let mut theme_grid = row().w_full().gap(10.0).flex_wrap();
    for preset in ThemePreset::ALL {
        let key = preset.key();
        theme_grid = theme_grid.child(
            theme_preset_card(preset, current == preset)
                .on_press(move |s: &mut AppState, tx: &mut Tx| s.set_theme_preset(key, tx)),
        );
    }
    col()
        .key("settings-appearance")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(190.0)
        .child(section_label("Theme").key("appearance-label-theme"))
        .child(settings_card(
            "appearance-theme-card",
            vec![
                text("Themes change the full palette: surfaces, borders, text, and highlights. Paper, Blush, and Frutiger Aero are the light themes; Frutiger Aero adds animated water, bubbles, and greenery, while dark themes support Acrylic.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
                theme_grid.px(16.0).py(12.0),
            ],
        ))
        .child(section_label("Panel").key("appearance-label-panel"))
        .child(settings_card(
            "appearance-panel-card",
            vec![
                settings_toggle_row(
                    "toggle-acrylic-material",
                    "Translucent material (Acrylic)",
                    if light_theme {
                        "Light themes always use a solid tint. Switch to a dark theme to use the Windows 11 popover material."
                    } else {
                        "Use the Windows 11 popover material behind the panel and HUD. Light themes always use a solid tint."
                    },
                    !light_theme && s.settings.acrylic_material,
                    |s, tx| s.toggle_acrylic_material(tx),
                ),
                row()
                    .w_full()
                    .gap(10.0)
                    .px(16.0)
                    .py(12.0)
                    .flex_wrap()
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::PanelOpacity,
                        "appearance-panel-opacity",
                        "appearance-panel-opacity-input",
                        "Panel opacity",
                    ))
                    .child(appearance_number_field(
                        s,
                        crate::app::AppearanceField::FontScale,
                        "appearance-font-scale",
                        "appearance-font-scale-input",
                        "Font scale",
                    ))
                    .child(settings_action_button(
                        "appearance-defaults",
                        "Defaults",
                        false,
                        |s, tx| s.reset_appearance_sizes(tx),
                    )),
                text("Select a percentage to edit it: typing replaces the whole value, then Enter locks it in. Opacity clamps to 60 to 100% and font scale to 80 to 120%. Defaults restores 92% and 100%.")
                    .font(theme::style(12.0, 450.0).lh(17.0))
                    .color(theme::muted())
                    .wrap()
                    .px(16.0)
                    .py(12.0),
            ],
        ))
}

fn appearance_number_field(
    s: &AppState,
    field: crate::app::AppearanceField,
    key: &'static str,
    input_key: &'static str,
    label: &'static str,
) -> El {
    let draft = match field {
        crate::app::AppearanceField::PanelOpacity => &s.panel_opacity_draft,
        crate::app::AppearanceField::FontScale => &s.font_scale_draft,
    };
    let focused = draft.focused || s.appearance_field_active(field);
    let accent = theme::accent_soft();
    let input = text_input(draft, theme::style(13.0, 660.0))
        .key(input_key)
        .label(format!("{label} percentage"))
        .single_line()
        .w(38.0)
        .h(24.0)
        .align(Align::Center)
        .align_y(Align::Center)
        .color(theme::ink())
        .placeholder("0", theme::faint())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .select_all_on_focus(true)
        .on_edit(move |s: &mut AppState| match field {
            crate::app::AppearanceField::PanelOpacity => &mut s.panel_opacity_draft,
            crate::app::AppearanceField::FontScale => &mut s.font_scale_draft,
        })
        .on_focus_change(move |s: &mut AppState, focused, tx: &mut Tx| {
            s.appearance_focus_changed(field, focused, tx)
        })
        .on_input_change(move |s: &mut AppState, _tx: &mut Tx| s.appearance_draft_changed(field))
        .on_input_selection(move |s: &mut AppState, _tx: &mut Tx| {
            s.appearance_selection_changed(field)
        })
        .on_input_key(move |s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            s.handle_appearance_number_key(field, ev, tx)
        })
        .on_submit(move |s: &mut AppState, tx: &mut Tx| s.commit_appearance_field(field, tx));
    // Keep the hint slot a fixed width so entering edit mode never shifts the row.
    row()
        .key(key)
        .h(38.0)
        .px(10.0)
        .gap(8.0)
        .center_y()
        .radius(9.0)
        .fill(if focused {
            theme::alpha(theme::accent(), 0.11)
        } else {
            theme::veil(0.045)
        })
        .border(
            if focused { 1.5 } else { 1.0 },
            if focused {
                theme::alpha(theme::accent(), 0.62)
            } else {
                theme::border_soft()
            },
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(crate::ui_icons::icon(
                    "keyboard",
                    14.0,
                    if focused { accent } else { theme::faint() },
                ))
                .child(
                    text(label.to_owned())
                        .font(theme::style(12.5, if focused { 640.0 } else { 560.0 }))
                        .color(theme::ink()),
                ),
        )
        .child(
            row()
                .h(28.0)
                .px(6.0)
                .gap(2.0)
                .center_y()
                .radius(7.0)
                .fill(theme::surface_raised())
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.72)
                    } else {
                        theme::selection_border()
                    },
                )
                .child(input)
                .child(
                    text("%".to_owned())
                        .font(theme::style(11.5, 620.0))
                        .color(if focused { accent } else { theme::muted() }),
                ),
        )
        .child(
            row()
                .w(98.0)
                .h(21.0)
                .px(6.0)
                .gap(4.0)
                .center_y()
                .radius(5.0)
                .fill(if focused {
                    theme::alpha(theme::accent(), 0.14)
                } else {
                    Color::TRANSPARENT
                })
                .border(
                    1.0,
                    if focused {
                        theme::alpha(theme::accent(), 0.32)
                    } else {
                        Color::TRANSPARENT
                    },
                )
                .child(el().w(1.5).h(10.0).radius(0.75).fill(if focused {
                    accent
                } else {
                    theme::faint()
                }))
                .child(
                    text(if focused {
                        "Type to replace"
                    } else {
                        "Click to edit"
                    })
                    .font(theme::style(10.0, 600.0))
                    .color(if focused { accent } else { theme::muted() }),
                ),
        )
}

fn theme_preset_card(preset: crate::theme::ThemePreset, selected: bool) -> El {
    let palette = preset.palette();
    let accent = palette.accent;
    let fill = if selected {
        theme::alpha(accent, 0.12)
    } else {
        theme::veil(0.035)
    };
    let border = if selected {
        theme::alpha(accent, 0.62)
    } else {
        theme::border_soft()
    };
    let hover = if selected {
        theme::alpha(accent, 0.20)
    } else {
        theme::veil(0.08)
    };
    let panel_preview = Color {
        r: palette.panel.r,
        g: palette.panel.g,
        b: palette.panel.b,
        a: 1.0,
    };
    col()
        .key(format!("appearance-theme-{}", preset.key()))
        .role("button")
        .label(format!(
            "{} theme{}",
            preset.label(),
            if preset.is_light() { " (light)" } else { "" }
        ))
        .a11y_selected(selected)
        .focusable(true)
        .w(115.0)
        .padding(10.0)
        .gap(6.0)
        .radius(11.0)
        .fill(fill)
        .border(1.0, border)
        .hover_fill(hover)
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            row()
                .w_full()
                .h(34.0)
                .padding(6.0)
                .gap(6.0)
                .center_y()
                .radius(8.0)
                .fill(panel_preview)
                .border(1.0, palette.border_soft)
                .child(el().size(10.0, 10.0).radius(5.0).fill(accent))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(3.0)
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.ink, 0.85)),
                        )
                        .child(
                            el().w_full()
                                .h(3.0)
                                .radius(1.5)
                                .fill(theme::alpha(palette.muted, 0.75)),
                        ),
                ),
        )
        .child(
            text(preset.label())
                .font(theme::style(12.5, 650.0))
                .color(if selected {
                    theme::accent_soft()
                } else {
                    theme::ink()
                }),
        )
        .child(
            text(preset.description())
                .font(theme::style(10.0, 450.0).lh(13.0))
                .color(theme::muted())
                .wrap(),
        )
}

const APPLICATIONS_ROW_HEIGHT: f32 = 64.0;
const APPLICATIONS_SEPARATOR_HEIGHT: f32 = 1.0;

fn applications_separator() -> El {
    row().w_full().px(16.0).child(
        el().w_full()
            .h(APPLICATIONS_SEPARATOR_HEIGHT)
            .fill(theme::border_faint()),
    )
}

fn application_control_button(key: String, label: String, width: f32, active: bool) -> El {
    row()
        .key(key)
        .role("button")
        .label(label.clone())
        .focusable(true)
        .h(34.0)
        .w(width)
        .px(12.0)
        .radius(9.0)
        .shrink_by(0.0)
        .center()
        .fill(if active {
            theme::alpha(theme::accent(), 0.12)
        } else {
            theme::veil(0.035)
        })
        .border(
            1.0,
            if active {
                theme::alpha(theme::accent(), 0.38)
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if active {
            theme::alpha(theme::accent(), 0.20)
        } else {
            theme::veil(0.10)
        })
        .focus_fill(theme::alpha(theme::accent(), 0.16))
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .no_focus_ring()
        .motion(spring_or_none(theme::CARD_MOTION))
        .child(
            text(label)
                .font(theme::style(12.5, 600.0))
                .color(if active {
                    theme::accent_soft()
                } else {
                    theme::ink()
                })
                .truncate(),
        )
}

fn application_icon(s: &AppState, app: &crate::model::AppEntry) -> El {
    let pixels = s
        .icons
        .get(&app.id)
        .or_else(|| app.icon_key.as_deref().and_then(|key| s.icons.get(key)));
    if let Some(pixels) = pixels {
        el().key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .pixels(pixels)
    } else {
        row()
            .key(crate::model::application_control_key("icon", &app.id))
            .size(36.0, 36.0)
            .radius(9.0)
            .center()
            .fill(theme::tile_color(&app.id))
            .child(
                text(theme::monogram(&app.name))
                    .font(theme::style(12.5, 720.0))
                    .color(theme::ink()),
            )
    }
}

fn applications_row(s: &AppState, app: &crate::model::AppEntry) -> El {
    let enabled = !s.local.is_hidden(&app.id);
    let alias = s.local.alias_for(&app.id).map(str::to_owned);
    let alias_label = alias.clone().unwrap_or_else(|| "Add Alias".to_owned());
    let alias_active = alias.is_some();
    let alias_id = app.id.clone();
    let alias_name = app.name.clone();
    let alias_key = crate::model::application_control_key("alias", &app.id);

    let chord = s
        .local
        .app_hotkeys
        .get(&app.id)
        .map(String::as_str)
        .unwrap_or("");
    let target = crate::model::HotkeyTarget::Entry(app.id.clone());
    let recording = s.recording_hotkey.as_ref() == Some(&target);
    let hotkey_label = if recording {
        "Press keys...".to_owned()
    } else if chord.is_empty() {
        "Record Hotkey".to_owned()
    } else {
        crate::config::hotkey_label(chord)
    };
    let record_key = format!("{}-record", crate::model::entry_hotkey_key(&app.id));
    let clear_key = format!("{}-clear", crate::model::entry_hotkey_key(&app.id));
    let record_target = target.clone();
    let mut hotkey_controls = row().gap(6.0).center_y().child(
        application_control_button(
            record_key,
            hotkey_label,
            132.0,
            !chord.is_empty() || recording,
        )
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            if s.recording_hotkey.as_ref() == Some(&record_target) {
                s.cancel_recording_hotkey(tx);
            } else {
                s.start_recording_hotkey(record_target.clone(), tx);
            }
        }),
    );
    if !chord.is_empty() && !recording {
        let clear_target = target.clone();
        hotkey_controls = hotkey_controls.child(
            row()
                .key(clear_key)
                .role("button")
                .label(format!("Clear hotkey for {}", app.name))
                .focusable(true)
                .size(28.0, 30.0)
                .radius(8.0)
                .center()
                .fill(Color::TRANSPARENT)
                .border(1.0, Color::TRANSPARENT)
                .hover_fill(theme::alpha(theme::rose(), 0.16))
                .focus_fill(theme::alpha(theme::rose(), 0.18))
                .focus_border(theme::alpha(theme::rose(), 0.58))
                .no_focus_ring()
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.clear_recorded_hotkey(clear_target.clone(), tx);
                })
                .child(
                    text("×")
                        .font(theme::style(13.0, 650.0))
                        .color(theme::muted()),
                ),
        );
    }

    let enable_key = crate::model::application_control_key("enable", &app.id);
    let enable_id = app.id.clone();
    let checkbox = row()
        .key(enable_key)
        .role("checkbox")
        .label(format!("Show {} in Runecall search", app.name))
        .checked(enabled)
        .focusable(true)
        .size(26.0, 26.0)
        .radius(7.0)
        .center()
        .fill(if enabled {
            theme::green()
        } else {
            Color::TRANSPARENT
        })
        .border(
            1.0,
            if enabled {
                theme::green()
            } else {
                theme::selection_border()
            },
        )
        .hover_fill(if enabled {
            theme::alpha(theme::green(), 0.85)
        } else {
            theme::veil(0.08)
        })
        .focus_border(theme::alpha(theme::accent(), 0.74))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, tx: &mut Tx| {
            let next = s.local.is_hidden(&enable_id);
            s.set_app_enabled(&enable_id, next, tx);
        });
    let checkbox = if enabled {
        checkbox.child(text("✓").font(theme::style(12.0, 760.0)).color(
            if theme::theme_is_light() {
                Color::WHITE
            } else {
                theme::surface_raised()
            },
        ))
    } else {
        checkbox
    };

    row()
        .key(crate::model::application_control_key("row", &app.id))
        .role("listitem")
        .w_full()
        .h(APPLICATIONS_ROW_HEIGHT)
        .px(14.0)
        .py(10.0)
        .gap(10.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.58 })
        .child(application_icon(s, app))
        .child(
            text(app.name.clone())
                .font(theme::style(13.5, 600.0))
                .color(if enabled {
                    theme::ink()
                } else {
                    theme::muted()
                })
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            application_control_button(alias_key, alias_label, 112.0, alias_active).on_press(
                move |s: &mut AppState, tx: &mut Tx| {
                    s.open_alias_modal(alias_id.clone(), alias_name.clone(), tx);
                },
            ),
        )
        .child(hotkey_controls)
        .child(checkbox)
}

fn settings_applications_tab(s: &AppState) -> El {
    #[cfg(debug_assertions)]
    s.debug_assert_applications_cache_current();
    let search_input = text_input(&s.applications_filter, theme::style(13.5, 480.0))
        .key("applications-search")
        .label("Search applications")
        .single_line()
        .grow(1.0)
        .min_w(0.0)
        .color(theme::ink())
        .placeholder("Search applications...", theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(|s: &mut AppState| &mut s.applications_filter)
        .on_input_change(|s: &mut AppState, tx: &mut Tx| {
            s.applications_filter_changed();
            s.reset_settings_scroll();
            tx.scroll_to_instant("settings-scroll", 0.0, 0.0);
        });
    let search_row = row()
        .key("applications-search-row")
        .w_full()
        .h(56.0)
        .px(14.0)
        .gap(10.0)
        .center_y()
        .child(crate::ui_icons::icon("search", 15.0, theme::muted()))
        .child(search_input);

    let indices = s.applications_visible_indices();
    let mut card = col()
        .key("applications-card")
        .w_full()
        .padding(8.0)
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(search_row);
    if s.catalog.apps.is_empty() && s.apps_loading {
        card = card.child(applications_separator()).child(
            text("Loading installed applications...")
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else if indices.is_empty() {
        let message = if s.catalog.apps.is_empty() {
            "No installed applications found.".to_owned()
        } else {
            format!(
                "No applications match \"{}\".",
                s.applications_filter.text.trim()
            )
        };
        card = card.child(applications_separator()).child(
            text(message)
                .font(theme::style(12.5, 480.0))
                .color(theme::muted())
                .padding(16.0),
        );
    } else {
        let count = indices.len();
        let list = col()
            .key("applications-list")
            .w_full()
            .gap(0.0)
            .growth(GrowthSpec::default())
            .virtual_rows(
                count,
                APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT,
                |s: &AppState, i| {
                    let key = s
                        .applications_visible
                        .get(i)
                        .and_then(|&app_index| s.catalog.apps.get(app_index))
                        .map(|app| crate::model::application_control_key("row", &app.id))
                        .unwrap_or_else(|| format!("applications-row-missing-{i}"));
                    Cow::Owned(key)
                },
                move |s: &AppState, i| {
                    let Some(&app_index) = s.applications_visible.get(i) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let Some(app) = s.catalog.apps.get(app_index) else {
                        return el().w_full().h(APPLICATIONS_ROW_HEIGHT);
                    };
                    let mut cell = col().w_full().gap(0.0).child(applications_row(s, app));
                    if i + 1 < count {
                        cell = cell.child(applications_separator());
                    }
                    cell
                },
            )
            .virtual_row_heights(move |_s: &AppState, i| {
                if i + 1 < count {
                    APPLICATIONS_ROW_HEIGHT + APPLICATIONS_SEPARATOR_HEIGHT
                } else {
                    APPLICATIONS_ROW_HEIGHT
                }
            });
        card = card.child(applications_separator()).child(list);
    }

    let mut page = col()
        .key("settings-applications")
        .w_full()
        .gap(0.0)
        .child(card);
    for issue in &s.entry_hotkey_issues {
        page = page.child(
            text(issue.clone())
                .font(theme::style(11.5, 480.0))
                .color(theme::warning_text())
                .px(16.0)
                .pt(8.0)
                .wrap(),
        );
    }
    page
}

fn settings_hotkeys_tab(s: &AppState) -> El {
    let global = settings_card(
        "hotkeys-global-card",
        vec![
            settings_hotkey_row(
                s,
                "hotkey-main",
                crate::model::HotkeyTarget::Main,
                "Toggle Runecall",
                "Global shortcut to summon or hide the launcher.",
                &s.settings.hotkey,
            ),
            settings_hotkey_row(
                s,
                "hotkey-clipboard",
                crate::model::HotkeyTarget::Clipboard,
                "Clipboard History",
                "Optional shortcut that opens straight into clipboard history.",
                &s.settings.clipboard_hotkey,
            ),
        ],
    );

    let tool_rows: Vec<El> = [
        (Scope::Files, "Files", "Summon or hide the Files view."),
        (
            Scope::Windows,
            "Switch Windows",
            "Summon or hide the open windows switcher.",
        ),
        (
            Scope::Emoji,
            "Emoji & Symbols",
            "Summon or hide emoji and symbols.",
        ),
        (
            Scope::System,
            "System & Controls",
            "Summon or hide system controls.",
        ),
        (
            Scope::Commands,
            "Commands & Snippets",
            "Summon or hide commands and snippets.",
        ),
    ]
    .into_iter()
    .map(|(scope, label, subtitle)| {
        let entry_id = crate::plugins::view_entry_id(scope);
        let chord = s
            .local
            .tool_hotkeys
            .get(scope.key())
            .map(String::as_str)
            .unwrap_or("");
        settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&entry_id),
            crate::model::HotkeyTarget::Entry(entry_id),
            label,
            subtitle,
            chord,
        )
    })
    .collect();

    let mut entries = Vec::new();
    for command in &s.catalog.commands {
        let kind = if command.quicklink.is_some() {
            "Quicklink"
        } else {
            "Command"
        };
        let target = crate::model::HotkeyTarget::Entry(command.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&command.id),
            target,
            &command.name,
            &format!("{kind} · managed in Commands & Snippets"),
            &command.hotkey,
        ));
    }
    for snippet in &s.catalog.snippets {
        let target = crate::model::HotkeyTarget::Entry(snippet.id.clone());
        entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&snippet.id),
            target,
            &snippet.name,
            "Snippet · managed in Commands & Snippets",
            &snippet.hotkey,
        ));
    }
    let entries = if entries.is_empty() {
        vec![
            text("No commands, quicklinks, or snippets yet. Add one in Commands & Snippets to assign a hotkey.")
                .font(theme::style(12.5, 480.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ]
    } else {
        entries
    };

    let mut app_entries = Vec::new();
    for app in &s.catalog.apps {
        let Some(chord) = s.local.app_hotkeys.get(&app.id) else {
            continue;
        };
        if chord.trim().is_empty() {
            continue;
        }
        let target = crate::model::HotkeyTarget::Entry(app.id.clone());
        app_entries.push(settings_hotkey_row(
            s,
            crate::model::entry_hotkey_key(&app.id),
            target,
            &app.name,
            "Application · managed in Applications",
            chord,
        ));
    }
    let mut out = col()
        .key("settings-hotkeys")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .child(section_label("Global hotkeys").key("hotkeys-label-global"))
        .child(global)
        .child(section_label("Tools & Views").key("hotkeys-label-tools"))
        .child(settings_card("hotkeys-tools-card", tool_rows))
        .child(section_label("Section aliases").key("hotkeys-label-keywords"))
        .child(settings_card(
            "hotkeys-keywords-card",
            settings_keyword_rows(s),
        ))
        .child(section_label("App aliases").key("hotkeys-label-aliases"))
        .child(settings_card(
            "hotkeys-aliases-card",
            vec![
                row()
                    .key("hotkeys-app-aliases-open")
                    .role("button")
                    .label("Open Applications to change app aliases")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_settings_tab(crate::model::SettingsTab::Applications, tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change app aliases in Applications")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit shortcuts and search names for installed apps.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Applications →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Plugin hotkeys & keywords").key("hotkeys-label-plugins"))
        .child(settings_card(
            "hotkeys-plugins-card",
            vec![
                row()
                    .key("hotkeys-plugins-open")
                    .role("button")
                    .label("Open Plugins to change plugin hotkeys and keywords")
                    .focusable(true)
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .center_y()
                    .hover_fill(theme::veil(0.045))
                    .focus_fill(theme::alpha(theme::accent(), 0.10))
                    .focus_border(theme::alpha(theme::accent(), 0.50))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .on_press(|s: &mut AppState, tx: &mut Tx| {
                        s.open_installed_plugins(tx)
                    })
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text("Change plugin hotkeys in Plugins")
                                    .font(theme::style(13.5, 540.0))
                                    .color(theme::ink())
                                    .truncate(),
                            )
                            .child(
                                text("Edit summon shortcuts and search keywords for installed plugins.")
                                    .font(theme::style(11.5, 450.0).lh(16.0))
                                    .color(theme::muted())
                                    .wrap(),
                            ),
                    )
                    .child(
                        text("Open Plugins →")
                            .font(theme::style(11.5, 600.0))
                            .color(theme::accent_soft()),
                    ),
            ],
        ))
        .child(section_label("Commands, quicklinks & snippets").key("hotkeys-label-entries"))
        .child(settings_card("hotkeys-entries-card", entries));
    if !app_entries.is_empty() {
        out = out
            .child(section_label("Applications").key("hotkeys-label-apps"))
            .child(settings_card("hotkeys-apps-card", app_entries));
    }
    out
}

fn settings_general_tab(s: &AppState) -> El {
    let reload_button = settings_action_button(
        "settings-reload",
        "Reload apps & commands",
        false,
        |s: &mut AppState, tx: &mut Tx| s.reload_catalog(tx),
    );
    let update_label = if s.update_installing {
        "Installing..."
    } else if s.update_checking {
        "Checking..."
    } else {
        "Check for updates"
    };
    let update_button = settings_action_button(
        "settings-check-updates",
        update_label,
        false,
        |s: &mut AppState, tx: &mut Tx| s.check_for_updates(tx),
    );

    let mut actions = row()
        .w_full()
        .gap(10.0)
        .px(16.0)
        .py(12.0)
        .flex_wrap()
        .child(reload_button)
        .child(update_button)
        .child(settings_action_button(
            "settings-export",
            "Export…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Export, tx)
            },
        ))
        .child(settings_action_button(
            "settings-import",
            "Import…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Import, tx)
            },
        ));
    if !s.clipboard.is_empty() {
        actions = actions.child(settings_action_button(
            "settings-clear-clipboard",
            "Clear clipboard…",
            false,
            |s: &mut AppState, tx: &mut Tx| s.open_clear_modal(tx),
        ));
    }

    col()
        .key("settings-general")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(140.0)
        .child(section_label("Startup & clipboard").key("general-label-startup"))
        .child(settings_card(
            "general-startup-card",
            vec![
                settings_toggle_row(
                    "toggle-startup",
                    if cfg!(target_os = "linux") {
                        "Start on sign-in"
                    } else {
                        "Start with Windows"
                    },
                    "Launch Runecall automatically in the tray when you sign in.",
                    s.startup_enabled,
                    |s, _tx| s.toggle_startup(),
                ),
                settings_toggle_row(
                    "toggle-clipboard",
                    "Record clipboard history",
                    "Capture copied text, links, colours, and images locally.",
                    !s.paused,
                    |s, tx| s.toggle_clipboard(tx),
                ),
            ],
        ))
        .child(section_label("Search & capture").key("general-label-search"))
        .child(settings_card(
            "general-search-card",
            vec![
                settings_toggle_row(
                    "toggle-ocr-images",
                    "Text from copied images",
                    "Read text in copied screenshots and images locally so you can search it and copy it from the image preview.",
                    s.settings.ocr_images,
                    |s, _tx| s.toggle_ocr_images(),
                ),
                settings_toggle_row(
                    "toggle-noise",
                    if cfg!(target_os = "linux") {
                        "Include launcher tools & noise"
                    } else {
                        "Include Start Menu tools & noise"
                    },
                    "Show VS prompts, admin tools, docs, and URL shortcuts by default.",
                    s.settings.include_start_menu_noise,
                    |s, _tx| s.toggle_include_noise(),
                ),
                settings_toggle_row(
                    "toggle-web-fallback",
                    "Web search in results",
                    "Show a web search row using your browser's default engine (also via \"web \").",
                    s.settings.web_fallback,
                    |s, _tx| s.toggle_web_fallback(),
                ),
                settings_toggle_row(
                    "toggle-run-fallback",
                    "Run command fallback",
                    "Offer a Run “…” row (executes only when explicitly selected).",
                    s.settings.run_command_fallback,
                    |s, _tx| s.toggle_run_command_fallback(),
                ),
            ],
        ))
        .child(section_label("Window & updates").key("general-label-window"))
        .child(settings_card(
            "general-window-card",
            vec![
                settings_toggle_row(
                    "toggle-close-on-focus-loss",
                    "Close on focus loss",
                    "Hide Runecall automatically when another window takes focus.",
                    s.settings.close_on_focus_loss,
                    |s, _tx| s.toggle_close_on_focus_loss(),
                ),
                settings_toggle_row(
                    "toggle-reduced-motion",
                    "Reduced motion",
                    "Remove typing, list, and panel animations.",
                    s.settings.reduced_motion,
                    |s, tx| s.toggle_reduced_motion(tx),
                ),
                settings_toggle_row(
                    "toggle-auto-update",
                    "Auto-update on startup",
                    "Check GitHub Releases on boot and install newer versions automatically.",
                    s.settings.auto_update,
                    |s, _tx| s.toggle_auto_update(),
                ),
            ],
        ))
        .child(section_label("Maintenance").key("general-label-maintenance"))
        .child(settings_card(
            "general-actions-card",
            vec![
                actions,
                text(
                    s.update_status
                        .clone()
                        .unwrap_or_else(|| format!("Runecall v{}", crate::model::APP_VERSION)),
                )
                .font(theme::style(12.0, 480.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
            ],
        ))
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

fn settings_guide_tab(s: &AppState) -> El {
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

fn lib_input_box(
    key: &'static str,
    label: &'static str,
    placeholder: &'static str,
    edit: &rune::TextEdit,
    accessor: fn(&mut AppState) -> &mut rune::TextEdit,
) -> El {
    let input = text_input(edit, theme::style(13.5, 480.0))
        .key(key)
        .label(label)
        .single_line()
        .w_full()
        .color(theme::ink())
        .placeholder(placeholder, theme::muted())
        .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
        .on_edit(accessor)
        .on_input_key(|s: &mut AppState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                s.set_lib_mode(crate::app::LibAddMode::None, tx);
                true
            } else {
                false
            }
        })
        .on_submit(|s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx));
    col()
        .w_full()
        .gap(4.0)
        .child(
            text(label)
                .font(theme::style(10.5, 620.0))
                .color(theme::faint()),
        )
        .child(
            row()
                .w_full()
                .h(36.0)
                .px(11.0)
                .radius(9.0)
                .center_y()
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.52))
                .child(input),
        )
}

pub(crate) fn file_drive_key(root: &std::path::Path) -> String {
    let raw = root.to_string_lossy();
    let mut label: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    if label.is_empty() {
        label.push_str("root");
    }
    format!("files-drive-{label}")
}

fn file_drive_row(s: &AppState, root: &std::path::Path) -> El {
    let enabled = crate::file_index::drive_enabled(&s.settings, root);
    let title = root.display().to_string();
    let subtitle = if root == std::path::Path::new("/") {
        "Root filesystem"
    } else {
        "Local drive"
    };
    let root_for_press = root.to_path_buf();
    row()
        .key(file_drive_key(root))
        .role("switch")
        .label(format!(
            "{title} drive, {}",
            if enabled { "on" } else { "off" }
        ))
        .focusable(true)
        .w_full()
        .min_h(60.0)
        .px(16.0)
        .py(10.0)
        .gap(14.0)
        .radius(10.0)
        .center_y()
        .fill(Color::TRANSPARENT)
        .border(1.0, Color::TRANSPARENT)
        .hover_fill(theme::veil(0.045))
        .focus_fill(theme::alpha(theme::accent(), 0.10))
        .focus_border(theme::alpha(theme::accent(), 0.50))
        .no_focus_ring()
        .on_press(move |s: &mut AppState, _tx: &mut Tx| {
            s.toggle_file_search_drive(&root_for_press);
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(title)
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text(subtitle)
                        .font(theme::style(11.5, 450.0))
                        .color(theme::muted()),
                ),
        )
        .child(
            row()
                .h(26.0)
                .px(10.0)
                .radius(7.0)
                .center()
                .fill(if enabled {
                    theme::alpha(theme::prompt_green(), 0.16)
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.0,
                    if enabled {
                        theme::alpha(theme::prompt_green(), 0.42)
                    } else {
                        theme::border_soft()
                    },
                )
                .child(
                    text(if enabled { "On" } else { "Off" })
                        .font(theme::style(11.0, 660.0))
                        .color(if enabled {
                            theme::green_soft()
                        } else {
                            theme::muted()
                        }),
                ),
        )
}

fn files_index_progress_card(s: &AppState) -> El {
    let title = if s.file_privileged_loading && !s.files_loading {
        "Indexing privileged routes..."
    } else if s.files.is_empty() {
        "Indexing files..."
    } else {
        "Refreshing file index..."
    };
    let count = if s.file_privileged_loading && !s.files_loading {
        format!(
            "Waiting for administrator approval · {} files indexed so far",
            crate::model::format_count(s.files.len())
        )
    } else {
        // Keep the regular progress counters for background indexing.
        format!(
            "{} files · {} folders scanned",
            crate::model::format_count(s.file_scan_files_found),
            crate::model::format_count(s.file_scan_dirs_scanned)
        )
    };
    settings_card(
        "files-progress-card",
        vec![
            col()
                .w_full()
                .gap(10.0)
                .px(16.0)
                .py(8.0)
                .child(
                    row()
                        .w_full()
                        .gap(10.0)
                        .center_y()
                        .child(
                            text(title)
                                .font(theme::style(13.5, 560.0))
                                .color(theme::ink())
                                .grow(1.0)
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(count)
                                .font(theme::style(11.5, 460.0))
                                .color(theme::muted()),
                        ),
                )
                .child(
                    row()
                        .key("files-index-progress")
                        .role("progressbar")
                        .label("File indexing progress")
                        .w_full()
                        .h(6.0)
                        .radius(3.0)
                        .clip_rounded(3.0)
                        .fill(theme::veil(0.08))
                        .child(
                            el().key("files-index-progress-bar")
                                .w_full()
                                .h_full()
                                .radius(3.0)
                                .fill(theme::accent())
                                .live_w_frac(&s.file_scan_progress),
                        ),
                ),
        ],
    )
}

fn files_privileged_card(s: &AppState) -> El {
    let routes = &s.file_privileged_routes;
    let status = if s.file_privileged_loading {
        "Waiting for administrator approval and scanning protected folders...".to_owned()
    } else if routes.is_empty() {
        "No administrator or sudo folders were skipped in the last scan.".to_owned()
    } else {
        let preview: Vec<String> = routes
            .iter()
            .take(3)
            .map(|r| r.display().to_string())
            .collect();
        let extra = routes.len().saturating_sub(preview.len());
        let suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        format!(
            "{} protected folder(s) skipped by default: {}{suffix}",
            routes.len(),
            preview.join(", ")
        )
    };
    let button_label = if s.file_privileged_loading {
        "Requesting..."
    } else {
        "Add privileged routes"
    };
    let can_scan_privileged =
        !s.file_privileged_loading && s.settings.file_search && !routes.is_empty();
    settings_card(
        "files-privileged-card",
        vec![
            col()
                .key("files-privileged-info")
                .w_full()
                .gap(4.0)
                .px(16.0)
                .py(10.0)
                .child(
                    text("Protected folders")
                        .font(theme::style(13.5, 560.0))
                        .color(theme::ink()),
                )
                .child(
                    text("Folders that need administrator or sudo access are skipped by default. Add privileged routes asks for approval once, then indexes them too.")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                ),
            row()
                .key("files-privileged-actions")
                .w_full()
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .center_y()
                .flex_wrap()
                .child(
                    settings_action_button(
                        "files-add-privileged",
                        button_label,
                        can_scan_privileged,
                        |s: &mut AppState, _tx: &mut Tx| s.start_privileged_file_scan(),
                    )
                    .disabled(!can_scan_privileged),
                )
                .child(
                    text(status)
                        .key("files-privileged-status")
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .grow(1.0)
                        .min_w(140.0)
                        .wrap(),
                ),
        ],
    )
}

fn settings_files_tab(s: &AppState) -> El {
    use crate::app::LibAddMode;

    let mut file_search_rows = vec![
        settings_toggle_row(
            "toggle-file-search",
            "File search",
            "Index every file for f search. Turn off to disable file search completely.",
            s.settings.file_search,
            |s, _tx| s.toggle_file_search(),
        ),
        settings_toggle_row(
            "toggle-file-search-include-system",
            "Include system and app folders",
            "Index Windows, Program Files, Steam libraries, SDK caches, and dependency folders. Off by default to keep results focused on your files.",
            s.settings.file_search_include_system,
            |s, _tx| s.toggle_file_search_include_system(),
        ),
    ];
    file_search_rows.push(
        row()
            .key("files-refresh-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Refresh file index")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Rescan every enabled drive and folder now, ignoring any matching cached index.")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            )
            .child(
                settings_action_button(
                    "files-refresh-index",
                    if s.files_loading {
                        "Working..."
                    } else {
                        "Refresh index"
                    },
                    false,
                    |s: &mut AppState, _tx: &mut Tx| s.refresh_file_index(),
                )
                .disabled(s.files_loading || !s.settings.file_search),
            ),
    );
    let master = settings_card("files-search-card", file_search_rows);

    let drive_roots = &s.system_drives;
    let mut drive_rows: Vec<El> = vec![settings_toggle_row(
        "toggle-file-search-index-drives",
        "Index entire drives",
        "Scan every enabled local drive instead of only your user and custom folders.",
        s.settings.file_search_index_drives,
        |s, _tx| s.toggle_file_search_index_drives(),
    )];
    if drive_roots.is_empty() {
        drive_rows.push(
            text("No local drives were found.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        drive_rows.extend(drive_roots.iter().map(|root| file_drive_row(s, root)));
    }
    let drives_card = settings_card("files-drives-card", drive_rows);
    let any_drive_enabled = drive_roots
        .iter()
        .any(|root| crate::file_index::drive_enabled(&s.settings, root));

    let add_rows = vec![
        row()
            .key("files-add-folder-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Custom folders")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text(if !s.settings.file_search {
                            "File search is off. Turn it on above to index folders."
                        } else if s.settings.file_search_specific_folders {
                            "Add folders here. They are indexed alongside your built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive)."
                        } else {
                            "Add folders here, then turn on Specific folders to index them."
                        })
                        .key("files-roots-hint")
                        .font(theme::style(11.5, 450.0).lh(16.0))
                        .color(if !s.settings.file_search {
                            theme::amber()
                        } else {
                            theme::muted()
                        })
                        .wrap(),
                    ),
            )
            .child(settings_action_button(
                "lib-add-root",
                "+ Add Folder",
                s.lib_mode == LibAddMode::FileRoot,
                |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::FileRoot, tx),
            )),
    ];

    let default_roots = file_index::default_root_entries();
    let mut root_rows = Vec::new();
    if !any_drive_enabled && !s.settings.file_search_specific_folders {
        root_rows.push(
            text("Nothing is being indexed. Turn on a drive above, or turn on Specific folders to use this list.")
                .key("files-roots-empty-hint")
                .font(theme::style(12.0, 480.0).lh(17.0))
                .color(theme::amber())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    if !s.settings.file_search_specific_folders {
        root_rows.push(
            text("Specific folders are off. Turn on the toggle above to index these folders.")
                .key("files-specific-off-hint")
                .font(theme::style(12.0, 460.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    for (i, root) in default_roots.iter().enumerate() {
        root_rows.push(
            row()
                .key(format!("lib-default-root-{i}"))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(root.label.to_owned())
                                .font(theme::style(13.5, 560.0))
                                .color(if s.settings.file_search_specific_folders {
                                    theme::ink()
                                } else {
                                    theme::muted()
                                }),
                        )
                        .child(
                            text(root.path.display().to_string())
                                .font(theme::style(11.0, 450.0))
                                .color(theme::muted())
                                .truncate(),
                        ),
                )
                .child(
                    row()
                        .h(22.0)
                        .px(8.0)
                        .radius(6.0)
                        .center()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::border_soft())
                        .child(
                            text("Default")
                                .font(theme::style(10.0, 600.0))
                                .color(theme::faint()),
                        ),
                ),
        );
    }
    if default_roots.is_empty() {
        root_rows.push(
            text("No standard Desktop, Documents, or Downloads folders were found.")
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    }
    if s.settings.file_search_roots.is_empty() {
        root_rows.push(
            text("No extra folders added yet.")
                .key("files-no-extra-roots")
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, root) in s.settings.file_search_roots.iter().enumerate() {
            root_rows.push(
                row()
                    .key(format!("lib-root-{i}"))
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
                        text(root.clone())
                            .font(theme::style(13.0, 480.0))
                            .color(if s.settings.file_search_specific_folders {
                                theme::ink()
                            } else {
                                theme::muted()
                            })
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("lib-root-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_file_root(i),
                    )),
            );
        }
    }

    let mut body = col()
        .key("settings-files")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(110.0)
        .child(section_label("File search").key("files-label-search"))
        .child(master);
    if s.files_loading || s.file_privileged_loading {
        body = body.child(files_index_progress_card(s).mt(10.0));
    }
    body = body
        .child(section_label("Specific folders").key("files-label-folders"))
        .child(
            settings_card(
                "files-add-card",
                std::iter::once(settings_toggle_row(
                    "toggle-file-search-specific-folders",
                    "Specific folders",
                    "Index Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive, and the folders you add below.",
                    s.settings.file_search_specific_folders,
                    |s, _tx| s.toggle_file_search_specific_folders(),
                ))
                .chain(add_rows)
                .collect(),
            )
            .mb(12.0),
        );
    if s.lib_mode == LibAddMode::FileRoot {
        let form = settings_card(
            "lib-form",
            vec![
                col()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .child(lib_input_box(
                        "lib-target",
                        "Folder path to index for f search",
                        "C:/Users/you/Documents",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(el().grow(1.0))
                            .child(settings_action_button(
                                "lib-cancel",
                                "Cancel",
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    s.set_lib_mode(LibAddMode::None, tx)
                                },
                            ))
                            .child(settings_action_button(
                                "lib-save",
                                "Save",
                                true,
                                |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                            )),
                    ),
            ],
        );
        body = body.child(form.mb(12.0));
    }
    let exclude_add_rows = vec![
        row()
            .key("files-add-exclude-row")
            .w_full()
            .gap(12.0)
            .px(16.0)
            .py(10.0)
            .center_y()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(
                        text("Exclude a folder")
                            .font(theme::style(13.5, 560.0))
                            .color(theme::ink()),
                    )
                    .child(
                        text("Skip specific folders during scanning and watching, even when their drive is enabled.")
                            .key("files-excludes-hint")
                            .font(theme::style(11.5, 450.0).lh(16.0))
                            .color(theme::muted())
                            .wrap(),
                    ),
            )
            .child(settings_action_button(
                "lib-add-exclude",
                "+ Exclude Folder",
                s.lib_mode == LibAddMode::FileExclude,
                |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::FileExclude, tx),
            )),
    ];
    let mut exclude_rows = Vec::new();
    if s.settings.file_search_excludes.is_empty() {
        exclude_rows.push(
            text("No excluded folders added yet.")
                .key("files-no-excludes")
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, excluded) in s.settings.file_search_excludes.iter().enumerate() {
            exclude_rows.push(
                row()
                    .key(format!("lib-exclude-{i}"))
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
                        text(excluded.clone())
                            .font(theme::style(13.0, 480.0))
                            .color(theme::ink())
                            .grow(1.0)
                            .truncate(),
                    )
                    .child(settings_action_button(
                        format!("lib-exclude-rm-{i}"),
                        "Remove",
                        false,
                        move |s: &mut AppState, _tx: &mut Tx| s.remove_file_exclude(i),
                    )),
            );
        }
    }

    body = body
        .child(settings_card("files-roots-card", root_rows))
        .child(section_label("Excluded folders").key("files-label-excludes"))
        .child(settings_card("files-excludes-add-card", exclude_add_rows).mb(12.0));
    if s.lib_mode == LibAddMode::FileExclude {
        let form = settings_card(
            "lib-exclude-form",
            vec![
                col()
                    .w_full()
                    .px(16.0)
                    .py(12.0)
                    .gap(12.0)
                    .child(lib_input_box(
                        "lib-target",
                        "Folder path to exclude from f search",
                        "C:/flutter",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .child(el().grow(1.0))
                            .child(settings_action_button(
                                "lib-exclude-cancel",
                                "Cancel",
                                false,
                                |s: &mut AppState, tx: &mut Tx| {
                                    s.set_lib_mode(LibAddMode::None, tx)
                                },
                            ))
                            .child(settings_action_button(
                                "lib-exclude-save",
                                "Save",
                                true,
                                |s: &mut AppState, tx: &mut Tx| s.submit_library_form(tx),
                            )),
                    ),
            ],
        );
        body = body.child(form.mb(12.0));
    }
    body.child(settings_card("files-excludes-card", exclude_rows))
        .child(section_label("Drives").key("files-label-drives"))
        .child(drives_card)
        .child(section_label("Privileged routes").key("files-label-privileged"))
        .child(files_privileged_card(s))
}

fn settings_commands_tab(s: &AppState) -> El {
    use crate::app::LibAddMode;

    let add_bar = row().w_full().gap(8.0).flex_wrap().children([
        settings_action_button(
            "lib-add-cmd",
            "+ Command",
            s.lib_mode == LibAddMode::Command,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Command, tx),
        ),
        settings_action_button(
            "lib-add-quicklink",
            "+ Quicklink",
            s.lib_mode == LibAddMode::Quicklink,
            |s: &mut AppState, tx: &mut Tx| s.set_lib_mode(LibAddMode::Quicklink, tx),
        ),
        settings_action_button(
            "lib-add-snippet",
            "+ Snippet",
            s.lib_mode == LibAddMode::Snippet,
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
        s.lib_mode,
        LibAddMode::Command | LibAddMode::Quicklink | LibAddMode::Snippet
    ) {
        let mut form = col()
            .key("lib-form")
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(10.0)
            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                if let Some(key) = s.settings_focus_request.take() {
                    tx.focus_when_shown(key, true);
                }
            });
        match s.lib_mode {
            LibAddMode::Command => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Open GitHub",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Local Path",
                        "https://github.com or C:/Tools/app.exe",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Subtitle (optional)",
                        "Short description",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ));
            }
            LibAddMode::Quicklink => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. GitHub Search",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword pattern",
                        "gh {query}",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "URL or Path template ({query}, {clipboard})",
                        "https://github.com/search?q={query}",
                        &s.lib_target,
                        |s| &mut s.lib_target,
                    ));
            }
            LibAddMode::Snippet => {
                form = form
                    .child(lib_input_box(
                        "lib-name",
                        "Name",
                        "e.g. Email sign-off",
                        &s.lib_name,
                        |s| &mut s.lib_name,
                    ))
                    .child(lib_input_box(
                        "lib-extra",
                        "Keyword or pattern (optional)",
                        ";sig or ;sig {name} {role}",
                        &s.lib_extra,
                        |s| &mut s.lib_extra,
                    ))
                    .child(lib_input_box(
                        "lib-target",
                        "Text ({date}, {time}, {clipboard}, {uuid}, {random:8}, {datetime:iso}, {cursor})",
                        "Best, {name}{cursor}",
                        &s.lib_target,
                        |s| &mut s.lib_target,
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
    if s.catalog.commands.is_empty() {
        command_rows.push(
            text("No custom commands or quicklinks yet.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, cmd) in s.catalog.commands.iter().enumerate() {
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
    if s.catalog.snippets.is_empty() {
        snippet_rows.push(
            text("No snippets yet. Add one above or press Ctrl+K and choose Save as Snippet on any clipboard entry.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (i, sn) in s.catalog.snippets.iter().enumerate() {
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

fn settings_keyword_rows(s: &AppState) -> Vec<El> {
    crate::model::VIEW_SCOPES
        .iter()
        .map(|&scope| {
            let keyword = crate::model::view_keyword_for(scope, &s.local.view_keywords);
            let edit_key = format!("hotkeys-keyword-edit-{}", scope.key());
            let opener = edit_key.clone();
            let secondary: Vec<&str> = crate::model::VIEW_KEYWORDS
                .iter()
                .filter(|&&(k, owner)| {
                    owner == scope && k != scope.view_keyword() && !k.eq_ignore_ascii_case(&keyword)
                })
                .map(|&(k, _)| k)
                .collect();
            let subtitle = if secondary.is_empty() {
                "Root keyword that opens this view.".to_owned()
            } else {
                format!("Root keyword; also accepts {}.", secondary.join(", "))
            };
            row()
                .key(format!("hotkeys-keyword-{}", scope.key()))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(&keyword))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(scope.view_title().unwrap_or(scope.label()))
                                .font(theme::style(13.5, 540.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(subtitle)
                                .font(theme::style(11.5, 450.0).lh(16.0))
                                .color(theme::muted())
                                .wrap(),
                        ),
                )
                .child(settings_action_button(
                    edit_key,
                    "Edit Keyword",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| {
                        s.open_view_keyword_modal(scope, Some(opener.clone()), tx);
                    },
                ))
        })
        .collect()
}

fn settings_alias_list_rows(
    s: &AppState,
    row_prefix: &'static str,
    edit_prefix: &'static str,
    removable: bool,
) -> Vec<El> {
    let aliases = s.managed_aliases();
    if aliases.is_empty() {
        return vec![
            text("No custom aliases yet. Highlight any app, command, snippet, or built-in and press Ctrl+K → Set Alias…")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        ];
    }
    let mut rows = Vec::new();
    for (index, (id, alias, label)) in aliases.iter().enumerate() {
        let edit_key = format!("{edit_prefix}{index}");
        let edit_id = id.clone();
        let edit_label = label.clone();
        let opener = edit_key.clone();
        let mut actions = row().gap(8.0).center_y().child(settings_action_button(
            edit_key,
            "Edit Alias",
            false,
            move |s: &mut AppState, tx: &mut Tx| {
                s.open_alias_modal_with_opener(
                    edit_id.clone(),
                    edit_label.clone(),
                    Some(opener.clone()),
                    tx,
                );
            },
        ));
        if removable {
            let remove_id = id.clone();
            actions = actions.child(settings_action_button(
                format!("alias-remove-{index}"),
                "Remove",
                false,
                move |s: &mut AppState, _tx: &mut Tx| s.remove_alias(&remove_id),
            ));
        }
        rows.push(
            row()
                .key(format!("{row_prefix}{index}"))
                .w_full()
                .min_h(58.0)
                .px(16.0)
                .py(10.0)
                .gap(12.0)
                .radius(9.0)
                .center_y()
                .hover_fill(theme::veil(0.045))
                .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                .child(alias_badge(alias))
                .child(
                    text(label.clone())
                        .font(theme::style(13.5, 540.0))
                        .color(theme::ink())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(actions),
        );
    }
    rows
}

fn settings_aliases_tab(s: &AppState) -> El {
    let alias_rows = settings_alias_list_rows(s, "alias-row-", "alias-edit-", true);

    let items = s.managed_items();
    let mut managed_rows = Vec::new();
    if items.is_empty() {
        managed_rows.push(
            text("Nothing pinned or hidden yet. Press Ctrl+K on any row to Pin or Hide it.")
                .font(theme::style(12.5, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap()
                .px(16.0)
                .py(12.0),
        );
    } else {
        for (index, (id, label, pinned, hidden)) in items.iter().enumerate() {
            let id_clone = id.clone();
            let mut actions = row().gap(8.0).center_y();
            if *pinned {
                actions = actions.child(settings_action_button(
                    format!("manage-unpin-{index}"),
                    "Unpin",
                    false,
                    move |s: &mut AppState, tx: &mut Tx| s.unpin_item(&id_clone, tx),
                ));
            }
            if *hidden {
                let id_clone = id.clone();
                actions = actions.child(settings_action_button(
                    format!("manage-unhide-{index}"),
                    "Unhide",
                    true,
                    move |s: &mut AppState, tx: &mut Tx| s.unhide_item(&id_clone, tx),
                ));
            }
            managed_rows.push(
                row()
                    .key(format!("managed-{index}"))
                    .role("listitem")
                    .w_full()
                    .min_h(58.0)
                    .px(16.0)
                    .py(10.0)
                    .gap(12.0)
                    .radius(9.0)
                    .hover_fill(theme::veil(0.045))
                    .focus_visible_within_ring(1.0, -1.0, theme::alpha(theme::accent(), 0.42))
                    .center_y()
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(
                                text(label.clone())
                                    .font(theme::style(13.5, 540.0))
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
                                .font(theme::style(11.0, 550.0))
                                .color(theme::faint()),
                            ),
                    )
                    .child(actions),
            );
        }
    }

    col()
        .key("settings-aliases")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(160.0)
        .child(section_label("Custom aliases").key("aliases-label-custom"))
        .child(settings_card("aliases-custom-card", alias_rows))
        .child(section_label("Pinned & hidden").key("aliases-label-managed"))
        .child(settings_card("aliases-managed-card", managed_rows))
}

fn settings_diagnostics_tab(s: &AppState) -> El {
    let app_count = s.catalog.apps.len();
    let maintenance = s
        .catalog
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Noise)
        .count();
    let tools = s
        .catalog
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Tool)
        .count();
    let command_count = s.catalog.commands.len();
    let snippet_count = s.catalog.snippets.len();
    let images = s
        .clipboard
        .read()
        .entries
        .iter()
        .filter(|c| c.kind == ClipKind::Image)
        .count();
    let image_noun = if images == 1 { "image" } else { "images" };
    let clipboard_count = s.clipboard.len();
    let config_path = s
        .paths
        .settings
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let commands_path = s
        .paths
        .commands
        .as_ref()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let data_path = s
        .paths
        .clipboard
        .as_deref()
        .or(s.paths.state.as_deref())
        .or(s.paths.usage.as_deref())
        .and_then(|p| p.parent())
        .or(s.paths.config_dir.as_deref())
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "Unavailable in headless mode".to_owned());
    let file_roots = s.effective_file_roots();
    let file_search = if !s.settings.file_search {
        "Off".to_owned()
    } else if file_roots.is_empty() {
        "On (no folders found)".to_owned()
    } else if s.file_privileged_loading {
        "Indexing privileged routes (waiting for administrator approval)".to_owned()
    } else if s.files_loading {
        format!(
            "Indexing {} folder(s)… {} files found",
            file_roots.len(),
            crate::model::format_count(s.file_scan_files_found)
        )
    } else if !s.file_privileged_routes.is_empty() {
        format!(
            "{} files · {} folder(s) · {} privileged skipped",
            crate::model::format_count(s.files.len()),
            file_roots.len(),
            s.file_privileged_routes.len()
        )
    } else {
        format!(
            "{} files · {} folder(s)",
            crate::model::format_count(s.files.len()),
            file_roots.len()
        )
    };

    let issues = s.persistent_issues();
    let mut view = col()
        .w_full()
        .gap(1.0)
        .growth(GrowthSpec::default())
        .virtualize(52.0)
        .child(
            section_label("Index & runtime")
                .key("diag-label-index")
                .px(16.0),
        )
        .child(settings_separated_block(
            "diag-block-apps",
            stat_row(
                "Applications indexed",
                format!("{app_count} ({tools} tools - {maintenance} noise filtered)"),
            )
            .key("diag-stat-apps"),
        ))
        .child(settings_separated_block(
            "diag-block-commands",
            stat_row(
                "Custom commands & quicklinks",
                format!("{command_count} commands - {snippet_count} snippets"),
            )
            .key("diag-stat-commands"),
        ))
        .child(settings_separated_block(
            "diag-block-windows",
            stat_row("Open windows", s.window_count.to_string()).key("diag-stat-windows"),
        ))
        .child(settings_separated_block(
            "diag-block-clipboard",
            stat_row(
                "Clipboard history",
                format!("{clipboard_count} entries - {images} {image_noun}"),
            )
            .key("diag-stat-clipboard"),
        ))
        .child(settings_separated_block(
            "diag-block-files",
            stat_row("File search", file_search).key("diag-stat-files"),
        ))
        .child(
            section_label("Locations")
                .key("diag-label-locations")
                .px(16.0),
        )
        .child(settings_separated_block(
            "diag-block-config",
            stat_row("config.toml", config_path).key("diag-stat-config"),
        ))
        .child(settings_separated_block(
            "diag-block-commands-path",
            stat_row("commands.toml", commands_path).key("diag-stat-commands-path"),
        ))
        .child(settings_separated_block(
            "diag-block-data",
            stat_row("Data folder", data_path).key("diag-stat-data"),
        ));
    let edit_commands = small_button("settings-edit-commands", "Edit commands.toml", false)
        .on_press(|s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.commands.clone()
                && let Err(err) = s.host.open_in_editor(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open commands.toml: {err}"
                )));
            }
        });
    let edit_config = small_button("settings-edit-config", "Edit config.toml", false).on_press(
        |s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.settings.clone()
                && let Err(err) = s.host.open_in_editor(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open config.toml: {err}"
                )));
            }
        },
    );
    let open_folder = small_button("settings-open-folder", "Open folder", false).on_press(
        |s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.config_dir.clone()
                && let Err(err) = s.host.open_folder(&path)
            {
                s.settings_notice = Some(crate::model::Notice::error(format!(
                    "Could not open config folder: {err}"
                )));
            }
        },
    );

    if !issues.is_empty() {
        view = view.child(section_label("Issues").key("diag-label-issues").px(16.0));
        for (index, issue) in issues.into_iter().enumerate() {
            view = view.child(
                text(issue)
                    .key(format!("diag-issue-{index}"))
                    .font(theme::style(12.0, 480.0).lh(17.0))
                    .color(theme::amber())
                    .px(16.0)
                    .py(6.0)
                    .wrap(),
            );
        }
    }
    let inner = view
        .child(
            section_label("Advanced (local files)")
                .key("diag-label-advanced")
                .px(16.0),
        )
        .child(
            row()
                .key("diag-actions")
                .w_full()
                .gap(10.0)
                .px(16.0)
                .py(12.0)
                .flex_wrap()
                .children([open_folder, edit_commands, edit_config]),
        );
    col()
        .key("settings-diagnostics")
        .w_full()
        .child(settings_card("diagnostics-card", vec![inner]))
}
