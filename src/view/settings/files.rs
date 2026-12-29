use super::*;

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
    let title = if s.files.index.privileged_loading && !s.files.index.loading {
        "Indexing privileged routes..."
    } else if s.files.index.entries.is_empty() {
        "Indexing files..."
    } else {
        "Refreshing file index..."
    };
    let count = if s.files.index.privileged_loading && !s.files.index.loading {
        format!(
            "Waiting for administrator approval · {} files indexed so far",
            crate::model::format_count(s.files.index.entries.len())
        )
    } else {
        // Keep the regular progress counters for background indexing.
        format!(
            "{} files · {} folders scanned",
            crate::model::format_count(s.files.index.files_found),
            crate::model::format_count(s.files.index.dirs_scanned)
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
                                .live_w_frac(&s.files.index.scan_progress),
                        ),
                ),
        ],
    )
}

fn files_privileged_card(s: &AppState) -> El {
    let routes = &s.files.index.privileged_routes;
    let status = if s.files.index.privileged_loading {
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
    let button_label = if s.files.index.privileged_loading {
        "Requesting..."
    } else {
        "Add privileged routes"
    };
    let can_scan_privileged =
        !s.files.index.privileged_loading && s.settings.file_search && !routes.is_empty();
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

pub(super) fn settings_files_tab(s: &AppState) -> El {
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
                    if s.files.index.loading {
                        "Working..."
                    } else {
                        "Refresh index"
                    },
                    false,
                    |s: &mut AppState, _tx: &mut Tx| s.refresh_file_index(),
                )
                .disabled(s.files.index.loading || !s.settings.file_search),
            ),
    );
    let master = settings_card("files-search-card", file_search_rows);

    let drive_roots = &s.files.index.drives;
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
                s.settings_ui.library.mode == LibAddMode::FileRoot,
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
    if s.files.index.loading || s.files.index.privileged_loading {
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
    if s.settings_ui.library.mode == LibAddMode::FileRoot {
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
                        &s.settings_ui.library.target,
                        |s| &mut s.settings_ui.library.target,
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
                s.settings_ui.library.mode == LibAddMode::FileExclude,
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
    if s.settings_ui.library.mode == LibAddMode::FileExclude {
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
                        &s.settings_ui.library.target,
                        |s| &mut s.settings_ui.library.target,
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
