use super::*;

// ---- Empty state -----------------------------------------------------------------------------

pub(super) fn empty_state(s: &AppState) -> El {
    let query = s.search.query.text.trim();
    let file_mode_title = |s: &AppState| -> Option<(String, String)> {
        if !file_index::has_file_prefix(&s.search.query.text) {
            return None;
        }
        let needle = file_index::file_query_needle(&s.search.query.text)?;
        if s.files.index.loading {
            let scanning = s.files.index.dirs_scanned > 0 || s.files.index.files_found > 0;
            return Some((
                if scanning {
                    "Indexing files…".to_owned()
                } else {
                    "Loading file index…".to_owned()
                },
                if scanning {
                    format!(
                        "Scanned {} folders and found {} files so far. Matches appear as soon as the index is ready.",
                        crate::model::format_count(s.files.index.dirs_scanned),
                        crate::model::format_count(s.files.index.files_found)
                    )
                } else {
                    "Loading the cached file index in the background. Matches appear as soon as it is ready."
                        .to_owned()
                },
            ));
        }
        if !s.settings.file_search {
            return Some((
                "File search is off".to_owned(),
                "Turn it on in Settings -> Files to index enabled drives or specific folders."
                    .to_owned(),
            ));
        }
        if s.effective_file_roots().is_empty() {
            return Some((
                "No folders to index".to_owned(),
                "Enable a drive or add a folder in Settings -> Files to search files with f."
                    .to_owned(),
            ));
        }
        if s.search.status_visible && !s.files.index.entries.is_empty() {
            return Some((
                "Searching files…".to_owned(),
                format!("Checking indexed files for \"{needle}\"…"),
            ));
        }
        if s.files.index.entries.is_empty() {
            return Some((
                "No files indexed".to_owned(),
                "The indexed folders produced no indexable files. Hidden folders, system folders, and links are skipped."
                    .to_owned(),
            ));
        }
        if needle.is_empty() {
            return Some((
                "Search files".to_owned(),
                "Keep typing after f to search your indexed files.".to_owned(),
            ));
        }
        Some((
            "No file matches".to_owned(),
            format!("No indexed file matched “{needle}”. Try fewer characters after f."),
        ))
    };
    let (glyph, title, subtitle) = if let Some(error) = &s.eval.calc_error {
        ("=", "Keep typing an expression".to_owned(), error.clone())
    } else if s.overlays.subview.is_none() && crate::path_browse::parse_path_query(query).is_some()
    {
        (
            "▤",
            "No visible path entries".to_owned(),
            format!(
                "No files or folders are shown for this path. Check \"{query}\", or press Alt+Up for the parent folder. Ctrl+Shift+N creates a folder, Ctrl+Alt+N creates a file.{}",
                if s.files.browser.clipboard.is_some() {
                    " Ctrl+Shift+V pastes files here."
                } else {
                    ""
                }
            ),
        )
    } else if s.overlays.subview.is_none()
        && s.search.scope == Scope::All
        && let Some((title, subtitle)) = file_mode_title(s)
    {
        ("▤", title, subtitle)
    } else if !query.is_empty() {
        (
            "?",
            "No matches".to_owned(),
            format!(
                "Nothing matched “{query}” in {}. Try fewer letters or another view.",
                s.search.scope.label()
            ),
        )
    } else {
        match s.search.scope {
            Scope::All => {
                if s.catalog.apps_loading {
                    (
                        "R",
                        "Indexing apps…".to_owned(),
                        if cfg!(target_os = "linux") {
                            "Built-ins are ready while installed apps are scanned."
                        } else {
                            "Built-ins are ready while Start Menu shortcuts are scanned."
                        }.to_owned(),
                    )
                } else if s.catalog.data.apps.is_empty() {
                    (
                        "R",
                        "No apps indexed yet".to_owned(),
                        "Add apps in Settings -> Library or rescan from the tray icon.".to_owned(),
                    )
                } else {
                    (
                        "R",
                        "Start typing".to_owned(),
                        "Search apps, commands, windows, clipboard history, or calculations."
                            .to_owned(),
                    )
                }
            }
            Scope::Applications => {
                if s.catalog.apps_loading {
                    (
                        "R",
                        "Indexing apps…".to_owned(),
                        if cfg!(target_os = "linux") {
                            "Built-ins are ready while installed apps are scanned."
                        } else {
                            "Built-ins are ready while Start Menu shortcuts are scanned."
                        }
                        .to_owned(),
                    )
                } else {
                    (
                        "A",
                        "No apps indexed yet".to_owned(),
                        "Add apps in Settings -> Library or rescan from the tray icon.".to_owned(),
                    )
                }
            }
            Scope::Windows => (
                "W",
                "No open windows".to_owned(),
                "Open an application and try again.".to_owned(),
            ),
            Scope::Clipboard => {
                if s.clipboard.paused {
                    (
                        "C",
                        "Clipboard history is paused".to_owned(),
                        "Resume from All (search “resume”) or from the tray icon.".to_owned(),
                    )
                } else {
                    (
                        "C",
                        "Nothing copied yet".to_owned(),
                        "Copy text, a colour, a link, or an image in any app and it will appear here."
                            .to_owned(),
                    )
                }
            }
            Scope::System => (
                "S",
                "No matching system command".to_owned(),
                "Try lock, sleep, hibernate, sign out, keep awake, dark mode, mute, snap, or flush dns."
                    .to_owned(),
            ),
            Scope::Commands => (
                "C",
                "No custom commands yet".to_owned(),
                "Add commands, quicklinks, or snippets in Settings -> Library.".to_owned(),
            ),
            Scope::Emoji => (
                "E",
                "No matching emoji".to_owned(),
                "Try rocket, check, arrow, heart, or currency names.".to_owned(),
            ),
            Scope::Files => {
                if !s.settings.file_search {
                    (
                        "F",
                        "File search is off".to_owned(),
                        "Turn on File search in Settings -> Files to index your folders."
                            .to_owned(),
                    )
                } else if s.files.index.loading {
                    (
                        "F",
                        "Indexing files…".to_owned(),
                        "Scanning your configured folders in the background.".to_owned(),
                    )
                } else if s.files.index.entries.is_empty() {
                    (
                        "F",
                        "No files indexed yet".to_owned(),
                        "Add folders in Settings -> Files or click Refresh index.".to_owned(),
                    )
                } else if s.search.query.text.trim().is_empty() {
                    (
                        "F",
                        "Start typing to search files".to_owned(),
                        "Type a filename or folder path to search your indexed files.".to_owned(),
                    )
                } else {
                    (
                        "F",
                        "No matching files".to_owned(),
                        "Try a different filename, or add more folders in Settings -> Files."
                            .to_owned(),
                    )
                }
            }
        }
    };

    col()
        .key("empty")
        .w_full()
        .h_full()
        .grow(1.0)
        .px(34.0)
        .gap(8.0)
        .center()
        .child(
            el().size(42.0, 42.0)
                .radius(12.0)
                .fill(theme::inset_tint())
                .border(1.0, theme::border_soft())
                .center()
                .child(
                    text(glyph)
                        .font(theme::style(17.0, 700.0))
                        .color(theme::iris_soft()),
                ),
        )
        .child(
            text(title)
                .font(theme::style(16.0, 650.0))
                .color(theme::ink()),
        )
        .child(
            text(subtitle)
                .font(theme::style(12.0, 450.0))
                .color(theme::muted())
                .wrap()
                .max_w(420.0)
                .align(rune::Align::Center),
        )
}
