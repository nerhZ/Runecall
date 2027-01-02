use super::*;

pub(super) fn plugin_header(
    s: &AppState,
    plugin: &PluginViewState,
    entry: Option<&PluginNavEntry>,
    gpu_spinner: bool,
) -> El {
    let view_title = entry
        .map(|entry| entry_view_title(&entry.view))
        .unwrap_or("Loading");
    let (kind_label, item_count) = entry
        .map(|entry| match &entry.view {
            View::List(_) => ("List", plugin.current_item_count()),
            View::Grid(_) => ("Grid", plugin.current_item_count()),
            View::Detail(_) => ("Detail", 0),
            View::Form(_) => ("Form", 0),
        })
        .unwrap_or(("View", 0));
    let subtitle = if item_count > 0 {
        format!(
            "{kind_label} view · {} {}",
            item_count,
            if item_count == 1 { "item" } else { "items" }
        )
    } else {
        format!("{kind_label} view")
    };
    let monogram = theme::monogram(&plugin.plugin_name);
    let icon_tile = if let Some((pixels, monochrome)) =
        s.plugin_icon_for(&plugin.plugin_id, Some(&plugin.command_id))
    {
        let img = el().size(24.0, 24.0).pixels_fit(pixels, SurfaceFit::Fit);
        let img = if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        };
        row()
            .size(36.0, 36.0)
            .radius(10.0)
            .fill(if theme::theme_is_light() {
                theme::settings_card_fill()
            } else {
                theme::surface_raised()
            })
            .border(1.0, theme::selection_border())
            .center()
            .child(img)
    } else {
        row()
            .size(36.0, 36.0)
            .radius(10.0)
            .fill(theme::alpha(theme::accent(), 0.13))
            .border(1.0, theme::alpha(theme::accent(), 0.34))
            .center()
            .child(
                text(monogram)
                    .font(theme::style(14.5, 720.0))
                    .color(selected_accent_text()),
            )
    };
    let has_status_bar = plugin.status_bar.is_some();
    let show_plugin_prefix = !plugin.plugin_name.trim().is_empty()
        && !plugin.plugin_name.eq_ignore_ascii_case(view_title);
    let mut title_col = col().key("plugin-title").min_w(0.0).gap(1.0);
    if has_status_bar {
        title_col = title_col.min_w(92.0).shrink_by(20.0);
    } else {
        title_col = title_col.grow(1.0);
    }
    let mut title_row = row().min_w(0.0).gap(6.0).center_y();
    if show_plugin_prefix {
        title_row = title_row
            .child(
                text(plugin.plugin_name.clone())
                    .font(theme::style(11.0, 640.0))
                    .color(theme::muted())
                    .min_w(0.0)
                    .truncate(),
            )
            .child(
                text("/")
                    .font(theme::style(11.0, 500.0))
                    .color(theme::faint())
                    .shrink_by(0.0),
            );
    }
    title_row = title_row.child(text_glow(
        text(view_title.to_owned())
            .font(theme::style(16.0, 680.0))
            .color(theme::ink())
            .min_w(0.0)
            .truncate(),
    ));
    let mut header = row()
        .key("plugin-header")
        .w_full()
        .min_h(46.0)
        .gap(11.0)
        .center_y()
        .child(icon_tile)
        .child(
            title_col.child(title_row).child(
                text(subtitle)
                    .font(theme::style(10.0, 480.0))
                    .color(theme::muted())
                    .min_w(0.0)
                    .truncate(),
            ),
        );
    let show_header_loading = (plugin.loading || entry.is_some_and(|e| e.auto_loading))
        && plugin.pending_status_action_id.is_none();
    if show_header_loading && plugin.status_bar.is_some() {
        header = header.child(loading_pill(s, "Loading", gpu_spinner));
    }
    if let Some(bar) = &plugin.status_bar {
        let (status_bar, min_width) = plugin_status_bar_widget(s, plugin, bar, gpu_spinner);
        header = header.child(
            row()
                .key("plugin-status-bar-slot")
                .grow(1.0)
                .shrink_by(1.0)
                .min_w(min_width)
                .clip_x()
                .child(status_bar),
        );
    }
    if show_header_loading && plugin.status_bar.is_none() {
        header = header.child(loading_pill(s, "Loading", gpu_spinner));
    }
    let entry_count = plugin.stack.len();
    if entry_count > 1 {
        let stack_pill = row()
            .key("plugin-stack-pill")
            .h(24.0)
            .px(9.0)
            .gap(5.0)
            .center_y()
            .radius(8.0)
            .fill(theme::veil(0.035))
            .border(1.0, theme::border_faint())
            .child(
                text(format!("{entry_count} deep"))
                    .font(theme::style(10.0, 580.0))
                    .color(theme::muted()),
            );
        header = header.child(stack_pill);
    }
    header
}

pub(super) fn equalizer_bars(s: &AppState, active: bool) -> El {
    const WAVE: [[f32; 5]; 8] = [
        [4.0, 9.0, 6.0, 12.0, 5.0],
        [7.0, 12.0, 9.0, 6.0, 10.0],
        [11.0, 6.0, 13.0, 8.0, 5.0],
        [6.0, 10.0, 5.0, 11.0, 9.0],
        [10.0, 5.0, 11.0, 7.0, 12.0],
        [5.0, 11.0, 8.0, 13.0, 6.0],
        [12.0, 7.0, 10.0, 5.0, 11.0],
        [6.0, 8.0, 12.0, 9.0, 4.0],
    ];
    let heights = if active {
        if s.settings.reduced_motion {
            [5.0, 10.0, 7.0, 12.0, 6.0]
        } else {
            WAVE[usize::from(s.plugins.viz_phase / 7) % WAVE.len()]
        }
    } else {
        [3.0, 4.0, 3.0, 4.0, 3.0]
    };
    let bar_color = if active {
        theme::mint()
    } else {
        theme::faint()
    };
    let mut eq = row().gap(2.0).h(13.0).shrink_by(0.0);
    for height in heights {
        eq = eq.child(
            col().w(2.5).h(13.0).child(el().grow(1.0)).child(
                el().w(2.5)
                    .h(height)
                    .radius(1.5)
                    .fill(bar_color)
                    .motion(crate::view::spring_or_none(STATUS_VIZ_SPRING)),
            ),
        );
    }
    eq
}

pub(super) fn status_bar_shortcut_label(shortcut: &str, strip_alt: bool) -> String {
    let trimmed = shortcut.trim();
    if strip_alt && let Some(rest) = trimmed.strip_prefix("Alt+") {
        return match rest {
            "Left" => "←".to_owned(),
            "Right" => "→".to_owned(),
            "Up" => "↑".to_owned(),
            "Down" => "↓".to_owned(),
            "=" => "+".to_owned(),
            other => other.to_owned(),
        };
    }
    trimmed
        .replace("Alt+Left", "Alt+←")
        .replace("Alt+Right", "Alt+→")
}

pub(super) fn status_bar_action_group(action: &Action) -> u8 {
    let name = action.icon.as_ref().and_then(|icon| match &icon.source {
        IconSource::Named(name) => Some(name.as_str()),
        _ => None,
    });
    match name.map(str::to_ascii_lowercase).as_deref() {
        Some(
            "play" | "resume" | "pause" | "stop" | "skip-back" | "skip-forward" | "previous"
            | "next",
        ) => 0,
        Some("rewind-15" | "forward-15" | "rewind" | "fast-forward") => 1,
        Some("volume-down" | "volume-up" | "volume-mute" | "volume" | "mute" | "muted") => 2,
        Some(
            "repeat" | "repeat-one" | "repeat-1" | "repeat-off" | "loop" | "loop-one" | "loop-off"
            | "shuffle" | "random",
        ) => 3,
        _ => 4,
    }
}

const STATUS_INFO_MIN_WIDTH: f32 = 160.0;
const STATUS_PROGRESS_WIDTH: f32 = 68.0;

fn status_bar_text_width(text: &str, size: f32, weight: f32) -> f32 {
    rune::text::measure(text, &[], theme::style(size, weight), None).0
}

fn status_bar_actions_width(actions: &El) -> f32 {
    let mut measure = |text: &str, spans: &[rune::Span], style: rune::TextStyle| {
        rune::text::measure(text, spans, style, None).0
    };
    rune::el::layout::intrinsic_width_with(actions, &mut measure)
}

pub(super) fn plugin_status_bar_widget(
    s: &AppState,
    plugin: &PluginViewState,
    bar: &StatusBar,
    gpu_spinner: bool,
) -> (El, f32) {
    let mut container = row()
        .key("plugin-status-bar")
        .h(46.0)
        .px(10.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(if theme::theme_is_light() {
            theme::settings_card_fill()
        } else {
            theme::surface_raised()
        })
        .border(
            1.0,
            if theme::theme_is_light() {
                theme::border_soft()
            } else {
                theme::border_faint()
            },
        )
        .w_full()
        .clip_x();
    if bar.icon.is_some() {
        container = container.child(
            plugin_icon_el(
                s,
                &plugin.plugin_id,
                bar.icon.as_ref(),
                32.0,
                7.0,
                &bar.title,
            )
            .key("status-icon"),
        );
    }
    let mut top_row = row().gap(6.0).center_y().min_w(0.0);
    match bar.activity {
        Some(StatusActivity::Equalizer { active }) => {
            top_row = top_row.child(equalizer_bars(s, active).key("status-activity"));
        }
        Some(StatusActivity::Dot { tone }) => {
            top_row = top_row.child(
                el().size(6.0, 6.0)
                    .key("status-activity")
                    .radius(3.0)
                    .fill(tone_color(tone))
                    .shrink_by(0.0),
            );
        }
        None => {}
    }
    top_row = top_row.child(
        text_glow(
            text(bar.title.clone())
                .font(theme::style(11.5, 620.0))
                .color(theme::ink())
                .min_w(0.0)
                .truncate(),
        )
        .key("status-title"),
    );
    if let Some(badge) = &bar.badge {
        top_row = top_row.child(accessory_el(badge).key("status-badge"));
    }
    let effective_progress = plugin.effective_status_progress();
    let effective_time = plugin.effective_status_time_label();
    let has_subtitle = bar
        .subtitle
        .as_deref()
        .is_some_and(|subtitle| !subtitle.trim().is_empty());
    let mut bottom_children = usize::from(has_subtitle);
    let mut bottom_min_width = 0.0;
    if let Some(time_label) = effective_time.as_deref() {
        bottom_children += 1;
        bottom_min_width += status_bar_text_width(time_label, 10.0, 540.0);
    }
    if effective_progress.is_some() {
        bottom_children += 1;
        bottom_min_width += STATUS_PROGRESS_WIDTH;
    }
    if bottom_children > 1 {
        bottom_min_width += 7.0 * (bottom_children - 1) as f32;
    }
    let info_min_width = STATUS_INFO_MIN_WIDTH.max(bottom_min_width);
    let mut info = col()
        .key("status-info")
        .min_w(info_min_width)
        .shrink_by(1.0)
        .clip_x()
        .gap(3.0)
        .child(top_row);
    if has_subtitle || effective_progress.is_some() || effective_time.is_some() {
        let mut bottom_row = row().gap(7.0).center_y().min_w(0.0);
        if let Some(subtitle) = &bar.subtitle
            && !subtitle.trim().is_empty()
        {
            bottom_row = bottom_row.child(
                text(subtitle.clone())
                    .key("status-subtitle")
                    .font(theme::style(10.0, 500.0))
                    .color(theme::muted())
                    .min_w(0.0)
                    .truncate(),
            );
        }
        if let Some(time_label) = effective_time {
            bottom_row = bottom_row.child(
                text(time_label)
                    .key("status-time")
                    .font(theme::style(10.0, 540.0))
                    .color(theme::muted())
                    .shrink_by(0.0),
            );
        }
        if let Some(progress) = effective_progress {
            let playing = matches!(
                bar.activity,
                Some(StatusActivity::Equalizer { active: true })
            );
            let fill_color = if playing {
                theme::mint()
            } else {
                theme::accent()
            };
            bottom_row = bottom_row.child(
                row()
                    .key("status-progress")
                    .w(STATUS_PROGRESS_WIDTH)
                    .min_w(0.0)
                    .h(3.0)
                    .radius(1.5)
                    .fill(theme::veil(0.09))
                    .shrink_by(1.0)
                    .clip_x()
                    .child(
                        el().w(STATUS_PROGRESS_WIDTH * progress)
                            .h(3.0)
                            .radius(1.5)
                            .fill(fill_color)
                            .motion(crate::view::spring_or_none(STATUS_VIZ_SPRING)),
                    ),
            );
        }
        info = info.child(bottom_row);
    }
    container = container.child(info);
    if !bar.actions.is_empty() {
        let actions: Vec<&Action> = bar.actions.iter().collect();
        let shared_alt_prefix = actions.len() >= 2
            && actions.iter().all(|a| {
                a.shortcut
                    .as_deref()
                    .is_some_and(|sc| sc.trim().starts_with("Alt+"))
            });
        let actions_el = if shared_alt_prefix {
            let mut tray = row()
                .key("status-actions")
                .h(32.0)
                .px(4.0)
                .gap(3.0)
                .center_y()
                .radius(8.0)
                .fill(if theme::theme_is_light() {
                    theme::inset_tint()
                } else {
                    theme::veil(0.03)
                })
                .border(1.0, theme::border_faint())
                .shrink_by(0.0)
                .child(
                    row().px(5.0).center_y().child(
                        text("Alt")
                            .font(theme::style(10.5, 660.0))
                            .color(theme::muted()),
                    ),
                )
                .child(el().w(1.0).h(18.0).fill(theme::border_faint()));
            let mut prev_group: Option<u8> = None;
            for (index, action) in actions.iter().enumerate() {
                let group = status_bar_action_group(action);
                if let Some(prev) = prev_group
                    && actions.len() >= 4
                    && prev < 4
                    && group < 4
                    && prev != group
                {
                    tray = tray.child(el().w(1.0).h(18.0).fill(theme::border_faint()));
                }
                prev_group = Some(group);
                let action_clone = (*action).clone();
                let is_pending =
                    plugin.pending_status_action_id.as_deref() == Some(action.id.as_str());
                let icon_key = action.icon.as_ref().and_then(|icon| match &icon.source {
                    IconSource::Named(name) => named_icon_key(name),
                    _ => None,
                });
                let icon_tint = action
                    .icon
                    .as_ref()
                    .and_then(|icon| icon.tint)
                    .map(tone_color)
                    .unwrap_or_else(|| match action.tone {
                        Tone::Success => {
                            if theme::theme_is_light() {
                                theme::green()
                            } else {
                                theme::mint()
                            }
                        }
                        Tone::Muted => theme::faint(),
                        Tone::Warning => theme::amber(),
                        Tone::Danger => theme::rose(),
                        _ => theme::ink(),
                    });
                let mut button = row()
                    .key(format!("plugin-status-action-{index}"))
                    .h(26.0)
                    .px(6.0)
                    .gap(4.0)
                    .center_y()
                    .radius(6.0)
                    .hover_fill(theme::veil(0.10))
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        let item_id = s
                            .plugins
                            .view
                            .as_ref()
                            .map(PluginViewState::selected_item_id)
                            .unwrap_or_default();
                        s.execute_plugin_status_action(action_clone.clone(), &item_id, tx);
                    });
                if is_pending {
                    button = button.child(crate::ui_icons::spinner(
                        s.plugins.viz_phase,
                        s.settings.reduced_motion,
                        gpu_spinner,
                        16.0,
                        selected_accent_text(),
                    ));
                } else if let Some(key) = icon_key {
                    button = button.child(crate::ui_icons::icon(key, 16.0, icon_tint));
                } else {
                    button = button.child(
                        text(action.title.clone())
                            .font(theme::style(10.5, 600.0))
                            .color(theme::ink())
                            .min_w(0.0)
                            .truncate(),
                    );
                }
                if let Some(shortcut) = &action.shortcut
                    && !shortcut.trim().is_empty()
                {
                    let label = status_bar_shortcut_label(shortcut, true);
                    button = button.child(
                        text(label)
                            .font(theme::style(10.5, 620.0))
                            .color(theme::muted()),
                    );
                }
                tray = tray.child(button);
            }
            tray
        } else {
            let mut actions_row = row()
                .key("status-actions")
                .gap(3.0)
                .center_y()
                .shrink_by(0.0);
            for (index, action) in actions.iter().enumerate() {
                let action_clone = (*action).clone();
                let is_pending =
                    plugin.pending_status_action_id.as_deref() == Some(action.id.as_str());
                let icon_key = action.icon.as_ref().and_then(|icon| match &icon.source {
                    IconSource::Named(name) => named_icon_key(name),
                    _ => None,
                });
                let icon_tint = action
                    .icon
                    .as_ref()
                    .and_then(|icon| icon.tint)
                    .map(tone_color)
                    .unwrap_or_else(|| match action.tone {
                        Tone::Success => {
                            if theme::theme_is_light() {
                                theme::green()
                            } else {
                                theme::mint()
                            }
                        }
                        Tone::Muted => theme::faint(),
                        Tone::Warning => theme::amber(),
                        Tone::Danger => theme::rose(),
                        _ => theme::ink(),
                    });
                let mut button = row()
                    .key(format!("plugin-status-action-{index}"))
                    .h(32.0)
                    .px(6.0)
                    .gap(4.0)
                    .center_y()
                    .radius(7.0)
                    .fill(if theme::theme_is_light() {
                        theme::inset_tint()
                    } else {
                        theme::veil(0.04)
                    })
                    .border(1.0, theme::border_faint())
                    .hover_fill(theme::veil(0.09))
                    .preserve_focus_on_press(true)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        let item_id = s
                            .plugins
                            .view
                            .as_ref()
                            .map(PluginViewState::selected_item_id)
                            .unwrap_or_default();
                        s.execute_plugin_status_action(action_clone.clone(), &item_id, tx);
                    });
                if is_pending {
                    button = button.child(crate::ui_icons::spinner(
                        s.plugins.viz_phase,
                        s.settings.reduced_motion,
                        gpu_spinner,
                        16.0,
                        selected_accent_text(),
                    ));
                } else if let Some(key) = icon_key {
                    button = button.child(crate::ui_icons::icon(key, 16.0, icon_tint));
                } else {
                    button = button.child(
                        text(action.title.clone())
                            .font(theme::style(10.5, 600.0))
                            .color(theme::ink())
                            .min_w(0.0)
                            .truncate(),
                    );
                }
                if let Some(shortcut) = &action.shortcut
                    && !shortcut.trim().is_empty()
                {
                    let label = status_bar_shortcut_label(shortcut, false);
                    button = button.child(
                        text(label)
                            .font(theme::style(10.5, 620.0))
                            .color(theme::muted()),
                    );
                }
                actions_row = actions_row.child(button);
            }
            actions_row
        };
        let mut min_width = 20.0 + 2.0 + info_min_width + status_bar_actions_width(&actions_el);
        if bar.icon.is_some() {
            min_width += 32.0 + 27.0;
        } else {
            min_width += 18.0;
        }
        container = container.child(el().grow(1.0).min_w(0.0).shrink_by(1.0));
        container = container.child(actions_el);
        return (container, min_width);
    }
    (container, 0.0)
}

pub(super) fn loading_pill(s: &AppState, label: &str, gpu_spinner: bool) -> El {
    row()
        .key("plugin-loading")
        .h(24.0)
        .px(9.0)
        .gap(6.0)
        .center_y()
        .shrink_by(0.0)
        .radius(12.0)
        .fill(theme::alpha(theme::accent(), 0.12))
        .border(1.0, theme::alpha(theme::accent(), 0.32))
        .child(crate::ui_icons::spinner(
            s.plugins.viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            12.0,
            selected_accent_text(),
        ))
        .child(
            text(label.to_owned())
                .font(theme::style(10.0, 620.0))
                .color(selected_accent_text()),
        )
}

pub(super) fn loading_state_el(s: &AppState, label: String, gpu_spinner: bool) -> El {
    col()
        .key("plugin-loading-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(10.0)
        .child(crate::ui_icons::spinner(
            s.plugins.viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            24.0,
            selected_accent_text(),
        ))
        .child(
            text(label)
                .font(theme::style(13.0, 560.0))
                .color(theme::muted()),
        )
}

pub(super) fn inline_auto_loading_banner(s: &AppState, gpu_spinner: bool) -> El {
    row()
        .key("plugin-inline-loading")
        .w_full()
        .px(10.0)
        .py(5.0)
        .gap(7.0)
        .center_y()
        .child(crate::ui_icons::spinner(
            s.plugins.viz_phase,
            s.settings.reduced_motion,
            gpu_spinner,
            13.0,
            selected_accent_text(),
        ))
        .child(
            text("Loading remaining items...")
                .font(theme::style(10.5, 520.0))
                .color(theme::muted()),
        )
}

pub(super) fn plugin_toast_banner(toast: &Toast) -> El {
    let (color, symbol) = match toast.style {
        ToastStyle::Info => (theme::iris_soft(), "i"),
        ToastStyle::Success => (theme::mint(), "✓"),
        ToastStyle::Error => (theme::error_text(), "!"),
        ToastStyle::Loading => (theme::amber(), "…"),
    };
    let mut banner = row()
        .key("plugin-toast")
        .w_full()
        .min_h(36.0)
        .px(12.0)
        .py(7.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(color, 0.12))
        .border(1.0, theme::alpha(color, 0.32))
        .child(
            row()
                .size(20.0, 20.0)
                .radius(10.0)
                .fill(theme::alpha(color, 0.2))
                .center()
                .child(text(symbol).font(theme::style(10.5, 720.0)).color(color)),
        )
        .child(
            text(toast.title.clone())
                .font(theme::style(11.5, 620.0))
                .color(theme::ink())
                .truncate(),
        );
    if let Some(message) = &toast.message
        && !message.trim().is_empty()
    {
        banner = banner.child(
            text(message.clone())
                .font(theme::style(10.5, 480.0))
                .color(theme::muted())
                .min_w(0.0)
                .truncate(),
        );
    }
    banner
}

pub(super) fn error_banner(message: &str) -> El {
    row()
        .key("plugin-error")
        .w_full()
        .min_h(36.0)
        .px(12.0)
        .py(8.0)
        .gap(9.0)
        .center_y()
        .radius(10.0)
        .fill(theme::alpha(theme::rose(), 0.12))
        .border(1.0, theme::alpha(theme::rose(), 0.32))
        .child(
            text("!")
                .font(theme::style(12.0, 760.0))
                .color(theme::error_text()),
        )
        .child(
            text(message.to_owned())
                .font(theme::style(11.0, 520.0))
                .color(theme::error_text())
                .wrap(),
        )
}

pub(super) fn entry_filter(entry: &PluginNavEntry) -> Option<&FilterDropdown> {
    match &entry.view {
        View::List(view) => view.filter_dropdown.as_ref(),
        View::Grid(view) => view.filter_dropdown.as_ref(),
        View::Detail(_) | View::Form(_) => None,
    }
}

pub(super) fn entry_view_title(view: &View) -> &str {
    match view {
        View::List(view) => &view.title,
        View::Grid(view) => &view.title,
        View::Detail(view) => &view.title,
        View::Form(view) => &view.title,
    }
}

pub(super) fn filter_strip(
    _s: &AppState,
    _plugin: &PluginViewState,
    entry: &PluginNavEntry,
    filter: &FilterDropdown,
) -> El {
    let active = entry.filter_id.clone().or_else(|| filter.value.clone());
    let mut strip = row()
        .key("plugin-filter-bar")
        .w_full()
        .min_h(28.0)
        .gap(6.0)
        .center_y()
        .flex_wrap()
        .role("tablist")
        .label(
            filter
                .placeholder
                .clone()
                .unwrap_or_else(|| "Filter results".to_owned()),
        )
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(false);
    for option in &filter.options {
        let selected = active.as_deref() == Some(option.id.as_str());
        let option_id = option.id.clone();
        strip = strip.child(
            row()
                .key(format!("plugin-filter-{}", option.id))
                .role("tab")
                .label(option.label.clone())
                .focusable(true)
                .a11y_selected(selected)
                .h(26.0)
                .px(11.0)
                .radius(13.0)
                .center()
                .fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.025)
                })
                .border(
                    1.0,
                    if selected {
                        theme::tab_active_border()
                    } else {
                        theme::border_faint()
                    },
                )
                .hover_fill(if selected {
                    theme::alpha(theme::accent(), 0.16)
                } else {
                    theme::veil(0.06)
                })
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.set_plugin_filter(option_id.clone(), tx);
                })
                .child(
                    text(option.label.clone())
                        .font(theme::style(10.5, 610.0))
                        .color(if selected {
                            theme::selected_ink()
                        } else {
                            theme::muted()
                        }),
                ),
        );
    }
    strip
}
