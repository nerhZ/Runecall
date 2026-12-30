use super::*;

pub(super) struct BuiltinCandidate {
    pub(super) id: String,
    pub(super) row: ResultRow,
    pub(super) action: BuiltinAction,
    pub(super) keywords: &'static [&'static str],
    pub(super) top_triggers: &'static [(&'static str, usize)],
    pub(super) alias: Option<&'static str>,
}

pub(super) fn os_text(linux: &'static str, windows: &'static str) -> &'static str {
    if cfg!(target_os = "linux") {
        linux
    } else {
        windows
    }
}

pub(super) fn system_builtin(
    action: SystemAction,
    subtitle: &str,
    keywords: &'static [&'static str],
    top_triggers: &'static [(&'static str, usize)],
) -> BuiltinCandidate {
    // Keep existing built-in IDs stable when a control's display label is localised.
    let id_source = match action {
        SystemAction::MaximizeWindow => "Window: Maximize",
        SystemAction::CenterWindow => "Window: Center",
        SystemAction::EmptyRecycleBin => "Empty Recycle Bin…",
        SystemAction::WindowsUpdate => "Windows Update",
        _ => action.title(),
    };
    let id = format!(
        "builtin:sys:{}",
        id_source
            .to_ascii_lowercase()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-")
            .trim_matches('-')
    );
    BuiltinCandidate {
        id: id.clone(),
        row: ResultRow::new(
            id,
            RowKind::Action,
            action.title(),
            subtitle,
            Action::Builtin(BuiltinAction::System(action)),
        ),
        action: BuiltinAction::System(action),
        keywords,
        top_triggers,
        alias: None,
    }
}

/// Count visible built-in system commands (excluding hidden IDs).
#[cfg(test)]
pub fn system_command_count(paused: bool, has_clips: bool, hidden: &[String]) -> usize {
    builtin_candidates(paused, has_clips)
        .iter()
        .filter(|b| !hidden.iter().any(|h| h == &b.id))
        .count()
}

pub(super) struct BuiltinTables {
    unpaused_with_clips: Vec<BuiltinCandidate>,
    unpaused_without_clips: Vec<BuiltinCandidate>,
    paused_with_clips: Vec<BuiltinCandidate>,
    paused_without_clips: Vec<BuiltinCandidate>,
}

/// Built-in command rows are static strings, so build each paused/clipboard variant once and
/// hand out a shared slice instead of allocating dozens of rows on every search or frame.
pub(super) fn builtin_candidates(paused: bool, has_clips: bool) -> &'static [BuiltinCandidate] {
    static TABLES: OnceLock<BuiltinTables> = OnceLock::new();
    let tables = TABLES.get_or_init(|| BuiltinTables {
        unpaused_with_clips: build_builtin_candidates(false, true),
        unpaused_without_clips: build_builtin_candidates(false, false),
        paused_with_clips: build_builtin_candidates(true, true),
        paused_without_clips: build_builtin_candidates(true, false),
    });
    match (paused, has_clips) {
        (false, true) => &tables.unpaused_with_clips,
        (false, false) => &tables.unpaused_without_clips,
        (true, true) => &tables.paused_with_clips,
        (true, false) => &tables.paused_without_clips,
    }
}

pub(super) fn build_builtin_candidates(paused: bool, has_clips: bool) -> Vec<BuiltinCandidate> {
    let mut out = Vec::new();
    out.push(BuiltinCandidate {
        id: "builtin:scope-clipboard".into(),
        row: ResultRow::new(
            "builtin:scope-clipboard",
            RowKind::Action,
            "Open Clipboard History",
            "Browse, filter, and paste copied items",
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Clipboard)),
        ),
        action: BuiltinAction::SwitchScope(Scope::Clipboard),
        keywords: &["clipboard", "history", "cb", "clip", "paste", "copies"],
        top_triggers: &[],
        alias: Some("cb"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:scope-windows".into(),
        row: ResultRow::new(
            "builtin:scope-windows",
            RowKind::Action,
            "Open Window Switcher",
            "Switch between open desktop windows",
            Action::Builtin(BuiltinAction::SwitchScope(Scope::Windows)),
        ),
        action: BuiltinAction::SwitchScope(Scope::Windows),
        keywords: &["windows", "switch", "win", "open"],
        top_triggers: &[],
        alias: Some("win"),
    });
    out.extend([
        system_builtin(
            SystemAction::LockScreen,
            os_text("Lock this session", "Lock this Windows session"),
            &["lock", "screen", "win+l", "security", "system", "sys"],
            &[("lock", 4), ("lock screen", 4)],
        ),
        system_builtin(
            SystemAction::Sleep,
            "Put the PC to sleep",
            &["sleep", "suspend", "power", "system", "sys"],
            &[("sleep", 4)],
        ),
        system_builtin(
            SystemAction::Restart,
            os_text(
                "Restart the computer (confirmation required)",
                "Restart Windows (confirmation required)",
            ),
            &["restart", "reboot", "power", "system", "sys"],
            &[("restart", 4), ("reboot", 4)],
        ),
        system_builtin(
            SystemAction::ShutDown,
            os_text(
                "Shut down the computer (confirmation required)",
                "Shut down Windows (confirmation required)",
            ),
            &["shutdown", "shut", "down", "power", "off", "system", "sys"],
            &[("shutdown", 4), ("shut down", 6)],
        ),
        system_builtin(
            SystemAction::EmptyRecycleBin,
            os_text(
                "Permanently delete items in the Bin",
                "Permanently delete items in the Recycle Bin",
            ),
            &[
                "empty",
                "empty bin",
                "empty recycle bin",
                "recycle",
                "bin",
                "trash",
                "clean",
                "system",
                "sys",
            ],
            &[
                ("empty bin", 7),
                ("empty recycle bin", 7),
                ("recycle bin", 4),
            ],
        ),
        system_builtin(
            SystemAction::ToggleDarkMode,
            os_text(
                "Switch the desktop colour scheme",
                "Switch Windows app and system theme",
            ),
            &[
                "dark",
                "light",
                "mode",
                "theme",
                "appearance",
                "system",
                "sys",
            ],
            &[("dark mode", 6), ("light mode", 7)],
        ),
        system_builtin(
            SystemAction::ToggleMute,
            "Toggle system audio mute",
            &[
                "mute", "unmute", "audio", "sound", "volume", "system", "sys",
            ],
            &[("mute", 4), ("unmute", 4)],
        ),
        system_builtin(
            SystemAction::ToggleKeepAwake,
            "Prevent sleep and display timeout until toggled off",
            &[
                "keep",
                "awake",
                "keep awake",
                "caffeine",
                "sleep",
                "prevent",
                "presentation",
                "system",
                "sys",
            ],
            &[("keep awake", 6), ("caffeine", 4)],
        ),
        system_builtin(
            SystemAction::Hibernate,
            os_text(
                "Hibernate the computer (confirmation required)",
                "Hibernate Windows (confirmation required)",
            ),
            &["hibernate", "power", "sleep", "system", "sys"],
            &[("hibernate", 4)],
        ),
        system_builtin(
            SystemAction::SignOut,
            os_text(
                "Sign out (confirmation required)",
                "Sign out of Windows (confirmation required)",
            ),
            &[
                "sign", "out", "sign out", "logoff", "logout", "account", "system", "sys",
            ],
            &[("sign out", 6), ("logoff", 4), ("logout", 4)],
        ),
        system_builtin(
            SystemAction::FlushDns,
            os_text(
                "Flush the DNS cache in the background",
                "Run ipconfig /flushdns in the background",
            ),
            &[
                "dns", "flush", "network", "cache", "ipconfig", "system", "sys",
            ],
            &[("flush dns", 4)],
        ),
        system_builtin(
            SystemAction::CopyLocalIp,
            "Copy your primary local IPv4 address",
            &["ip", "address", "local", "ipv4", "network", "copy", "sys"],
            &[("copy local ip", 7)],
        ),
        system_builtin(
            SystemAction::DisplaySettings,
            os_text("Open Display Settings", "Open Windows Display Settings"),
            &[
                "display",
                "monitor",
                "resolution",
                "brightness",
                "settings",
                "sys",
            ],
            &[("display settings", 9)],
        ),
        system_builtin(
            SystemAction::SoundSettings,
            os_text("Open Sound Settings", "Open Windows Sound Settings"),
            &["sound", "audio", "speaker", "microphone", "settings", "sys"],
            &[("sound settings", 7)],
        ),
        system_builtin(
            SystemAction::NetworkSettings,
            os_text("Open Network Settings", "Open Windows Network Settings"),
            &["network", "wifi", "ethernet", "internet", "settings", "sys"],
            &[("network settings", 9)],
        ),
        system_builtin(
            SystemAction::BluetoothSettings,
            os_text("Open Bluetooth Settings", "Open Windows Bluetooth Settings"),
            &["bluetooth", "devices", "headphones", "settings", "sys"],
            &[("bluetooth settings", 11)],
        ),
        system_builtin(
            SystemAction::WindowsUpdate,
            os_text("Open System Updates", "Open Windows Update"),
            &["windows", "windows update", "system updates", "sys"],
            &[
                ("windows update", 9),
                ("system updates", 8),
                ("system update", 8),
            ],
        ),
        system_builtin(
            SystemAction::SnapLeft,
            "Tile the active window to the left half",
            &[
                "snap",
                "tile",
                "left",
                "half",
                "snap left",
                "left half",
                "window",
                "manage",
                "sys",
            ],
            &[("snap left", 6)],
        ),
        system_builtin(
            SystemAction::SnapRight,
            "Tile the active window to the right half",
            &[
                "snap",
                "tile",
                "right",
                "half",
                "snap right",
                "right half",
                "window",
                "manage",
                "sys",
            ],
            &[("snap right", 6)],
        ),
        system_builtin(
            SystemAction::SnapTop,
            "Tile the active window to the top half",
            &[
                "snap", "tile", "top", "half", "snap top", "top half", "window", "manage", "sys",
            ],
            &[("snap top", 6)],
        ),
        system_builtin(
            SystemAction::SnapBottom,
            "Tile the active window to the bottom half",
            &[
                "snap",
                "tile",
                "bottom",
                "half",
                "snap bottom",
                "bottom half",
                "window",
                "manage",
                "sys",
            ],
            &[("snap bottom", 6)],
        ),
        system_builtin(
            SystemAction::SnapTopLeft,
            "Tile the active window to the top left quarter",
            &[
                "snap",
                "tile",
                "top",
                "left",
                "top left",
                "corner",
                "quarter",
                "snap top left",
                "top left quarter",
                "window",
                "manage",
                "sys",
            ],
            &[("snap top left", 10)],
        ),
        system_builtin(
            SystemAction::SnapTopRight,
            "Tile the active window to the top right quarter",
            &[
                "snap",
                "tile",
                "top",
                "right",
                "top right",
                "corner",
                "quarter",
                "snap top right",
                "top right quarter",
                "window",
                "manage",
                "sys",
            ],
            &[("snap top right", 10)],
        ),
        system_builtin(
            SystemAction::SnapBottomLeft,
            "Tile the active window to the bottom left quarter",
            &[
                "snap",
                "tile",
                "bottom",
                "left",
                "bottom left",
                "corner",
                "quarter",
                "snap bottom left",
                "bottom left quarter",
                "window",
                "manage",
                "sys",
            ],
            &[("snap bottom left", 13)],
        ),
        system_builtin(
            SystemAction::SnapBottomRight,
            "Tile the active window to the bottom right quarter",
            &[
                "snap",
                "tile",
                "bottom",
                "right",
                "bottom right",
                "corner",
                "quarter",
                "snap bottom right",
                "bottom right quarter",
                "window",
                "manage",
                "sys",
            ],
            &[("snap bottom right", 13)],
        ),
        system_builtin(
            SystemAction::SnapLeftThird,
            "Tile the active window to the left third",
            &[
                "snap",
                "tile",
                "left",
                "third",
                "left third",
                "snap left third",
                "window",
                "manage",
                "sys",
            ],
            &[("snap left third", 11)],
        ),
        system_builtin(
            SystemAction::SnapCenterThird,
            "Tile the active window to the centre third",
            &[
                "snap",
                "tile",
                "third",
                "center third",
                "centre third",
                "middle third",
                "snap center third",
                "window",
                "manage",
                "sys",
            ],
            &[("snap center third", 11), ("snap centre third", 11)],
        ),
        system_builtin(
            SystemAction::SnapRightThird,
            "Tile the active window to the right third",
            &[
                "snap",
                "tile",
                "right",
                "third",
                "right third",
                "snap right third",
                "window",
                "manage",
                "sys",
            ],
            &[("snap right third", 12)],
        ),
        system_builtin(
            SystemAction::MaximizeWindow,
            "Maximise the active window",
            &[
                "maximize", "maximise", "full", "window", "manage", "snap", "sys",
            ],
            &[("maximize", 4), ("maximise", 4)],
        ),
        system_builtin(
            SystemAction::CenterWindow,
            "Centre and size the active window",
            &[
                "center", "centre", "middle", "window", "manage", "snap", "sys",
            ],
            &[("center window", 8), ("centre window", 8)],
        ),
        system_builtin(
            SystemAction::ToggleAlwaysOnTop,
            "Keep the active window above other windows",
            &[
                "always",
                "on",
                "top",
                "always on top",
                "alwaysontop",
                "topmost",
                "pin",
                "float",
                "window",
                "manage",
                "sys",
            ],
            &[("always on top", 4), ("alwaysontop", 6), ("topmost", 4)],
        ),
        system_builtin(
            SystemAction::NextDisplay,
            "Move active window to the next monitor",
            &[
                "next", "display", "monitor", "screen", "window", "move", "sys",
            ],
            &[("next display", 6)],
        ),
        system_builtin(
            SystemAction::PreviousDisplay,
            "Move active window to the previous monitor",
            &[
                "previous", "prev", "display", "monitor", "screen", "window", "move", "sys",
            ],
            &[("previous display", 10), ("prev display", 6)],
        ),
    ]);
    let toggle = if paused {
        BuiltinCandidate {
            id: "builtin:toggle-clipboard".into(),
            row: ResultRow::new(
                "builtin:toggle-clipboard",
                RowKind::Action,
                "Resume clipboard history",
                "Clipboard history is paused",
                Action::Builtin(BuiltinAction::ToggleClipboard),
            ),
            action: BuiltinAction::ToggleClipboard,
            keywords: &[
                "clipboard",
                "history",
                "resume",
                "start",
                "record",
                "capture",
                "unpause",
            ],
            top_triggers: &[("resume clipboard", 8), ("resume clipboard history", 8)],
            alias: None,
        }
    } else {
        BuiltinCandidate {
            id: "builtin:toggle-clipboard".into(),
            row: ResultRow::new(
                "builtin:toggle-clipboard",
                RowKind::Action,
                "Pause clipboard history",
                "Stop recording new clipboard text",
                Action::Builtin(BuiltinAction::ToggleClipboard),
            ),
            action: BuiltinAction::ToggleClipboard,
            keywords: &["clipboard", "history", "pause", "stop", "record", "privacy"],
            top_triggers: &[("pause clipboard", 7), ("pause clipboard history", 7)],
            alias: None,
        }
    };
    out.push(toggle);
    out.push(BuiltinCandidate {
        id: "builtin:paste-stack-next".into(),
        row: ResultRow::new(
            "builtin:paste-stack-next",
            RowKind::Action,
            "Paste Next from Stack",
            "Paste the next stacked clip and remove it",
            Action::Builtin(BuiltinAction::PasteStackNext),
        ),
        action: BuiltinAction::PasteStackNext,
        keywords: &["paste", "stack", "queue", "next", "sequential", "clipboard"],
        top_triggers: &[("paste stack", 7), ("paste next from stack", 7)],
        alias: None,
    });
    if has_clips {
        out.push(BuiltinCandidate {
            id: "builtin:clear-clipboard".into(),
            row: ResultRow::new(
                "builtin:clear-clipboard",
                RowKind::Action,
                "Clear clipboard history…",
                "Remove all saved clipboard entries",
                Action::Builtin(BuiltinAction::ClearClipboard),
            ),
            action: BuiltinAction::ClearClipboard,
            keywords: &[
                "clipboard",
                "history",
                "clear",
                "delete",
                "wipe",
                "forget",
                "remove",
            ],
            top_triggers: &[("clear clipboard", 7), ("clear clipboard history", 7)],
            alias: None,
        });
    }
    out.push(BuiltinCandidate {
        id: "builtin:settings".into(),
        row: ResultRow::new(
            "builtin:settings",
            RowKind::Action,
            "Settings & Diagnostics",
            "Indexes, clipboard totals, hotkey and config paths",
            Action::Builtin(BuiltinAction::OpenSettings),
        ),
        action: BuiltinAction::OpenSettings,
        keywords: &[
            "settings",
            "diagnostics",
            "stats",
            "index",
            "about",
            "preferences",
            "hidden",
            "pinned",
        ],
        top_triggers: &[("settings", 4), ("diagnostics", 4), ("preferences", 4)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:appearance".into(),
        row: ResultRow::new(
            "builtin:appearance",
            RowKind::Action,
            "Open Appearance",
            "Themes, panel opacity, font scale, and Acrylic",
            Action::Builtin(BuiltinAction::OpenAppearance),
        ),
        action: BuiltinAction::OpenAppearance,
        keywords: &[
            "appearance",
            "appearance settings",
            "appearancesettings",
            "theme",
            "themes",
            "theme settings",
            "themesettings",
            "look and feel",
            "lookandfeel",
            "customize",
            "customise",
            "style",
            "styling",
        ],
        top_triggers: &[
            ("appearance", 4),
            ("appearance settings", 12),
            ("appearancesettings", 11),
            ("theme", 4),
            ("themes", 4),
            ("theme settings", 7),
            ("themesettings", 7),
            ("look and feel", 6),
            ("lookandfeel", 6),
            ("style", 4),
            ("styling", 4),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:hotkeys".into(),
        row: ResultRow::new(
            "builtin:hotkeys",
            RowKind::Action,
            "Open Hotkeys",
            "Manage global hotkeys for Runecall, commands, quicklinks, and snippets",
            Action::Builtin(BuiltinAction::OpenHotkeys),
        ),
        action: BuiltinAction::OpenHotkeys,
        keywords: &[
            "hotkeys",
            "global hotkeys",
            "globalhotkeys",
            "keybindings",
            "key bindings",
            "bindings",
            "shortcuts",
            "keyboard shortcuts",
        ],
        top_triggers: &[
            ("hotkeys", 4),
            ("global hotkeys", 8),
            ("globalhotkeys", 8),
            ("keybindings", 4),
            ("key bindings", 5),
            ("bindings", 4),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:plugins".into(),
        row: ResultRow::new(
            "builtin:plugins",
            RowKind::Action,
            "Open Plugins",
            "Manage installed plugins, aliases, hotkeys, and browse the Marketplace",
            Action::Builtin(BuiltinAction::OpenPlugins),
        ),
        action: BuiltinAction::OpenPlugins,
        keywords: &[
            "plugin",
            "plugins",
            "marketplace",
            "plugin marketplace",
            "extensions",
            "plugin settings",
        ],
        top_triggers: &[
            ("plugin", 4),
            ("plugins", 4),
            ("marketplace", 5),
            ("plugin marketplace", 8),
            ("pluginmarketplace", 8),
            ("extensions", 4),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:guide".into(),
        row: ResultRow::new(
            "builtin:guide",
            RowKind::Action,
            "Open Guide",
            "Keyboard shortcuts, commands, and how-to (Ctrl+/)",
            Action::Builtin(BuiltinAction::OpenGuide),
        ),
        action: BuiltinAction::OpenGuide,
        keywords: &[
            "help",
            "?",
            "guide",
            "docs",
            "documentation",
            "manual",
            "tutorial",
            "shortcuts",
            "keyboard shortcuts",
            "keyboardshortcuts",
            "how to",
            "howto",
            "how do i",
            "howdoi",
            "faq",
            "reference",
            "tips",
            "using runecall",
        ],
        top_triggers: &[
            ("help", 3),
            ("?", 1),
            ("guide", 3),
            ("docs", 3),
            ("documentation", 4),
            ("manual", 4),
            ("tutorial", 3),
            ("shortcuts", 5),
            ("keyboard shortcuts", 10),
            ("keyboardshortcuts", 10),
            ("how to", 5),
            ("howto", 5),
            ("how do i", 5),
            ("howdoi", 5),
            ("faq", 3),
            ("reference", 4),
            ("tips", 4),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:check-for-updates".into(),
        row: ResultRow::new(
            "builtin:check-for-updates",
            RowKind::Action,
            "Check for Updates",
            "Check Runecall and verified plugins for updates",
            Action::Builtin(BuiltinAction::CheckForUpdates),
        ),
        action: BuiltinAction::CheckForUpdates,
        keywords: &[
            "update",
            "updates",
            "check for updates",
            "check updates",
            "app update",
            "runecall update",
        ],
        top_triggers: &[
            ("update", 3),
            ("updates", 3),
            ("check for updates", 7),
            ("check updates", 7),
            ("app update", 5),
            ("runecall update", 10),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:patch-notes".into(),
        row: ResultRow::new(
            "builtin:patch-notes",
            RowKind::Action,
            "Open Patch Notes",
            "What's new, release notes, and recent changes",
            Action::Builtin(BuiltinAction::OpenPatchNotes),
        ),
        action: BuiltinAction::OpenPatchNotes,
        keywords: &[
            "patch notes",
            "patchnotes",
            "what's new",
            "whats new",
            "whatsnew",
            "what is new",
            "changelog",
            "release notes",
            "releasenotes",
            "what's changed",
        ],
        top_triggers: &[
            ("patch notes", 4),
            ("patchnotes", 4),
            ("whats new", 5),
            ("whatsnew", 5),
            ("what is new", 6),
            ("whatisnew", 6),
            ("changelog", 4),
            ("release notes", 5),
            ("releasenotes", 5),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:public-ip".into(),
        row: ResultRow::new(
            "builtin:public-ip",
            RowKind::Action,
            "My IP",
            "Look up your public IP address (also public ip)",
            Action::Builtin(BuiltinAction::PublicIp),
        ),
        action: BuiltinAction::PublicIp,
        keywords: &[
            "my ip",
            "public ip",
            "what is my ip",
            "my public ip",
            "ip address",
            "external ip",
            "internet",
            "network",
        ],
        top_triggers: &[
            ("my ip", 4),
            ("public ip", 8),
            ("what is my ip", 9),
            ("my public ip", 5),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:timer".into(),
        row: ResultRow::new(
            "builtin:timer",
            RowKind::Action,
            "Timer",
            "Start a countdown - type timer 15m tea",
            Action::Builtin(BuiltinAction::Timer),
        ),
        action: BuiltinAction::Timer,
        keywords: &["timer", "countdown", "alarm", "minutes", "hours"],
        top_triggers: &[("timer", 5)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:stopwatch".into(),
        row: ResultRow::new(
            "builtin:stopwatch",
            RowKind::Action,
            "Stopwatch",
            "Start counting elapsed time",
            Action::Builtin(BuiltinAction::Stopwatch),
        ),
        action: BuiltinAction::Stopwatch,
        keywords: &["stopwatch", "stop watch", "elapsed", "timer"],
        top_triggers: &[("stopwatch", 5), ("stop watch", 6)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:pomodoro".into(),
        row: ResultRow::new(
            "builtin:pomodoro",
            RowKind::Action,
            "Pomodoro",
            "Start a 25 minute focus / 5 minute break cycle",
            Action::Builtin(BuiltinAction::Pomodoro),
        ),
        action: BuiltinAction::Pomodoro,
        keywords: &["pomodoro", "focus", "break", "timer", "tomato"],
        top_triggers: &[("pomodoro", 4)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:brightness".into(),
        row: ResultRow::new(
            "builtin:brightness",
            RowKind::Action,
            "Brightness",
            "Adjust the current display - type brightness 50, brightness up, or down",
            Action::Builtin(BuiltinAction::Brightness),
        ),
        action: BuiltinAction::Brightness,
        keywords: &[
            "brightness",
            "bright",
            "screen",
            "display",
            "monitor",
            "dim",
            "backlight",
        ],
        top_triggers: &[("brightness", 4)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:audio-outputs".into(),
        row: ResultRow::new(
            "builtin:audio-outputs",
            RowKind::Action,
            "Output Devices",
            "List active speakers and headphones and switch the default output",
            Action::Builtin(BuiltinAction::AudioOutputs),
        ),
        action: BuiltinAction::AudioOutputs,
        keywords: &[
            "output devices",
            "output device",
            "outputs",
            "output",
            "speakers",
            "headphones",
            "playback",
            "audio",
            "sound",
            "default output",
        ],
        top_triggers: &[
            ("outputs", 4),
            ("output device", 8),
            ("output devices", 8),
            ("playback devices", 6),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:audio-inputs".into(),
        row: ResultRow::new(
            "builtin:audio-inputs",
            RowKind::Action,
            "Input Devices",
            "List microphones and recording inputs and switch the default input",
            Action::Builtin(BuiltinAction::AudioInputs),
        ),
        action: BuiltinAction::AudioInputs,
        keywords: &[
            "input devices",
            "input device",
            "inputs",
            "input",
            "microphone",
            "microphones",
            "mic",
            "recording",
            "audio",
            "sound",
            "default input",
        ],
        top_triggers: &[
            ("inputs", 4),
            ("input device", 7),
            ("input devices", 7),
            ("microphones", 6),
            ("recording devices", 11),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:volume".into(),
        row: ResultRow::new(
            "builtin:volume",
            RowKind::Action,
            "Volume",
            "Check or set output volume - type volume 30, up, down, mute",
            Action::Builtin(BuiltinAction::Volume),
        ),
        action: BuiltinAction::Volume,
        keywords: &[
            "volume", "sound", "audio", "mute", "unmute", "speaker", "speakers", "louder",
            "quieter",
        ],
        top_triggers: &[("volume", 4)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:now-playing".into(),
        row: ResultRow::new(
            "builtin:now-playing",
            RowKind::Action,
            "Now Playing",
            "Show the current track and playback controls",
            Action::Builtin(BuiltinAction::NowPlaying),
        ),
        action: BuiltinAction::NowPlaying,
        keywords: &[
            "now playing",
            "nowplaying",
            "what's playing",
            "whats playing",
            "media",
            "current track",
            "song",
            "music",
        ],
        top_triggers: &[
            ("now playing", 5),
            ("nowplaying", 5),
            ("now-playing", 4),
            ("media", 4),
            ("current track", 9),
            ("whats playing", 7),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-play-pause".into(),
        row: ResultRow::new(
            "builtin:media-play-pause",
            RowKind::Action,
            "Play/Pause",
            "Toggle playback in the active media app",
            Action::Builtin(BuiltinAction::MediaPlayPause),
        ),
        action: BuiltinAction::MediaPlayPause,
        keywords: &[
            "play pause",
            "play/pause",
            "toggle",
            "media",
            "music",
            "pause",
            "play",
        ],
        top_triggers: &[
            ("play/pause", 5),
            ("play pause", 6),
            ("toggle play", 8),
            ("toggle play pause", 8),
            ("media play", 7),
            ("media pause", 7),
            ("media toggle", 7),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-next".into(),
        row: ResultRow::new(
            "builtin:media-next",
            RowKind::Action,
            "Next Track",
            "Skip to the next track",
            Action::Builtin(BuiltinAction::MediaNext),
        ),
        action: BuiltinAction::MediaNext,
        keywords: &["next track", "next", "skip", "forward", "media", "music"],
        top_triggers: &[
            ("next track", 6),
            ("skip next", 6),
            ("skip forward", 6),
            ("media next", 7),
            ("media skip", 7),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:media-previous".into(),
        row: ResultRow::new(
            "builtin:media-previous",
            RowKind::Action,
            "Previous Track",
            "Go back to the previous track",
            Action::Builtin(BuiltinAction::MediaPrevious),
        ),
        action: BuiltinAction::MediaPrevious,
        keywords: &[
            "previous track",
            "previous",
            "prev",
            "skip back",
            "media",
            "music",
        ],
        top_triggers: &[
            ("previous track", 10),
            ("prev track", 6),
            ("skip previous", 6),
            ("previous song", 10),
            ("media previous", 8),
            ("media prev", 8),
        ],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:screen-ocr".into(),
        row: ResultRow::new(
            "builtin:screen-ocr",
            RowKind::Action,
            "Text from Screen",
            "Select a region on screen and copy its text",
            Action::Builtin(BuiltinAction::ScreenOcr),
        ),
        action: BuiltinAction::ScreenOcr,
        keywords: crate::screen_ocr::KEYWORDS,
        // Phrases come from `crate::screen_ocr::KEYWORDS` inside `builtin_top_trigger_score`.
        top_triggers: &[],
        alias: Some("TXT"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:color-picker".into(),
        row: ResultRow::new(
            "builtin:color-picker",
            RowKind::Action,
            "Pick Colour",
            "Eyedropper - pick a pixel from anywhere on the screen and open it as a colour card",
            Action::Builtin(BuiltinAction::ColorPicker),
        ),
        action: BuiltinAction::ColorPicker,
        keywords: &[
            "eyedropper",
            "pick a color",
            "pick a colour",
            "pick color",
            "pick colour",
            "color picker",
            "colour picker",
            "color pick",
            "colour pick",
            "eyedrop",
            "screen color",
            "screen colour",
        ],
        top_triggers: &[
            ("eyedropper", 3),
            ("pick a color", 7),
            ("pick a colour", 7),
            ("pick color", 6),
            ("pick colour", 6),
            ("color picker", 7),
            ("colour picker", 8),
            ("color pick", 7),
            ("colour pick", 8),
            ("screen color", 8),
            ("screen colour", 8),
        ],
        alias: Some("PICK"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:color-palette".into(),
        row: ResultRow::new(
            "builtin:color-palette",
            RowKind::Action,
            "All Colours",
            "Browse every CSS named colour with swatches and hex codes",
            Action::Builtin(BuiltinAction::ColorPalette),
        ),
        action: BuiltinAction::ColorPalette,
        keywords: &[
            "show colours",
            "show colors",
            "all colours",
            "all colors",
            "colours",
            "colors",
            "colour list",
            "color list",
            "colour palette",
            "color palette",
            "css colours",
            "css colors",
            "colour names",
            "color names",
            "list colours",
            "list colors",
            "colour chart",
            "color chart",
            "palette",
        ],
        top_triggers: &[
            ("colour", 4),
            ("color", 4),
            ("colours", 4),
            ("colors", 4),
            ("palette", 4),
            ("colour list", 7),
            ("color list", 6),
            ("colour palette", 8),
            ("color palette", 7),
            ("colour names", 8),
            ("color names", 7),
            ("colour chart", 8),
            ("color chart", 7),
            ("css colours", 5),
            ("css colors", 5),
            ("all colours", 5),
            ("all colors", 5),
            ("show colours", 6),
            ("show colors", 6),
            ("list colours", 6),
            ("list colors", 6),
        ],
        alias: Some("COL"),
    });
    out.push(BuiltinCandidate {
        id: "builtin:open-commands".into(),
        row: ResultRow::new(
            "builtin:open-commands",
            RowKind::Action,
            "Open commands.toml",
            "Add apps, scripts, quicklinks, and snippets",
            Action::Builtin(BuiltinAction::OpenCommands),
        ),
        action: BuiltinAction::OpenCommands,
        keywords: &[
            "commands",
            "config",
            "configure",
            "scripts",
            "urls",
            "edit",
            "apps",
            "toml",
        ],
        top_triggers: &[("open commands", 7), ("commands.toml", 9)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:open-config-folder".into(),
        row: ResultRow::new(
            "builtin:open-config-folder",
            RowKind::Action,
            "Open config folder",
            "Show Runecall settings and commands",
            Action::Builtin(BuiltinAction::OpenConfigFolder),
        ),
        action: BuiltinAction::OpenConfigFolder,
        keywords: &[
            "config", "folder", "settings", "data", "location", "explorer",
        ],
        top_triggers: &[("open config folder", 7), ("config folder", 8)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:reload".into(),
        row: ResultRow::new(
            "builtin:reload",
            RowKind::Action,
            "Reload commands & apps",
            os_text(
                "Rescan installed apps and commands.toml",
                "Rescan Start Menu shortcuts and commands.toml",
            ),
            Action::Builtin(BuiltinAction::ReloadCatalog),
        ),
        action: BuiltinAction::ReloadCatalog,
        keywords: &[
            "reload",
            "refresh",
            "rescan",
            "apps",
            "commands",
            "index",
            "start menu",
        ],
        top_triggers: &[("reload commands", 4)],
        alias: None,
    });
    out.push(BuiltinCandidate {
        id: "builtin:quit".into(),
        row: ResultRow::new(
            "builtin:quit",
            RowKind::Action,
            "Quit Runecall",
            "Stop the overlay, clipboard watcher, and tray icon",
            Action::Builtin(BuiltinAction::Quit),
        ),
        action: BuiltinAction::Quit,
        keywords: &["quit", "exit", "close", "stop", "shutdown"],
        top_triggers: &[("quit", 4), ("quit runecall", 4)],
        alias: None,
    });
    out
}
