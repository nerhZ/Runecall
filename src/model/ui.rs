use serde::{Deserialize, Serialize};

use super::*;

/// A transient inline status line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeTone {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub tone: NoticeTone,
    pub text: String,
}

impl Notice {
    pub fn info(text: impl Into<String>) -> Self {
        Self {
            tone: NoticeTone::Info,
            text: text.into(),
        }
    }

    pub fn success(text: impl Into<String>) -> Self {
        Self {
            tone: NoticeTone::Success,
            text: text.into(),
        }
    }

    pub fn error(text: impl Into<String>) -> Self {
        Self {
            tone: NoticeTone::Error,
            text: text.into(),
        }
    }
}

/// Modal data describing missing Linux helper dependencies and an install command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyPrompt {
    pub feature: String,
    pub tools: Vec<String>,
    pub command: Option<String>,
    pub copied: bool,
    pub copy_error: Option<String>,
}

/// Which direction a settings/commands/aliases backup dialog is running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupMode {
    Export,
    Import,
}

/// Modal overlays owned by the app state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Modal {
    #[default]
    None,
    ClearClipboard,
    KillProcess {
        pid: u32,
        name: String,
    },
    ConfirmUninstall {
        name: String,
        target: LaunchTarget,
    },
    ConfirmSystem(SystemAction),
    SetAlias {
        id: String,
        label: String,
    },
    SetViewKeyword {
        scope: Scope,
    },
    RenameFile {
        path: PathBuf,
        name: String,
    },
    CreateEntry {
        parent: PathBuf,
        kind: NewEntryKind,
    },
    MoveFile {
        paths: Vec<PathBuf>,
        name: String,
    },
    SaveImage {
        source: PathBuf,
    },
    Backup {
        mode: BackupMode,
    },
    ConfirmImportBackup {
        source: PathBuf,
    },
    ConfirmRecycle {
        paths: Vec<PathBuf>,
        name: String,
    },
    PatchNotes,
    Onboarding,
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    MissingDependencies(DependencyPrompt),
}

/// Kind of file-system entry created from the path browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NewEntryKind {
    Folder,
    File,
}

impl NewEntryKind {
    pub const fn noun(self) -> &'static str {
        match self {
            NewEntryKind::Folder => "folder",
            NewEntryKind::File => "file",
        }
    }

    pub const fn default_name(self) -> &'static str {
        match self {
            NewEntryKind::Folder => "New folder",
            NewEntryKind::File => "New file.txt",
        }
    }
}

impl Modal {
    pub fn is_open(&self) -> bool {
        !matches!(self, Modal::None)
    }
}

/// Which global shortcut is being recorded or updated from Settings.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyTarget {
    Main,
    Clipboard,
    /// A user command, quicklink, snippet, or installed app id.
    Entry(String),
}

pub(super) fn stable_key_component(id: &str) -> String {
    let mut out = String::new();
    for ch in id.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('-');
        }
    }
    out
}

/// Stable Rune element key for a command/snippet/app hotkey row.
pub fn entry_hotkey_key(id: &str) -> String {
    format!("hotkey-entry-{}", stable_key_component(id))
}

/// Stable Rune element key for an Applications row action.
pub fn application_control_key(prefix: &str, id: &str) -> String {
    format!("applications-{prefix}-{}", stable_key_component(id))
}

/// Tabs inside the Settings window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Appearance,
    Hotkeys,
    Evaluation,
    Applications,
    Files,
    Commands,
    Plugins,
    Guide,
    Aliases,
    Diagnostics,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 11] = [
        SettingsTab::General,
        SettingsTab::Appearance,
        SettingsTab::Hotkeys,
        SettingsTab::Evaluation,
        SettingsTab::Applications,
        SettingsTab::Files,
        SettingsTab::Commands,
        SettingsTab::Plugins,
        SettingsTab::Guide,
        SettingsTab::Aliases,
        SettingsTab::Diagnostics,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            SettingsTab::General => "General",
            SettingsTab::Appearance => "Appearance",
            SettingsTab::Hotkeys => "Hotkeys",
            SettingsTab::Evaluation => "Evaluation",
            SettingsTab::Applications => "Applications",
            SettingsTab::Files => "Files",
            SettingsTab::Commands => "Commands & Snippets",
            SettingsTab::Plugins => "Plugins",
            SettingsTab::Guide => "Guide",
            SettingsTab::Aliases => "Aliases",
            SettingsTab::Diagnostics => "Diagnostics",
        }
    }

    /// Compact label for the fixed-width sidebar, which must fit at the largest font scale.
    pub const fn sidebar_label(self) -> &'static str {
        match self {
            SettingsTab::Commands => "Commands",
            other => other.label(),
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            SettingsTab::General => "general",
            SettingsTab::Appearance => "appearance",
            SettingsTab::Hotkeys => "hotkeys",
            SettingsTab::Evaluation => "eval",
            SettingsTab::Applications => "applications",
            SettingsTab::Files => "files",
            SettingsTab::Commands => "commands",
            SettingsTab::Plugins => "plugins",
            SettingsTab::Guide => "guide",
            SettingsTab::Aliases => "aliases",
            SettingsTab::Diagnostics => "diagnostics",
        }
    }
}

/// Tabs inside Settings -> Plugins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PluginSettingsSubTab {
    #[default]
    Installed,
    Marketplace,
}

impl PluginSettingsSubTab {
    pub const fn label(self) -> &'static str {
        match self {
            PluginSettingsSubTab::Installed => "Installed",
            PluginSettingsSubTab::Marketplace => "Marketplace",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            PluginSettingsSubTab::Installed => "installed",
            PluginSettingsSubTab::Marketplace => "marketplace",
        }
    }
}

/// Sub-views that replace the result list inside the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubView {
    /// Manage pinned and hidden item ids.
    HiddenPinned,
    /// 90-day searchable evaluation engine history.
    EvalHistory,
    /// Captured output from a script command running/finished in `panel` output mode.
    ScriptOutput,
    /// Extracted text from full-screen OCR capture.
    ScreenOcr,
    /// Scrollable swatch grid of all CSS named colours.
    ColorPalette,
    /// Forecast detail with city search and unit toggle.
    Weather,
    /// Native rendered plugin view and navigation stack.
    Plugin,
}

impl SubView {
    pub const fn title(self) -> &'static str {
        match self {
            SubView::HiddenPinned => "Hidden & Pinned",
            SubView::EvalHistory => "Evaluation History",
            SubView::ScriptOutput => "Script Output",
            SubView::ScreenOcr => "Text from Screen",
            SubView::ColorPalette => "Colours",
            SubView::Weather => "Weather",
            SubView::Plugin => "Plugin",
        }
    }
}

/// A row in the action panel opened with `Ctrl+K`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAction {
    Primary,
    RunAsAdmin,
    Uninstall,
    PreviewFile,
    OpenFileLocation,
    OpenFolder,
    OpenInTerminal,
    ExcludeFolderFromSearch,
    CopyPath,
    InspectUrl,
    SaveImage,
    PasteStackToggle,
    CopyFile,
    CutFile,
    PasteFiles,
    NewFolder,
    NewFile,
    PathBack,
    PathForward,
    RenameFile,
    MoveFile,
    DuplicateFile,
    CopyFileContents,
    CompressZip,
    RecycleFile,
    ParentFolder,
    PastePlainText,
    SaveAsSnippet,
    Transform(crate::transforms::TextTransform),
    CopyOnly,
    PasteResult,
    PutInSearchBar,
    SwapUnits,
    RefreshCurrencies,
    RefreshPublicIp,
    OpenExternal,
    ShowEvalHistory,
    TogglePin,
    SetAlias,
    ToggleHidden,
    KillProcess,
    DeleteClipboard,
    CopyImage,
    CopyOcrText,
    TimerReset,
    TimerCancel,
    TimerCopyLabel,
    BrightnessUp,
    BrightnessDown,
    BrightnessMax,
    BrightnessHalf,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    VolumeMax,
    VolumeHalf,
    AudioOutputs,
    AudioInputs,
    MediaToggle,
    MediaNext,
    MediaPrevious,
    MediaCopyInfo,
    Regenerate,
    PasteEmoji,
}

impl PanelAction {
    pub fn label(self) -> String {
        match self {
            PanelAction::Primary => "Open".to_owned(),
            PanelAction::RunAsAdmin => "Run as Administrator".to_owned(),
            PanelAction::Uninstall => "Uninstall…".to_owned(),
            PanelAction::PreviewFile => "Open Preview".to_owned(),
            PanelAction::OpenFileLocation => "Open File Location".to_owned(),
            PanelAction::OpenFolder => "Open Folder".to_owned(),
            PanelAction::OpenInTerminal => "Open in Terminal".to_owned(),
            PanelAction::ExcludeFolderFromSearch => "Exclude Folder from File Search".to_owned(),
            PanelAction::CopyPath => "Copy Path".to_owned(),
            PanelAction::InspectUrl => "Inspect URL".to_owned(),
            PanelAction::SaveImage => "Save Image…".to_owned(),
            PanelAction::PasteStackToggle => "Add to Paste Stack".to_owned(),
            PanelAction::CopyFile => "Copy File".to_owned(),
            PanelAction::CutFile => "Cut File".to_owned(),
            PanelAction::PasteFiles => "Paste Files Here".to_owned(),
            PanelAction::NewFolder => "New Folder…".to_owned(),
            PanelAction::NewFile => "New File…".to_owned(),
            PanelAction::PathBack => "Back".to_owned(),
            PanelAction::PathForward => "Forward".to_owned(),
            PanelAction::RenameFile => "Rename…".to_owned(),
            PanelAction::MoveFile => "Move To…".to_owned(),
            PanelAction::DuplicateFile => "Duplicate".to_owned(),
            PanelAction::CopyFileContents => "Copy File Contents".to_owned(),
            PanelAction::CompressZip => "Compress to ZIP".to_owned(),
            PanelAction::RecycleFile => "Move to Recycle Bin".to_owned(),
            PanelAction::ParentFolder => "Parent Folder".to_owned(),
            PanelAction::PastePlainText => "Paste as Plain Text".to_owned(),
            PanelAction::SaveAsSnippet => "Save as Snippet".to_owned(),
            PanelAction::Transform(t) => t.label().to_owned(),
            PanelAction::CopyOnly => "Copy".to_owned(),
            PanelAction::PasteResult => "Paste Answer".to_owned(),
            PanelAction::PutInSearchBar => "Put Answer in Search Bar".to_owned(),
            PanelAction::SwapUnits => "Swap Units".to_owned(),
            PanelAction::RefreshCurrencies => "Refresh Currencies".to_owned(),
            PanelAction::RefreshPublicIp => "Refresh Public IP".to_owned(),
            PanelAction::OpenExternal => "Open in Browser / Maps".to_owned(),
            PanelAction::ShowEvalHistory => "Show Evaluation History".to_owned(),
            PanelAction::TogglePin => "Pin".to_owned(),
            PanelAction::SetAlias => "Set Alias…".to_owned(),
            PanelAction::ToggleHidden => "Hide from Results".to_owned(),
            PanelAction::KillProcess => "Kill Process…".to_owned(),
            PanelAction::DeleteClipboard => "Delete Clipboard Item".to_owned(),
            PanelAction::CopyImage => "Copy Image".to_owned(),
            PanelAction::CopyOcrText => "Copy Text from Image".to_owned(),
            PanelAction::TimerReset => "Reset Timer".to_owned(),
            PanelAction::TimerCancel => "Cancel Timer".to_owned(),
            PanelAction::TimerCopyLabel => "Copy Label".to_owned(),
            PanelAction::BrightnessUp => "Brightness Up 10%".to_owned(),
            PanelAction::BrightnessDown => "Brightness Down 10%".to_owned(),
            PanelAction::BrightnessMax => "Brightness 100%".to_owned(),
            PanelAction::BrightnessHalf => "Brightness 50%".to_owned(),
            PanelAction::VolumeUp => "Volume Up 10%".to_owned(),
            PanelAction::VolumeDown => "Volume Down 10%".to_owned(),
            PanelAction::VolumeMute => "Mute".to_owned(),
            PanelAction::VolumeMax => "Volume 100%".to_owned(),
            PanelAction::VolumeHalf => "Volume 50%".to_owned(),
            PanelAction::AudioOutputs => "Output Devices".to_owned(),
            PanelAction::AudioInputs => "Input Devices".to_owned(),
            PanelAction::MediaToggle => "Play/Pause".to_owned(),
            PanelAction::MediaNext => "Next Track".to_owned(),
            PanelAction::MediaPrevious => "Previous Track".to_owned(),
            PanelAction::MediaCopyInfo => "Copy Track Info".to_owned(),
            PanelAction::Regenerate => "Regenerate".to_owned(),
            PanelAction::PasteEmoji => "Paste Emoji".to_owned(),
        }
    }

    pub const fn destructive(self) -> bool {
        matches!(
            self,
            PanelAction::Uninstall
                | PanelAction::KillProcess
                | PanelAction::DeleteClipboard
                | PanelAction::RecycleFile
                | PanelAction::TimerCancel
        )
    }

    /// Extra words matched by the Action Panel filter in addition to the visible label.
    pub const fn keywords(self) -> &'static str {
        match self {
            PanelAction::Primary => "open run launch enter",
            PanelAction::RunAsAdmin => "elevate admin uac administrator",
            PanelAction::Uninstall => "uninstall remove app application program",
            PanelAction::PreviewFile => {
                "preview quick look view read text log file contents document"
            }
            PanelAction::OpenFileLocation => "reveal explorer location containing folder",
            PanelAction::OpenFolder => "folder directory explorer",
            PanelAction::OpenInTerminal => "terminal shell console powershell cmd",
            PanelAction::ExcludeFolderFromSearch => {
                "exclude ignore hide folder directory file search blocklist"
            }
            PanelAction::CopyPath => "copy path url title",
            PanelAction::InspectUrl => {
                "inspect url parse breakdown query params host scheme path link"
            }
            PanelAction::SaveImage => "save image png export file as picture screenshot",
            PanelAction::PasteStackToggle => {
                "paste stack queue add remove sequential multiple clips"
            }
            PanelAction::CopyFile => "copy file folder clipboard paste actual",
            PanelAction::CutFile => "cut file folder clipboard transfer",
            PanelAction::PasteFiles => "paste files here drop transfer",
            PanelAction::NewFolder => "new create folder directory mkdir",
            PanelAction::NewFile => "new create file document",
            PanelAction::PathBack => "back previous history navigate",
            PanelAction::PathForward => "forward next history navigate",
            PanelAction::RenameFile => "rename name",
            PanelAction::MoveFile => "move relocate destination folder file",
            PanelAction::DuplicateFile => "duplicate copy clone in place file folder",
            PanelAction::CopyFileContents => "copy file contents text read clipboard",
            PanelAction::CompressZip => "compress zip archive folder file",
            PanelAction::RecycleFile => "recycle delete remove trash bin",
            PanelAction::ParentFolder => "parent up directory folder navigate",
            PanelAction::PastePlainText => "paste plain unformatted text",
            PanelAction::SaveAsSnippet => "save snippet library",
            PanelAction::Transform(_) => "transform convert copy case",
            PanelAction::CopyOnly => "copy clipboard",
            PanelAction::PasteResult => "paste answer result",
            PanelAction::PutInSearchBar => "fill search query answer",
            PanelAction::SwapUnits => "swap units convert",
            PanelAction::RefreshCurrencies => "refresh currency rates",
            PanelAction::RefreshPublicIp => "refresh public ip address network",
            PanelAction::OpenExternal => "browser maps open external",
            PanelAction::ShowEvalHistory => "history evaluation eval",
            PanelAction::TogglePin => "pin unpin sticky",
            PanelAction::SetAlias => "alias rename shortcut",
            PanelAction::ToggleHidden => "hide unhide show results",
            PanelAction::KillProcess => "kill terminate process close task",
            PanelAction::DeleteClipboard => "delete remove trash clipboard",
            PanelAction::CopyImage => "copy image screenshot",
            PanelAction::CopyOcrText => {
                "copy text from image copy text in image text from image text in image text on image ocr extracted screenshot clipboard read extract"
            }
            PanelAction::TimerReset => "reset restart timer stopwatch pomodoro",
            PanelAction::TimerCancel => "cancel delete remove timer countdown",
            PanelAction::TimerCopyLabel => "copy label name timer",
            PanelAction::BrightnessUp => {
                "brightness bright screen display increase raise up lighter brighter 10"
            }
            PanelAction::BrightnessDown => {
                "brightness bright screen display decrease lower down dim darker 10"
            }
            PanelAction::BrightnessMax => "brightness bright screen display maximum max full 100",
            PanelAction::BrightnessHalf => "brightness bright screen display half 50",
            PanelAction::VolumeUp => "volume sound audio increase raise up louder 10",
            PanelAction::VolumeDown => "volume sound audio decrease lower down quieter 10",
            PanelAction::VolumeMute => "volume sound audio mute unmute silence toggle",
            PanelAction::VolumeMax => "volume sound audio maximum max full 100",
            PanelAction::VolumeHalf => "volume sound audio half 50",
            PanelAction::AudioOutputs => {
                "output devices speakers headphones audio sound playback switch"
            }
            PanelAction::AudioInputs => "input devices microphone mic recording audio sound switch",
            PanelAction::MediaToggle => "media play pause toggle resume stop music song",
            PanelAction::MediaNext => "media next skip track forward music song",
            PanelAction::MediaPrevious => "media previous prev skip back track music song",
            PanelAction::MediaCopyInfo => "copy track song title artist album info media",
            PanelAction::Regenerate => "regenerate reroll refresh random new",
            PanelAction::PasteEmoji => "paste emoji insert type",
        }
    }

    /// Direct shortcut label shown as a keycap and handled while the Action Panel is open.
    pub const fn shortcut_label(self) -> Option<&'static str> {
        match self {
            PanelAction::Primary => Some("Enter"),
            PanelAction::CopyOnly | PanelAction::CopyImage => Some("Ctrl+Enter"),
            PanelAction::PastePlainText => Some("Ctrl+Shift+V"),
            PanelAction::RunAsAdmin | PanelAction::CopyOcrText => Some("Ctrl+Shift+Enter"),
            PanelAction::PreviewFile => Some("Ctrl+Enter"),
            PanelAction::OpenFileLocation => Some("Ctrl+Shift+E"),
            PanelAction::OpenInTerminal => Some("Ctrl+Shift+T"),
            PanelAction::CopyPath => Some("Ctrl+Shift+C"),
            PanelAction::NewFolder => Some("Ctrl+Shift+N"),
            PanelAction::NewFile => Some("Ctrl+Alt+N"),
            PanelAction::PasteEmoji => Some("Ctrl+Shift+V"),
            PanelAction::PathBack => Some("Alt+Left"),
            PanelAction::PathForward => Some("Alt+Right"),
            PanelAction::PasteFiles => Some("Ctrl+Shift+V"),
            PanelAction::ParentFolder => Some("Alt+Up"),
            PanelAction::TogglePin => Some("Ctrl+Shift+P"),
            PanelAction::ToggleHidden => Some("Ctrl+Shift+H"),
            PanelAction::DeleteClipboard => Some("Ctrl+Del"),
            _ => None,
        }
    }
}

/// Serializable window geometry for secondary windows restored across launches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWindowPlacement {
    pub position: (i32, i32),
    pub content_size: (u32, u32),
    /// Physical outer frame size, including Rune's custom-frame borders, when recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer_size: Option<(u32, u32)>,
    pub scale: f64,
    pub maximized: bool,
    pub restore: Option<((i32, i32), (u32, u32))>,
}

/// Persisted local UI preferences (pins and hidden IDs). Stored separately from settings so
/// normal config edits never race with pin changes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalPrefs {
    pub version: u32,
    pub pinned: Vec<String>,
    pub hidden: Vec<String>,
    /// Map of item ID -> short lowercase alias (e.g. `"app:visual-studio-code"` -> `"v"`).
    pub aliases: BTreeMap<String, String>,
    /// Map of installed app ID -> global shortcut chord recorded from Applications.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub app_hotkeys: BTreeMap<String, String>,
    /// Version whose patch notes the user has dismissed; empty on pre-feature installs.
    pub patch_notes_seen_version: String,
    /// Sequential clipboard paste stack (bounded text items, oldest first).
    pub paste_stack: Vec<String>,
    /// `Some(true)` once the welcome/onboarding screen has been dismissed, `Some(false)` on a
    /// fresh install that has not dismissed it yet, and `None` on legacy installs that predate
    /// onboarding (migrated to `Some(true)` silently).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub onboarding_complete: Option<bool>,
    /// Highest onboarding tour version dismissed by the user.
    #[serde(default)]
    pub onboarding_version: u32,
    /// Last size and position of the standalone Settings window.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settings_window_placement: Option<SavedWindowPlacement>,
    /// Preferred emoji skin tone (0 = default yellow, 1..5 = Fitzpatrick tones).
    #[serde(default)]
    pub emoji_skin_tone: u8,
    /// Preferred emoji category filter index (0 = all categories).
    #[serde(default)]
    pub emoji_category: u8,
    /// Custom root keywords for first-class views, keyed by `Scope::key()`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub view_keywords: BTreeMap<String, String>,
    /// User overrides for plugin view-command keywords, keyed by `<plugin_id>:<command_id>`.
    #[serde(default)]
    pub plugin_keywords: BTreeMap<String, String>,
    /// Plugin IDs hidden from search, Tools & Views, indexing, and hotkeys.
    #[serde(default)]
    pub disabled_plugins: Vec<String>,
    /// Explicit per-plugin overrides for keeping a plugin process loaded while idle.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_keep_loaded: BTreeMap<String, bool>,
    /// Explicit per-plugin overrides for launching and preloading a plugin when Runecall starts.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_launch_on_startup: BTreeMap<String, bool>,
    /// Global shortcut overrides for plugin commands, keyed by `<plugin_id>:<command_id>`.
    /// A present empty value explicitly clears a manifest `default_hotkey`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plugin_hotkeys: BTreeMap<String, String>,
    /// Global shortcut overrides for built-in Tools & Views, keyed by scope key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_hotkeys: BTreeMap<String, String>,
}

impl LocalPrefs {
    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p == id)
    }

    pub fn is_hidden(&self, id: &str) -> bool {
        self.hidden.iter().any(|h| h == id)
    }

    pub fn alias_for(&self, id: &str) -> Option<&str> {
        self.aliases.get(id).map(String::as_str)
    }

    /// Assign or clear an alias for `id`. Normalised to trimmed lowercase.
    /// Ensures one alias maps to at most one item ID.
    pub fn set_alias(&mut self, id: &str, raw_alias: &str) -> Option<String> {
        let normalized = raw_alias
            .trim()
            .to_ascii_lowercase()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join("");
        if normalized.is_empty() {
            self.aliases.remove(id);
            return None;
        }
        self.aliases.retain(|_, v| v != &normalized);
        self.aliases.insert(id.to_owned(), normalized.clone());
        Some(normalized)
    }

    /// Toggle a pin. Returns the new pinned state.
    pub fn toggle_pin(&mut self, id: &str) -> bool {
        if let Some(pos) = self.pinned.iter().position(|p| p == id) {
            self.pinned.remove(pos);
            false
        } else {
            self.pinned.push(id.to_owned());
            true
        }
    }

    /// Toggle hidden. Returns the new hidden state.
    pub fn toggle_hidden(&mut self, id: &str) -> bool {
        if let Some(pos) = self.hidden.iter().position(|h| h == id) {
            self.hidden.remove(pos);
            false
        } else {
            self.hidden.push(id.to_owned());
            true
        }
    }
}
