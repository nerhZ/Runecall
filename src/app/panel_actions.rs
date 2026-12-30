use super::AppState;
use super::is_uninstallable_app_target;
use crate::model::Action;
use crate::model::ClipEntry;
use crate::model::LaunchTarget;
use crate::model::PanelAction;
use crate::model::ResultRow;
use crate::model::RowKind;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;

impl AppState {
    pub(super) fn panel_actions_for_inner(
        &self,
        row: &ResultRow,
        include_transforms: bool,
    ) -> Vec<PanelAction> {
        let mut out = vec![PanelAction::Primary];
        match &row.action {
            Action::Launch { target, .. } => {
                let uninstallable = matches!(
                    target,
                    LaunchTarget::Shortcut(_)
                        | LaunchTarget::App { .. }
                        | LaunchTarget::PackagedApp { .. }
                );
                if uninstallable {
                    out.push(PanelAction::RunAsAdmin);
                }
                if target.physical_path().is_some() {
                    out.push(PanelAction::OpenFileLocation);
                    out.push(PanelAction::CopyPath);
                } else if matches!(target, LaunchTarget::Url(_)) {
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::InspectUrl);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::SetAlias);
                out.push(PanelAction::ToggleHidden);
                if row.kind == RowKind::App
                    && is_uninstallable_app_target(target)
                    && self.app_row_is_uninstallable(&row.id)
                {
                    out.push(PanelAction::Uninstall);
                }
            }
            Action::FocusWindow { pid, .. } => {
                if *pid != 0 {
                    out.push(PanelAction::KillProcess);
                }
                out.push(PanelAction::CopyPath);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::PasteClipboard { .. } => {
                let kind_info = self.with_clip(&row.id, |clip| {
                    let has_ocr = clip
                        .ocr_text
                        .as_deref()
                        .is_some_and(|text| !text.trim().is_empty());
                    let transforms = if include_transforms
                        && !matches!(
                            clip.kind,
                            crate::model::ClipKind::Image | crate::model::ClipKind::Files
                        ) {
                        crate::transforms::TextTransform::available_for(&clip.text)
                    } else {
                        Vec::new()
                    };
                    (clip.kind, has_ocr, transforms)
                });
                match kind_info {
                    Some((crate::model::ClipKind::Image, has_ocr, _)) => {
                        out.push(PanelAction::CopyImage);
                        out.push(PanelAction::SaveImage);
                        if has_ocr {
                            out.push(PanelAction::CopyOcrText);
                        }
                    }
                    Some((crate::model::ClipKind::Files, _, _)) => out.push(PanelAction::CopyOnly),
                    Some((_, _, transforms)) => {
                        out.push(PanelAction::CopyOnly);
                        out.push(PanelAction::PastePlainText);
                        out.push(PanelAction::SaveAsSnippet);
                        out.push(PanelAction::PasteStackToggle);
                        for tr in transforms {
                            out.push(PanelAction::Transform(tr));
                        }
                    }
                    None => {
                        out.push(PanelAction::CopyOnly);
                        out.push(PanelAction::PastePlainText);
                        out.push(PanelAction::SaveAsSnippet);
                        out.push(PanelAction::PasteStackToggle);
                    }
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
                out.push(PanelAction::DeleteClipboard);
            }
            Action::PasteSnippet { .. } => {
                out.push(PanelAction::CopyOnly);
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::SetAlias);
                out.push(PanelAction::ToggleHidden);
            }
            Action::PasteEmoji { .. } => {
                out.push(PanelAction::PasteEmoji);
                out.push(PanelAction::TogglePin);
            }
            Action::PasteStackNext => {}
            Action::Timer(timer_action) => {
                if timer_action.timer_id().is_some() {
                    out.push(PanelAction::TimerReset);
                    if timer_action.timer_id() != Some("stopwatch") {
                        out.push(PanelAction::TimerCancel);
                    }
                    out.push(PanelAction::TimerCopyLabel);
                }
            }
            Action::Brightness(_) => {
                if !matches!(
                    self.system.brightness,
                    crate::brightness::BrightnessState::Unsupported(_)
                ) {
                    out.push(PanelAction::BrightnessUp);
                    out.push(PanelAction::BrightnessDown);
                    out.push(PanelAction::BrightnessMax);
                    out.push(PanelAction::BrightnessHalf);
                }
            }
            Action::Audio(audio_action) => {
                if !matches!(
                    audio_action,
                    crate::audio::AudioAction::SwitchDevice { .. }
                        | crate::audio::AudioAction::OpenSoundSettings
                ) && !matches!(self.system.audio, crate::audio::AudioState::Unavailable(_))
                {
                    out.push(PanelAction::VolumeUp);
                    out.push(PanelAction::VolumeDown);
                    out.push(PanelAction::VolumeMute);
                    out.push(PanelAction::VolumeMax);
                    out.push(PanelAction::VolumeHalf);
                    out.push(PanelAction::AudioOutputs);
                    out.push(PanelAction::AudioInputs);
                }
            }
            Action::Media(action) => {
                if self.system.media.ready().is_some() {
                    if !matches!(action, crate::media::MediaAction::TogglePlayPause) {
                        out.push(PanelAction::MediaToggle);
                    }
                    if !matches!(action, crate::media::MediaAction::Next) {
                        out.push(PanelAction::MediaNext);
                    }
                    if !matches!(action, crate::media::MediaAction::Previous) {
                        out.push(PanelAction::MediaPrevious);
                    }
                    out.push(PanelAction::MediaCopyInfo);
                }
            }
            Action::CopyCalculator { .. } => {
                out.push(PanelAction::PasteResult);
                out.push(PanelAction::PutInSearchBar);
                if let Some(eval) = &row.eval {
                    if eval.can_regenerate() {
                        out.push(PanelAction::Regenerate);
                    }
                    if eval.swapped_query().is_some() {
                        out.push(PanelAction::SwapUnits);
                    }
                    if eval.can_refresh_currencies() {
                        out.push(PanelAction::RefreshCurrencies);
                    }
                    if eval.can_refresh_public_ip() {
                        out.push(PanelAction::RefreshPublicIp);
                    }
                    if eval.external_url().is_some() {
                        out.push(PanelAction::OpenExternal);
                    }
                }
                out.push(PanelAction::ShowEvalHistory);
            }
            Action::OpenFile { .. } => {
                let path_browsing = self.is_path_browsing();
                out.push(PanelAction::PreviewFile);
                out.push(PanelAction::OpenFileLocation);
                out.push(PanelAction::OpenFolder);
                out.push(PanelAction::OpenInTerminal);
                if !path_browsing && self.settings.file_search {
                    out.push(PanelAction::ExcludeFolderFromSearch);
                }
                out.push(PanelAction::CopyPath);
                out.push(PanelAction::CopyFile);
                if !self.file_context_is_batch(row) {
                    out.push(PanelAction::CopyFileContents);
                }
                if path_browsing {
                    out.push(PanelAction::CutFile);
                }
                if !self.file_context_is_batch(row) {
                    out.push(PanelAction::RenameFile);
                }
                out.push(PanelAction::DuplicateFile);
                out.push(PanelAction::CompressZip);
                out.push(PanelAction::MoveFile);
                out.push(PanelAction::RecycleFile);
                if path_browsing {
                    if self.files.browser.clipboard.is_some() {
                        out.push(PanelAction::PasteFiles);
                    }
                    out.push(PanelAction::NewFolder);
                    out.push(PanelAction::NewFile);
                    if self.browse_parent_target().is_some() {
                        out.push(PanelAction::ParentFolder);
                    }
                    if !self.files.browser.back.is_empty() {
                        out.push(PanelAction::PathBack);
                    }
                    if !self.files.browser.forward.is_empty() {
                        out.push(PanelAction::PathForward);
                    }
                } else if self.browse_parent_target().is_some() {
                    out.push(PanelAction::ParentFolder);
                }
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::BrowseFolder { path } => {
                let path_browsing = self.is_path_browsing();
                let indexed_root = !path_browsing
                    && self
                        .effective_file_roots()
                        .iter()
                        .any(|root| crate::path_browse::same_path(root, path));
                out.push(PanelAction::PreviewFile);
                if indexed_root {
                    // Indexed root rows are navigation shortcuts; never expose rename, move,
                    // duplicate, compress, or recycle actions for the whole indexed folder.
                    out.push(PanelAction::OpenFolder);
                    out.push(PanelAction::OpenInTerminal);
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::TogglePin);
                    out.push(PanelAction::ToggleHidden);
                } else {
                    if self.browse_parent_target().is_some() {
                        out.push(PanelAction::ParentFolder);
                    }
                    if path_browsing {
                        if self.files.browser.clipboard.is_some() {
                            out.push(PanelAction::PasteFiles);
                        }
                        out.push(PanelAction::NewFolder);
                        out.push(PanelAction::NewFile);
                        if !self.files.browser.back.is_empty() {
                            out.push(PanelAction::PathBack);
                        }
                        if !self.files.browser.forward.is_empty() {
                            out.push(PanelAction::PathForward);
                        }
                    }
                    out.push(PanelAction::OpenFolder);
                    out.push(PanelAction::OpenInTerminal);
                    out.push(PanelAction::CopyPath);
                    out.push(PanelAction::CopyFile);
                    if path_browsing {
                        out.push(PanelAction::CutFile);
                    }
                    if !self.file_context_is_batch(row) {
                        out.push(PanelAction::RenameFile);
                    }
                    out.push(PanelAction::DuplicateFile);
                    out.push(PanelAction::CompressZip);
                    out.push(PanelAction::MoveFile);
                    out.push(PanelAction::RecycleFile);
                    out.push(PanelAction::TogglePin);
                    out.push(PanelAction::ToggleHidden);
                }
            }
            Action::Builtin(_) => {
                // Dashboard and keyword-prompt view rows are fixed navigation, not aliasable
                // managed items.
                if !row.id.starts_with("view:") && !row.id.starts_with("view-prompt:") {
                    out.push(PanelAction::SetAlias);
                }
            }
            Action::PluginCommand { .. } | Action::PluginIndexEntry { .. } => {
                out.push(PanelAction::TogglePin);
                out.push(PanelAction::ToggleHidden);
            }
            Action::SearchWeb { .. } | Action::RunCommand { .. } | Action::CompleteQuery { .. } => {
            }
        }
        out
    }

    pub(super) fn browse_parent_target(&self) -> Option<PathBuf> {
        let parsed = crate::path_browse::parse_path_query(&self.search.query.text)?;
        crate::path_browse::parent_dir(&parsed.path)
    }

    pub(super) fn with_clip<R>(&self, id: &str, f: impl FnOnce(&ClipEntry) -> R) -> Option<R> {
        let store = self.clipboard.store.read();
        store.entries.iter().find(|c| c.id == id).map(f)
    }

    pub(super) fn find_clip_by_text_or_id(&self, id: &str) -> Option<ClipEntry> {
        self.with_clip(id, Clone::clone)
    }

    pub fn panel_label(&self, action: PanelAction) -> String {
        let Some(row) = self.selected_row() else {
            return action.label().to_owned();
        };
        match action {
            PanelAction::Primary => row.enter_hint().to_owned(),
            PanelAction::TogglePin => {
                if self.local.is_pinned(&row.id) {
                    "Unpin".to_owned()
                } else {
                    "Pin".to_owned()
                }
            }
            PanelAction::SetAlias => {
                if let Some(existing) = self.local.alias_for(&row.id) {
                    format!("Edit Alias ({existing})…")
                } else {
                    "Set Alias…".to_owned()
                }
            }
            PanelAction::ToggleHidden => {
                if self.local.is_hidden(&row.id) {
                    "Unhide from Results".to_owned()
                } else {
                    "Hide from Results".to_owned()
                }
            }
            PanelAction::CopyPath => match &row.action {
                Action::Launch {
                    target: LaunchTarget::Url(_),
                    ..
                } => "Copy URL".to_owned(),
                Action::FocusWindow { .. } => "Copy Window Title".to_owned(),
                _ => "Copy Path".to_owned(),
            },
            PanelAction::CopyFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Copy {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Copy Folder".to_owned()
                } else {
                    "Copy File".to_owned()
                }
            }
            PanelAction::CutFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Cut {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Cut Folder".to_owned()
                } else {
                    "Cut File".to_owned()
                }
            }
            PanelAction::RenameFile => {
                if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Rename Folder…".to_owned()
                } else {
                    "Rename File…".to_owned()
                }
            }
            PanelAction::MoveFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Move {count} Items…")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Move Folder…".to_owned()
                } else {
                    "Move File…".to_owned()
                }
            }
            PanelAction::PasteStackToggle => {
                let in_stack = matches!(
                    &row.action,
                    Action::PasteClipboard { text, .. }
                        if crate::paste_stack::contains(&self.local.paste_stack, text)
                );
                if in_stack {
                    "Remove from Paste Stack".to_owned()
                } else {
                    "Add to Paste Stack".to_owned()
                }
            }
            PanelAction::DuplicateFile => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Duplicate {count} Items")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Duplicate Folder".to_owned()
                } else {
                    "Duplicate File".to_owned()
                }
            }
            PanelAction::CompressZip => {
                let count = self.context_paths(row).len();
                if count > 1 {
                    format!("Compress {count} Items to ZIP")
                } else if matches!(row.action, Action::BrowseFolder { .. }) {
                    "Compress Folder to ZIP".to_owned()
                } else {
                    "Compress File to ZIP".to_owned()
                }
            }
            PanelAction::RecycleFile => {
                let count = self.context_paths(row).len();
                let bin = if cfg!(target_os = "linux") {
                    "Bin"
                } else {
                    "Recycle Bin"
                };
                if count > 1 {
                    format!("Move {count} Items to {bin}")
                } else {
                    format!("Move to {bin}")
                }
            }
            PanelAction::OpenFolder => {
                if matches!(row.action, Action::BrowseFolder { .. }) {
                    if cfg!(target_os = "linux") {
                        "Open in File Manager".to_owned()
                    } else {
                        "Open in Explorer".to_owned()
                    }
                } else {
                    "Open Folder".to_owned()
                }
            }
            PanelAction::CopyOnly => match row.kind {
                RowKind::Clipboard => {
                    if self
                        .with_clip(&row.id, ClipEntry::is_files)
                        .unwrap_or(false)
                    {
                        "Copy Files".to_owned()
                    } else {
                        "Copy".to_owned()
                    }
                }
                RowKind::Snippet => "Copy Snippet".to_owned(),
                RowKind::Emoji => "Copy Emoji".to_owned(),
                RowKind::Calculator => "Copy Result".to_owned(),
                _ => "Copy".to_owned(),
            },
            PanelAction::PastePlainText => "Paste as Plain Text".to_owned(),
            PanelAction::KillProcess => "Kill Process…".to_owned(),
            PanelAction::OpenFileLocation => "Open File Location".to_owned(),
            PanelAction::OpenInTerminal => "Open in Terminal".to_owned(),
            PanelAction::ExcludeFolderFromSearch => {
                if let Some(parent) = self
                    .context_path(row)
                    .and_then(|path| path.parent().map(Path::to_path_buf))
                {
                    let name = parent
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .filter(|n| !n.is_empty())
                        .unwrap_or_else(|| parent.display().to_string());
                    format!("Exclude Folder \"{name}\" from File Search")
                } else {
                    "Exclude Folder from File Search".to_owned()
                }
            }
            PanelAction::OpenExternal => row
                .eval
                .as_ref()
                .and_then(|e| e.external_url())
                .map(|(_, label)| label.to_owned())
                .unwrap_or_else(|| "Open in Browser".to_owned()),
            PanelAction::VolumeMute => match &self.system.audio {
                crate::audio::AudioState::Ready(info) if info.muted => "Unmute".to_owned(),
                _ => "Mute".to_owned(),
            },
            PanelAction::MediaToggle => match &self.system.media {
                state if state.is_playing() => "Pause".to_owned(),
                crate::media::MediaState::Ready(_) => "Play".to_owned(),
                _ => "Play/Pause".to_owned(),
            },
            PanelAction::RunAsAdmin => "Run as Administrator".to_owned(),
            _ => action.label().to_owned(),
        }
    }

    pub fn move_panel(&mut self, delta: isize, tx: &mut Tx) {
        let len = self.overlays.panel_actions.len();
        if len == 0 {
            return;
        }
        self.overlays.panel_selected =
            (self.overlays.panel_selected as isize + delta).rem_euclid(len as isize) as usize;
        tx.scroll_into_view(format!("panel-{}", self.overlays.panel_selected));
    }

    pub fn activate_panel_index(&mut self, index: usize, tx: &mut Tx) {
        if index >= self.overlays.panel_actions.len() {
            return;
        }
        self.overlays.panel_selected = index;
        self.activate_panel(tx);
    }

    pub fn activate_panel(&mut self, tx: &mut Tx) {
        let Some(action) = self
            .overlays
            .panel_actions
            .get(self.overlays.panel_selected)
            .copied()
        else {
            return;
        };
        self.run_panel_action(action, tx);
    }
}
