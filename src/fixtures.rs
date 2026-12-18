//! Deterministic demo data for headless snapshots, scripted runs, and UI tests.

use std::sync::atomic::Ordering;

use crate::app::AppState;
use crate::model::{
    AppEntry, Catalog, ClipEntry, CommandEntry, LaunchTarget, Modal, Scope, WindowEntry,
};
use crate::usage::Usage;

pub const NOW: u64 = 1_800_000_000;

pub fn demo_catalog() -> Catalog {
    let app = |name: &str, file: &str, keywords: &[&str]| AppEntry {
        id: format!("app:{}", slug(name)),
        name: name.to_owned(),
        path: format!("C:/ProgramData/Microsoft/Windows/Start Menu/Programs/{file}").into(),
        keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
    };
    let command =
        |name: &str, subtitle: &str, keywords: &[&str], target: LaunchTarget| CommandEntry {
            id: format!("cmd:{}", slug(name)),
            name: name.to_owned(),
            subtitle: subtitle.to_owned(),
            keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
            target,
        };
    Catalog {
        apps: vec![
            app(
                "Visual Studio Code",
                "Visual Studio Code.lnk",
                &["editor", "ide", "vscode"],
            ),
            app("Microsoft Edge", "Microsoft Edge.lnk", &["browser", "web"]),
            app(
                "Windows Terminal",
                "Windows Terminal.lnk",
                &["shell", "console", "powershell"],
            ),
            app("Calculator", "Calculator.lnk", &["math"]),
            app("File Explorer", "File Explorer.lnk", &["files", "folders"]),
            app("Notepad", "Notepad.lnk", &["notes", "text"]),
            app("Spotify", "Spotify.lnk", &["music"]),
            app("Figma", "Figma.lnk", &["design"]),
        ],
        commands: vec![
            command(
                "Open GitHub",
                "Repositories and pull requests",
                &["git", "web", "code"],
                LaunchTarget::Url("https://github.com".into()),
            ),
            command(
                "Deploy blog",
                "Publish and purge cache",
                &["ship", "release", "script"],
                LaunchTarget::Script {
                    program: "pwsh".into(),
                    args: vec![
                        "-NoProfile".into(),
                        "-File".into(),
                        "C:/scripts/deploy-blog.ps1".into(),
                    ],
                    cwd: Some("C:/dev/blog".into()),
                },
            ),
            command(
                "Rust std docs",
                "doc.rust-lang.org/std",
                &["rust", "reference", "documentation"],
                LaunchTarget::Url("https://doc.rust-lang.org/std/".into()),
            ),
            command(
                "Projects folder",
                "Open C:/dev",
                &["work", "code", "folder"],
                LaunchTarget::App {
                    path: "C:/dev".into(),
                    args: vec![],
                },
            ),
        ],
        issues: Vec::new(),
        scan_issues: Vec::new(),
        apps_loaded: true,
    }
}

fn slug(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

pub fn demo_windows() -> Vec<WindowEntry> {
    vec![
        WindowEntry {
            hwnd: 0x10a4,
            title: "rune-command — Visual Studio Code".into(),
            app: "Code".into(),
            minimized: false,
        },
        WindowEntry {
            hwnd: 0x20b8,
            title: "Rust Documentation — Microsoft Edge".into(),
            app: "Edge".into(),
            minimized: false,
        },
        WindowEntry {
            hwnd: 0x30cc,
            title: "Windows Terminal".into(),
            app: "Windows Terminal".into(),
            minimized: false,
        },
        WindowEntry {
            hwnd: 0x40e0,
            title: "Release notes — Notepad".into(),
            app: "Notepad".into(),
            minimized: true,
        },
        WindowEntry {
            hwnd: 0x50f2,
            title: "OpenCode".into(),
            app: "OpenCode".into(),
            minimized: false,
        },
    ]
}

pub fn demo_clips() -> Vec<ClipEntry> {
    vec![
        ClipEntry::from_text(
            "clip-demo-1".into(),
            "cargo test --workspace --all-targets".into(),
            NOW - 40,
        ),
        ClipEntry::from_text(
            "clip-demo-2".into(),
            "The quick brown fox jumps over the lazy dog.\nPack my box with five dozen liquor jugs.\nHow vexingly quick daft zebras jump!".into(),
            NOW - 9 * 60,
        ),
        ClipEntry::from_text(
            "clip-demo-3".into(),
            "https://github.com/anomalyco/rune".into(),
            NOW - 47 * 60,
        ),
        ClipEntry::from_text(
            "clip-demo-4".into(),
            "fn main() {\n    println!(\"hello from the clipboard\");\n}".into(),
            NOW - 5 * 3600,
        ),
        ClipEntry::from_text(
            "clip-demo-5".into(),
            "Remember to pick up oat milk and lemons on the way home.".into(),
            NOW - 26 * 3600,
        ),
    ]
}

pub fn demo_usage() -> Usage {
    Usage::with_entries([
        ("app:visual-studio-code".to_owned(), 14, NOW - 900),
        ("app:microsoft-edge".to_owned(), 6, NOW - 4_000),
        ("cmd:open-github".to_owned(), 5, NOW - 7_200),
        ("app:windows-terminal".to_owned(), 8, NOW - 86_400),
    ])
}

/// Fill `state` with deterministic demo data and make it visible as if just summoned.
pub fn apply_demo(state: &mut AppState) {
    state.freeze_clock = true;
    state.now = NOW;
    state.visible = true;
    state.entered = true;
    state.focused_once = false;
    state.visible_signal.store(true, Ordering::Release);
    state.catalog = demo_catalog();
    state.config_issues.clear();
    state.startup_warning = None;
    state.windows = demo_windows();
    state.clipboard.replace_all(demo_clips());
    state.usage = demo_usage();
    state.paused = false;
    state.paused_signal.store(false, Ordering::SeqCst);
    state.modal = Modal::None;
    state.notice = None;
    state.query = rune::TextEdit::new("");
    state.query.focused = true;
    state.scope = Scope::All;
    state.selected = 0;
    state.apps_loading = false;
    state.recompute(true);
}

/// Prime demo data but arm the overlay hidden, matching the real app's startup state. Headless
/// scripts can then summon it with the virtual global shortcut.
pub fn arm_hidden(state: &mut AppState) {
    apply_demo(state);
    state.visible = false;
    state.entered = false;
    state.focused_once = false;
    state.visible_signal.store(false, Ordering::Release);
    state.query.focused = false;
}

/// Default headless state: visible demo dashboard with suggestions.
pub fn scene_default(state: &mut AppState) {
    apply_demo(state);
}

pub fn scene_search(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("code");
}

pub fn scene_calc(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("sqrt(144) + 2^3");
}

pub fn scene_windows(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Windows;
    state.set_query_text("");
}

pub fn scene_windows_search(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Windows;
    state.set_query_text("rust");
}

pub fn scene_clipboard(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
}

pub fn scene_clipboard_search(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("fox");
}

/// Multi-line clipboard entry selected so the preview strip shows wrapped lines.
pub fn scene_clipboard_preview(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.selected = 1;
    state.recompute(false);
}

pub fn scene_paused(state: &mut AppState) {
    apply_demo(state);
    state.clipboard.clear();
    state.paused = true;
    state.paused_signal.store(true, Ordering::SeqCst);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.notice = Some(crate::model::Notice::success("Clipboard history paused"));
}

pub fn scene_empty(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("zzzz");
}

pub fn scene_calc_error(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("=1/0");
}

pub fn scene_issues(state: &mut AppState) {
    apply_demo(state);
    state.catalog.issues = vec![
        "commands.toml: command #2 (\"Deploy blog\"): script.cwd does not exist: C:/dev/blog"
            .into(),
        "commands.toml: command #4 (\"Old link\"): action.url must start with http:// or https://"
            .into(),
    ];
    state.startup_warning = Some(
        "Could not register Alt+Space: Conflict. Use the tray icon or edit config.toml.".into(),
    );
    state.set_query_text("deploy");
}

pub fn scene_confirm(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.modal = Modal::ClearClipboard;
}

pub fn scene_error_notice(state: &mut AppState) {
    apply_demo(state);
    state.notice = Some(crate::model::Notice::error(
        "Could not launch: The system cannot find the file specified. (os error 2)",
    ));
    state.set_query_text("deploy");
    state.notice = Some(crate::model::Notice::error(
        "Could not launch: The system cannot find the file specified. (os error 2)",
    ));
}

pub type Scene = (&'static str, fn(&mut AppState));

pub const SCENES: &[Scene] = &[
    ("default", scene_default),
    ("search", scene_search),
    ("calc", scene_calc),
    ("windows", scene_windows),
    ("windows-search", scene_windows_search),
    ("clipboard", scene_clipboard),
    ("clipboard-search", scene_clipboard_search),
    ("clipboard-preview", scene_clipboard_preview),
    ("paused", scene_paused),
    ("empty", scene_empty),
    ("calc-error", scene_calc_error),
    ("issues", scene_issues),
    ("confirm", scene_confirm),
    ("error-notice", scene_error_notice),
];
