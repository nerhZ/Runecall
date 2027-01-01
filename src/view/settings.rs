use super::*;

mod aliases;
mod appearance;
mod applications;
mod commands;
mod diagnostics;
mod evaluation;
mod files;
mod general;
mod guide;
mod hotkeys;
mod plugins;

use aliases::{settings_aliases_tab, settings_keyword_rows};
use appearance::settings_appearance_tab;
use applications::settings_applications_tab;
use commands::settings_commands_tab;
use diagnostics::settings_diagnostics_tab;
use evaluation::settings_evaluation_tab;
#[cfg(test)]
pub(crate) use files::file_drive_key;
use files::settings_files_tab;
use general::settings_general_tab;
use guide::settings_guide_tab;
use hotkeys::{settings_hotkey_row, settings_hotkeys_tab};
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
    settings_toggle_row_with_availability(key, label, subtitle, enabled, true, on_press)
}

fn settings_toggle_row_disabled(
    key: impl Into<String>,
    label: impl Into<String>,
    subtitle: impl Into<String>,
) -> El {
    settings_toggle_row_with_availability(key, label, subtitle, false, false, |_, _| {})
}

fn settings_toggle_row_with_availability(
    key: impl Into<String>,
    label: impl Into<String>,
    subtitle: impl Into<String>,
    enabled: bool,
    available: bool,
    on_press: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    let key = key.into();
    let label = label.into();
    let subtitle = subtitle.into();
    row()
        .key(key)
        .role("switch")
        .label(if available {
            format!("{label}, {}", if enabled { "on" } else { "off" })
        } else {
            format!("{label}, off, unavailable")
        })
        .focusable(available)
        .disabled(!available)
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
                        .color(if available {
                            theme::ink()
                        } else {
                            theme::muted()
                        }),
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
                .fill(if enabled && available {
                    theme::alpha(theme::prompt_green(), 0.16)
                } else {
                    theme::surface_raised()
                })
                .border(
                    1.0,
                    if enabled && available {
                        theme::alpha(theme::prompt_green(), 0.42)
                    } else {
                        theme::border_soft()
                    },
                )
                .child(
                    text(if enabled && available { "On" } else { "Off" })
                        .font(theme::style(11.0, 660.0))
                        .color(if enabled && available {
                            theme::green_soft()
                        } else {
                            theme::muted()
                        }),
                ),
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
    let active = s.settings_ui.tab == tab;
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
            s.settings_ui.pending_focus = None;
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
    match s.settings_ui.tab {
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
                if !s.scroll.settings.update(pos.offset[1], pos.max[1]) {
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
                        el().key(format!("settings-tab-body-{}", s.settings_ui.tab.key()))
                            .w_full()
                            .max_w(SETTINGS_CONTENT_MAX_WIDTH)
                            .directional_focus()
                            .transition(tab_enter_anim(0.0, 3.0))
                            .on_mount(|s: &mut AppState, tx: &mut Tx| {
                                if tx
                                    .window_key()
                                    .is_none_or(|key| key == crate::settings_window::KEY)
                                    && let Some(key) = s.settings_ui.pending_focus.take()
                                {
                                    tx.focus_when_shown(key, true);
                                }
                            })
                            .child(content),
                    ),
            ),
        s.scroll.settings.fades(),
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
                                    text(s.settings_ui.tab.label())
                                        .font(theme::style(26.0, 680.0))
                                        .color(theme::ink()),
                                )
                                .child(
                                    text(settings_tab_description(s.settings_ui.tab))
                                        .font(theme::style(12.5, 450.0).lh(17.0))
                                        .color(theme::muted())
                                        .wrap(),
                                ),
                        )
                        .child(settings_window_controls()),
                ),
        );
    if s.settings_ui.tab == crate::model::SettingsTab::Plugins {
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
    if let Some(notice) = notice_strip(s.settings_ui.notice.as_ref()) {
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
                && let Some(key) = s.settings_ui.pending_focus.take()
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
