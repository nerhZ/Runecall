//! In-memory host for deterministic state and Rune runtime tests.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use rune::Tx;

use crate::model::{LaunchTarget, WindowEntry};
use crate::platform::{ClipboardCommand, UiHost};

#[derive(Default)]
struct FakeHostInner {
    visible: Cell<bool>,
    entrance_requests: Cell<u32>,
    quit_requested: Cell<bool>,
    launches: RefCell<Vec<LaunchTarget>>,
    copied: RefCell<Vec<String>>,
    focused_windows: RefCell<Vec<isize>>,
    clipboard_commands: RefCell<Vec<ClipboardCommand>>,
    tray_syncs: RefCell<Vec<bool>>,
    opened_editors: RefCell<Vec<String>>,
    opened_folders: RefCell<Vec<String>>,
    windows: RefCell<Vec<WindowEntry>>,
    launch_error: RefCell<Option<String>>,
    copy_error: RefCell<Option<String>>,
    focus_error: RefCell<Option<String>>,
    editor_error: RefCell<Option<String>>,
    folder_error: RefCell<Option<String>>,
    refresh_apps_calls: Cell<u32>,
    defer_entrance: Cell<bool>,
}

/// Shared handle around recorded host calls. Cloning keeps pointing at the same log.
#[derive(Clone, Default)]
pub struct FakeHost {
    inner: Rc<FakeHostInner>,
}

#[allow(dead_code)]
impl FakeHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Mimic the real host's deferred entrance so tests can inspect the transparent first frame.
    pub fn set_defer_entrance(&self, deferred: bool) {
        self.inner.defer_entrance.set(deferred);
    }

    pub fn with_windows(windows: Vec<WindowEntry>) -> Self {
        let host = Self::new();
        host.set_windows(windows);
        host
    }

    pub fn set_windows(&self, windows: Vec<WindowEntry>) {
        *self.inner.windows.borrow_mut() = windows;
    }

    pub fn set_launch_error(&self, message: Option<&str>) {
        *self.inner.launch_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_copy_error(&self, message: Option<&str>) {
        *self.inner.copy_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_focus_error(&self, message: Option<&str>) {
        *self.inner.focus_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_editor_error(&self, message: Option<&str>) {
        *self.inner.editor_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn set_folder_error(&self, message: Option<&str>) {
        *self.inner.folder_error.borrow_mut() = message.map(str::to_owned);
    }

    pub fn is_visible(&self) -> bool {
        self.inner.visible.get()
    }

    pub fn entrance_requests(&self) -> u32 {
        self.inner.entrance_requests.get()
    }

    pub fn quit_requested(&self) -> bool {
        self.inner.quit_requested.get()
    }

    pub fn launches(&self) -> Vec<LaunchTarget> {
        self.inner.launches.borrow().clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.inner.copied.borrow().clone()
    }

    pub fn focused_windows(&self) -> Vec<isize> {
        self.inner.focused_windows.borrow().clone()
    }

    pub fn clipboard_commands(&self) -> Vec<ClipboardCommand> {
        self.inner.clipboard_commands.borrow().clone()
    }

    pub fn tray_syncs(&self) -> Vec<bool> {
        self.inner.tray_syncs.borrow().clone()
    }

    pub fn opened_editors(&self) -> Vec<String> {
        self.inner.opened_editors.borrow().clone()
    }

    pub fn opened_folders(&self) -> Vec<String> {
        self.inner.opened_folders.borrow().clone()
    }

    pub fn refresh_apps_calls(&self) -> u32 {
        self.inner.refresh_apps_calls.get()
    }
}

impl UiHost for FakeHost {
    fn set_visible(&self, visible: bool, tx: &mut Tx) {
        self.inner.visible.set(visible);
        if visible {
            tx.focus_when_shown("query", false);
        }
    }

    fn queue_entrance(&self) -> bool {
        self.inner
            .entrance_requests
            .set(self.inner.entrance_requests.get() + 1);
        self.inner.defer_entrance.get()
    }

    fn quit(&self) {
        self.inner.quit_requested.set(true);
    }

    fn launch(&self, target: &LaunchTarget) -> Result<(), String> {
        if let Some(message) = self.inner.launch_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.launches.borrow_mut().push(target.clone());
        Ok(())
    }

    fn focus_window(&self, hwnd: isize) -> Result<(), String> {
        if let Some(message) = self.inner.focus_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.focused_windows.borrow_mut().push(hwnd);
        Ok(())
    }

    fn copy_text(&self, text: &str) -> Result<(), String> {
        if let Some(message) = self.inner.copy_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner.copied.borrow_mut().push(text.to_owned());
        Ok(())
    }

    fn open_in_editor(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.editor_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_editors
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn open_folder(&self, path: &Path) -> Result<(), String> {
        if let Some(message) = self.inner.folder_error.borrow().as_ref() {
            return Err(message.clone());
        }
        self.inner
            .opened_folders
            .borrow_mut()
            .push(path.display().to_string());
        Ok(())
    }

    fn clipboard_command(&self, command: ClipboardCommand) {
        self.inner.clipboard_commands.borrow_mut().push(command);
    }

    fn sync_tray(&self, paused: bool) {
        self.inner.tray_syncs.borrow_mut().push(paused);
    }

    fn list_windows(&self) -> Vec<WindowEntry> {
        self.inner.windows.borrow().clone()
    }

    fn refresh_apps(&self) {
        self.inner
            .refresh_apps_calls
            .set(self.inner.refresh_apps_calls.get() + 1);
    }
}
