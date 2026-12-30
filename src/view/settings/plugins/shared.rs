use super::*;

pub(super) fn settings_plugin_pill(
    label: impl Into<String>,
    color: Color,
    fill: Color,
    border: Color,
) -> El {
    let label = label.into();
    row()
        .h(18.0)
        .px(6.0)
        .radius(5.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .child(text(label).font(theme::style(9.5, 660.0)).color(color))
}

pub(super) fn settings_meta_pill(
    label: impl Into<String>,
    color: Color,
    fill: Color,
    border: Color,
) -> El {
    let label = label.into();
    row()
        .h(22.0)
        .px(8.0)
        .radius(6.0)
        .center()
        .fill(fill)
        .border(1.0, border)
        .child(text(label).font(theme::style(11.0, 540.0)).color(color))
}

pub(super) fn settings_plugin_shortcut_badge(
    key: String,
    label: String,
    accessible_label: String,
    action: impl Fn(&mut AppState, &mut Tx) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(accessible_label)
        .focusable(true)
        .min_h(24.0)
        .center_y()
        .radius(6.0)
        .shrink_by(0.0)
        .hover_fill(theme::alpha(theme::accent(), 0.08))
        .focus_border(theme::alpha(theme::accent(), 0.72))
        .on_press(action)
        .child(settings_meta_pill(
            label,
            theme::accent_soft(),
            theme::alpha(theme::accent(), 0.14),
            theme::alpha(theme::accent(), 0.36),
        ))
}

pub(super) fn settings_plugin_verified_pill() -> El {
    settings_plugin_pill(
        "VERIFIED",
        theme::green_soft(),
        theme::alpha(theme::prompt_green(), 0.14),
        theme::alpha(theme::prompt_green(), 0.36),
    )
}

pub(super) fn settings_plugin_author_row(plugin_id: &str, author: &str, verified: bool) -> El {
    let mut row = row().gap(6.0).center_y().child(
        text(format!(
            "by {}",
            crate::plugins::marketplace::display_plugin_author(author)
        ))
        .font(theme::style(11.5, 500.0))
        .color(theme::muted())
        .truncate(),
    );
    if verified {
        row =
            row.child(settings_plugin_verified_pill().key(format!("plugin-verified-{plugin_id}")));
    }
    row
}

pub(super) fn settings_permission_labels(
    permissions: &runecall_plugin_proto::manifest::PermissionsSpec,
) -> Vec<&'static str> {
    let mut labels = Vec::new();
    if !permissions.network.is_empty() {
        labels.push("Network");
    }
    if !permissions.fs_read.is_empty() {
        labels.push("Files read");
    }
    if !permissions.registry_read.is_empty() {
        labels.push("Registry read");
    }
    if !permissions.oauth.is_empty() {
        labels.push("OAuth");
    }
    if permissions.clipboard {
        labels.push("Clipboard");
    }
    if !permissions.open_uri.is_empty() {
        labels.push("Open URI");
    }
    labels
}

pub(super) fn settings_permission_pills(
    permissions: &runecall_plugin_proto::manifest::PermissionsSpec,
) -> El {
    let labels = settings_permission_labels(permissions);
    if labels.is_empty() {
        text("No special permissions")
            .font(theme::style(11.5, 460.0))
            .color(theme::muted())
    } else {
        let mut row = row().gap(6.0).flex_wrap();
        for label in labels {
            row = row.child(settings_meta_pill(
                label,
                theme::ink(),
                theme::veil(0.06),
                theme::border_soft(),
            ));
        }
        row
    }
}

pub(super) fn settings_permission_summary(
    permissions: &runecall_plugin_proto::manifest::PermissionsSpec,
) -> String {
    let labels = settings_permission_labels(permissions);
    if labels.is_empty() {
        "No special permissions".to_owned()
    } else {
        labels.join(", ")
    }
}

/// Summary of the directory preferences a registry entry advertises, shown on the
/// marketplace confirm card so folder-access grants are visible before install.
pub(super) fn directory_preference_note(
    plugin: &crate::plugins::marketplace::MarketplacePlugin,
) -> Option<String> {
    let preferences = plugin.preferences.as_deref()?;
    let keys: Vec<&str> = preferences
        .iter()
        .filter(|preference| {
            preference.kind == runecall_plugin_proto::manifest::PreferenceKind::Directory
                && !preference.is_effective_secret()
        })
        .map(|preference| preference.key.as_str())
        .collect();
    if keys.is_empty() {
        return None;
    }
    Some(format!(
        "Directory preferences: {} (read access activates only after you select a folder in Settings -> Plugins)",
        keys.join(", ")
    ))
}

pub(super) fn settings_plugin_icon(s: &AppState, plugin: &crate::plugins::DiscoveredPlugin) -> El {
    if let Some((pixels, monochrome)) = s.plugin_icon_for(&plugin.manifest.id, None) {
        let img = el().size(26.0, 26.0).pixels_fit(pixels, SurfaceFit::Fit);
        let img = if monochrome {
            img.pixels_tint(theme::ink())
        } else {
            img
        };
        row()
            .size(40.0, 40.0)
            .radius(11.0)
            .fill(theme::surface_raised())
            .border(1.0, theme::selection_border())
            .center()
            .child(img)
    } else {
        row()
            .size(40.0, 40.0)
            .radius(11.0)
            .fill(theme::alpha(theme::accent(), 0.13))
            .border(1.0, theme::alpha(theme::accent(), 0.34))
            .center()
            .child(
                text(theme::monogram(&plugin.manifest.name))
                    .font(theme::style(15.0, 720.0))
                    .color(theme::accent_soft()),
            )
    }
}
