use super::AppState;
use super::FileClipboard;
use super::LibAddMode;
use super::is_uninstallable_app_target;
use super::preview_line;
use super::unique_copy_target;
use super::unique_zip_target;
use crate::model::Action;
use crate::model::LaunchTarget;
use crate::model::Modal;
use crate::model::NewEntryKind;
use crate::model::Notice;
use crate::model::PanelAction;
use crate::model::RowKind;
use crate::model::SettingsTab;
use crate::model::SubView;
use crate::platform::ClipboardCommand;
use rune::TextEdit;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    pub(super) fn run_panel_action(&mut self, action: PanelAction, tx: &mut Tx) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        let id = row.id.clone();
        // Close/filter-reset/focus restoration happens once for every action path.
        self.reset_panel_for_action(tx);
        match action {
            PanelAction::Primary => {
                self.overlays.panel_open = false;
                if self.handle_incomplete_invocation_submit(tx) {
                    return;
                }
                self.run_action(row.id, row.action, tx);
            }
            PanelAction::PreviewFile => {
                self.open_preview_window();
            }
            PanelAction::TogglePin => {
                let pinned = self.local.toggle_pin(&id);
                if pinned {
                    self.local.hidden.retain(|h| h != &id);
                }
                self.clipboard.store.set_pinned(&self.local.pinned);
                self.persist_local();
                self.overlays.panel_open = false;
                self.invalidate_snapshot();
                self.scroll.list.reset();
                self.recompute(false);
                if self.search.service.is_none() {
                    self.select_preserving_id(Some(id));
                } else {
                    self.search.pending_selection = Some(id);
                }
                tx.focus("query", false);
                self.overlays.notice = Some(Notice::info(if pinned {
                    "Pinned to the top"
                } else {
                    "Unpinned"
                }));
            }
            PanelAction::SetAlias => {
                self.open_alias_modal(id, row.title, tx);
            }
            PanelAction::ToggleHidden => {
                let hidden = self.local.toggle_hidden(&id);
                if hidden {
                    self.local.pinned.retain(|p| p != &id);
                }
                self.clipboard.store.set_pinned(&self.local.pinned);
                self.persist_local();
                self.overlays.panel_open = false;
                self.scroll.list.reset();
                self.invalidate_snapshot();
                if hidden {
                    self.recompute(true);
                    tx.scroll_to_instant("results-scroll", 0.0, 0.0);
                    self.overlays.notice = Some(Notice::info(
                        "Hidden from results - manage in Settings & Diagnostics",
                    ));
                } else {
                    self.recompute(false);
                    if self.search.service.is_none() {
                        self.select_preserving_id(Some(id));
                    } else {
                        self.search.pending_selection = Some(id);
                    }
                    self.overlays.notice = Some(Notice::info("Visible in results again"));
                }
                tx.focus("query", false);
            }
            PanelAction::DeleteClipboard => {
                if let Action::PasteClipboard { id: clip_id, .. } = &row.action
                    && self.clipboard.store.remove(clip_id)
                {
                    self.evict_clip_icon(clip_id);
                    self.scroll.list.reset();
                    self.host.clipboard_command(ClipboardCommand::Persist);
                    self.overlays.panel_open = false;
                    self.overlays.notice = Some(Notice::success("Removed clipboard entry"));
                    self.invalidate_snapshot();
                    self.recompute(false);
                    tx.focus("query", false);
                }
            }
            PanelAction::KillProcess => {
                let Action::FocusWindow { pid, title, .. } = &row.action else {
                    return;
                };
                let name = row.app.clone().unwrap_or_else(|| title.clone());
                self.overlays.panel_open = false;
                self.overlays.modal = Modal::KillProcess { pid: *pid, name };
                self.overlays.notice = None;
                tx.focus_when_shown("modal-kill", true);
            }
            PanelAction::Uninstall => {
                let Action::Launch { target, .. } = &row.action else {
                    return;
                };
                if row.kind != RowKind::App
                    || !is_uninstallable_app_target(target)
                    || !self.app_row_is_uninstallable(&id)
                {
                    return;
                }
                self.overlays.modal = Modal::ConfirmUninstall {
                    name: row.title.clone(),
                    target: target.clone(),
                };
                self.overlays.notice = None;
                tx.focus_when_shown("modal-uninstall", true);
            }
            PanelAction::CopyOnly => {
                self.overlays.panel_open = false;
                match &row.action {
                    Action::PasteClipboard { id, text } => {
                        let id = id.clone();
                        let text = text.clone();
                        self.copy_clipboard_item(&id, &text, "Copied", tx);
                    }
                    Action::PasteSnippet { id, text, .. } => {
                        if let Some(args) = self.snippet_args_complete(id) {
                            let (expanded, _) = self.expand_snippet(text, &args);
                            self.copy_with_hud(&expanded, "Copied snippet", tx);
                        } else {
                            self.handle_incomplete_invocation_submit(tx);
                        }
                    }
                    Action::PasteEmoji { ch, .. } => {
                        let ch = ch.clone();
                        self.copy_with_hud(&ch, "Copied emoji", tx);
                    }
                    Action::CopyCalculator {
                        expression, value, ..
                    } => {
                        let expression = expression.clone();
                        let value = value.clone();
                        self.record_eval_row(&row);
                        self.copy_with_hud(&value, "Copied result", tx);
                        let _ = expression;
                    }
                    _ => {}
                }
            }
            PanelAction::PasteResult => {
                self.overlays.panel_open = false;
                if let Action::CopyCalculator { value, .. } = &row.action {
                    let value = value.clone();
                    self.record_eval_row(&row);
                    let restore_previous = self.visible;
                    self.hide(tx);
                    match self.host.paste_text(&value, 0, restore_previous) {
                        Ok(()) => self.host.show_hud("Pasted", &value),
                        Err(err) => {
                            let _ = self.host.copy_text(&value);
                            self.host.show_hud("Copied - couldn't paste here", &err);
                        }
                    }
                }
            }
            PanelAction::PutInSearchBar => {
                self.overlays.panel_open = false;
                if let Action::CopyCalculator { value, .. } = &row.action {
                    let value = value.clone();
                    self.apply_query_prefix(&value, tx);
                }
            }
            PanelAction::SwapUnits => {
                self.overlays.panel_open = false;
                if let Some(swapped) = row
                    .eval
                    .as_ref()
                    .and_then(|e| e.swapped_query())
                    .map(str::to_owned)
                {
                    self.apply_query_prefix(&swapped, tx);
                }
            }
            PanelAction::RefreshCurrencies => {
                self.overlays.panel_open = false;
                self.force_refresh_currencies(tx);
            }
            PanelAction::RefreshPublicIp => {
                self.overlays.panel_open = false;
                self.refresh_public_ip(tx);
            }
            PanelAction::OpenExternal => {
                self.overlays.panel_open = false;
                if let Some((url, _)) = row.eval.as_ref().and_then(|e| e.external_url()) {
                    let url = url.to_owned();
                    let restore_previous = self.visible;
                    self.hide(tx);
                    if let Err(err) = self.host.launch(&LaunchTarget::Url(url), restore_previous) {
                        self.reopen_with_error(format!("Could not open link: {err}"), tx);
                    }
                }
            }
            PanelAction::ShowEvalHistory => {
                self.overlays.panel_open = false;
                self.open_subview(SubView::EvalHistory, tx);
            }
            PanelAction::Regenerate => {
                self.overlays.panel_open = false;
                self.invalidate_snapshot();
                self.recompute(true);
                tx.focus("query", false);
            }
            PanelAction::PasteEmoji => {
                self.overlays.panel_open = false;
                if let Action::PasteEmoji { ch, name } = &row.action {
                    let ch = ch.clone();
                    let name = name.clone();
                    self.record_usage(&row.id);
                    match self.host.copy_text(&ch) {
                        Ok(()) => {
                            let restore_previous = self.visible;
                            self.hide(tx);
                            match self.host.paste_text(&ch, 0, restore_previous) {
                                Ok(()) => self.host.show_hud("Pasted", &format!("{ch} {name}")),
                                Err(err) => {
                                    self.host.show_hud("Copied - couldn't paste here", &err)
                                }
                            }
                        }
                        Err(err) => {
                            if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                                self.overlays.notice =
                                    Some(Notice::error(format!("Could not copy emoji: {err}")));
                            }
                        }
                    }
                }
            }
            PanelAction::TimerReset => {
                self.overlays.panel_open = false;
                if let Action::Timer(action) = &row.action
                    && let Some(id) = action.timer_id()
                {
                    let id = id.to_owned();
                    self.run_timer_action(crate::timers::TimerAction::Reset { id }, tx);
                }
            }
            PanelAction::TimerCancel => {
                self.overlays.panel_open = false;
                if let Action::Timer(action) = &row.action
                    && let Some(id) = action.timer_id()
                {
                    let id = id.to_owned();
                    self.run_timer_action(crate::timers::TimerAction::Cancel { id }, tx);
                }
            }
            PanelAction::TimerCopyLabel => {
                self.overlays.panel_open = false;
                let label = match &row.action {
                    Action::Timer(action) if action.timer_id() == Some("stopwatch") => {
                        "Stopwatch".to_owned()
                    }
                    Action::Timer(action) => action
                        .timer_id()
                        .and_then(|id| self.timers.data.find(id))
                        .map(|timer| timer.label.clone())
                        .or_else(|| Some("Timer".to_owned()))
                        .unwrap_or_else(|| "Timer".to_owned()),
                    _ => "Timer".to_owned(),
                };
                self.copy_with_hud(&label, "Copied timer label", tx);
            }
            PanelAction::BrightnessUp => {
                self.overlays.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Adjust { delta: 10 },
                    tx,
                );
            }
            PanelAction::BrightnessDown => {
                self.overlays.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Adjust { delta: -10 },
                    tx,
                );
            }
            PanelAction::BrightnessMax => {
                self.overlays.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Set { percent: 100 },
                    tx,
                );
            }
            PanelAction::BrightnessHalf => {
                self.overlays.panel_open = false;
                self.run_brightness_action(
                    crate::brightness::BrightnessAction::Set { percent: 50 },
                    tx,
                );
            }
            PanelAction::VolumeUp => {
                self.overlays.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::AdjustVolume { delta: 10 }, tx);
            }
            PanelAction::VolumeDown => {
                self.overlays.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::AdjustVolume { delta: -10 }, tx);
            }
            PanelAction::VolumeMute => {
                self.overlays.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::ToggleMute, tx);
            }
            PanelAction::VolumeMax => {
                self.overlays.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::SetVolume { percent: 100 }, tx);
            }
            PanelAction::VolumeHalf => {
                self.overlays.panel_open = false;
                self.run_audio_action(crate::audio::AudioAction::SetVolume { percent: 50 }, tx);
            }
            PanelAction::AudioOutputs => {
                self.overlays.panel_open = false;
                self.apply_query_prefix("output devices", tx);
            }
            PanelAction::AudioInputs => {
                self.overlays.panel_open = false;
                self.apply_query_prefix("input devices", tx);
            }
            PanelAction::MediaToggle => {
                self.overlays.panel_open = false;
                self.run_media_action(crate::media::MediaAction::TogglePlayPause, tx);
            }
            PanelAction::MediaNext => {
                self.overlays.panel_open = false;
                self.run_media_action(crate::media::MediaAction::Next, tx);
            }
            PanelAction::MediaPrevious => {
                self.overlays.panel_open = false;
                self.run_media_action(crate::media::MediaAction::Previous, tx);
            }
            PanelAction::MediaCopyInfo => {
                self.overlays.panel_open = false;
                if let crate::media::MediaState::Ready(info) = &self.system.media {
                    let text = info.copy_text();
                    self.copy_with_hud(&text, "Copied track info", tx);
                }
            }
            PanelAction::SaveAsSnippet => {
                if let Action::PasteClipboard { text, .. } = &row.action {
                    let was_on_commands = self.settings_ui.window_open
                        && self.settings_ui.tab == SettingsTab::Commands;
                    let preview = preview_line(text, 28);
                    self.overlays.panel_open = false;
                    if was_on_commands {
                        // Queue the Settings focus request before focusing the existing window so
                        // its next poll drains a ready request.
                        self.settings_ui.focus_request = Some("lib-extra".to_owned());
                    }
                    self.open_settings_window(Some(SettingsTab::Commands), tx);
                    self.settings_ui.library.name = TextEdit::new(preview);
                    self.settings_ui.library.target = TextEdit::new(text.clone());
                    self.settings_ui.library.extra = TextEdit::new("");
                    self.settings_ui.library.mode = LibAddMode::Snippet;
                    if !was_on_commands {
                        self.settings_ui.pending_focus = Some("lib-extra".to_owned());
                        self.settings_ui.focus_request = None;
                    }
                    tx.focus_window(crate::settings_window::KEY);
                }
            }
            PanelAction::PasteStackToggle => {
                self.overlays.panel_open = false;
                if let Action::PasteClipboard { text, .. } = &row.action {
                    let text = text.clone();
                    if crate::paste_stack::contains(&self.local.paste_stack, &text) {
                        crate::paste_stack::remove(&mut self.local.paste_stack, &text);
                        self.persist_local();
                        self.overlays.notice = Some(Notice::info("Removed from paste stack"));
                    } else {
                        match crate::paste_stack::add(&mut self.local.paste_stack, &text) {
                            Ok(count) => {
                                self.persist_local();
                                self.overlays.notice = Some(Notice::success(format!(
                                    "Added to paste stack ({count})"
                                )));
                            }
                            Err(err) => self.overlays.notice = Some(Notice::error(err)),
                        }
                    }
                    self.invalidate_snapshot();
                    self.recompute(false);
                    tx.focus("query", false);
                }
            }
            PanelAction::Transform(tr) => {
                self.overlays.panel_open = false;
                if let Action::PasteClipboard { text, .. } = &row.action {
                    match tr.apply(text) {
                        Ok(out) => self.copy_with_hud(&out, tr.hud_label(), tx),
                        Err(err) => self.overlays.notice = Some(Notice::error(err)),
                    }
                }
            }
            PanelAction::PastePlainText => {
                self.overlays.panel_open = false;
                match &row.action {
                    Action::PasteClipboard { id, text } => {
                        let id = id.clone();
                        let text = text.clone();
                        self.paste_clipboard_item(&id, &text, 0, tx);
                    }
                    Action::PasteSnippet { text, .. } => {
                        let text = text.clone();
                        self.run_action(
                            row.id,
                            Action::PasteSnippet {
                                id,
                                name: String::new(),
                                text,
                            },
                            tx,
                        );
                    }
                    _ => {}
                }
            }
            PanelAction::RunAsAdmin => {
                let Action::Launch { target, .. } = &row.action else {
                    return;
                };
                let target = target.clone();
                self.overlays.panel_open = false;
                self.record_usage(&id);
                self.hide(tx);
                if let Err(err) = self.host.launch_admin(&target)
                    && !self.open_dependency_for_error("Run as Administrator", &err, tx)
                {
                    self.reopen_with_error(format!("Could not run as administrator: {err}"), tx);
                }
            }
            PanelAction::OpenFileLocation => {
                let Some(path) = self.context_path(&row) else {
                    self.overlays.notice = Some(Notice::error("No file location for this item"));
                    return;
                };
                self.overlays.panel_open = false;
                match self.host.reveal_path(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.overlays.notice =
                            Some(Notice::error(format!("Could not open location: {err}")));
                    }
                }
            }
            PanelAction::ExcludeFolderFromSearch => {
                let Some(parent) = self
                    .context_path(&row)
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                else {
                    self.overlays.notice = Some(Notice::error("No parent folder for this item"));
                    return;
                };
                let display_path = parent.to_string_lossy().into_owned();
                let already_excluded = self
                    .settings
                    .file_search_excludes
                    .iter()
                    .any(|root| crate::file_index::same_root(Path::new(root), &parent));
                if !already_excluded {
                    self.settings
                        .file_search_excludes
                        .push(display_path.clone());
                }
                if let Some(err) = self.persist_settings() {
                    if !already_excluded
                        && self
                            .settings
                            .file_search_excludes
                            .last()
                            .map(String::as_str)
                            == Some(display_path.as_str())
                    {
                        self.settings.file_search_excludes.pop();
                    }
                    self.overlays.notice = Some(Notice::error(err));
                    return;
                }
                self.overlays.panel_open = false;
                crate::file_index::remove_files_under_roots(
                    Arc::make_mut(&mut self.files.index.entries),
                    std::slice::from_ref(&parent),
                );
                self.start_file_index();
                self.invalidate_snapshot();
                if self.visible {
                    self.recompute(false);
                }
                self.overlays.notice = Some(Notice::success(format!(
                    "Excluded folder from file search: {display_path}"
                )));
            }
            PanelAction::OpenFolder => {
                let Some(path) = self.context_path(&row) else {
                    self.overlays.notice = Some(Notice::error("No folder for this item"));
                    return;
                };
                let folder = if matches!(row.action, Action::BrowseFolder { .. }) {
                    path
                } else {
                    path.parent()
                        .map(PathBuf::from)
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(path)
                };
                self.overlays.panel_open = false;
                match self.host.open_folder(&folder) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.overlays.notice =
                            Some(Notice::error(format!("Could not open folder: {err}")));
                    }
                }
            }
            PanelAction::OpenInTerminal => {
                let Some(path) = self.context_path(&row) else {
                    self.overlays.notice = Some(Notice::error("No folder for this item"));
                    return;
                };
                let folder = if self.host.path_is_dir(&path) {
                    path
                } else {
                    path.parent().map(PathBuf::from).unwrap_or(path)
                };
                self.overlays.panel_open = false;
                match self.host.open_terminal(&folder) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.overlays.notice =
                            Some(Notice::error(format!("Could not open terminal: {err}")));
                    }
                }
            }
            PanelAction::CopyPath => {
                self.overlays.panel_open = false;
                let (text, hud) = match &row.action {
                    Action::Launch {
                        target: LaunchTarget::Url(url),
                        ..
                    } => (url.clone(), "Copied URL"),
                    Action::FocusWindow { title, .. } => (title.clone(), "Copied window title"),
                    _ => match self.context_path(&row) {
                        Some(path) => (path.display().to_string(), "Copied path"),
                        None => {
                            self.overlays.notice = Some(Notice::error("No path for this item"));
                            return;
                        }
                    },
                };
                self.copy_with_hud(&text, hud, tx);
            }
            PanelAction::InspectUrl => {
                if let Action::Launch {
                    target: LaunchTarget::Url(url),
                    ..
                } = &row.action
                {
                    let url = url.clone();
                    self.apply_query_prefix(&format!("inspect {url}"), tx);
                }
            }
            PanelAction::CopyFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder for this item"));
                    return;
                }
                self.overlays.panel_open = false;
                match self.host.copy_files(&paths) {
                    Ok(()) => {
                        let count = paths.len();
                        self.files.browser.clipboard = Some(FileClipboard { paths, cut: false });
                        self.files.browser.multi_selected.clear();
                        self.hide(tx);
                        if count == 1 {
                            let is_dir = matches!(row.action, Action::BrowseFolder { .. });
                            self.host.show_hud(
                                if is_dir {
                                    "Copied folder"
                                } else {
                                    "Copied file"
                                },
                                &row.title,
                            );
                        } else {
                            self.host.show_hud(&format!("Copied {count} items"), "");
                        }
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy files", &err, tx) {
                            self.overlays.notice =
                                Some(Notice::error(format!("Could not copy file: {err}")));
                        }
                    }
                }
            }
            PanelAction::CutFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder to cut"));
                    return;
                }
                self.overlays.panel_open = false;
                let count = paths.len();
                self.files.browser.clipboard = Some(FileClipboard { paths, cut: true });
                self.files.browser.multi_selected.clear();
                self.refresh_panel_actions();
                self.overlays.notice = Some(Notice::info(if count == 1 {
                    format!(
                        "Cut \"{}\" - open a folder and choose Paste Files",
                        row.title
                    )
                } else {
                    format!("Cut {count} items - open a folder and choose Paste Files")
                }));
                tx.focus("query", false);
            }
            PanelAction::PasteFiles => {
                self.overlays.panel_open = false;
                self.paste_file_clipboard(tx);
            }
            PanelAction::NewFolder => {
                self.start_create_entry(NewEntryKind::Folder, tx);
            }
            PanelAction::NewFile => {
                self.start_create_entry(NewEntryKind::File, tx);
            }
            PanelAction::PathBack => {
                self.overlays.panel_open = false;
                if !self.navigate_path_history(false, tx) {
                    tx.focus("query", false);
                }
            }
            PanelAction::PathForward => {
                self.overlays.panel_open = false;
                if !self.navigate_path_history(true, tx) {
                    tx.focus("query", false);
                }
            }
            PanelAction::RenameFile => {
                let Some(path) = self.context_path(&row) else {
                    self.overlays.notice = Some(Notice::error("No file or folder to rename"));
                    return;
                };
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| row.title.clone());
                self.overlays.rename_draft = TextEdit::new(name.clone());
                self.overlays.rename_draft.anchor = 0;
                self.overlays.rename_draft.focus = self.overlays.rename_draft.text.len();
                self.overlays.rename_draft.focused = true;
                self.overlays.rename_error = None;
                self.overlays.panel_open = false;
                self.overlays.notice = None;
                self.overlays.modal = Modal::RenameFile {
                    path,
                    name: name.clone(),
                };
                tx.focus_when_shown("rename-input", false);
            }
            PanelAction::MoveFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder to move"));
                    return;
                }
                let name = if paths.len() == 1 {
                    paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| row.title.clone())
                } else {
                    format!("{} items", paths.len())
                };
                self.overlays.move_draft = TextEdit::new("");
                self.overlays.move_draft.focused = true;
                self.overlays.move_error = None;
                self.overlays.panel_open = false;
                self.overlays.notice = None;
                self.overlays.modal = Modal::MoveFile { paths, name };
                tx.focus_when_shown("move-input", false);
            }
            PanelAction::DuplicateFile => {
                self.overlays.panel_open = false;
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder to duplicate"));
                    return;
                }
                let mut planned: Vec<PathBuf> = Vec::new();
                let mut changes = Vec::new();
                let mut last_name = String::new();
                for path in &paths {
                    let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
                        self.overlays.notice = Some(Notice::error("Cannot duplicate this item"));
                        return;
                    };
                    let Some(file_name) = path.file_name() else {
                        self.overlays.notice = Some(Notice::error("Cannot duplicate this item"));
                        return;
                    };
                    let is_dir = self.host.path_is_dir(path);
                    let target =
                        unique_copy_target(self.host.as_ref(), parent, file_name, is_dir, &planned);
                    match self.host.copy_path(path, &target) {
                        Ok(()) => {
                            last_name = target
                                .file_name()
                                .map(|name| name.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            planned.push(target.clone());
                            changes.push((path.clone(), Some(target)));
                        }
                        Err(err) => {
                            if changes.is_empty() {
                                self.overlays.notice =
                                    Some(Notice::error(format!("Could not duplicate: {err}")));
                            } else {
                                self.overlays.notice = Some(Notice::error(format!(
                                    "Duplicated {} of {} items; could not duplicate {}: {err}",
                                    changes.len(),
                                    paths.len(),
                                    path.display()
                                )));
                                self.refresh_after_path_changes(&changes, tx);
                            }
                            return;
                        }
                    }
                }
                let count = changes.len();
                self.overlays.notice = Some(Notice::success(if count == 1 {
                    format!("Duplicated as \"{last_name}\"")
                } else {
                    format!("Duplicated {count} items")
                }));
                self.refresh_after_path_changes(&changes, tx);
            }
            PanelAction::CopyFileContents => {
                self.overlays.panel_open = false;
                let Some(path) = self.context_path(&row) else {
                    self.overlays.notice = Some(Notice::error("No file for this item"));
                    return;
                };
                if self.host.path_is_dir(&path) {
                    self.overlays.notice = Some(Notice::error("Folders do not have text contents"));
                    return;
                }
                match self
                    .host
                    .read_text_file(&path, crate::platform::MAX_COPY_FILE_BYTES)
                {
                    Ok(text) => self.copy_with_hud(&text, "Copied file contents", tx),
                    Err(err) => self.overlays.notice = Some(Notice::error(err)),
                }
            }
            PanelAction::CompressZip => {
                self.overlays.panel_open = false;
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder to compress"));
                    return;
                }
                let Some(parent) = paths[0].parent().filter(|p| !p.as_os_str().is_empty()) else {
                    self.overlays.notice = Some(Notice::error("Cannot compress this location"));
                    return;
                };
                if paths.iter().skip(1).any(|path| {
                    !path
                        .parent()
                        .is_some_and(|other| crate::path_browse::same_path(other, parent))
                }) {
                    self.overlays.notice = Some(Notice::error(
                        "Select items from the same folder to compress",
                    ));
                    return;
                }
                let stem = if paths.len() == 1 {
                    paths[0]
                        .file_stem()
                        .or_else(|| paths[0].file_name())
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .filter(|stem| !stem.is_empty())
                        .unwrap_or_else(|| "archive".to_owned())
                } else {
                    parent
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "archive".to_owned())
                };
                let target = unique_zip_target(self.host.as_ref(), parent, &stem);
                match self.host.compress_paths(&paths, &target) {
                    Ok(()) => {
                        let name = target
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| "archive.zip".to_owned());
                        self.overlays.notice = Some(Notice::success(format!("Created \"{name}\"")));
                        self.refresh_after_path_changes(&[(target.clone(), Some(target))], tx);
                    }
                    Err(err) => {
                        self.overlays.notice =
                            Some(Notice::error(format!("Could not compress: {err}")));
                    }
                }
            }
            PanelAction::RecycleFile => {
                let paths = self.context_paths(&row);
                if paths.is_empty() {
                    self.overlays.notice = Some(Notice::error("No file or folder to remove"));
                    return;
                }
                let name = if paths.len() == 1 {
                    paths[0]
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| row.title.clone())
                } else {
                    format!("{} items", paths.len())
                };
                self.overlays.panel_open = false;
                self.overlays.notice = None;
                self.overlays.modal = Modal::ConfirmRecycle { paths, name };
                tx.focus_when_shown("modal-recycle", true);
            }
            PanelAction::ParentFolder => {
                self.overlays.panel_open = false;
                self.browse_parent_folder(tx);
            }
            PanelAction::CopyImage => {
                self.overlays.panel_open = false;
                let Some(clip) = self.find_clip_by_text_or_id(&id) else {
                    return;
                };
                let Some(file) = clip.image_file.as_deref() else {
                    return;
                };
                if !crate::clipboard::is_safe_image_filename(file) {
                    self.overlays.notice =
                        Some(Notice::error("Clipboard image file is unavailable"));
                    return;
                }
                let Some(dir) = self.paths.clipboard_images.clone() else {
                    self.overlays.notice =
                        Some(Notice::error("Clipboard image folder is unavailable"));
                    return;
                };
                match self.host.copy_image(&dir.join(file)) {
                    Ok(()) => {
                        self.clipboard.store.promote(&id, self.now);
                        self.host.clipboard_command(ClipboardCommand::Persist);
                        self.invalidate_snapshot();
                        self.hide(tx);
                        self.host.show_hud("Copied image", "");
                    }
                    Err(err) => {
                        if !self.open_dependency_for_error("Copy image", &err, tx) {
                            self.overlays.notice =
                                Some(Notice::error(format!("Could not copy image: {err}")));
                        }
                    }
                }
            }
            PanelAction::SaveImage => {
                self.overlays.panel_open = false;
                let Some(clip) = self.find_clip_by_text_or_id(&id) else {
                    return;
                };
                let Some(file) = clip.image_file.as_deref() else {
                    return;
                };
                if !crate::clipboard::is_safe_image_filename(file) {
                    self.overlays.notice =
                        Some(Notice::error("Clipboard image file is unavailable"));
                    return;
                }
                let Some(dir) = self.paths.clipboard_images.clone() else {
                    self.overlays.notice =
                        Some(Notice::error("Clipboard image folder is unavailable"));
                    return;
                };
                let default_path = self.default_image_save_path();
                self.overlays.save_draft = TextEdit::new(default_path);
                self.overlays.save_draft.anchor = 0;
                self.overlays.save_draft.focus = self.overlays.save_draft.text.len();
                self.overlays.save_draft.focused = true;
                self.overlays.save_error = None;
                self.overlays.notice = None;
                self.overlays.modal = Modal::SaveImage {
                    source: dir.join(file),
                };
                tx.focus_when_shown("save-input", false);
            }
            PanelAction::CopyOcrText => {
                self.overlays.panel_open = false;
                let text = self
                    .find_clip_by_text_or_id(&id)
                    .and_then(|clip| clip.ocr_text)
                    .filter(|text| !text.trim().is_empty());
                let Some(text) = text else {
                    self.overlays.notice = Some(Notice::info("No image text to copy"));
                    return;
                };
                self.copy_with_hud(&text, "Copied image text", tx);
            }
        }
    }
}
