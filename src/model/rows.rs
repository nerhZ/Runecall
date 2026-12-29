use super::*;

/// The visual family of a result row; also drives its icon and category label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    Calculator,
    App,
    Command,
    Quicklink,
    Snippet,
    Url,
    Window,
    Clipboard,
    Emoji,
    Action,
    File,
    Timer,
    Brightness,
    Audio,
    Media,
    Generator,
    Fallback,
    Plugin,
}

impl RowKind {
    /// Right-hand muted category label.
    pub const fn category(self) -> &'static str {
        match self {
            RowKind::Calculator => "Calculator",
            RowKind::App => "Application",
            RowKind::Command => "Command",
            RowKind::Quicklink => "Quicklink",
            RowKind::Snippet => "Snippet",
            RowKind::Emoji => "Emoji",
            RowKind::Url => "Link",
            RowKind::Window => "Window",
            RowKind::Clipboard => "Clipboard",
            RowKind::Action => "Command",
            RowKind::File => "File",
            RowKind::Timer => "Timer",
            RowKind::Brightness => "Display",
            RowKind::Audio => "Audio",
            RowKind::Media => "Media",
            RowKind::Generator => "Generator",
            RowKind::Fallback => "Fallback",
            RowKind::Plugin => "Plugin",
        }
    }

    /// Tie-break order when two candidates have equal scores.
    pub const fn rank(self) -> u8 {
        match self {
            RowKind::Calculator => 0,
            RowKind::Url => 1,
            RowKind::Quicklink => 2,
            RowKind::App => 3,
            RowKind::Command => 4,
            RowKind::Snippet => 5,
            RowKind::Window => 6,
            RowKind::Clipboard => 7,
            RowKind::Emoji => 7,
            RowKind::Action => 8,
            RowKind::File => 9,
            RowKind::Timer => 0,
            RowKind::Brightness => 0,
            RowKind::Audio => 0,
            RowKind::Media => 0,
            RowKind::Generator => 0,
            RowKind::Fallback => 10,
            RowKind::Plugin => 5,
        }
    }
}

/// Muted uppercase section header grouping rows in mixed lists. Headers are decoration and
/// keyboard navigation skips them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Section {
    Top,
    Generators,
    Timers,
    Pinned,
    Recent,
    ToolsAndViews,
    OpenWindows,
    Clipboard,
    Commands,
    Applications,
    Files,
    Actions,
    Fallbacks,
}

impl Section {
    pub const fn label(self) -> &'static str {
        match self {
            Section::Top => "Top Result",
            Section::Generators => "Generators",
            Section::Timers => "Timers",
            Section::Pinned => "Pinned",
            Section::Recent => "Recent",
            Section::ToolsAndViews => "Tools & Views",
            Section::OpenWindows => "Open Windows",
            Section::Clipboard => "Clipboard",
            Section::Commands => "Commands",
            Section::Applications => "Applications",
            Section::Files => "Files",
            Section::Actions => "Runecall Commands",
            Section::Fallbacks => "Search & Run",
        }
    }

    /// Short alias badge shown beside the section header and supported as `<alias> <query>`.
    pub const fn alias(self) -> Option<&'static str> {
        match self {
            Section::Generators => Some("gen"),
            Section::OpenWindows => Some("win"),
            Section::Clipboard => Some("cb"),
            Section::Commands => Some("cmd"),
            Section::Applications => Some("app"),
            Section::Files => Some("f"),
            Section::Actions => Some("sys"),
            Section::Fallbacks => Some("web"),
            Section::Top
            | Section::Timers
            | Section::Pinned
            | Section::Recent
            | Section::ToolsAndViews => None,
        }
    }
}

/// Type filter shown inside the Clipboard scope (`Ctrl+T` or clickable pills).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClipFilter {
    #[default]
    All,
    Text,
    Url,
    Color,
    Image,
    Files,
}

impl ClipFilter {
    pub const ALL: [ClipFilter; 6] = [
        ClipFilter::All,
        ClipFilter::Text,
        ClipFilter::Url,
        ClipFilter::Color,
        ClipFilter::Image,
        ClipFilter::Files,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            ClipFilter::All => "All",
            ClipFilter::Text => "Text",
            ClipFilter::Url => "URL",
            ClipFilter::Color => "Colour",
            ClipFilter::Image => "Image",
            ClipFilter::Files => "Files",
        }
    }

    pub const fn next(self) -> Self {
        match self {
            ClipFilter::All => ClipFilter::Text,
            ClipFilter::Text => ClipFilter::Url,
            ClipFilter::Url => ClipFilter::Color,
            ClipFilter::Color => ClipFilter::Image,
            ClipFilter::Image => ClipFilter::Files,
            ClipFilter::Files => ClipFilter::All,
        }
    }

    pub const fn matches(self, kind: ClipKind) -> bool {
        match self {
            ClipFilter::All => true,
            ClipFilter::Text => matches!(kind, ClipKind::Text),
            ClipFilter::Url => matches!(kind, ClipKind::Url),
            ClipFilter::Color => matches!(kind, ClipKind::Color),
            ClipFilter::Image => matches!(kind, ClipKind::Image),
            ClipFilter::Files => matches!(kind, ClipKind::Files),
        }
    }
}

/// Windows system commands executed through `UiHost::run_system_action`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemAction {
    LockScreen,
    Sleep,
    Restart,
    ShutDown,
    EmptyRecycleBin,
    ToggleDarkMode,
    ToggleMute,
    ToggleKeepAwake,
    Hibernate,
    SignOut,
    FlushDns,
    CopyLocalIp,
    DisplaySettings,
    SoundSettings,
    NetworkSettings,
    BluetoothSettings,
    WindowsUpdate,
    SnapLeft,
    SnapRight,
    SnapTop,
    SnapBottom,
    SnapTopLeft,
    SnapTopRight,
    SnapBottomLeft,
    SnapBottomRight,
    SnapLeftThird,
    SnapCenterThird,
    SnapRightThird,
    MaximizeWindow,
    CenterWindow,
    ToggleAlwaysOnTop,
    NextDisplay,
    PreviousDisplay,
}

impl SystemAction {
    pub const fn title(self) -> &'static str {
        match self {
            SystemAction::LockScreen => "Lock Screen",
            SystemAction::Sleep => "Sleep",
            SystemAction::Restart => "Restart…",
            SystemAction::ShutDown => "Shut Down…",
            SystemAction::EmptyRecycleBin => {
                if cfg!(target_os = "linux") {
                    "Empty Bin…"
                } else {
                    "Empty Recycle Bin…"
                }
            }
            SystemAction::ToggleDarkMode => "Toggle Dark / Light Mode",
            SystemAction::ToggleMute => "Mute / Unmute Audio",
            SystemAction::ToggleKeepAwake => "Keep Awake (Caffeine)",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::FlushDns => "Flush DNS Cache",
            SystemAction::CopyLocalIp => "Copy Local IP Address",
            SystemAction::DisplaySettings => "Display Settings",
            SystemAction::SoundSettings => "Sound Settings",
            SystemAction::NetworkSettings => "Network Settings",
            SystemAction::BluetoothSettings => "Bluetooth Settings",
            SystemAction::WindowsUpdate => {
                if cfg!(target_os = "linux") {
                    "System Updates"
                } else {
                    "Windows Update"
                }
            }
            SystemAction::SnapLeft => "Window: Left Half",
            SystemAction::SnapRight => "Window: Right Half",
            SystemAction::SnapTop => "Window: Top Half",
            SystemAction::SnapBottom => "Window: Bottom Half",
            SystemAction::SnapTopLeft => "Window: Top Left Quarter",
            SystemAction::SnapTopRight => "Window: Top Right Quarter",
            SystemAction::SnapBottomLeft => "Window: Bottom Left Quarter",
            SystemAction::SnapBottomRight => "Window: Bottom Right Quarter",
            SystemAction::SnapLeftThird => "Window: Left Third",
            SystemAction::SnapCenterThird => "Window: Centre Third",
            SystemAction::SnapRightThird => "Window: Right Third",
            SystemAction::MaximizeWindow => "Window: Maximise",
            SystemAction::CenterWindow => "Window: Centre",
            SystemAction::ToggleAlwaysOnTop => "Window: Always on Top",
            SystemAction::NextDisplay => "Window: Move to Next Display",
            SystemAction::PreviousDisplay => "Window: Move to Previous Display",
        }
    }

    /// Canonical workflow step name for window snap actions.
    pub const fn workflow_name(self) -> Option<&'static str> {
        match self {
            SystemAction::SnapLeft => Some("left"),
            SystemAction::SnapRight => Some("right"),
            SystemAction::SnapTop => Some("top"),
            SystemAction::SnapBottom => Some("bottom"),
            SystemAction::SnapTopLeft => Some("top left"),
            SystemAction::SnapTopRight => Some("top right"),
            SystemAction::SnapBottomLeft => Some("bottom left"),
            SystemAction::SnapBottomRight => Some("bottom right"),
            SystemAction::SnapLeftThird => Some("left third"),
            SystemAction::SnapCenterThird => Some("center third"),
            SystemAction::SnapRightThird => Some("right third"),
            SystemAction::MaximizeWindow => Some("maximize"),
            SystemAction::CenterWindow => Some("center"),
            SystemAction::ToggleAlwaysOnTop => Some("always on top"),
            SystemAction::NextDisplay => Some("next display"),
            SystemAction::PreviousDisplay => Some("previous display"),
            _ => None,
        }
    }

    /// Parse a workflow `snap` action name (accepts common spelling variants).
    pub fn from_workflow_name(raw: &str) -> Option<Self> {
        let key = raw
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase();
        let action = match key.as_str() {
            "left" | "left half" => SystemAction::SnapLeft,
            "right" | "right half" => SystemAction::SnapRight,
            "top" | "top half" => SystemAction::SnapTop,
            "bottom" | "bottom half" => SystemAction::SnapBottom,
            "top left" | "top left quarter" => SystemAction::SnapTopLeft,
            "top right" | "top right quarter" => SystemAction::SnapTopRight,
            "bottom left" | "bottom left quarter" => SystemAction::SnapBottomLeft,
            "bottom right" | "bottom right quarter" => SystemAction::SnapBottomRight,
            "left third" => SystemAction::SnapLeftThird,
            "center third" | "centre third" | "middle third" => SystemAction::SnapCenterThird,
            "right third" => SystemAction::SnapRightThird,
            "maximize" | "maximise" | "max" => SystemAction::MaximizeWindow,
            "center" | "centre" => SystemAction::CenterWindow,
            "always on top" | "topmost" | "pin" => SystemAction::ToggleAlwaysOnTop,
            "next display" | "next monitor" => SystemAction::NextDisplay,
            "previous display" | "previous monitor" | "prev display" => {
                SystemAction::PreviousDisplay
            }
            _ => return None,
        };
        Some(action)
    }

    pub const fn is_window_snap(self) -> bool {
        matches!(
            self,
            SystemAction::SnapLeft
                | SystemAction::SnapRight
                | SystemAction::SnapTop
                | SystemAction::SnapBottom
                | SystemAction::SnapTopLeft
                | SystemAction::SnapTopRight
                | SystemAction::SnapBottomLeft
                | SystemAction::SnapBottomRight
                | SystemAction::SnapLeftThird
                | SystemAction::SnapCenterThird
                | SystemAction::SnapRightThird
                | SystemAction::MaximizeWindow
                | SystemAction::CenterWindow
                | SystemAction::ToggleAlwaysOnTop
                | SystemAction::NextDisplay
                | SystemAction::PreviousDisplay
        )
    }

    pub const fn confirm_label(self) -> &'static str {
        match self {
            SystemAction::Restart => "Restart",
            SystemAction::ShutDown => "Shut Down",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::EmptyRecycleBin => "Empty Bin",
            _ => "Confirm",
        }
    }

    pub const fn confirm_body(self) -> &'static str {
        match self {
            SystemAction::Restart => {
                if cfg!(target_os = "linux") {
                    "Restart now? Unsaved work in open apps may be lost."
                } else {
                    "Restart Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::ShutDown => {
                if cfg!(target_os = "linux") {
                    "Shut down now? Unsaved work in open apps may be lost."
                } else {
                    "Shut down Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::Hibernate => {
                if cfg!(target_os = "linux") {
                    "Hibernate now? Unsaved work in open apps may be lost."
                } else {
                    "Hibernate Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::SignOut => {
                if cfg!(target_os = "linux") {
                    "Sign out now? Unsaved work in open apps may be lost."
                } else {
                    "Sign out of Windows now? Unsaved work in open apps may be lost."
                }
            }
            SystemAction::EmptyRecycleBin => {
                if cfg!(target_os = "linux") {
                    "Permanently delete all items in the Bin? This cannot be undone."
                } else {
                    "Permanently delete all items in the Recycle Bin? This cannot be undone."
                }
            }
            _ => "",
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(
            self,
            SystemAction::Restart
                | SystemAction::ShutDown
                | SystemAction::Hibernate
                | SystemAction::SignOut
                | SystemAction::EmptyRecycleBin
        )
    }

    pub const fn verb(self) -> &'static str {
        match self {
            SystemAction::LockScreen => "Lock",
            SystemAction::Sleep => "Sleep",
            SystemAction::Restart => "Restart",
            SystemAction::ShutDown => "Shut Down",
            SystemAction::Hibernate => "Hibernate",
            SystemAction::SignOut => "Sign Out",
            SystemAction::EmptyRecycleBin => "Empty",
            SystemAction::ToggleDarkMode
            | SystemAction::ToggleMute
            | SystemAction::ToggleKeepAwake
            | SystemAction::ToggleAlwaysOnTop => "Toggle",
            SystemAction::FlushDns => "Flush",
            SystemAction::CopyLocalIp => "Copy",
            SystemAction::DisplaySettings
            | SystemAction::SoundSettings
            | SystemAction::NetworkSettings
            | SystemAction::BluetoothSettings
            | SystemAction::WindowsUpdate => "Open",
            SystemAction::SnapLeft
            | SystemAction::SnapRight
            | SystemAction::SnapTop
            | SystemAction::SnapBottom
            | SystemAction::SnapTopLeft
            | SystemAction::SnapTopRight
            | SystemAction::SnapBottomLeft
            | SystemAction::SnapBottomRight
            | SystemAction::SnapLeftThird
            | SystemAction::SnapCenterThird
            | SystemAction::SnapRightThird
            | SystemAction::MaximizeWindow
            | SystemAction::CenterWindow
            | SystemAction::NextDisplay
            | SystemAction::PreviousDisplay => "Snap",
        }
    }
}

/// How output from a configured script command is presented.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScriptOutputMode {
    /// Detached with null stdio (the v0.3 behaviour).
    #[default]
    Silent,
    /// Run in the background and show a HUD toast when it completes.
    Toast,
    /// Show a scrollable output detail view inside the overlay while running/finished.
    Panel,
}

impl ScriptOutputMode {
    pub const fn config_name(self) -> &'static str {
        match self {
            ScriptOutputMode::Silent => "silent",
            ScriptOutputMode::Toast => "toast",
            ScriptOutputMode::Panel => "panel",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "silent" => Some(ScriptOutputMode::Silent),
            "toast" => Some(ScriptOutputMode::Toast),
            "panel" => Some(ScriptOutputMode::Panel),
            _ => None,
        }
    }

    pub const fn captures_output(self) -> bool {
        !matches!(self, ScriptOutputMode::Silent)
    }
}

/// Human-readable command line for display/copying (arguments are not interpreted by a shell).
pub fn format_command_line(program: &str, args: &[String]) -> String {
    fn quote(arg: &str) -> String {
        if !arg.is_empty() && !arg.chars().any(|ch| ch.is_whitespace() || ch == '"') {
            arg.to_owned()
        } else {
            format!("\"{}\"", arg.replace('"', "\\\""))
        }
    }
    let mut out = quote(program);
    for arg in args {
        out.push(' ');
        out.push_str(&quote(arg));
    }
    out
}

/// A concrete thing the host can launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaunchTarget {
    /// A Start Menu shortcut (`.lnk` / `.url`) opened through the Windows shell.
    Shortcut(PathBuf),
    /// A packaged / UWP app identified by its `AppsFolder` parsing name (AUMID).
    PackagedApp {
        app_id: String,
        name: String,
        icon_key: Option<String>,
    },
    /// An executable or document with optional arguments.
    App { path: PathBuf, args: Vec<String> },
    /// A child process configured by the user.
    Script {
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
        output: ScriptOutputMode,
        /// Optional invocation pattern (e.g. `deploy {env} {query}`) used to fill args.
        pattern: Option<String>,
    },
    /// An `http`/`https` URL passed to the default browser.
    Url(String),
    /// A fixed multi-step sequence run by the app in order.
    Workflow(Workflow),
}

/// How a workflow reacts when a step fails.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorkflowOnError {
    /// Stop at the first failed step (default).
    #[default]
    Stop,
    /// Keep running remaining steps and report failures at the end.
    Continue,
}

impl WorkflowOnError {
    pub const fn config_name(self) -> &'static str {
        match self {
            WorkflowOnError::Stop => "stop",
            WorkflowOnError::Continue => "continue",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "stop" | "fail" | "fail-fast" => Some(WorkflowOnError::Stop),
            "continue" => Some(WorkflowOnError::Continue),
            _ => None,
        }
    }
}

/// One fixed-vocabulary step in a workflow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkflowStep {
    App {
        path: PathBuf,
        args: Vec<String>,
    },
    Url(String),
    Script {
        program: String,
        args: Vec<String>,
        cwd: Option<PathBuf>,
    },
    Snap(SystemAction),
    Timer {
        duration_secs: u64,
        label: String,
    },
    Wait {
        ms: u64,
    },
}

impl WorkflowStep {
    pub fn summary(&self) -> String {
        match self {
            WorkflowStep::App { path, .. } => {
                format!("app {}", path.display())
            }
            WorkflowStep::Url(url) => format!("url {url}"),
            WorkflowStep::Script { program, .. } => format!("script {program}"),
            WorkflowStep::Snap(action) => format!("snap {}", action.title()),
            WorkflowStep::Timer { label, .. } => format!("timer {label}"),
            WorkflowStep::Wait { ms } => format!("wait {ms}ms"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workflow {
    pub steps: Vec<WorkflowStep>,
    pub on_error: WorkflowOnError,
}

impl LaunchTarget {
    /// A filesystem path suitable for "Open file location" and "Copy path", when there is one.
    pub fn physical_path(&self) -> Option<&PathBuf> {
        match self {
            LaunchTarget::Shortcut(path) => Some(path),
            LaunchTarget::App { path, .. } => Some(path),
            LaunchTarget::Script { cwd: Some(cwd), .. } => Some(cwd),
            LaunchTarget::Script { cwd: None, .. } => None,
            _ => None,
        }
    }
}

/// Built-in commands, kept separate from user launch configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinAction {
    ToggleClipboard,
    ClearClipboard,
    PasteStackNext,
    OpenCommands,
    OpenConfigFolder,
    OpenSettings,
    OpenAppearance,
    OpenHotkeys,
    OpenPlugins,
    OpenGuide,
    OpenPatchNotes,
    CheckForUpdates,
    PublicIp,
    Timer,
    Stopwatch,
    Pomodoro,
    Brightness,
    AudioOutputs,
    AudioInputs,
    Volume,
    NowPlaying,
    MediaPlayPause,
    MediaNext,
    MediaPrevious,
    ScreenOcr,
    ColorPicker,
    ColorPalette,
    ReloadCatalog,
    SwitchScope(Scope),
    System(SystemAction),
    Quit,
}

impl BuiltinAction {
    /// Maintenance commands stay out of the idle suggestion list.
    #[cfg(test)]
    pub const fn maintenance(self) -> bool {
        matches!(
            self,
            BuiltinAction::OpenCommands
                | BuiltinAction::OpenConfigFolder
                | BuiltinAction::OpenSettings
                | BuiltinAction::OpenAppearance
                | BuiltinAction::OpenHotkeys
                | BuiltinAction::OpenPlugins
                | BuiltinAction::OpenGuide
                | BuiltinAction::OpenPatchNotes
                | BuiltinAction::CheckForUpdates
                | BuiltinAction::PublicIp
                | BuiltinAction::Timer
                | BuiltinAction::Stopwatch
                | BuiltinAction::Pomodoro
                | BuiltinAction::Brightness
                | BuiltinAction::AudioOutputs
                | BuiltinAction::AudioInputs
                | BuiltinAction::Volume
                | BuiltinAction::NowPlaying
                | BuiltinAction::MediaPlayPause
                | BuiltinAction::MediaNext
                | BuiltinAction::MediaPrevious
                | BuiltinAction::ScreenOcr
                | BuiltinAction::ColorPicker
                | BuiltinAction::ColorPalette
                | BuiltinAction::ReloadCatalog
                | BuiltinAction::SwitchScope(_)
                | BuiltinAction::System(_)
                | BuiltinAction::Quit
        )
    }
}

/// What pressing Enter on a row does.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Launch {
        name: String,
        target: LaunchTarget,
    },
    FocusWindow {
        hwnd: isize,
        pid: u32,
        title: String,
    },
    /// Paste after restoring the previous foreground window (default clipboard action).
    PasteClipboard {
        id: String,
        text: String,
    },
    CopyCalculator {
        expression: String,
        value: String,
    },
    PasteSnippet {
        id: String,
        name: String,
        text: String,
    },
    PasteStackNext,
    PasteEmoji {
        ch: String,
        name: String,
    },
    Timer(crate::timers::TimerAction),
    Brightness(crate::brightness::BrightnessAction),
    Audio(crate::audio::AudioAction),
    Media(crate::media::MediaAction),
    OpenFile {
        path: PathBuf,
    },
    /// Open the folder inside Runecall's path browser (update the query to that directory).
    BrowseFolder {
        path: PathBuf,
    },
    SearchWeb {
        query: String,
    },
    RunCommand {
        command: String,
    },
    /// Fill an evaluation engine command template into the search bar without hiding.
    CompleteQuery {
        query: String,
    },
    PluginCommand {
        plugin_id: String,
        command_id: String,
        mode: runecall_plugin_proto::manifest::CommandMode,
        title: String,
    },
    PluginIndexEntry {
        plugin_id: String,
        entry: runecall_plugin_proto::rpc::IndexEntry,
    },
    Builtin(BuiltinAction),
}

impl Action {
    pub fn builtin(&self) -> Option<BuiltinAction> {
        match self {
            Action::Builtin(action) => Some(*action),
            _ => None,
        }
    }

    /// Footer verb for Enter, e.g. `Open`, `Switch`, `Paste`, `Copy`.
    pub fn primary_verb(&self) -> &'static str {
        match self {
            Action::Launch { target, .. } => match target {
                LaunchTarget::Script { .. } | LaunchTarget::Workflow(_) => "Run",
                _ => "Open",
            },
            Action::FocusWindow { .. } => "Switch",
            Action::PasteClipboard { .. }
            | Action::PasteSnippet { .. }
            | Action::PasteStackNext => "Paste",
            Action::PasteEmoji { .. } => "Copy",
            Action::Timer(action) => action.primary_verb(),
            Action::Brightness(action) => action.primary_verb(),
            Action::Audio(action) => action.primary_verb(),
            Action::Media(action) => action.primary_verb(),
            Action::CopyCalculator { .. } => "Copy",
            Action::OpenFile { .. } | Action::BrowseFolder { .. } => "Open",
            Action::SearchWeb { .. } => "Search web",
            Action::RunCommand { .. } => "Run",
            Action::CompleteQuery { .. } => "Fill",
            Action::PluginCommand { mode, .. } => match mode {
                runecall_plugin_proto::manifest::CommandMode::View => "Open",
                runecall_plugin_proto::manifest::CommandMode::NoView => "Run",
                runecall_plugin_proto::manifest::CommandMode::Index => "Sync",
            },
            Action::PluginIndexEntry { .. } => "Open",
            Action::Builtin(BuiltinAction::ClearClipboard) => "Clear",
            Action::Builtin(BuiltinAction::PasteStackNext) => "Paste",
            Action::Builtin(BuiltinAction::OpenGuide) => "Read",
            Action::Builtin(BuiltinAction::OpenPatchNotes) => "Read",
            Action::Builtin(BuiltinAction::CheckForUpdates) => "Check",
            Action::Builtin(BuiltinAction::OpenAppearance) => "Edit",
            Action::Builtin(BuiltinAction::OpenHotkeys) => "Edit",
            Action::Builtin(BuiltinAction::OpenPlugins) => "Edit",
            Action::Builtin(BuiltinAction::OpenCommands) => "Edit",
            Action::Builtin(BuiltinAction::PublicIp) => "Look up",
            Action::Builtin(BuiltinAction::Timer) => "Fill",
            Action::Builtin(BuiltinAction::Stopwatch | BuiltinAction::Pomodoro) => "Start",
            Action::Builtin(BuiltinAction::Brightness) => "Show",
            Action::Builtin(BuiltinAction::AudioOutputs | BuiltinAction::AudioInputs) => "List",
            Action::Builtin(BuiltinAction::Volume) => "Show",
            Action::Builtin(BuiltinAction::NowPlaying) => "Show",
            Action::Builtin(BuiltinAction::MediaPlayPause) => "Play/Pause",
            Action::Builtin(BuiltinAction::MediaNext) => "Next",
            Action::Builtin(BuiltinAction::MediaPrevious) => "Previous",
            Action::Builtin(BuiltinAction::ScreenOcr) => "Select",
            Action::Builtin(BuiltinAction::ColorPicker) => "Pick",
            Action::Builtin(BuiltinAction::ColorPalette) => "Browse",
            Action::Builtin(BuiltinAction::ReloadCatalog) => "Reload",
            Action::Builtin(BuiltinAction::ToggleClipboard) => "Toggle",
            Action::Builtin(BuiltinAction::System(sys)) => sys.verb(),
            Action::Builtin(BuiltinAction::Quit) => "Quit",
            Action::Builtin(_) => "Open",
        }
    }

    pub fn destructive(&self) -> bool {
        match self {
            Action::Builtin(BuiltinAction::ClearClipboard | BuiltinAction::Quit) => true,
            Action::Builtin(BuiltinAction::System(sys)) => sys.destructive(),
            _ => false,
        }
    }
}

/// One rendered result row. The view is a pure function of the state's rows.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    /// Stable identity used to preserve selection across refreshes.
    pub id: String,
    pub kind: RowKind,
    pub title: String,
    /// Short muted inline subtitle; may be empty.
    pub subtitle: String,
    pub section: Section,
    pub action: Action,
    /// Byte ranges in `title` to accent as fuzzy-match hits.
    pub spans: Vec<(usize, usize)>,
    /// Extra preview text (clipboard / detail panes).
    pub detail: Option<String>,
    /// True when the user pinned this row.
    pub pinned: bool,
    /// Optional user-assigned or built-in alias badge displayed on the row.
    pub alias: Option<String>,
    /// Display name of the owning application for window rows (used for icons).
    pub app: Option<String>,
    /// Optional icon cache key attached by the producer (e.g. resolved executable key for windows).
    pub icon_key: Option<String>,
    /// Structured payload for rows produced by the unified evaluation engine.
    pub eval: Option<Box<crate::eval::EvaluationResult>>,
    /// True for near-command suggestions that should show the ALMOST badge.
    pub almost: bool,
}

impl ResultRow {
    pub fn new(
        id: impl Into<String>,
        kind: RowKind,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        action: Action,
    ) -> Self {
        Self {
            id: id.into(),
            kind,
            title: title.into(),
            subtitle: subtitle.into(),
            section: Section::Top,
            action,
            spans: Vec::new(),
            detail: None,
            pinned: false,
            alias: None,
            app: None,
            icon_key: None,
            eval: None,
            almost: false,
        }
    }

    pub fn with_eval(mut self, eval: crate::eval::EvaluationResult) -> Self {
        self.eval = Some(Box::new(eval));
        self
    }

    pub fn with_almost(mut self, almost: bool) -> Self {
        self.almost = almost;
        self
    }

    pub fn with_alias(mut self, alias: Option<String>) -> Self {
        self.alias = alias;
        self
    }

    pub fn in_section(mut self, section: Section) -> Self {
        self.section = section;
        self
    }

    pub fn pinned(mut self, pinned: bool) -> Self {
        self.pinned = pinned;
        self
    }

    pub fn with_detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    pub fn with_app(mut self, app: Option<String>) -> Self {
        self.app = app;
        self
    }

    pub fn with_icon_key(mut self, icon_key: Option<String>) -> Self {
        self.icon_key = icon_key;
        self
    }

    /// Footer verb for the primary action.
    pub fn enter_hint(&self) -> &'static str {
        self.action.primary_verb()
    }

    /// Muted category label shown on the right of the row.
    pub fn category(&self) -> &'static str {
        if self.kind == RowKind::Generator {
            return "Generator";
        }
        if matches!(self.action, Action::CompleteQuery { .. }) {
            return "Eval";
        }
        if matches!(
            self.action,
            Action::Builtin(
                BuiltinAction::SwitchScope(_)
                    | BuiltinAction::OpenSettings
                    | BuiltinAction::OpenGuide
            )
        ) {
            return "View";
        }
        if matches!(self.action, Action::BrowseFolder { .. }) {
            return "Folder";
        }
        match self.kind {
            RowKind::Url => "Link",
            RowKind::Quicklink => "Quicklink",
            RowKind::Fallback => "Search",
            _ => self.kind.category(),
        }
    }
}
