use super::AppState;
use super::combined_script_output;
use crate::model::HotkeyTarget;
use crate::model::LaunchTarget;
use crate::model::Modal;
use crate::model::NewEntryKind;
use crate::model::Notice;
use crate::model::PanelAction;
use crate::model::SubView;
use crate::platform::AppUninstallRequest;
use crate::platform::HotkeyErrorKind;
use crate::platform::ScriptRunResult;
use crate::platform::UiHost;
use rune::Key;
use rune::KeyEvent;
use rune::Tx;
use runecall_plugin_proto::ui::Toast;
use runecall_plugin_proto::ui::ToastStyle;
use std::path::Path;
use std::path::PathBuf;

pub(crate) fn plugin_notice_from_toast(toast: &Toast) -> Notice {
    match toast.style {
        ToastStyle::Info | ToastStyle::Loading => Notice::info(toast.title.clone()),
        ToastStyle::Success => Notice::success(toast.title.clone()),
        ToastStyle::Error => Notice::error(toast.title.clone()),
    }
}

/// Package family prefix of a packaged app AUMID (`PackageFamilyName!AppId`).
pub(crate) fn packaged_family_prefix(app_id: &str) -> &str {
    app_id.split_once('!').map_or(app_id, |(family, _)| family)
}

pub(crate) fn is_uninstallable_app_target(target: &LaunchTarget) -> bool {
    match target {
        LaunchTarget::Shortcut(path) => !path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("url")),
        LaunchTarget::App { .. } | LaunchTarget::PackagedApp { .. } => true,
        LaunchTarget::Url(_) | LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => false,
    }
}

pub(crate) fn app_uninstall_request(
    name: &str,
    target: &LaunchTarget,
) -> Option<AppUninstallRequest> {
    if !is_uninstallable_app_target(target) {
        return None;
    }
    match target {
        LaunchTarget::Shortcut(path) | LaunchTarget::App { path, .. } => {
            Some(AppUninstallRequest {
                name: name.to_owned(),
                shortcut_path: Some(path.clone()),
                packaged_id: None,
            })
        }
        LaunchTarget::PackagedApp { app_id, .. } => Some(AppUninstallRequest {
            name: name.to_owned(),
            shortcut_path: None,
            packaged_id: Some(app_id.clone()),
        }),
        LaunchTarget::Url(_) | LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => None,
    }
}

/// Map Action Panel direct shortcuts to the matching action when it is available on the row.
pub(crate) fn panel_shortcut_action(ev: &KeyEvent, actions: &[PanelAction]) -> Option<PanelAction> {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    if !ctrl {
        return None;
    }
    let available = |action: PanelAction| actions.contains(&action);
    if ev.key == Key::Enter {
        if ev.mods.alt {
            return None;
        }
        if ev.mods.shift {
            return available(PanelAction::RunAsAdmin)
                .then_some(PanelAction::RunAsAdmin)
                .or_else(|| {
                    available(PanelAction::CopyOcrText).then_some(PanelAction::CopyOcrText)
                });
        }
        if available(PanelAction::CopyOnly) {
            return Some(PanelAction::CopyOnly);
        }
        if available(PanelAction::CopyImage) {
            return Some(PanelAction::CopyImage);
        }
        if available(PanelAction::PreviewFile) {
            return Some(PanelAction::PreviewFile);
        }
        return None;
    }
    if ev.key == Key::Delete && !ev.mods.shift && !ev.mods.alt {
        return available(PanelAction::DeleteClipboard).then_some(PanelAction::DeleteClipboard);
    }
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if t.chars().count() == 1 => t.chars().next()?,
        _ => return None,
    };
    if ev.mods.alt && !ev.mods.shift && ch.eq_ignore_ascii_case(&'n') {
        return available(PanelAction::NewFile).then_some(PanelAction::NewFile);
    }
    if ev.mods.alt || !ev.mods.shift {
        return None;
    }
    let action = match ch.to_ascii_lowercase() {
        'c' => PanelAction::CopyPath,
        'e' => PanelAction::OpenFileLocation,
        't' => PanelAction::OpenInTerminal,
        'p' => PanelAction::TogglePin,
        'h' => PanelAction::ToggleHidden,
        'n' => PanelAction::NewFolder,
        'v' => {
            if available(PanelAction::PasteEmoji) {
                PanelAction::PasteEmoji
            } else if available(PanelAction::PasteFiles) {
                PanelAction::PasteFiles
            } else {
                PanelAction::PastePlainText
            }
        }
        _ => return None,
    };
    available(action).then_some(action)
}

pub(crate) fn script_toast_summary(name: &str, result: &ScriptRunResult) -> (String, String) {
    if result.cancelled {
        return ("Script cancelled".to_owned(), name.to_owned());
    }
    if let Some(error) = &result.error {
        return (format!("{name} failed"), preview_line(error, 70));
    }
    let failed = result.exit_code != Some(0);
    let output = if failed && !result.stderr.is_empty() {
        result.stderr.clone()
    } else {
        combined_script_output(&result.stdout, &result.stderr)
    };
    let preview = output
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| preview_line(line, 70))
        .filter(|line| !line.is_empty())
        .unwrap_or_else(|| {
            if failed {
                "No error output".to_owned()
            } else {
                "Completed".to_owned()
            }
        });
    match result.exit_code {
        Some(0) => (format!("{name} finished"), preview),
        Some(code) => (format!("{name} failed (exit {code})"), preview),
        None => (format!("{name} failed"), preview),
    }
}

pub(crate) fn preview_line(text: &str, max_chars: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= max_chars {
        line
    } else {
        let mut out: String = line.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Convert a Rune `KeyEvent` into canonical lowercase shortcut syntax (e.g. `"ctrl+shift+v"`).
/// Returns `None` for bare non-function keys without a modifier.
pub(crate) fn shortcut_string_from_event(ev: &KeyEvent) -> Option<String> {
    let key_name = match &ev.key {
        Key::Text(t) => match t.as_str() {
            " " => "space".to_owned(),
            s if s.chars().count() == 1 => {
                let ch = s.chars().next()?;
                if ch.is_ascii_graphic() {
                    ch.to_ascii_lowercase().to_string()
                } else {
                    return None;
                }
            }
            _ => return None,
        },
        Key::Command(' ') => "space".to_owned(),
        Key::Command(c) if c.is_ascii_graphic() => c.to_ascii_lowercase().to_string(),
        Key::Function(n) => format!("f{n}"),
        Key::Enter => "enter".to_owned(),
        Key::Tab => "tab".to_owned(),
        Key::Backspace => "backspace".to_owned(),
        Key::Delete => "delete".to_owned(),
        Key::Home => "home".to_owned(),
        Key::End => "end".to_owned(),
        Key::PageUp => "pageup".to_owned(),
        Key::PageDown => "pagedown".to_owned(),
        Key::Up => "up".to_owned(),
        Key::Down => "down".to_owned(),
        Key::Left => "left".to_owned(),
        Key::Right => "right".to_owned(),
        _ => return None,
    };
    let mut parts: Vec<String> = Vec::new();
    if ev.mods.ctrl {
        parts.push("ctrl".to_owned());
    }
    if ev.mods.alt {
        parts.push("alt".to_owned());
    }
    if ev.mods.shift {
        parts.push("shift".to_owned());
    }
    if ev.mods.logo || (cfg!(any(target_os = "macos", target_os = "ios")) && ev.mods.cmd) {
        parts.push("super".to_owned());
    }
    let has_mod = !parts.is_empty();
    let is_fn = matches!(ev.key, Key::Function(_));
    if !has_mod && !is_fn {
        return None;
    }
    parts.push(key_name);
    let chord = parts.join("+");
    chord.parse::<rune::Shortcut>().ok()?;
    Some(chord)
}

pub(crate) fn unique_copy_target(
    host: &dyn UiHost,
    dest: &Path,
    file_name: &std::ffi::OsStr,
    is_dir: bool,
    planned: &[PathBuf],
) -> PathBuf {
    let raw = file_name.to_string_lossy();
    let original = dest.join(file_name);
    if !host.path_exists(&original)
        && !planned
            .iter()
            .any(|planned| crate::path_browse::same_path(planned, &original))
    {
        return original;
    }
    let (stem, ext) = if is_dir {
        (raw.into_owned(), String::new())
    } else {
        match raw.rfind('.') {
            Some(dot) if dot > 0 => (raw[..dot].to_owned(), raw[dot..].to_owned()),
            _ => (raw.into_owned(), String::new()),
        }
    };
    for n in 1..=9999u32 {
        let name = if n == 1 {
            format!("{stem} - Copy{ext}")
        } else {
            format!("{stem} - Copy ({n}){ext}")
        };
        let candidate = dest.join(name);
        if !host.path_exists(&candidate)
            && !planned
                .iter()
                .any(|planned| crate::path_browse::same_path(planned, &candidate))
        {
            return candidate;
        }
    }
    dest.join(format!("{stem} - Copy{ext}"))
}

pub(crate) fn unique_zip_target(host: &dyn UiHost, dir: &Path, stem: &str) -> PathBuf {
    let first = dir.join(format!("{stem}.zip"));
    if !host.path_exists(&first) {
        return first;
    }
    for n in 2..=9999u32 {
        let candidate = dir.join(format!("{stem} ({n}).zip"));
        if !host.path_exists(&candidate) {
            return candidate;
        }
    }
    first
}

pub(crate) fn shortcut_char(ev: &KeyEvent) -> Option<char> {
    match &ev.key {
        Key::Command(c) => Some(*c),
        Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
        _ => None,
    }
}

/// `Ctrl+Shift+N` starts New Folder; `Ctrl+Alt+N` starts New File.
pub(crate) fn new_entry_shortcut(ev: &KeyEvent) -> Option<NewEntryKind> {
    if !(ev.mods.ctrl || ev.mods.cmd) {
        return None;
    }
    let ch = shortcut_char(ev)?;
    if !ch.eq_ignore_ascii_case(&'n') {
        return None;
    }
    if ev.mods.shift && !ev.mods.alt {
        Some(NewEntryKind::Folder)
    } else if ev.mods.alt && !ev.mods.shift {
        Some(NewEntryKind::File)
    } else {
        None
    }
}

pub(crate) fn ctrl_space_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.alt
        && !ev.mods.shift
        && match &ev.key {
            Key::Command(' ') => true,
            Key::Text(t) => t == " ",
            _ => false,
        }
}

pub(crate) fn paste_files_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd)
        && ev.mods.shift
        && !ev.mods.alt
        && shortcut_char(ev).is_some_and(|ch| ch.eq_ignore_ascii_case(&'v'))
}

pub(crate) fn path_contains(parent: &Path, child: &Path) -> bool {
    crate::path_browse::path_contains(parent, child)
}

/// Detect plain `Alt+1` through `Alt+9` across Rune's `Command` and modified-text forms,
/// returning the zero-based result index.
pub(crate) fn alt_result_index(ev: &KeyEvent) -> Option<usize> {
    if !ev.mods.alt || ev.mods.ctrl || ev.mods.cmd || ev.mods.shift || ev.mods.logo {
        return None;
    }
    let ch = match &ev.key {
        Key::Command(c) => *c,
        Key::Text(t) if t.chars().count() == 1 => t.chars().next()?,
        _ => return None,
    };
    match ch {
        '1'..='9' => Some((ch as u8 - b'1') as usize),
        _ => None,
    }
}

/// Detect plain `Ctrl+K`, `Ctrl+N`, `Ctrl+P`, `Ctrl+,` across Rune's `Command` and
/// modified-text forms. Shifted combos are handled by the Action Panel shortcut table.
pub(crate) fn ctrl_char(ev: &KeyEvent) -> Option<char> {
    if !(ev.mods.ctrl || ev.mods.cmd) || ev.mods.alt || ev.mods.shift {
        return None;
    }
    match &ev.key {
        Key::Command(c) => Some(c.to_ascii_lowercase()),
        Key::Text(t) => t.chars().next().map(|c| c.to_ascii_lowercase()),
        _ => None,
    }
}

/// `App::on_close` hook for OS-initiated window close.
pub(crate) fn on_window_closed(s: &mut AppState, _tx: &mut Tx) {
    s.handle_window_closed();
    s.host.schedule_memory_trim();
}

pub(crate) fn contains_ascii_case_insensitive(haystack: &str, needle_lower: &str) -> bool {
    let needle = needle_lower.as_bytes();
    if needle.is_empty() {
        return true;
    }
    haystack
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle))
}

pub(crate) fn cmp_ascii_case_insensitive(left: &str, right: &str) -> std::cmp::Ordering {
    let mut left = left.bytes().map(|byte| byte.to_ascii_lowercase());
    let mut right = right.bytes().map(|byte| byte.to_ascii_lowercase());
    loop {
        match (left.next(), right.next()) {
            (Some(a), Some(b)) => match a.cmp(&b) {
                std::cmp::Ordering::Equal => continue,
                other => return other,
            },
            (None, None) => return std::cmp::Ordering::Equal,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (Some(_), None) => return std::cmp::Ordering::Greater,
        }
    }
}

/// App poll hook used to register global shortcuts once the native event loop is running and to
/// advance the Frutiger Aero `Live<f32>` animation clock while visible and ready.
pub(crate) fn poll_app(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
    const MAX_NOT_RUNNING_ATTEMPTS: u16 = 600;
    let mut changed = false;
    if !s.hotkeys.ready {
        let main_hk = s.settings.hotkey.clone();
        let clip_hk = s.settings.clipboard_hotkey.clone();
        let main_result = s.host.set_hotkey(HotkeyTarget::Main, &main_hk);
        let clip_result =
            (!clip_hk.is_empty()).then(|| s.host.set_hotkey(HotkeyTarget::Clipboard, &clip_hk));
        let not_running = main_result
            .as_ref()
            .err()
            .is_some_and(|err| err.kind == HotkeyErrorKind::NotRunning)
            || clip_result
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .is_some_and(|err| err.kind == HotkeyErrorKind::NotRunning);
        if not_running && s.hotkeys.attempts < MAX_NOT_RUNNING_ATTEMPTS {
            s.hotkeys.attempts = s.hotkeys.attempts.saturating_add(1);
            tx.wake_after(std::time::Duration::from_millis(50));
        } else {
            let mut add_warning = |s: &mut AppState, message: String| {
                eprintln!("runecall: {message}");
                s.add_startup_warning(message);
                changed = true;
            };
            if let Err(err) = main_result {
                add_warning(s, format!("{err}. {}", err.startup_hint()));
            }
            if let Some(Err(err)) = clip_result {
                add_warning(
                    s,
                    format!("Clipboard hotkey: {err}. {}", err.startup_hint()),
                );
            }
            s.hotkeys.ready = true;
            s.sync_entry_hotkeys();
            if !s.hotkeys.issues.is_empty() {
                changed = true;
            }
        }
    }
    if s.boot_tasks_pending {
        if s.visible || s.host.shell_ready() {
            s.start_boot_tasks();
        } else {
            tx.wake_after(std::time::Duration::from_millis(250));
        }
    }
    s.poll_aero_animation(now, tx);
    s.poll_file_scan_progress(now, tx);
    s.poll_onboarding_animation(now, tx);
    if s.poll_search_status(tx) {
        changed = true;
    }
    changed
}

impl AppState {
    /// Start nonessential background work once the desktop shell is ready or the user first
    /// summons Runecall, so an early logon launch does not compete with boot.
    pub fn start_boot_tasks(&mut self) {
        if !self.boot_tasks_pending {
            return;
        }
        self.boot_tasks_pending = false;
        self.start_weather_prewarm();
        self.start_initial_index();
        self.start_file_index();
        self.start_auto_update_check();
        self.start_plugin_auto_update_check();
        self.start_plugin_startup_preload();
    }
}

/// App-level key fallback used when focus is not in the query field.
pub(crate) fn handle_app_key(s: &mut AppState, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !s.visible {
        if s.settings_ui.window_open {
            return s.handle_settings_window_key(ev, tx);
        }
        return false;
    }
    if s.hotkeys.recording.is_some() {
        return s.handle_hotkey_record_key(ev, tx);
    }
    if s.handle_onboarding_key(ev, tx) {
        return true;
    }
    if s.handle_dependency_modal_shortcut(ev, tx) {
        return true;
    }
    if s.handle_patch_notes_key(ev, tx) {
        return true;
    }
    if s.overlays.subview == Some(SubView::Plugin) && s.handle_plugin_key(ev, tx) {
        return true;
    }
    if s.overlays.subview == Some(SubView::Weather) && s.handle_weather_shortcut(ev, tx) {
        return true;
    }
    if ev.key == Key::Escape {
        s.handle_escape(tx);
        return true;
    }
    if s.overlays.panel_open {
        return s.handle_panel_filter_key(ev, tx);
    }
    if s.overlays.context_menu.is_some() {
        return s.handle_context_menu_key(ev, tx);
    }
    if s.overlays.modal == Modal::None
        && s.overlays.subview == Some(SubView::ScreenOcr)
        && (ev.mods.ctrl || ev.mods.cmd)
        && !ev.mods.shift
        && ev.key == Key::Enter
    {
        s.copy_screen_ocr_text(tx);
        return true;
    }
    if s.overlays.modal == Modal::None
        && !s.overlays.panel_open
        && s.overlays.context_menu.is_none()
        && s.overlays.subview == Some(SubView::Plugin)
        && !s.plugin_view_is_form()
    {
        if let Some(text) = plain_text_key(ev) {
            s.search.query.focused = true;
            s.search.query.insert(&text);
            s.on_query_changed(tx);
            tx.focus("query", false);
            return true;
        }
        if plain_edit_key(ev) {
            s.search.query.focused = true;
            let _ = s.search.query.key(ev, None);
            s.on_query_changed(tx);
            tx.focus("query", false);
            return true;
        }
    }
    if s.overlays.modal == Modal::None
        && !s.overlays.panel_open
        && s.overlays.context_menu.is_none()
        && s.overlays.subview.is_some()
    {
        if let Some(text) = plain_text_key(ev) {
            return s.type_to_search_from_subview(&text, tx);
        }
        if plain_edit_key(ev) {
            return s.edit_query_from_subview(ev, tx);
        }
    }
    if s.overlays.modal == Modal::None && ctrl_char(ev) == Some(',') {
        s.toggle_settings(tx);
        return true;
    }
    false
}

pub(crate) fn canonical_usage_id(row_id: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = row_id.strip_prefix("plugin-prompt:") {
        std::borrow::Cow::Owned(format!("plugin:{rest}"))
    } else if let Some(rest) = row_id.strip_prefix("view-prompt:") {
        std::borrow::Cow::Owned(format!("view:{rest}"))
    } else if row_id == "tool:settings" {
        std::borrow::Cow::Borrowed("builtin:settings")
    } else if row_id == "tool:guide" {
        std::borrow::Cow::Borrowed("builtin:guide")
    } else {
        std::borrow::Cow::Borrowed(row_id)
    }
}

pub(crate) fn is_text_edit_shortcut(ev: &KeyEvent) -> bool {
    let ctrl = ev.mods.ctrl || ev.mods.cmd;
    ctrl && !ev.mods.shift
        && !ev.mods.alt
        && matches!(ctrl_char(ev), Some('a' | 'c' | 'v' | 'x' | 'z' | 'y'))
}

pub(crate) fn parse_plugin_shortcut(shortcut: &str) -> Option<(bool, bool, bool, String)> {
    let mut want_ctrl = false;
    let mut want_shift = false;
    let mut want_alt = false;
    let mut key_token: Option<String> = None;
    for raw in shortcut.split('+') {
        let token = raw.trim().to_ascii_lowercase();
        if token.is_empty() {
            continue;
        }
        match token.as_str() {
            "ctrl" | "control" | "cmd" | "command" | "meta" => want_ctrl = true,
            "shift" => want_shift = true,
            "alt" | "option" => want_alt = true,
            _ => {
                if key_token.is_some() {
                    return None;
                }
                key_token = Some(token);
            }
        }
    }
    let token = key_token?;
    let is_fn_key = token.starts_with('f')
        && token.len() >= 2
        && token.len() <= 3
        && token[1..]
            .parse::<u8>()
            .is_ok_and(|n| (1..=12).contains(&n));
    if !want_ctrl && !want_shift && !want_alt && !is_fn_key {
        return None;
    }
    Some((want_ctrl, want_shift, want_alt, token))
}

pub(crate) fn plugin_shortcut_matches_chord(shortcut: &str, chord: &str) -> bool {
    let Some(left) = parse_plugin_shortcut(shortcut) else {
        return false;
    };
    let Some(right) = parse_plugin_shortcut(chord) else {
        return false;
    };
    left == right
}

pub(crate) fn plugin_shortcut_matches(shortcut: &str, ev: &KeyEvent) -> bool {
    let Some((want_ctrl, want_shift, want_alt, token)) = parse_plugin_shortcut(shortcut) else {
        return false;
    };
    let has_ctrl = ev.mods.ctrl || ev.mods.cmd;
    if has_ctrl != want_ctrl || ev.mods.shift != want_shift || ev.mods.alt != want_alt {
        return false;
    }
    match token.as_str() {
        "enter" | "return" => ev.key == Key::Enter,
        "tab" => ev.key == Key::Tab,
        "space" => matches!(&ev.key, Key::Text(t) if t == " ") || ev.key == Key::Command(' '),
        "backspace" => ev.key == Key::Backspace,
        "delete" | "del" => ev.key == Key::Delete,
        "escape" | "esc" => ev.key == Key::Escape,
        "up" => ev.key == Key::Up,
        "down" => ev.key == Key::Down,
        "left" => ev.key == Key::Left,
        "right" => ev.key == Key::Right,
        "home" => ev.key == Key::Home,
        "end" => ev.key == Key::End,
        "pageup" => ev.key == Key::PageUp,
        "pagedown" => ev.key == Key::PageDown,
        "f1" => ev.key == Key::Function(1),
        "f2" => ev.key == Key::Function(2),
        "f3" => ev.key == Key::Function(3),
        "f4" => ev.key == Key::Function(4),
        "f5" => ev.key == Key::Function(5),
        "f6" => ev.key == Key::Function(6),
        "f7" => ev.key == Key::Function(7),
        "f8" => ev.key == Key::Function(8),
        "f9" => ev.key == Key::Function(9),
        "f10" => ev.key == Key::Function(10),
        "f11" => ev.key == Key::Function(11),
        "f12" => ev.key == Key::Function(12),
        s if s.len() == 1 => {
            let expected = s.as_bytes()[0].to_ascii_lowercase();
            match &ev.key {
                Key::Command(ch) => ch.is_ascii() && (*ch as u8).to_ascii_lowercase() == expected,
                Key::Text(text) if text.len() == 1 => {
                    text.as_bytes()[0].to_ascii_lowercase() == expected
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// `Ctrl+Tab` / `Ctrl+Shift+Tab` for cycling Settings tabs.
pub(crate) fn ctrl_tab_shortcut(ev: &KeyEvent) -> bool {
    (ev.mods.ctrl || ev.mods.cmd) && !ev.mods.alt && ev.key == Key::Tab
}

/// Backspace/Delete that should resume search and edit the query from a non-text subview control.
pub(crate) fn plain_edit_key(ev: &KeyEvent) -> bool {
    !ev.mods.ctrl && !ev.mods.cmd && !ev.mods.alt && matches!(ev.key, Key::Backspace | Key::Delete)
}

/// Printable text that should resume search when typed on a non-text subview control.
pub(crate) fn plain_text_key(ev: &KeyEvent) -> Option<String> {
    if ev.mods.ctrl || ev.mods.cmd || ev.mods.alt {
        return None;
    }
    let text = match &ev.key {
        Key::Text(text) => text.clone(),
        Key::Command(ch) if !ch.is_control() => ch.to_string(),
        _ => return None,
    };
    if text.is_empty() || text.chars().all(char::is_whitespace) {
        return None;
    }
    Some(text)
}

pub(crate) fn hotkey_record_key(target: &HotkeyTarget) -> String {
    match target {
        HotkeyTarget::Main => "hotkey-main-record".to_owned(),
        HotkeyTarget::Clipboard => "hotkey-clipboard-record".to_owned(),
        HotkeyTarget::Entry(id) => {
            format!("{}-record", crate::model::entry_hotkey_key(id))
        }
    }
}
