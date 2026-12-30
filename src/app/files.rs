use super::AppState;
use super::path_contains;
use super::unique_copy_target;
use crate::model::Action;
use crate::model::Modal;
use crate::model::NewEntryKind;
use crate::model::Notice;
use crate::model::ResultRow;
use crate::model::Scope;
use crate::platform::FileWatchRequest;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

impl AppState {
    /// Current folder when the query is a path-browsing directory listing.
    pub(super) fn path_browse_dir(&self) -> Option<PathBuf> {
        if self.search.scope != Scope::All
            || crate::path_browse::is_unc_query(&self.search.query.text)
        {
            return None;
        }
        let parsed = crate::path_browse::parse_path_query(&self.search.query.text)?;
        self.host.path_is_dir(&parsed.path).then_some(parsed.path)
    }

    pub fn is_path_browsing(&self) -> bool {
        self.path_browse_dir().is_some()
    }

    /// Paths targeted by a file/folder Action Panel action: the checked batch when the selected
    /// row is part of a multi-selection, otherwise just the selected row.
    pub(crate) fn context_paths(&self, row: &ResultRow) -> Vec<PathBuf> {
        let single = match &row.action {
            Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
            _ => self.context_path(row),
        };
        let Some(single) = single else {
            return Vec::new();
        };
        if matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) && self
            .files
            .browser
            .multi_selected
            .iter()
            .any(|id| id == &row.id)
        {
            let paths: Vec<PathBuf> = self
                .search
                .results
                .iter()
                .filter(|candidate| {
                    self.files
                        .browser
                        .multi_selected
                        .iter()
                        .any(|id| id == &candidate.id)
                })
                .filter_map(|candidate| match &candidate.action {
                    Action::OpenFile { path } | Action::BrowseFolder { path } => Some(path.clone()),
                    _ => None,
                })
                .collect();
            if !paths.is_empty() {
                return paths;
            }
        }
        vec![single]
    }

    /// Copy-only OS drag payload for a file/folder row. The checked batch is included when the
    /// dragged row is part of the multi-selection, matching the Action Panel's file operations.
    pub(crate) fn file_drag_item(&self, row: &ResultRow) -> Option<rune::DragItem> {
        if !matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) {
            return None;
        }
        let existing: Vec<PathBuf> = self
            .context_paths(row)
            .into_iter()
            .filter(|path| self.host.path_exists(path))
            .collect();
        if existing.is_empty() {
            return None;
        }
        Some(
            existing
                .iter()
                .fold(rune::DragItem::new(), |item, path| item.file(path)),
        )
    }

    /// Drag payload for the highlighted result when it represents a file or folder.
    pub(crate) fn selected_file_drag_item(&self) -> Option<rune::DragItem> {
        self.selected_row().and_then(|row| self.file_drag_item(row))
    }

    pub(super) fn file_context_is_batch(&self, row: &ResultRow) -> bool {
        matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) && self
            .files
            .browser
            .multi_selected
            .iter()
            .any(|id| id == &row.id)
            && self.context_paths(row).len() > 1
    }

    /// Toggle the highlighted file/folder row in the multi-selection set (`Ctrl+Space`).
    pub fn toggle_multi_select(&mut self, tx: &mut Tx) -> bool {
        if self.overlays.modal.is_open()
            || self.overlays.subview.is_some()
            || self.overlays.panel_open
            || !self.is_path_browsing()
        {
            return false;
        }
        let Some(row) = self.selected_row() else {
            return false;
        };
        if !matches!(
            row.action,
            Action::OpenFile { .. } | Action::BrowseFolder { .. }
        ) {
            return false;
        }
        let id = row.id.clone();
        if let Some(pos) = self
            .files
            .browser
            .multi_selected
            .iter()
            .position(|item| item == &id)
        {
            self.files.browser.multi_selected.remove(pos);
        } else {
            self.files.browser.multi_selected.push(id);
        }
        self.refresh_panel_actions();
        let _ = tx;
        true
    }

    /// Navigate the query to a directory listing (keeps the current scope and focus).
    pub fn browse_folder(&mut self, path: &Path, tx: &mut Tx) {
        let text = crate::path_browse::dir_query_like(&self.search.query.text, path);
        let same_query = self.search.query.text.trim() == text.trim();
        if !same_query && crate::path_browse::parse_path_query(&self.search.query.text).is_some() {
            self.files.browser.back.push(self.search.query.text.clone());
            self.files.browser.forward.clear();
        }
        self.set_query_text(&text);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    /// Move the query up to the parent directory of the current path query.
    pub fn browse_parent_folder(&mut self, tx: &mut Tx) -> bool {
        let Some(parent) = self.browse_parent_target() else {
            return false;
        };
        self.browse_folder(&parent, tx);
        true
    }

    /// Walk the path-browser history stack (`forward=false` is Back, `forward=true` is Forward).
    pub fn navigate_path_history(&mut self, forward: bool, tx: &mut Tx) -> bool {
        let target = if forward {
            self.files.browser.forward.pop()
        } else {
            self.files.browser.back.pop()
        };
        let Some(target) = target else {
            return false;
        };
        let current = self.search.query.text.clone();
        if crate::path_browse::parse_path_query(&current).is_some() {
            if forward {
                self.files.browser.back.push(current);
            } else {
                self.files.browser.forward.push(current);
            }
        }
        self.set_query_text(&target);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
        true
    }

    /// Open the New Folder / New File modal for the current path-browser directory.
    pub fn start_create_entry(&mut self, kind: NewEntryKind, tx: &mut Tx) -> bool {
        if self.overlays.modal.is_open() || self.overlays.subview.is_some() {
            return false;
        }
        let Some(parent) = self.path_browse_dir() else {
            return false;
        };
        let name = kind.default_name().to_owned();
        self.overlays.create_draft = TextEdit::new(name.clone());
        self.overlays.create_draft.anchor = 0;
        self.overlays.create_draft.focus = name.len();
        self.overlays.create_draft.focused = true;
        self.overlays.create_error = None;
        self.overlays.panel_open = false;
        self.overlays.context_menu = None;
        self.overlays.notice = None;
        self.overlays.modal = Modal::CreateEntry { parent, kind };
        tx.focus_when_shown("create-input", false);
        true
    }

    pub fn handle_create_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::CreateEntry { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_create_entry(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_create_entry(&mut self, tx: &mut Tx) {
        let Modal::CreateEntry { parent, kind } = self.overlays.modal.clone() else {
            return;
        };
        let name = match crate::path_browse::validate_entry_name(&self.overlays.create_draft.text) {
            Ok(name) => name,
            Err(err) => {
                self.overlays.create_error = Some(err);
                return;
            }
        };
        let target = parent.join(&name);
        if self.host.path_exists(&target) {
            self.overlays.create_error =
                Some(format!("A file or folder named \"{name}\" already exists"));
            return;
        }
        let result = match kind {
            NewEntryKind::Folder => self.host.create_folder(&target),
            NewEntryKind::File => self.host.create_file(&target),
        };
        match result {
            Ok(()) => {
                self.overlays.modal = Modal::None;
                self.overlays.create_error = None;
                self.overlays.notice = Some(Notice::success(format!(
                    "Created {} \"{name}\"",
                    kind.noun()
                )));
                let changes = vec![(target.clone(), Some(target))];
                self.refresh_after_path_changes(&changes, tx);
            }
            Err(err) => {
                self.overlays.create_error =
                    Some(format!("Could not create {}: {err}", kind.noun()));
            }
        }
    }

    pub(super) fn paste_file_clipboard(&mut self, tx: &mut Tx) {
        let Some(clip) = self.files.browser.clipboard.clone() else {
            return;
        };
        let Some(dest) = self.path_browse_dir() else {
            self.overlays.notice = Some(Notice::error("Open a folder path before pasting files"));
            tx.focus("query", false);
            return;
        };
        let mut targets: Vec<(PathBuf, PathBuf)> = Vec::new();
        let mut planned: Vec<PathBuf> = Vec::new();
        for path in &clip.paths {
            if !self.host.path_exists(path) {
                self.overlays.notice = Some(Notice::error(format!(
                    "{} no longer exists",
                    path.display()
                )));
                tx.focus("query", false);
                return;
            }
            let Some(file_name) = path.file_name() else {
                self.overlays.notice =
                    Some(Notice::error(format!("Cannot paste {}", path.display())));
                tx.focus("query", false);
                return;
            };
            if self.host.path_is_dir(path) && path_contains(path, &dest) {
                self.overlays.notice = Some(Notice::error(format!(
                    "Cannot {} \"{}\" into itself",
                    if clip.cut { "move" } else { "copy" },
                    file_name.to_string_lossy()
                )));
                tx.focus("query", false);
                return;
            }
            if clip.cut {
                if path
                    .parent()
                    .is_some_and(|parent| crate::path_browse::same_canonical_path(parent, &dest))
                {
                    self.overlays.notice = Some(Notice::error(format!(
                        "\"{}\" is already in that folder",
                        file_name.to_string_lossy()
                    )));
                    tx.focus("query", false);
                    return;
                }
                let target = dest.join(file_name);
                if self.host.path_exists(&target)
                    || planned
                        .iter()
                        .any(|planned| crate::path_browse::same_path(planned, &target))
                {
                    self.overlays.notice = Some(Notice::error(format!(
                        "A file or folder named \"{}\" already exists in {}",
                        file_name.to_string_lossy(),
                        dest.display()
                    )));
                    tx.focus("query", false);
                    return;
                }
                planned.push(target.clone());
                targets.push((path.clone(), target));
            } else {
                let is_dir = self.host.path_is_dir(path);
                let target =
                    unique_copy_target(self.host.as_ref(), &dest, file_name, is_dir, &planned);
                planned.push(target.clone());
                targets.push((path.clone(), target));
            }
        }
        let mut changes = Vec::new();
        let mut error = None;
        for (source, target) in &targets {
            let result = if clip.cut {
                self.host.move_path(source, target)
            } else {
                self.host.copy_path(source, target)
            };
            match result {
                Ok(()) => {
                    if clip.cut {
                        changes.push((source.clone(), Some(target.clone())));
                    } else {
                        changes.push((target.clone(), Some(target.clone())));
                    }
                }
                Err(err) => {
                    error = Some(err);
                    break;
                }
            }
        }
        if let Some(err) = error {
            self.overlays.notice = Some(Notice::error(format!("Could not paste: {err}")));
            if clip.cut && !changes.is_empty() {
                let moved: Vec<PathBuf> = changes.iter().map(|(old, _)| old.clone()).collect();
                if let Some(clipboard) = self.files.browser.clipboard.as_mut() {
                    clipboard.paths.retain(|path| {
                        !moved
                            .iter()
                            .any(|moved| crate::path_browse::same_path(path, moved))
                    });
                    if clipboard.paths.is_empty() {
                        self.files.browser.clipboard = None;
                    }
                }
            }
            if !changes.is_empty() {
                self.refresh_after_path_changes(&changes, tx);
            } else {
                tx.focus("query", false);
            }
            return;
        }
        let count = targets.len();
        let first_name = targets
            .first()
            .and_then(|(source, target)| {
                if clip.cut {
                    source.file_name()
                } else {
                    target.file_name()
                }
            })
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "item".to_owned());
        if clip.cut {
            self.files.browser.clipboard = None;
        }
        self.files.browser.multi_selected.clear();
        self.overlays.notice = Some(Notice::success(if clip.cut {
            if count == 1 {
                format!("Moved \"{first_name}\" here")
            } else {
                format!("Moved {count} items here")
            }
        } else if count == 1 {
            format!("Pasted \"{first_name}\"")
        } else {
            format!("Pasted {count} items")
        }));
        self.refresh_after_path_changes(&changes, tx);
    }

    /// Recompute after file/folder changes (rename, create, move, paste, recycle), updating the
    /// active path query and file index in one pass.
    pub(super) fn refresh_after_path_changes(
        &mut self,
        changes: &[(PathBuf, Option<PathBuf>)],
        tx: &mut Tx,
    ) {
        self.reset_file_preview();
        if self.settings.file_search && !changes.is_empty() {
            let roots = self.effective_file_roots();
            let options = self.effective_file_scan_options();
            let mut changed = Vec::new();
            for (old_path, new_path) in changes {
                changed.push(old_path.clone());
                if let Some(new_path) = new_path {
                    changed.push(new_path.clone());
                }
            }
            let handled = self.paths.file_index.clone().is_some_and(|cache_path| {
                self.host.apply_file_watch(FileWatchRequest {
                    generation: self.files.index.generation,
                    roots: roots.clone(),
                    options: options.clone(),
                    changed: changed.clone(),
                    cache_path,
                })
            });
            if !handled
                && crate::file_index::apply_path_changes(
                    Arc::make_mut(&mut self.files.index.entries),
                    &roots,
                    &options,
                    &changed,
                )
            {
                self.save_file_index_cache();
            }
        }
        self.files.browser.multi_selected.clear();
        let old_query = self.search.query.text.clone();
        if let Some(parsed) = crate::path_browse::parse_path_query(&old_query)
            && let Some((old_path, new_path)) = changes
                .iter()
                .find(|(old_path, _)| crate::path_browse::same_path(&parsed.path, old_path))
        {
            if let Some(new_path) = new_path {
                let text = crate::path_browse::file_query_like(&old_query, new_path);
                self.set_query_text(&text);
            } else if let Some(parent) = crate::path_browse::parent_dir(old_path) {
                let text = crate::path_browse::dir_query_like(&old_query, &parent);
                self.set_query_text(&text);
            } else {
                self.set_query_text("");
            }
            tx.scroll_to_instant("results-scroll", 0.0, 0.0);
            tx.focus("query", false);
            return;
        }
        if let Some((_, Some(new_path))) = changes.last() {
            self.search.pending_selection =
                Some(crate::model::FileEntry::from_path(new_path.clone()).id());
        }
        self.invalidate_snapshot();
        self.recompute(false);
        tx.focus("query", false);
    }

    /// Recompute after a single file/folder change (kept as a wrapper for rename callers).
    pub(super) fn refresh_after_path_change(
        &mut self,
        old_path: &Path,
        new_path: Option<&Path>,
        tx: &mut Tx,
    ) {
        let change = (old_path.to_path_buf(), new_path.map(Path::to_path_buf));
        self.refresh_after_path_changes(&[change], tx);
    }

    pub fn handle_rename_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::RenameFile { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_rename_file(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_rename_file(&mut self, tx: &mut Tx) {
        let Modal::RenameFile { path, name } = self.overlays.modal.clone() else {
            return;
        };
        let new_name =
            match crate::path_browse::validate_entry_name(&self.overlays.rename_draft.text) {
                Ok(name) => name,
                Err(err) => {
                    self.overlays.rename_error = Some(err);
                    return;
                }
            };
        if new_name == name {
            self.overlays.modal = Modal::None;
            self.overlays.rename_error = None;
            self.overlays.notice = Some(Notice::info("Name unchanged"));
            tx.focus("query", false);
            return;
        }
        let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        else {
            self.overlays.rename_error = Some("Cannot rename this item".to_owned());
            return;
        };
        let new_path = parent.join(&new_name);
        let case_only = name != new_name && name.eq_ignore_ascii_case(&new_name);
        if self.host.path_exists(&new_path) && !case_only {
            self.overlays.rename_error = Some(format!(
                "A file or folder named \"{new_name}\" already exists"
            ));
            return;
        }
        match self.host.rename_path(&path, &new_path) {
            Ok(()) => {
                self.overlays.modal = Modal::None;
                self.overlays.rename_error = None;
                self.overlays.notice = Some(Notice::success(format!("Renamed to \"{new_name}\"")));
                self.refresh_after_path_change(&path, Some(&new_path), tx);
            }
            Err(err) => {
                self.overlays.rename_error = Some(format!("Could not rename: {err}"));
            }
        }
    }

    pub fn handle_move_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if !matches!(self.overlays.modal, Modal::MoveFile { .. }) {
            return false;
        }
        match ev.key {
            Key::Escape => {
                self.cancel_modal(tx);
                true
            }
            Key::Enter => {
                self.confirm_move_path(tx);
                true
            }
            _ => false,
        }
    }

    pub fn confirm_move_path(&mut self, tx: &mut Tx) {
        let Modal::MoveFile { paths, name } = self.overlays.modal.clone() else {
            return;
        };
        let raw = self.overlays.move_draft.text.trim().to_owned();
        if raw.is_empty() {
            self.overlays.move_error = Some("Enter a destination folder path".to_owned());
            return;
        }
        let Some(parsed) = crate::path_browse::parse_path_query(&raw) else {
            self.overlays.move_error =
                Some("Enter an absolute folder path (for example C:\\ or ~\\Documents)".to_owned());
            return;
        };
        let dest = parsed.path;
        if !self.host.path_exists(&dest) {
            self.overlays.move_error = Some(format!("Destination folder does not exist: {raw}"));
            return;
        }
        if !self.host.path_is_dir(&dest) {
            self.overlays.move_error = Some(format!("Destination is not a folder: {raw}"));
            return;
        }
        let mut targets: Vec<(PathBuf, PathBuf)> = Vec::new();
        for path in &paths {
            if self.host.path_is_dir(path) && path_contains(path, &dest) {
                self.overlays.move_error = Some(format!(
                    "Cannot move a folder into itself: {}",
                    path.display()
                ));
                return;
            }
            let Some(file_name) = path.file_name() else {
                self.overlays.move_error = Some("Cannot move this item".to_owned());
                return;
            };
            if path
                .parent()
                .is_some_and(|parent| crate::path_browse::same_canonical_path(parent, &dest))
            {
                self.overlays.move_error = Some(format!(
                    "\"{}\" is already in that folder",
                    file_name.to_string_lossy()
                ));
                return;
            }
            let target = dest.join(file_name);
            if self.host.path_exists(&target) {
                self.overlays.move_error = Some(format!(
                    "A file or folder named \"{}\" already exists in {}",
                    file_name.to_string_lossy(),
                    dest.display()
                ));
                return;
            }
            targets.push((path.clone(), target));
        }
        let mut changes = Vec::new();
        for (path, target) in &targets {
            match self.host.move_path(path, target) {
                Ok(()) => changes.push((path.clone(), Some(target.clone()))),
                Err(err) => {
                    if changes.is_empty() {
                        self.overlays.move_error = Some(format!("Could not move: {err}"));
                    } else {
                        self.overlays.modal = Modal::None;
                        self.overlays.move_error = None;
                        self.overlays.notice = Some(Notice::error(format!(
                            "Moved {} of {} items; could not move {}: {err}",
                            changes.len(),
                            targets.len(),
                            path.display()
                        )));
                        self.refresh_after_path_changes(&changes, tx);
                    }
                    return;
                }
            }
        }
        self.overlays.modal = Modal::None;
        self.overlays.move_error = None;
        let count = changes.len();
        self.overlays.notice = Some(Notice::success(if count == 1 {
            format!("Moved \"{name}\" to {}", dest.display())
        } else {
            format!("Moved {count} items to {}", dest.display())
        }));
        self.refresh_after_path_changes(&changes, tx);
    }

    pub fn confirm_recycle_path(&mut self, tx: &mut Tx) {
        let Modal::ConfirmRecycle { paths, name } = self.overlays.modal.clone() else {
            return;
        };
        self.overlays.modal = Modal::None;
        let mut changes = Vec::new();
        let mut failures = Vec::new();
        for path in &paths {
            match self.host.recycle_path(path) {
                Ok(()) => changes.push((path.clone(), None)),
                Err(err) => failures.push(format!("{}: {err}", path.display())),
            }
        }
        if failures.is_empty() {
            let count = changes.len();
            let bin = if cfg!(target_os = "linux") {
                "Bin"
            } else {
                "Recycle Bin"
            };
            self.overlays.notice = Some(Notice::success(if count == 1 {
                format!("Moved \"{name}\" to the {bin}")
            } else {
                format!("Moved {count} items to the {bin}")
            }));
            self.refresh_after_path_changes(&changes, tx);
        } else {
            let bin = if cfg!(target_os = "linux") {
                "Bin"
            } else {
                "Recycle Bin"
            };
            self.overlays.notice = Some(Notice::error(format!(
                "Could not move \"{name}\" to the {bin}: {}",
                failures.join("; ")
            )));
            if !changes.is_empty() {
                self.refresh_after_path_changes(&changes, tx);
            } else {
                tx.focus("query", false);
            }
        }
    }

    // ---- Captured script commands -----------------------------------------------------------
}
