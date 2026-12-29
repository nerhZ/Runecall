use super::*;

mod appearance;
mod applications;
mod evaluation;
mod plugins;

use appearance::settings_appearance_tab;
use applications::settings_applications_tab;
use evaluation::settings_evaluation_tab;
use plugins::{settings_plugin_subtabs, settings_plugins_tab};

mod general;
mod guide;
mod hotkeys;

use general::settings_general_tab;
use guide::settings_guide_tab;
use hotkeys::{settings_hotkey_row, settings_hotkeys_tab};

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
