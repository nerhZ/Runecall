use super::*;

pub(super) fn marketplace_status_banner(s: &AppState) -> Option<El> {
    let notice = s.plugins.marketplace.status.as_ref()?;
    let (fg, bg, border) = match notice.tone {
        NoticeTone::Info => (
            theme::iris_soft(),
            theme::alpha(theme::iris(), 0.13),
            theme::alpha(theme::iris(), 0.28),
        ),
        NoticeTone::Success => (
            theme::mint(),
            theme::alpha(theme::mint(), 0.10),
            theme::alpha(theme::mint(), 0.26),
        ),
        NoticeTone::Error => (
            theme::error_text(),
            theme::alpha(theme::rose(), 0.14),
            theme::alpha(theme::rose(), 0.32),
        ),
    };
    Some(
        row()
            .key("marketplace-status")
            .role("status")
            .label(notice.text.clone())
            .w_full()
            .mt(10.0)
            .px(12.0)
            .py(8.0)
            .gap(8.0)
            .radius(10.0)
            .fill(bg)
            .border(1.0, border)
            .center_y()
            .child(el().size(6.0, 6.0).radius(3.0).fill(fg))
            .child(
                text(notice.text.clone())
                    .font(theme::style(11.5, 550.0))
                    .color(fg)
                    .wrap()
                    .grow(1.0),
            ),
    )
}

pub(super) fn settings_marketplace_icon(
    s: &AppState,
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
    installed: Option<&crate::plugins::DiscoveredPlugin>,
) -> El {
    let icon_key = plugin
        .icon_url
        .as_deref()
        .map(|icon_url| crate::plugins::artwork::marketplace_icon_cache_key(&plugin.id, icon_url));
    let artwork = s.marketplace_icon_for_key(&plugin.id, icon_key.as_deref(), installed.is_some());
    let has_artwork = artwork.is_some();
    let content = if let Some((pixels, monochrome)) = artwork {
        let image = el().size(24.0, 24.0).pixels_fit(pixels, SurfaceFit::Fit);
        if monochrome {
            image.pixels_tint(theme::ink())
        } else {
            image
        }
    } else {
        text(theme::monogram(&plugin.name))
            .font(theme::style(13.5, 720.0))
            .color(theme::accent_soft())
    };
    let mount_id = plugin.id.clone();
    row()
        .key(format!(
            "marketplace-icon-{}-{}",
            plugin.id,
            icon_key.as_deref().unwrap_or("none")
        ))
        .size(34.0, 34.0)
        .radius(10.0)
        .shrink_by(0.0)
        .center()
        .fill(if has_artwork {
            theme::surface_raised()
        } else {
            theme::alpha(theme::accent(), 0.13)
        })
        .border(
            1.0,
            if has_artwork {
                theme::selection_border()
            } else {
                theme::alpha(theme::accent(), 0.34)
            },
        )
        .on_mount(move |s: &mut AppState, _tx: &mut Tx| {
            s.queue_marketplace_icon(&mount_id);
        })
        .child(content)
}

pub(super) fn settings_marketplace_card(
    s: &AppState,
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
    installed: Option<&crate::plugins::DiscoveredPlugin>,
) -> El {
    use crate::plugins::marketplace::{is_verified_marketplace_plugin, version_is_newer};
    let is_dev = installed.is_some_and(|installed| installed.is_dev);
    let is_busy = s.plugins.marketplace.busy_plugin.as_deref() == Some(plugin.id.as_str());
    let verified = is_verified_marketplace_plugin(&s.settings.plugin_registry_url, plugin);
    let has_tags = plugin.default_keyword.is_some() || plugin.default_hotkey.is_some();
    let installed_pill = |plugin_id: &str| {
        settings_plugin_pill(
            "INSTALLED",
            theme::green_soft(),
            theme::alpha(theme::prompt_green(), 0.14),
            theme::alpha(theme::prompt_green(), 0.36),
        )
        .key(format!("marketplace-installed-{plugin_id}"))
    };
    let mut tags = row().gap(6.0).flex_wrap();
    if let Some(keyword) = &plugin.default_keyword {
        tags = tags.child(settings_meta_pill(
            format!("keyword: {keyword}"),
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ));
    }
    if let Some(hotkey) = &plugin.default_hotkey {
        tags = tags.child(settings_meta_pill(
            format!("hotkey: {hotkey}"),
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ));
    }
    let mut info = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(
            row()
                .gap(7.0)
                .center_y()
                .child(settings_marketplace_icon(s, plugin, installed))
                .child(
                    row()
                        .gap(7.0)
                        .center_y()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(
                            text(plugin.name.clone())
                                .font(theme::style(14.0, 640.0))
                                .color(theme::ink())
                                .truncate(),
                        )
                        .child(
                            text(format!("v{}", plugin.version))
                                .font(theme::style(11.0, 540.0))
                                .color(theme::muted()),
                        ),
                ),
        )
        .child(settings_plugin_author_row(
            &plugin.id,
            &plugin.author,
            verified,
        ))
        .child(
            text(plugin.description.clone())
                .font(theme::style(12.0, 450.0).lh(17.0))
                .color(theme::muted())
                .wrap(),
        );
    if has_tags {
        info = info.child(tags);
    }
    info = info.child(
        row()
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(
                text("Permissions")
                    .font(theme::style(11.5, 580.0))
                    .color(theme::muted()),
            )
            .child(settings_permission_pills(&plugin.permissions)),
    );
    let mut action_col = col().items_end().gap(6.0).shrink_by(0.0);
    if is_busy {
        action_col = action_col.child(settings_plugin_pill(
            "Installing...",
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.12),
            theme::alpha(theme::accent(), 0.34),
        ));
    } else if is_dev {
        action_col = action_col.child(settings_plugin_pill(
            "DEV BUILD",
            theme::muted(),
            theme::veil(0.05),
            theme::border_soft(),
        ));
    } else if let Some(installed) = installed {
        if version_is_newer(&installed.manifest.version, &plugin.version) {
            let install_id = plugin.id.clone();
            action_col = action_col.child(settings_action_button(
                format!("marketplace-action-{}", plugin.id),
                format!("Update to v{}", plugin.version),
                true,
                move |s: &mut AppState, _tx: &mut Tx| {
                    s.request_marketplace_install_review(&install_id);
                },
            ));
        } else {
            action_col = action_col.child(installed_pill(&plugin.id));
        }
    } else if plugin.artifact_for_current_platform().is_none() {
        action_col = action_col.child(settings_plugin_pill(
            "Unavailable",
            theme::muted(),
            theme::veil(0.05),
            theme::border_soft(),
        ));
    } else {
        let install_id = plugin.id.clone();
        action_col = action_col.child(settings_action_button(
            format!("marketplace-action-{}", plugin.id),
            "Install",
            true,
            move |s: &mut AppState, _tx: &mut Tx| {
                s.request_marketplace_install_review(&install_id);
            },
        ));
    }
    let header = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .px(16.0)
        .py(12.0)
        .child(info)
        .child(action_col);
    let mut blocks = vec![header];
    if s.plugins.marketplace.confirm_install.as_deref() == Some(plugin.id.as_str()) {
        let artifact = plugin.artifact_for_current_platform();
        let permission_summary = settings_permission_summary(&plugin.permissions);
        let sha_summary = artifact
            .map(|artifact| {
                let short: String = artifact.sha256.chars().take(8).collect();
                format!("sha256: {short}...")
            })
            .unwrap_or_else(|| "No build for this platform".to_owned());
        let confirm_id = plugin.id.clone();
        blocks.push(settings_separator());
        blocks.push(
            col()
                .w_full()
                .gap(8.0)
                .px(16.0)
                .py(12.0)
                .child(
                    text("Confirm install")
                        .font(theme::style(12.5, 620.0))
                        .color(theme::ink()),
                )
                .child(
                    text(format!("Requested permissions: {permission_summary}"))
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .wrap(),
                )
                .children(directory_preference_note(plugin).map(|note| {
                    text(note)
                        .font(theme::style(11.5, 460.0).lh(16.0))
                        .color(theme::muted())
                        .wrap()
                }))
                .children(
                    s.plugins
                        .updates
                        .permission_updates
                        .iter()
                        .find(|update| update.plugin_id == plugin.id)
                        .map(|update| {
                            text(format!(
                                "New permissions requested: {}",
                                update.added_permissions.join(", ")
                            ))
                            .font(theme::style(11.5, 560.0).lh(16.0))
                            .color(theme::warning_text())
                            .wrap()
                        }),
                )
                .child(
                    text(sha_summary)
                        .font(theme::style(11.0, 500.0))
                        .color(theme::faint()),
                )
                .child(
                    row()
                        .gap(8.0)
                        .center_y()
                        .child(settings_action_button(
                            format!("marketplace-confirm-{}", plugin.id),
                            "Confirm Install",
                            true,
                            move |s: &mut AppState, tx: &mut Tx| {
                                s.confirm_marketplace_install(&confirm_id, tx);
                            },
                        ))
                        .child(settings_action_button(
                            format!("marketplace-cancel-{}", plugin.id),
                            "Cancel",
                            false,
                            |s: &mut AppState, _tx: &mut Tx| s.cancel_marketplace_install(),
                        )),
                ),
        );
    }
    col()
        .key(format!("marketplace-card-{}", plugin.id))
        .w_full()
        .gap(0.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .clip_rounded(15.0)
        .children(blocks)
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let n = needle_lower.as_bytes();
    if n.is_empty() {
        return true;
    }
    let h = haystack.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).any(|win| win.eq_ignore_ascii_case(n))
}

pub(super) fn settings_plugins_marketplace_tab(s: &AppState) -> El {
    let query = s
        .plugins
        .marketplace
        .search
        .text
        .trim()
        .to_ascii_lowercase();
    let installed_by_id: std::collections::HashMap<&str, &crate::plugins::DiscoveredPlugin> = s
        .plugins
        .installed
        .iter()
        .map(|plugin| (plugin.manifest.id.as_str(), plugin))
        .collect();
    let filtered: Vec<_> = s
        .plugins
        .marketplace
        .plugins
        .iter()
        .filter(|plugin| {
            query.is_empty()
                || contains_ascii_ci(&plugin.name, &query)
                || contains_ascii_ci(&plugin.description, &query)
                || contains_ascii_ci(&plugin.author, &query)
                || plugin
                    .default_keyword
                    .as_deref()
                    .is_some_and(|keyword| contains_ascii_ci(keyword, &query))
        })
        .collect();
    let count_label = if s.plugins.marketplace.loading {
        "Loading marketplace...".to_owned()
    } else if query.is_empty() {
        format!(
            "{} available {}",
            s.plugins.marketplace.plugins.len(),
            if s.plugins.marketplace.plugins.len() == 1 {
                "plugin"
            } else {
                "plugins"
            }
        )
    } else {
        format!(
            "{} of {} plugins match",
            filtered.len(),
            s.plugins.marketplace.plugins.len()
        )
    };
    let topbar = col()
        .key("marketplace-topbar")
        .w_full()
        .gap(10.0)
        .padding(8.0)
        .radius(15.0)
        .fill(theme::settings_card_fill())
        .border(1.0, theme::settings_card_border())
        .child(
            row()
                .w_full()
                .gap(10.0)
                .center_y()
                .px(8.0)
                .py(4.0)
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(34.0)
                        .px(10.0)
                        .radius(9.0)
                        .center_y()
                        .fill(theme::surface_raised())
                        .border(1.0, theme::selection_border())
                        .child(
                            text_input(&s.plugins.marketplace.search, theme::style(12.5, 460.0))
                                .key("marketplace-search-input")
                                .label("Search marketplace")
                                .single_line()
                                .grow(1.0)
                                .color(theme::ink())
                                .placeholder(
                                    "Search plugins, authors, or keywords...",
                                    theme::faint(),
                                )
                                .caret(theme::accent(), theme::alpha(theme::green(), 0.26))
                                .on_edit(|s: &mut AppState| &mut s.plugins.marketplace.search),
                        ),
                )
                .child(settings_action_button(
                    "marketplace-refresh",
                    if s.plugins.marketplace.loading {
                        "Refreshing..."
                    } else {
                        "Refresh"
                    },
                    false,
                    |s: &mut AppState, tx: &mut Tx| s.refresh_marketplace(tx),
                )),
        )
        .child(
            row().w_full().px(8.0).pb(2.0).gap(8.0).center_y().child(
                text(count_label)
                    .font(theme::style(11.5, 500.0))
                    .color(theme::muted()),
            ),
        );
    let mut body = col()
        .key("settings-plugins-marketplace")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(180.0)
        .child(section_label("Plugin Marketplace").key("plugins-label-marketplace"))
        .child(topbar);
    if let Some(error) = &s.plugins.marketplace.error {
        body = body.child(
            col()
                .key("marketplace-error")
                .w_full()
                .mt(10.0)
                .px(12.0)
                .py(9.0)
                .radius(10.0)
                .fill(theme::alpha(theme::warning_text(), 0.08))
                .border(1.0, theme::alpha(theme::warning_text(), 0.28))
                .child(
                    text(error.clone())
                        .font(theme::style(11.5, 500.0).lh(16.0))
                        .color(theme::warning_text())
                        .wrap(),
                ),
        );
    }
    if let Some(banner) = marketplace_status_banner(s) {
        body = body.child(banner);
    }
    if s.plugins.marketplace.loading && s.plugins.marketplace.plugins.is_empty() {
        body = body
            .child(el().key("marketplace-loading-spacer").h(14.0))
            .child(settings_card(
                "marketplace-loading-card",
                vec![
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .px(16.0)
                        .py(14.0)
                        .child(el().size(8.0, 8.0).radius(4.0).fill(theme::accent()))
                        .child(
                            text("Loading plugin catalog...")
                                .font(theme::style(12.5, 500.0))
                                .color(theme::muted()),
                        ),
                ],
            ));
    } else if filtered.is_empty() {
        body = body
            .child(el().key("marketplace-empty-spacer").h(14.0))
            .child(settings_card(
                "marketplace-empty-card",
                vec![
                    text(if query.is_empty() {
                        "No plugins are available in the registry yet."
                    } else {
                        "No plugins match your search."
                    })
                    .font(theme::style(12.5, 500.0).lh(17.0))
                    .color(theme::muted())
                    .px(16.0)
                    .py(14.0)
                    .wrap(),
                ],
            ));
    } else {
        for plugin in filtered {
            let installed = installed_by_id.get(plugin.id.as_str()).copied();
            body = body
                .child(
                    el().key(format!("marketplace-spacer-{}", plugin.id))
                        .h(14.0),
                )
                .child(settings_marketplace_card(s, plugin, installed));
        }
    }
    body
}
