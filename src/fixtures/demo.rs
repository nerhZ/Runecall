use super::*;

pub const NOW: u64 = 1_800_000_000;

pub fn demo_catalog() -> Catalog {
    let app = |name: &str, file: &str, keywords: &[&str]| {
        let mut entry = AppEntry::shortcut(
            format!("app:{}", slug(name)),
            name.to_owned(),
            format!("C:/ProgramData/Microsoft/Windows/Start Menu/Programs/{file}").into(),
            keywords.iter().map(|k| (*k).to_owned()).collect(),
        );
        entry.icon_key = Some(format!(
            "C:/ProgramData/Microsoft/Windows/Start Menu/Programs/{file}"
        ));
        entry
    };
    let command =
        |name: &str, subtitle: &str, keywords: &[&str], target: LaunchTarget| CommandEntry {
            id: format!("cmd:{}", slug(name)),
            name: name.to_owned(),
            subtitle: subtitle.to_owned(),
            keywords: keywords.iter().map(|k| (*k).to_owned()).collect(),
            target,
            quicklink: None,
            hotkey: String::new(),
        };
    let mut noisy = app("Uninstall Helper", "Uninstall Helper.lnk", &["uninstall"]);
    noisy.tier = crate::model::AppTier::Noise;
    let mut quicklink = command(
        "GitHub Search",
        "Search repositories on GitHub",
        &["gh", "git", "search"],
        LaunchTarget::Url("https://github.com/search?q={query}".into()),
    );
    quicklink.quicklink = Some(Quicklink {
        pattern: "gh {query}".into(),
        url_template: "https://github.com/search?q={query}".into(),
    });
    Catalog {
        apps: vec![
            app(
                "Visual Studio Code",
                "Visual Studio Code.lnk",
                &["editor", "ide", "vscode", "code"],
            ),
            app(
                "Microsoft Edge",
                "Microsoft Edge.lnk",
                &["browser", "web", "edge"],
            ),
            app(
                "Windows Terminal",
                "Windows Terminal.lnk",
                &["shell", "console", "powershell", "terminal"],
            ),
            app("Calculator", "Calculator.lnk", &["math", "calc"]),
            app("File Explorer", "File Explorer.lnk", &["files", "folders"]),
            app("Notepad", "Notepad.lnk", &["notes", "text"]),
            app("Spotify", "Spotify.lnk", &["music"]),
            app("Figma", "Figma.lnk", &["design"]),
            noisy,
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
                    output: crate::model::ScriptOutputMode::Silent,
                    pattern: None,
                },
            ),
            command(
                "Rust std docs",
                "doc.rust-lang.org/std",
                &["rust", "reference", "documentation"],
                LaunchTarget::Url("https://doc.rust-lang.org/std/".into()),
            ),
            quicklink,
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
        snippets: vec![
            SnippetEntry {
                id: "snippet:todays-date".into(),
                name: "Today's date".into(),
                keyword: Some(";date".into()),
                pattern: None,
                text: "{date}".into(),
                hotkey: String::new(),
            },
            SnippetEntry {
                id: "snippet:email-sign-off".into(),
                name: "Email sign-off".into(),
                keyword: Some(";sig".into()),
                pattern: None,
                text: "Best,\nAlex{cursor}".into(),
                hotkey: String::new(),
            },
            SnippetEntry {
                id: "snippet:meeting-notes".into(),
                name: "Meeting notes".into(),
                keyword: Some(";notes".into()),
                pattern: None,
                text: "## Meeting notes - {date}\n\nAttendees:\n- \n\nAction items:\n- {cursor}"
                    .into(),
                hotkey: String::new(),
            },
        ],
        issues: Vec::new(),
        scan_issues: Vec::new(),
        apps_loaded: true,
    }
}

pub(super) fn slug(name: &str) -> String {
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
            title: "Runecall - Visual Studio Code".into(),
            app: "Visual Studio Code".into(),
            pid: 4200,
            minimized: false,
            icon_key: None,
        },
        WindowEntry {
            hwnd: 0x20b8,
            title: "Rust Documentation - Microsoft Edge".into(),
            app: "Microsoft Edge".into(),
            pid: 4312,
            minimized: false,
            icon_key: None,
        },
        WindowEntry {
            hwnd: 0x30cc,
            title: "Windows Terminal".into(),
            app: "Windows Terminal".into(),
            pid: 4424,
            minimized: false,
            icon_key: None,
        },
        WindowEntry {
            hwnd: 0x40e0,
            title: "Weekly planning notes".into(),
            app: "Notepad".into(),
            pid: 4536,
            minimized: true,
            icon_key: None,
        },
        WindowEntry {
            hwnd: 0x50f2,
            title: "OpenCode".into(),
            app: "OpenCode".into(),
            pid: 4648,
            minimized: false,
            icon_key: None,
        },
    ]
}

pub fn demo_clips() -> Vec<ClipEntry> {
    let text = |id: &str, body: &str, ago: u64, source: &str| {
        ClipEntry::from_text(id.into(), body.into(), NOW - ago).with_source_app(Some(source.into()))
    };
    vec![
        text(
            "clip-demo-1",
            "cargo test --workspace --all-targets",
            40,
            "Windows Terminal",
        ),
        text(
            "clip-demo-2",
            "The quick brown fox jumps over the lazy dog.\nPack my box with five dozen liquor jugs.\nHow vexingly quick daft zebras jump!",
            9 * 60,
            "Zen Browser",
        ),
        text(
            "clip-demo-3",
            "https://github.com/anomalyco/rune",
            47 * 60,
            "Zen Browser",
        ),
        text("clip-demo-4", "#7C88FF", 5 * 3600, "Figma"),
        text(
            "clip-demo-5",
            "fn main() {\n    println!(\"hello from the clipboard\");\n}",
            6 * 3600,
            "Visual Studio Code",
        ),
        ClipEntry::from_image(
            "clip-demo-image".into(),
            "img-demo.png".into(),
            96,
            64,
            NOW - 8 * 3600,
        )
        .with_ocr_text(Some("Design review\nCopy text from images".into()))
        .with_source_app(Some("Snipping Tool".into())),
        text(
            "clip-demo-6",
            "Remember to pick up oat milk and lemons on the way home.",
            26 * 3600,
            "Notes",
        ),
    ]
}

/// Synthetic preview pixels for the demo image clip so headless snapshots show the image layout.
pub fn demo_image_pixels() -> Pixels {
    let (w, h) = (96u32, 64u32);
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let fy = y as f32 / h as f32;
            let r = (60.0 + 120.0 * fx) as u8;
            let g = (80.0 + 60.0 * fy) as u8;
            let b = (230.0 - 40.0 * fx) as u8;
            let alpha = 255u8;
            let i = ((y * w + x) * 4) as usize;
            data[i..i + 4].copy_from_slice(&[r, g, b, alpha]);
        }
    }
    Pixels::from_rgba(w, h, data)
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
    state.catalog.data = demo_catalog();
    state.config_issues.clear();
    state.startup_warning = None;
    state.catalog.windows = demo_windows();
    state.clipboard.store.replace_all(demo_clips());
    state.usage = demo_usage();
    state.local = LocalPrefs::default();
    state.local.patch_notes_seen_version = crate::model::APP_VERSION.to_owned();
    state.appearance.raw_scene = crate::aero::AeroRawScene::None;
    state.appearance.aero.reset();
    crate::theme::set_appearance("warm", 92, 100, true);
    state.clipboard.store.set_pinned(&[]);
    state.clipboard.paused = false;
    state.paused_signal.store(false, Ordering::SeqCst);
    state.overlays.modal = Modal::None;
    state.overlays.notice = None;
    state.overlays.rename_draft = rune::TextEdit::new("");
    state.overlays.rename_error = None;
    state.overlays.move_draft = rune::TextEdit::new("");
    state.overlays.move_error = None;
    state.overlays.save_draft = rune::TextEdit::new("");
    state.overlays.save_error = None;
    state.overlays.backup_draft = rune::TextEdit::new("");
    state.overlays.backup_error = None;
    state.reset_file_preview();
    state.clipboard.ocr_pending.clear();
    state.clipboard.ocr_failed.clear();
    state.timers.data = crate::timers::TimerState::default();
    state.timers.writable = true;
    state.timers.last_tick = NOW;
    state.timers.save_ticks = 0;
    state.system.brightness = crate::brightness::BrightnessState::Unknown;
    state.system.audio = crate::audio::AudioState::Unknown;
    state.system.media = crate::media::MediaState::Unknown;
    state.overlays.panel_open = false;
    state.overlays.panel_selected = 0;
    state.overlays.panel_actions.clear();
    state.overlays.panel_filter = rune::TextEdit::new("");
    state.scroll.panel.reset();
    state.overlays.script_view = None;
    state.overlays.screen_ocr = None;
    state.overlays.script_toasts.clear();
    state.overlays.script_run_seq = 0;
    state.scroll.script.reset();
    state.scroll.screen_ocr.reset();
    state.scroll.palette.reset();
    state.overlays.palette_selected = 0;
    state.overlays.subview = None;
    state.plugins.view = None;
    state.plugins.retained_views.clear();
    state.plugins.clear_artwork_cache();
    state.plugins.icons.clear();
    state.plugins.artwork_generation = state.plugins.artwork_generation.wrapping_add(1);
    state.plugins.installed.clear();
    state.plugins.issues.clear();
    state.plugins.indices.clear();
    state.settings_ui.window_open = false;
    state.settings_ui.pending_focus = None;
    state.settings_ui.tab = crate::model::SettingsTab::General;
    state
        .clipboard
        .thumbs
        .insert("clip-demo-image".to_owned(), demo_image_pixels());
    state.clipboard.preview = None;
    state.files.index.entries = std::sync::Arc::new(Vec::new());
    state.files.index.loading = false;
    state.files.index.issues.clear();
    state.search.query = rune::TextEdit::new("");
    state.search.query.focused = true;
    state.search.scope = Scope::All;
    state.search.emoji_category = crate::emoji::EmojiCategory::All;
    state.search.emoji_menu = None;
    state.search.emoji_menu_index = 0;
    state.search.selected = 0;
    state.catalog.apps_loading = false;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_applications_visible();
}

/// Prime demo data but arm the overlay hidden, matching the real app's startup state. Headless
/// scripts can then summon it with the virtual global shortcut.
pub fn arm_hidden(state: &mut AppState) {
    apply_demo(state);
    state.visible = false;
    state.entered = false;
    state.focused_once = false;
    state.visible_signal.store(false, Ordering::Release);
    state.search.query.focused = false;
}
