use super::*;

pub(super) fn settings_diagnostics_tab(s: &AppState) -> El {
    let app_count = s.catalog.data.apps.len();
    let maintenance = s
        .catalog
        .data
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Noise)
        .count();
    let tools = s
        .catalog
        .data
        .apps
        .iter()
        .filter(|a| a.tier == crate::model::AppTier::Tool)
        .count();
    let command_count = s.catalog.data.commands.len();
    let snippet_count = s.catalog.data.snippets.len();
    let images = s
        .clipboard
        .store
        .read()
        .entries
        .iter()
        .filter(|c| c.kind == ClipKind::Image)
        .count();
    let image_noun = if images == 1 { "image" } else { "images" };
    let clipboard_count = s.clipboard.store.len();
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
    } else if s.files.index.privileged_loading {
        "Indexing privileged routes (waiting for administrator approval)".to_owned()
    } else if s.files.index.loading {
        format!(
            "Indexing {} folder(s)… {} files found",
            file_roots.len(),
            crate::model::format_count(s.files.index.files_found)
        )
    } else if !s.files.index.privileged_routes.is_empty() {
        format!(
            "{} files · {} folder(s) · {} privileged skipped",
            crate::model::format_count(s.files.index.entries.len()),
            file_roots.len(),
            s.files.index.privileged_routes.len()
        )
    } else {
        format!(
            "{} files · {} folder(s)",
            crate::model::format_count(s.files.index.entries.len()),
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
            stat_row("Open windows", s.catalog.window_count.to_string()).key("diag-stat-windows"),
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
                s.settings_ui.notice = Some(crate::model::Notice::error(format!(
                    "Could not open commands.toml: {err}"
                )));
            }
        });
    let edit_config = small_button("settings-edit-config", "Edit config.toml", false).on_press(
        |s: &mut AppState, _tx: &mut Tx| {
            if let Some(path) = s.paths.settings.clone()
                && let Err(err) = s.host.open_in_editor(&path)
            {
                s.settings_ui.notice = Some(crate::model::Notice::error(format!(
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
                s.settings_ui.notice = Some(crate::model::Notice::error(format!(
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
