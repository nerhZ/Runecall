//! Deterministic demo data for headless snapshots, scripted runs, and UI tests.

use std::sync::atomic::Ordering;

use rune::Pixels;

use crate::app::AppState;
use crate::file_preview::{FilePreview, FilePreviewContent};
use crate::model::{
    AppEntry, Catalog, ClipEntry, CommandEntry, FileEntry, LaunchTarget, LocalPrefs, Modal,
    Quicklink, RowKind, Scope, SnippetEntry, SubView, WindowEntry,
};
use crate::usage::Usage;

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
    state.catalog = demo_catalog();
    state.config_issues.clear();
    state.startup_warning = None;
    state.windows = demo_windows();
    state.clipboard.replace_all(demo_clips());
    state.usage = demo_usage();
    state.local = LocalPrefs::default();
    state.local.patch_notes_seen_version = crate::model::APP_VERSION.to_owned();
    state.aero_raw_scene = crate::aero::AeroRawScene::None;
    state.aero.reset();
    crate::theme::set_appearance("warm", 92, 100, true);
    state.clipboard.set_pinned(&[]);
    state.paused = false;
    state.paused_signal.store(false, Ordering::SeqCst);
    state.modal = Modal::None;
    state.notice = None;
    state.rename_draft = rune::TextEdit::new("");
    state.rename_error = None;
    state.move_draft = rune::TextEdit::new("");
    state.move_error = None;
    state.save_draft = rune::TextEdit::new("");
    state.save_error = None;
    state.backup_draft = rune::TextEdit::new("");
    state.backup_error = None;
    state.reset_file_preview();
    state.ocr_pending.clear();
    state.ocr_failed.clear();
    state.notes = crate::notes::NoteStore::default();
    state.notes_filter = rune::TextEdit::new("");
    state.timers = crate::timers::TimerState::default();
    state.timers_writable = true;
    state.timer_last_tick = NOW;
    state.timer_save_ticks = 0;
    state.brightness = crate::brightness::BrightnessState::Unknown;
    state.audio = crate::audio::AudioState::Unknown;
    state.media = crate::media::MediaState::Unknown;
    state.panel_open = false;
    state.panel_selected = 0;
    state.panel_actions.clear();
    state.panel_filter = rune::TextEdit::new("");
    state.reset_panel_scroll();
    state.script_view = None;
    state.screen_ocr = None;
    state.script_toasts.clear();
    state.script_run_seq = 0;
    state.reset_script_scroll();
    state.reset_screen_ocr_scroll();
    state.reset_palette_scroll();
    state.palette_selected = 0;
    state.subview = None;
    state.settings_window_open = false;
    state.settings_pending_focus = None;
    state.settings_tab = crate::model::SettingsTab::General;
    state
        .clip_thumbs
        .insert("clip-demo-image".to_owned(), demo_image_pixels());
    state.clip_preview = None;
    state.files = std::sync::Arc::new(Vec::new());
    state.files_loading = false;
    state.file_issues.clear();
    state.query = rune::TextEdit::new("");
    state.query.focused = true;
    state.scope = Scope::All;
    state.emoji_category = crate::emoji::EmojiCategory::All;
    state.emoji_menu = None;
    state.emoji_menu_index = 0;
    state.selected = 0;
    state.apps_loading = false;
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

pub fn scene_almost_command(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("45 yen in");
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

/// Multi-line clipboard entry selected so the split preview shows wrapped text.
pub fn scene_clipboard_preview(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.selected = 1;
    state.refresh_overlays();
}

/// Long code clip selected so the preview shows monospace, thousands-formatted counts, and
/// bottom padding/fade without clipping lines.
pub fn scene_clipboard_code(state: &mut AppState) {
    apply_demo(state);
    let code = r#"use std::collections::HashMap;

/// Count words in a piece of text while keeping the original spelling.
fn word_counts(input: &str) -> HashMap<&str, usize> {
    let mut counts = HashMap::new();
    for word in input.split_whitespace() {
        *counts.entry(word).or_insert(0) += 1;
    }
    counts
}

/// Render a frequency table sorted by count (descending) then word.
fn print_report(title: &str, counts: &HashMap<&str, usize>) {
    println!("{title}");
    println!("{}", "-".repeat(title.len()));
    let mut rows: Vec<(&str, usize)> = counts.iter().map(|(w, c)| (*w, *c)).collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    for (word, count) in rows {
        println!("{word:>16} : {count}");
    }
}

fn main() {
    let sample = "the quick brown fox jumps over the lazy dog \
                  the quick brown fox jumps over the lazy dog again";
    let counts = word_counts(sample);
    print_report("Word frequencies", &counts);
    let total: usize = counts.values().sum();
    println!("total words: {total}");
}

// extra notes: this clipboard entry is intentionally long enough to overflow the preview pane
// so padding, scrolling, and the bottom fade mask can be inspected in the headless snapshot.
// 1. Select another entry and come back to confirm preview scroll reset.
// 2. Ctrl+Enter copies the whole snippet without pasting.
// 3. Enter pastes it into the previously focused window after restoring focus.
// 4. Long lines should wrap inside the padded scroll container rather than clipping.
// 5. Trailing lines remain reachable with the wheel or arrow keys.
// 6. The bottom fade only appears while more content remains below the fold.
// 7. Metadata counts use thousands separators for readability.
// 8. Source app appears in the uppercase header line with kind and age.
// 9. No duplicate bold Text heading is rendered above the body.
// 10. Footer shows Ctrl+Enter Copy for copy-only behaviour.
"#;
    let long = ClipEntry::from_text("clip-long-code".into(), code.into(), NOW - 2 * 3600)
        .with_source_app(Some("Visual Studio Code".into()));
    let mut entries = state.clipboard.read().entries.clone();
    entries.insert(0, long);
    state.clipboard.replace_all(entries);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.selected = 0;
    state.refresh_overlays();
}

pub fn scene_clipboard_color(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    if let Some(index) = state.results.iter().position(|r| r.id == "clip-demo-4") {
        state.selected = index;
    }
    state.refresh_overlays();
}

pub fn scene_clipboard_image(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    if let Some(index) = state.results.iter().position(|r| r.id == "clip-demo-image") {
        state.selected = index;
    }
    state.refresh_overlays();
    state
        .clip_thumbs
        .insert("clip-demo-image".to_owned(), demo_image_pixels());
    state.clip_preview = Some(("clip-demo-image".to_owned(), demo_image_pixels()));
}

pub fn scene_action_panel(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("terminal");
    if let Some(index) = state.results.iter().position(|r| r.kind == RowKind::Window) {
        state.selected = index;
    }
    state.refresh_overlays();
    state.panel_open = true;
    state.panel_selected = 0;
    state.refresh_overlays();
}

fn open_settings_scene(state: &mut AppState, tab: crate::model::SettingsTab) {
    state.visible = false;
    state.entered = false;
    state.focused_once = false;
    state.query.focused = false;
    state.settings_window_open = true;
    state.settings_tab = tab;
    let key = state.settings_initial_focus_key();
    state.settings_pending_focus = Some(key);
    state.refresh_overlays();
}

pub fn scene_settings(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec!["app:visual-studio-code".into()];
    state.local.hidden = vec!["app:spotify".into()];
    state.refresh_overlays();
    open_settings_scene(state, crate::model::SettingsTab::General);
}

pub fn scene_settings_appearance(state: &mut AppState) {
    apply_demo(state);
    state.settings.theme = "ocean".into();
    state.settings.panel_opacity = 88;
    state.settings.font_scale = 110;
    crate::theme::set_appearance("ocean", 88, 110, true);
    state.refresh_overlays();
    open_settings_scene(state, crate::model::SettingsTab::Appearance);
}

pub fn scene_settings_applications(state: &mut AppState) {
    apply_demo(state);
    state.local.set_alias("app:visual-studio-code", "vsc");
    state
        .local
        .app_hotkeys
        .insert("app:visual-studio-code".into(), "ctrl+alt+v".into());
    state.local.hidden.push("app:spotify".into());
    open_settings_scene(state, crate::model::SettingsTab::Applications);
}

pub fn scene_settings_files(state: &mut AppState) {
    apply_demo(state);
    state.settings.file_search = true;
    state.settings.file_search_specific_folders = true;
    state.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Projects".into()];
    state.files = std::sync::Arc::new(demo_files());
    state.files_loading = false;
    open_settings_scene(state, crate::model::SettingsTab::Files);
}

pub fn scene_settings_hotkeys(state: &mut AppState) {
    apply_demo(state);
    state
        .local
        .app_hotkeys
        .insert("app:visual-studio-code".into(), "ctrl+alt+v".into());
    state.local.set_alias("app:visual-studio-code", "vsc");
    open_settings_scene(state, crate::model::SettingsTab::Hotkeys);
}

pub fn scene_settings_guide(state: &mut AppState) {
    apply_demo(state);
    open_settings_scene(state, crate::model::SettingsTab::Guide);
}

fn scene_theme(state: &mut AppState, key: &str) {
    apply_demo(state);
    state.settings.theme = key.into();
    crate::theme::set_appearance(key, 92, 100, true);
    state.refresh_overlays();
}

pub fn scene_theme_paper(state: &mut AppState) {
    scene_theme(state, "paper");
}

pub fn scene_theme_blush(state: &mut AppState) {
    scene_theme(state, "blush");
}

pub fn scene_theme_aero(state: &mut AppState) {
    scene_theme(state, "aero");
}

pub fn scene_aero_base(state: &mut AppState) {
    scene_theme(state, "aero");
    state.settings.panel_opacity = 100;
    crate::theme::set_appearance("aero", 100, 100, false);
    state.aero_raw_scene = crate::aero::AeroRawScene::Base;
}

pub fn scene_aero_backdrop(state: &mut AppState) {
    scene_theme(state, "aero");
    state.settings.panel_opacity = 100;
    crate::theme::set_appearance("aero", 100, 100, false);
    state.aero_raw_scene = crate::aero::AeroRawScene::FirstFrame;
}

pub fn scene_theme_ocean(state: &mut AppState) {
    scene_theme(state, "ocean");
}

pub fn scene_theme_violet(state: &mut AppState) {
    scene_theme(state, "violet");
}

pub fn scene_theme_rose(state: &mut AppState) {
    scene_theme(state, "rose");
}

pub fn scene_theme_forest(state: &mut AppState) {
    scene_theme(state, "forest");
}

pub fn scene_theme_oled(state: &mut AppState) {
    scene_theme(state, "oled");
}

pub fn scene_theme_paper_settings(state: &mut AppState) {
    scene_theme(state, "paper");
    open_settings_scene(state, crate::model::SettingsTab::General);
}

pub fn scene_theme_paper_confirm(state: &mut AppState) {
    scene_theme(state, "paper");
    state.scope = Scope::Clipboard;
    state.set_query_text("");
    state.modal = Modal::ClearClipboard;
}

pub fn scene_emoji(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec![
        "emoji:1f496".into(),
        "emoji:1f44b".into(),
        "emoji:1f44d".into(),
        "emoji:1f680".into(),
        "emoji:1f389".into(),
        "emoji:1f64f".into(),
    ];
    state.emoji_category = crate::emoji::EmojiCategory::All;
    state.emoji_menu = None;
    state.emoji_menu_index = 0;
    state.panel_open = false;
    state.scope = Scope::Emoji;
    state.selected = 0;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_overlays();
}

pub fn scene_emoji_18(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec![
        "emoji:1faeb".into(),
        "emoji:1faf9".into(),
        "emoji:1fafa".into(),
        "emoji:1facc".into(),
        "emoji:1fadd".into(),
        "emoji:1f6d9".into(),
        "emoji:1fa8b".into(),
        "emoji:1fa8c".into(),
        "emoji:1fa8d".into(),
        "emoji:1f1ec-1f1e7".into(),
        "emoji:0031-fe0f-20e3".into(),
        "emoji:1f468-200d-1f469-200d-1f467-200d-1f466".into(),
        "emoji:1f469-200d-1f4bb".into(),
    ];
    state.emoji_category = crate::emoji::EmojiCategory::All;
    state.emoji_menu = None;
    state.emoji_menu_index = 0;
    state.panel_open = false;
    state.local.emoji_skin_tone = 3;
    state.scope = Scope::Emoji;
    state.selected = 0;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_overlays();
}

fn scene_onboarding_slide(state: &mut AppState, slide: usize) {
    apply_demo(state);
    state.local.onboarding_complete = Some(false);
    state.modal = Modal::Onboarding;
    state.onboarding_slide = slide.min(crate::onboarding::SLIDE_COUNT - 1);
    state.onboarding_direction = 0;
    state.onboarding_motion_started = None;
    state.onboarding_pulse.set(1.0);
    state.onboarding_caret.set(1.0);
    state.onboarding_hotkey_ok = false;
    state.refresh_overlays();
}

pub fn scene_onboarding(state: &mut AppState) {
    scene_onboarding_slide(state, 0);
}

pub fn scene_onboarding_action_button(state: &mut AppState) {
    scene_onboarding_slide(state, 1);
}

pub fn scene_onboarding_type(state: &mut AppState) {
    scene_onboarding_slide(state, 2);
}

pub fn scene_onboarding_views(state: &mut AppState) {
    scene_onboarding_slide(state, 3);
}

pub fn scene_onboarding_actions(state: &mut AppState) {
    scene_onboarding_slide(state, 4);
}

pub fn scene_onboarding_emoji(state: &mut AppState) {
    scene_onboarding_slide(state, 5);
}

pub fn scene_onboarding_settings(state: &mut AppState) {
    scene_onboarding_slide(state, 6);
}

pub fn scene_hidden_pinned(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec![
        "app:visual-studio-code".into(),
        "clip-demo-1".into(),
        "snippet:todays-date".into(),
    ];
    state.local.hidden = vec!["app:spotify".into(), "win:50f2".into()];
    state.refresh_overlays();
    state.subview = Some(SubView::HiddenPinned);
    state.refresh_overlays();
}

pub fn demo_files() -> Vec<FileEntry> {
    [
        "C:/dev/runecall/src/main.rs",
        "C:/dev/runecall/src/view.rs",
        "C:/dev/runecall/README.md",
        "C:/dev/runecall/scripts/snapshots.ps1",
        "C:/dev/blog/2026/release-report.md",
        "C:/dev/blog/2026/report-notes.txt",
        "C:/dev/blog/2026/cover.png",
        "C:/dev/blog/2026/final-report.pdf",
        "C:/Users/you/Documents/quarterly-report.docx",
        "C:/Users/you/Downloads/archive.zip",
    ]
    .into_iter()
    .map(|p| FileEntry::from_path(p.into()))
    .collect()
}

pub fn scene_convert_unit(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("10 km to mi");
}

pub fn scene_convert_color(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("#7c88ff to rgb");
}

pub fn scene_convert_timestamp(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("1700000000 to utc");
}

pub fn scene_convert_timezone(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("14:30 utc to jst");
}

pub fn scene_files(state: &mut AppState) {
    apply_demo(state);
    state.files = std::sync::Arc::new(demo_files());
    state.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
    state.set_query_text("f report");
    if let Some(path) = state.selected_row().and_then(|row| match &row.action {
        crate::model::Action::OpenFile { path } => Some(path.clone()),
        _ => None,
    }) {
        state.file_preview = Some(FilePreview {
            name: path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string()),
            size: 18_432,
            modified: Some("2026-03-12 09:30".into()),
            content: FilePreviewContent::Text {
                text: "Quarterly report\n\nRevenue grew 18% with strong demand across all regions.\nNext release focuses on image text, previews, and faster search."
                    .into(),
                truncated: false,
            },
            path,
        });
    }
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
        "commands.toml: command #2 (\"Deploy blog\"): script.cwd is not a directory: C:/dev/blog"
            .into(),
        "commands.toml: command #4 (\"Old link\"): url must start with http:// or https://".into(),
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

pub fn scene_kill_confirm(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Windows;
    state.set_query_text("");
    state.selected = 2;
    state.refresh_overlays();
    state.modal = Modal::KillProcess {
        pid: 4424,
        name: "Windows Terminal".into(),
    };
}

pub fn scene_error_notice(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("deploy");
    state.notice = Some(crate::model::Notice::error(
        "Could not launch: The system cannot find the file specified. (os error 2)",
    ));
}

pub fn demo_notes() -> crate::notes::NoteStore {
    use crate::notes::{NoteEntry, NoteStore};
    NoteStore {
        dir: Some(std::path::PathBuf::from(r"C:\Users\you\AppData\Local\Runecall\notes")),
        active_id: Some("Release checklist.md".into()),
        notes: vec![
            NoteEntry {
                id: "Release checklist.md".into(),
                title: "Release checklist".into(),
                body: "# Release checklist\n\nShip **Phase A** with:\n\n- [x] Timers and Pomodoro\n- [x] Read-only notes in `notes\\`\n- [ ] Developer generators\n\n> Run `cargo test` before tagging.\n\n```powershell\ncargo test --quiet\n```\n\nOpen [release docs](https://example.com/docs).".into(),
                created_at: NOW - 7_200,
                updated_at: NOW - 120,
                truncated: false,
            },
            NoteEntry {
                id: "Ideas.md".into(),
                title: "Ideas".into(),
                body: "Try a **notes hotkey** in Settings next.\n\nAdd *quick capture* later.".into(),
                created_at: NOW - 30_000,
                updated_at: NOW - 43_200,
                truncated: false,
            },
            NoteEntry {
                id: "Groceries.md".into(),
                title: "Groceries".into(),
                body: "- [ ] oat milk\n- [ ] lemons\n- [x] coffee beans".into(),
                created_at: NOW - 86_400,
                updated_at: NOW - 90_000,
                truncated: false,
            },
        ],
    }
}

pub fn scene_notes(state: &mut AppState) {
    apply_demo(state);
    state.notes = demo_notes();
    state.subview = Some(SubView::Notes);
    state.notes_filter = rune::TextEdit::new("");
    state.refresh_overlays();
}

pub fn scene_note_zoom(state: &mut AppState) {
    apply_demo(state);
    state.notes = demo_notes();
    state.subview = Some(SubView::Notes);
    state.notes_filter = rune::TextEdit::new("");
    state.modal = Modal::NoteZoom {
        id: "Release checklist.md".into(),
    };
    state.refresh_overlays();
}

pub fn scene_notes_empty(state: &mut AppState) {
    apply_demo(state);
    state.notes = crate::notes::NoteStore {
        dir: Some(std::path::PathBuf::from(
            r"C:\Users\you\AppData\Local\Runecall\notes",
        )),
        ..Default::default()
    };
    state.subview = Some(SubView::Notes);
    state.notes_filter = rune::TextEdit::new("");
    state.refresh_overlays();
}

pub fn scene_gen(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("gen");
}

pub fn scene_commands(state: &mut AppState) {
    apply_demo(state);
    state.local.pinned = vec!["clip-demo-2".into()];
    state.clipboard.set_pinned(&state.local.pinned);
    state.set_query_text("my");
}

pub fn scene_applications(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Applications;
    state.set_query_text("");
}

pub fn scene_notes_scope(state: &mut AppState) {
    apply_demo(state);
    state.notes = demo_notes();
    state.scope = Scope::Notes;
    state.set_query_text("");
}

pub fn scene_timers(state: &mut AppState) {
    use crate::timers::{StopwatchState, TimerKind, TimerState};
    apply_demo(state);
    let mut timers = TimerState::default();
    let _ = timers.start_countdown("Tea", 15 * 60, NOW);
    if let Some(entry) = timers.timers.first_mut() {
        entry.remaining_secs = 14 * 60 + 35;
    }
    let _ = timers.start_pomodoro(25 * 60, 5 * 60, NOW);
    if let Some(entry) = timers.timers.first_mut() {
        entry.total_secs = 5 * 60;
        entry.remaining_secs = 4 * 60 + 12;
        if let TimerKind::Pomodoro { on_break, .. } = &mut entry.kind {
            *on_break = true;
        }
    }
    timers.stopwatch = StopwatchState {
        running: true,
        elapsed_secs: 12 * 60 + 34,
    };
    state.timers = timers;
    state.set_query_text("timer");
}

pub fn scene_brightness(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("brightness");
}

pub fn scene_brightness_unsupported(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("brightness");
    state.brightness = crate::brightness::BrightnessState::Unsupported(
        "Brightness control is not supported on this display.".to_owned(),
    );
    state.invalidate_snapshot();
    state.recompute(true);
}

pub fn scene_audio_volume(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("volume");
}

pub fn scene_audio_devices(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("output devices");
}

pub fn scene_media(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("now playing");
}

pub fn scene_media_none(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("now playing");
    state.media = crate::media::MediaState::NoSession;
    state.invalidate_snapshot();
    state.recompute(true);
}

pub fn scene_screen_ocr(state: &mut AppState) {
    apply_demo(state);
    state.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Text(
        "Quarterly roadmap\n\nCopy text from screenshots\nDesign review notes\nSelect text on screen with Runecall"
            .to_owned(),
    ));
    state.subview = Some(SubView::ScreenOcr);
    state.reset_screen_ocr_scroll();
    state.refresh_overlays();
}

pub fn scene_screen_ocr_empty(state: &mut AppState) {
    apply_demo(state);
    state.screen_ocr = Some(crate::screen_ocr::ScreenOcrOutcome::Empty);
    state.subview = Some(SubView::ScreenOcr);
    state.reset_screen_ocr_scroll();
    state.refresh_overlays();
}

pub fn scene_color_picker(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("eyedropper");
}

pub fn scene_picked_color(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("#3a86ff");
    state.notice = Some(crate::model::Notice::success("Picked #3a86ff"));
}

pub fn scene_color_palette(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("all colours");
    state.subview = Some(SubView::ColorPalette);
    state.reset_palette_scroll();
    state.palette_selected = 0;
    state.refresh_overlays();
}

pub fn scene_patch_notes(state: &mut AppState) {
    apply_demo(state);
    state.modal = Modal::PatchNotes;
    state.refresh_overlays();
}

pub fn scene_dependencies(state: &mut AppState) {
    apply_demo(state);
    state.modal = Modal::MissingDependencies(crate::model::DependencyPrompt {
        feature: "Text from Screen".into(),
        tools: vec!["grim".into(), "slurp".into(), "tesseract".into()],
        command: Some("sudo pacman -S --needed grim slurp tesseract tesseract-data-eng".into()),
        copied: false,
        copy_error: None,
    });
    state.refresh_overlays();
}

pub type Scene = (&'static str, fn(&mut AppState));

pub const SCENES: &[Scene] = &[
    ("default", scene_default),
    ("search", scene_search),
    ("calc", scene_calc),
    ("almost-command", scene_almost_command),
    ("convert-unit", scene_convert_unit),
    ("convert-color", scene_convert_color),
    ("convert-timestamp", scene_convert_timestamp),
    ("convert-timezone", scene_convert_timezone),
    ("files", scene_files),
    ("windows", scene_windows),
    ("windows-search", scene_windows_search),
    ("clipboard", scene_clipboard),
    ("clipboard-search", scene_clipboard_search),
    ("clipboard-preview", scene_clipboard_preview),
    ("clipboard-code", scene_clipboard_code),
    ("clipboard-color", scene_clipboard_color),
    ("clipboard-image", scene_clipboard_image),
    ("action-panel", scene_action_panel),
    ("settings", scene_settings),
    ("settings-applications", scene_settings_applications),
    ("settings-files", scene_settings_files),
    ("settings-hotkeys", scene_settings_hotkeys),
    ("settings-guide", scene_settings_guide),
    ("settings-appearance", scene_settings_appearance),
    ("theme-paper", scene_theme_paper),
    ("theme-blush", scene_theme_blush),
    ("theme-aero", scene_theme_aero),
    ("aero-base", scene_aero_base),
    ("aero-backdrop", scene_aero_backdrop),
    ("theme-ocean", scene_theme_ocean),
    ("theme-violet", scene_theme_violet),
    ("theme-rose", scene_theme_rose),
    ("theme-forest", scene_theme_forest),
    ("theme-oled", scene_theme_oled),
    ("theme-paper-settings", scene_theme_paper_settings),
    ("theme-paper-confirm", scene_theme_paper_confirm),
    ("onboarding", scene_onboarding),
    ("onboarding-action-button", scene_onboarding_action_button),
    ("onboarding-type", scene_onboarding_type),
    ("onboarding-views", scene_onboarding_views),
    ("onboarding-actions", scene_onboarding_actions),
    ("onboarding-emoji", scene_onboarding_emoji),
    ("onboarding-settings", scene_onboarding_settings),
    ("emoji", scene_emoji),
    ("emoji-18", scene_emoji_18),
    ("applications", scene_applications),
    ("hidden-pinned", scene_hidden_pinned),
    ("paused", scene_paused),
    ("empty", scene_empty),
    ("calc-error", scene_calc_error),
    ("issues", scene_issues),
    ("confirm", scene_confirm),
    ("kill-confirm", scene_kill_confirm),
    ("error-notice", scene_error_notice),
    ("timers", scene_timers),
    ("brightness", scene_brightness),
    ("brightness-unsupported", scene_brightness_unsupported),
    ("audio-volume", scene_audio_volume),
    ("audio-devices", scene_audio_devices),
    ("media", scene_media),
    ("media-none", scene_media_none),
    ("screen-ocr", scene_screen_ocr),
    ("screen-ocr-empty", scene_screen_ocr_empty),
    ("color-picker", scene_color_picker),
    ("picked-color", scene_picked_color),
    ("color-palette", scene_color_palette),
    ("patch-notes", scene_patch_notes),
    ("dependencies", scene_dependencies),
    ("gen", scene_gen),
    ("commands", scene_commands),
    ("notes-scope", scene_notes_scope),
    ("notes", scene_notes),
    ("note-zoom", scene_note_zoom),
    ("notes-empty", scene_notes_empty),
];
