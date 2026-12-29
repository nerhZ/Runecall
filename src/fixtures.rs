//! Deterministic demo data for headless snapshots, scripted runs, and UI tests.

use std::sync::atomic::Ordering;

use rune::Pixels;

use crate::app::AppState;
use crate::file_preview::{FilePreview, FilePreviewContent};
use crate::model::{
    AppEntry, Catalog, ClipEntry, CommandEntry, FileEntry, LaunchTarget, LocalPrefs, Modal,
    Quicklink, RowKind, Scope, SnippetEntry, SubView, WindowEntry,
};
use crate::plugins::artwork::artwork_cache_key;
use crate::plugins::ui_state::PluginViewState;
use crate::usage::Usage;
use runecall_plugin_proto::ui::{
    Accessory, Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, DetailContent,
    DetailView, FilterDropdown, FilterOption, FormField, FormFieldKind, FormView, GridAspect,
    GridItem, GridSection, GridView, IconRef, IconSource, ListItem, ListSection, ListView,
    MetadataItem, NavDirective, RenderFrame, Toast, ToastStyle, Tone, View,
};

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
    state.plugin_view = None;
    state.plugin_form_edits.clear();
    state.plugin_artwork.clear();
    state.plugin_icons.clear();
    state.plugin_artwork_generation = state.plugin_artwork_generation.wrapping_add(1);
    state.plugins.clear();
    state.plugin_issues.clear();
    state.plugin_indices.clear();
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

pub fn scene_settings_plugins(state: &mut AppState) {
    apply_demo(state);
    let manifest: runecall_plugin_proto::manifest::PluginManifest = toml::from_str(&format!(
        r#"
id = "demo-ui"
name = "Demo UI"
version = "1.2.3"
protocol = {}
description = "Search and control demo playback from Runecall."
author = "Runecall"
executable = "demo-ui.exe"

[[commands]]
id = "search"
title = "Spotify Search"
mode = "view"
keyword = "sp"
default_hotkey = "Alt+S"

[[commands]]
id = "connect"
title = "Spotify Connect"
mode = "view"
keyword = "con"

[[commands]]
id = "toggle"
title = "Play Pause"
mode = "no-view"
default_hotkey = "Alt+P"
"#,
        runecall_plugin_proto::PROTOCOL_VERSION
    ))
    .expect("settings plugin snapshot manifest");
    state.plugins = vec![crate::plugins::DiscoveredPlugin {
        manifest,
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo-ui"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo-ui/demo-ui.exe"),
        is_dev: false,
    }];
    state.plugin_settings_subtab = crate::model::PluginSettingsSubTab::Installed;
    open_settings_scene(state, crate::model::SettingsTab::Plugins);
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

pub fn scene_emoticons(state: &mut AppState) {
    apply_demo(state);
    state.emoji_tab = crate::emoji::EmojiTab::Emoticons;
    state.emoticon_category = crate::kaomoji::EmoticonCategory::All;
    state.emoji_menu = None;
    state.emoji_menu_index = 0;
    state.panel_open = false;
    state.scope = Scope::Emoji;
    state.selected = 0;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_overlays();
}

/// Emoticons tab with the category dropdown open, showing the display order (Classic ASCII last).
pub fn scene_emoticons_category_menu(state: &mut AppState) {
    scene_emoticons(state);
    state.emoji_menu = Some(crate::emoji::EmojiDropdown::Category);
    state.emoji_menu_index = 0;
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

pub fn scene_onboarding_plugins(state: &mut AppState) {
    scene_onboarding_slide(state, 2);
}

pub fn scene_onboarding_type(state: &mut AppState) {
    scene_onboarding_slide(state, 3);
}

pub fn scene_onboarding_views(state: &mut AppState) {
    scene_onboarding_slide(state, 4);
}

pub fn scene_onboarding_actions(state: &mut AppState) {
    scene_onboarding_slide(state, 5);
}

pub fn scene_onboarding_emoji(state: &mut AppState) {
    scene_onboarding_slide(state, 6);
}

pub fn scene_onboarding_settings(state: &mut AppState) {
    scene_onboarding_slide(state, 7);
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

/// Install deterministic detached-preview data for interaction tests.
pub fn install_preview_window_demo(state: &mut AppState) {
    apply_demo(state);
    state.files = std::sync::Arc::new(demo_files());
    state.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
    state.set_query_text("f report");
    let path = state
        .selected_row()
        .and_then(|row| match &row.action {
            crate::model::Action::OpenFile { path } => Some(path.clone()),
            _ => None,
        })
        .unwrap_or_else(|| std::path::PathBuf::from("C:/dev/runecall.log"));
    let mut text = String::new();
    for index in 0..40 {
        text.push_str(&format!(
            "2026-04-09 14:{:02}:{:02} :: Function Check_StepInstalled : step {index:02} completed with processor verification and a fairly long trailing detail for wrapping.\n",
            index,
            (index * 7) % 60
        ));
    }
    state.file_preview = Some(FilePreview {
        name: "runecall.log".into(),
        size: 25_900,
        modified: Some("2026-04-09 14:29".into()),
        content: FilePreviewContent::Text {
            text,
            truncated: false,
        },
        path,
    });
    state.preview_window_open = true;
    state.preview_window_wrap = true;
    state.preview_window_scroll_offset = 0.0;
    state.preview_window_scroll_max = 0.0;
}

pub fn scene_preview_window(state: &mut AppState) {
    install_preview_window_demo(state);
    state.refresh_overlays();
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

pub fn scene_update(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("update");
}

pub fn scene_alias(state: &mut AppState) {
    apply_demo(state);
    state
        .local
        .aliases
        .insert("app:spotify".into(), "sp".into());
    state.set_query_text("sptoif");
}

pub fn scene_applications(state: &mut AppState) {
    apply_demo(state);
    state.scope = Scope::Applications;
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

/// Deterministic forecast matching the reference weather layout.
pub fn demo_weather_snapshot(
    fetched_at: u64,
    place: Option<(&str, &str, f64, f64)>,
) -> crate::eval::live::weather::WeatherSnapshot {
    use crate::eval::live::weather::{
        CurrentWeather, DailyWeather, HourlyWeather, WeatherPlace, WeatherSnapshot,
    };
    let (name, country_code, latitude, longitude) =
        place.unwrap_or(("Dunstable", "", 51.8876, -0.5221));
    let hourly_times = [
        "2026-12-29T17:00",
        "2026-12-29T18:00",
        "2026-12-29T19:00",
        "2026-12-29T20:00",
        "2026-12-29T21:00",
        "2026-12-29T22:00",
        "2026-12-29T23:00",
        "2026-12-30T00:00",
    ];
    let hourly_temps = [9.0, 9.0, 9.0, 9.0, 8.0, 8.0, 8.0, 9.0];
    let hourly_codes = [3u16, 3, 3, 3, 3, 3, 61, 61];
    let daily_dates = [
        "2026-12-29",
        "2026-12-30",
        "2026-12-31",
        "2027-01-01",
        "2027-01-02",
    ];
    let daily_codes = [3u16, 2, 3, 3, 2];
    let daily_highs = [9.0, 9.0, 5.0, 2.0, 1.0];
    let daily_lows = [8.0, 3.0, 2.0, 0.0, -1.0];
    let daily_precip = [38u8, 27, 59, 38, 22];
    WeatherSnapshot {
        place: WeatherPlace {
            name: name.to_owned(),
            admin1: None,
            country: None,
            country_code: country_code.to_owned(),
            latitude,
            longitude,
        },
        fetched_at,
        current: CurrentWeather {
            temp_c: 9.0,
            feels_like_c: 3.0,
            humidity_pct: 91,
            wind_kmh: 28.0,
            wind_dir_deg: 225,
            code: 3,
            is_day: true,
            pressure_hpa: Some(1012.4),
            cloud_cover_pct: Some(96),
            wind_gusts_kmh: Some(43.2),
        },
        hourly: hourly_times
            .iter()
            .enumerate()
            .map(|(index, time)| HourlyWeather {
                time: (*time).to_owned(),
                temp_c: hourly_temps[index],
                code: hourly_codes[index],
                precip_prob: Some(daily_precip[0]),
                is_day: index < 2,
            })
            .collect(),
        daily: daily_dates
            .iter()
            .enumerate()
            .map(|(index, date)| DailyWeather {
                date: (*date).to_owned(),
                code: daily_codes[index],
                high_c: daily_highs[index],
                low_c: daily_lows[index],
                precip_prob: Some(daily_precip[index]),
                uv_index_max: Some(0.4 + index as f64 * 0.2),
                sunrise: Some(format!("{date}T08:05")),
                sunset: Some(format!("{date}T16:01")),
            })
            .collect(),
    }
}

pub fn install_demo_weather(state: &mut AppState) {
    let snapshot = demo_weather_snapshot(state.now, None);
    state.weather_cache.auto_location = Some(snapshot.place.clone());
    state.weather_cache.auto_location_at = state.now;
    state.weather_cache.upsert(snapshot);
}

pub fn scene_weather_card(state: &mut AppState) {
    apply_demo(state);
    install_demo_weather(state);
    state.set_query_text("w");
    state.refresh_overlays();
}

pub fn scene_weather_view(state: &mut AppState) {
    apply_demo(state);
    let snapshot = demo_weather_snapshot(state.now, Some(("London", "GB", 51.5072, -0.1276)));
    state.weather_cache.auto_location = Some(snapshot.place.clone());
    state.weather_cache.auto_location_at = state.now;
    state.weather_cache.upsert(snapshot);
    state.set_query_text("weather");
    state.subview = Some(SubView::Weather);
    state.weather_return_query = "weather".to_owned();
    state.weather_hero_prev = None;
    state.weather_hero_seen = Some(9);
    state.weather_retained_snapshot = None;
    state.weather_stationary = false;
    state.weather_city_query = rune::TextEdit::new("");
    state.weather_search_results.clear();
    state.weather_search_pending = false;
    state.weather_error = None;
    state.refresh_overlays();
}

/// Exercises the rolling two-digit temperature transition (9 -> 11).
pub fn scene_weather_roll(state: &mut AppState) {
    scene_weather_view(state);
    if let Some(snapshot) = state.weather_cache.snapshots.first_mut() {
        snapshot.current.temp_c = 11.0;
        if let Some(day) = snapshot.daily.first_mut() {
            day.high_c = 11.0;
            day.low_c = 9.0;
        }
    }
    state.weather_hero_prev = Some(9);
    state.weather_hero_seen = Some(11);
    state.weather_hero_token = 1;
    state.refresh_overlays();
}

pub fn scene_weather_city_search(state: &mut AppState) {
    scene_weather_view(state);
    state.weather_city_query = rune::TextEdit::new("London");
    state.weather_search_results = vec![
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("England".to_owned()),
            country: Some("United Kingdom".to_owned()),
            country_code: "GB".to_owned(),
            latitude: 51.5072,
            longitude: -0.1276,
        },
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("Ontario".to_owned()),
            country: Some("Canada".to_owned()),
            country_code: "CA".to_owned(),
            latitude: 42.9834,
            longitude: -81.233,
        },
        crate::eval::live::weather::WeatherPlace {
            name: "London".to_owned(),
            admin1: Some("Ohio".to_owned()),
            country: Some("United States".to_owned()),
            country_code: "US".to_owned(),
            latitude: 39.8865,
            longitude: -83.4483,
        },
    ];
    state.weather_search_selected = 0;
    state.weather_search_pending = false;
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

// ---- Plugin view scenes ----------------------------------------------------------------------

fn plugin_gradient(seed: u32, width: u32, height: u32, top: [u8; 3], bottom: [u8; 3]) -> Pixels {
    let mut rgba = vec![0u8; (width * height * 4) as usize];
    let fx = ((seed.wrapping_mul(37) % 70) as f32) / 100.0 + 0.15;
    let fy = ((seed.wrapping_mul(53) % 40) as f32) / 100.0 + 0.18;
    for y in 0..height {
        let ty = y as f32 / (height.max(2) - 1) as f32;
        for x in 0..width {
            let tx = x as f32 / (width.max(2) - 1) as f32;
            let wave = ((tx * 5.0 + ty * 2.3 + seed as f32 * 0.31).sin() * 0.5 + 0.5) * 0.16;
            let blend = (ty * 0.82 + wave).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| a as f32 + (b as f32 - a as f32) * blend;
            let mut r = mix(top[0], bottom[0]);
            let mut g = mix(top[1], bottom[1]);
            let mut b = mix(top[2], bottom[2]);
            let dx = tx - fx;
            let dy = ty - fy;
            let glow = (1.0 - (dx * dx + dy * dy).sqrt() * 2.2)
                .clamp(0.0, 1.0)
                .powf(2.0);
            r += glow * 52.0;
            g += glow * 48.0;
            b += glow * 42.0;
            let sheen = ((tx * 0.8 + ty * 1.4 + seed as f32 * 0.13).fract() * 9.0 - 4.5).sin();
            let sheen = if sheen > 0.82 {
                (sheen - 0.82) * 220.0
            } else {
                0.0
            };
            r += sheen;
            g += sheen;
            b += sheen;
            let edge_x = (tx * 2.0 - 1.0).abs();
            let edge_y = (ty * 2.0 - 1.0).abs();
            let vignette = 1.0 - 0.28 * (edge_x * edge_x * edge_y * edge_y).powf(0.35);
            let index = ((y * width + x) * 4) as usize;
            rgba[index] = (r * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 1] = (g * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 2] = (b * vignette).clamp(0.0, 255.0) as u8;
            rgba[index + 3] = 255;
        }
    }
    Pixels::from_rgba(width, height, rgba)
}

fn register_plugin_art(
    state: &mut AppState,
    plugin_id: &str,
    url: &str,
    seed: u32,
    size: (u32, u32),
    palette: ([u8; 3], [u8; 3]),
) -> IconRef {
    let source = IconSource::Url(url.to_owned());
    let pixels = plugin_gradient(seed, size.0, size.1, palette.0, palette.1);
    state.plugin_artwork.insert(
        artwork_cache_key(plugin_id, &source, size.0, size.1),
        pixels,
    );
    IconRef {
        source,
        tint: None,
        rounded: true,
    }
}

fn action(
    id: &str,
    title: &str,
    tone: Tone,
    kind: ActionKind,
    confirm: Option<ConfirmDialog>,
) -> Action {
    Action {
        id: id.to_owned(),
        title: title.to_owned(),
        icon: None,
        shortcut: None,
        footer_hint: false,
        tone,
        confirm,
        kind,
    }
}

fn plugin_demo_state(
    state: &mut AppState,
    plugin_id: &str,
    plugin_name: &str,
    command_id: &str,
    frame: RenderFrame,
) -> PluginViewState {
    let mut plugin = PluginViewState::new(plugin_id, plugin_name, command_id);
    plugin.apply_frame(frame);
    plugin.loading = false;
    state.plugin_view = Some(plugin);
    state.subview = Some(SubView::Plugin);
    state.query = rune::TextEdit::new("");
    state.query.focused = true;
    state.sync_plugin_form_edits();
    state.refresh_overlays();
    state.plugin_view.clone().expect("plugin view")
}

struct DemoTrack<'a> {
    id: &'a str,
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    duration: &'a str,
    tag: Option<(&'a str, Tone)>,
    seed: u32,
    palette: ([u8; 3], [u8; 3]),
}

fn spotify_track(state: &mut AppState, track: DemoTrack<'_>) -> ListItem {
    let DemoTrack {
        id,
        title,
        artist,
        album,
        duration,
        tag,
        seed,
        palette,
    } = track;
    let icon_url = format!("https://cdn.runecall.invalid/spotify/{id}.png");
    let hero_url = format!("https://cdn.runecall.invalid/spotify/{id}-hero.png");
    let icon = register_plugin_art(state, "spotify", &icon_url, seed, (96, 96), palette);
    let image = register_plugin_art(state, "spotify", &hero_url, seed + 11, (480, 320), palette);
    let mut accessories = vec![Accessory {
        text: Some(duration.to_owned()),
        tone: Tone::Muted,
        ..Accessory::default()
    }];
    if let Some((label, tone)) = tag {
        accessories.push(Accessory {
            tag: Some(label.to_owned()),
            tone,
            ..Accessory::default()
        });
    }
    ListItem {
        id: id.to_owned(),
        title: title.to_owned(),
        subtitle: Some(format!("{artist} · {album}")),
        icon: Some(icon),
        accessories,
        detail: Some(DetailContent {
            markdown: Some(format!(
                "# {title}\n\n**{artist}** · *{album}*\n\nA late-night synth anthem built on a driving bass line, neon pads, and a chorus that opens up like a city skyline.\n\n- Duration: {duration}\n- Album: {album}\n- Source: Spotify plugin"
            )),
            image: Some(image),
            metadata: vec![
                MetadataItem::Label {
                    title: "Artist".into(),
                    value: artist.to_owned(),
                    tone: Tone::Accent,
                },
                MetadataItem::Label {
                    title: "Album".into(),
                    value: album.to_owned(),
                    tone: Tone::Neutral,
                },
                MetadataItem::TagList {
                    title: "Mood".into(),
                    tags: vec![Accessory {
                        tag: Some("Electronic".into()),
                        tone: Tone::Accent,
                        ..Accessory::default()
                    }],
                },
            ],
            markdown_first: false,
            separate_boxes: true,
        }),
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Playback".into()),
                actions: vec![
                    action(
                        "play",
                        "Play track",
                        Tone::Success,
                        ActionKind::Callback {
                            payload: serde_json::json!({"track": id}),
                        },
                        None,
                    ),
                    action(
                        "queue",
                        "Add to queue",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"queue": id}),
                        },
                        None,
                    ),
                    action(
                        "copy",
                        "Copy track link",
                        Tone::Neutral,
                        ActionKind::CopyText {
                            text: format!("https://open.spotify.com/track/{id}"),
                            conceal: false,
                        },
                        None,
                    ),
                ],
            }],
        }),
        keywords: vec![artist.to_owned(), album.to_owned(), "music".into()],
    }
}

pub fn scene_plugin_list(state: &mut AppState) {
    apply_demo(state);
    let items = vec![
        spotify_track(
            state,
            DemoTrack {
                id: "midnight-city",
                title: "Midnight City",
                artist: "M83",
                album: "Hurry Up, We're Dreaming",
                duration: "4:03",
                tag: Some(("Hi-Res", Tone::Accent)),
                seed: 11,
                palette: ([24, 36, 92], [129, 57, 196]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "blinding-lights",
                title: "Blinding Lights",
                artist: "The Weeknd",
                album: "After Hours",
                duration: "3:20",
                tag: Some(("Hot", Tone::Warning)),
                seed: 19,
                palette: ([148, 22, 54], [242, 112, 54]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "starboy",
                title: "Starboy",
                artist: "The Weeknd",
                album: "Starboy",
                duration: "3:50",
                tag: None,
                seed: 23,
                palette: ([46, 16, 78], [190, 45, 88]),
            },
        ),
        spotify_track(
            state,
            DemoTrack {
                id: "levitating",
                title: "Levitating",
                artist: "Dua Lipa",
                album: "Future Nostalgia",
                duration: "3:23",
                tag: Some(("Explicit", Tone::Muted)),
                seed: 31,
                palette: ([18, 94, 126], [247, 184, 88]),
            },
        ),
    ];
    let playlist = ListItem {
        id: "discover-weekly".into(),
        title: "Discover Weekly".into(),
        subtitle: Some("Your weekly mixtape of fresh music".into()),
        icon: Some(IconRef {
            source: IconSource::Named("music".into()),
            tint: Some(Tone::Accent),
            rounded: true,
        }),
        accessories: vec![Accessory {
            tag: Some("Playlist".into()),
            tone: Tone::Success,
            ..Accessory::default()
        }],
        detail: Some(DetailContent {
            markdown: Some(
                "## Discover Weekly\n\nThirty songs picked from what you have been listening to, refreshed every Monday.\n\nBrowse the full playlist or press **Enter** to start playback.".into(),
            ),
            image: None,
            metadata: vec![MetadataItem::Label {
                title: "Updated".into(),
                value: "Every Monday".into(),
                tone: Tone::Success,
            }],
            markdown_first: false,
            separate_boxes: true,
        }),
        actions: None,
        keywords: vec!["playlist".into(), "mix".into()],
    };
    let view = ListView {
        id: "music".into(),
        title: "Music Library".into(),
        search_placeholder: Some("Search tracks, artists, or albums...".into()),
        client_filtering: true,
        filter_dropdown: Some(FilterDropdown {
            id: "kind".into(),
            placeholder: Some("Filter library".into()),
            value: Some("all".into()),
            options: vec![
                FilterOption {
                    id: "all".into(),
                    label: "All".into(),
                },
                FilterOption {
                    id: "tracks".into(),
                    label: "Tracks".into(),
                },
                FilterOption {
                    id: "albums".into(),
                    label: "Albums".into(),
                },
                FilterOption {
                    id: "playlists".into(),
                    label: "Playlists".into(),
                },
            ],
        }),
        showing_detail: true,
        sections: vec![
            ListSection {
                title: Some("Recently played".into()),
                subtitle: Some("Picked up where you left off".into()),
                items,
            },
            ListSection {
                title: Some("Made for you".into()),
                subtitle: None,
                items: vec![playlist],
            },
        ],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Library".into()),
                actions: vec![
                    action(
                        "shuffle",
                        "Shuffle library",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"shuffle": true}),
                        },
                        None,
                    ),
                    action(
                        "refresh",
                        "Refresh library",
                        Tone::Neutral,
                        ActionKind::Callback {
                            payload: serde_json::json!({"refresh": true}),
                        },
                        None,
                    ),
                ],
            }],
        }),
        ..ListView::default()
    };
    let _ = plugin_demo_state(
        state,
        "spotify",
        "Spotify",
        "search",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
}

struct DemoGame {
    title: &'static str,
    subtitle: &'static str,
    slug: &'static str,
    badge: Option<(&'static str, Tone)>,
    seed: u32,
    palette: ([u8; 3], [u8; 3]),
}

pub fn scene_plugin_grid(state: &mut AppState) {
    apply_demo(state);
    let games = [
        DemoGame {
            title: "Hades II",
            subtitle: "Supergiant Games · 18.2 hrs",
            slug: "hades-2",
            badge: Some(("Installed", Tone::Success)),
            seed: 41,
            palette: ([32, 8, 44], [232, 67, 46]),
        },
        DemoGame {
            title: "Baldur's Gate 3",
            subtitle: "Larian Studios · 86.4 hrs",
            slug: "bg3",
            badge: Some(("Update", Tone::Accent)),
            seed: 47,
            palette: ([58, 30, 18], [214, 158, 74]),
        },
        DemoGame {
            title: "Elden Ring",
            subtitle: "FromSoftware · 112 hrs",
            slug: "elden-ring",
            badge: Some(("Installed", Tone::Success)),
            seed: 53,
            palette: ([18, 22, 32], [180, 141, 76]),
        },
        DemoGame {
            title: "Hollow Knight: Silksong",
            subtitle: "Team Cherry · 6.1 hrs",
            slug: "silksong",
            badge: Some(("New", Tone::Warning)),
            seed: 59,
            palette: ([104, 18, 24], [244, 236, 214]),
        },
        DemoGame {
            title: "Cyberpunk 2077",
            subtitle: "CD PROJEKT RED · 54.7 hrs",
            slug: "cyberpunk-2077",
            badge: Some(("Installed", Tone::Success)),
            seed: 61,
            palette: ([16, 32, 44], [236, 206, 38]),
        },
        DemoGame {
            title: "Stardew Valley",
            subtitle: "ConcernedApe · 203 hrs",
            slug: "stardew-valley",
            badge: None,
            seed: 67,
            palette: ([24, 76, 42], [252, 196, 84]),
        },
        DemoGame {
            title: "Counter-Strike 2",
            subtitle: "Valve · 31.9 hrs",
            slug: "cs2",
            badge: Some(("Sale", Tone::Danger)),
            seed: 71,
            palette: ([14, 26, 50], [236, 124, 42]),
        },
        DemoGame {
            title: "Disco Elysium",
            subtitle: "ZA/UM · 42.3 hrs",
            slug: "disco-elysium",
            badge: Some(("Installed", Tone::Success)),
            seed: 79,
            palette: ([12, 52, 58], [230, 154, 72]),
        },
    ];
    let mut items = Vec::new();
    for game in games {
        let DemoGame {
            title,
            subtitle,
            slug,
            badge,
            seed,
            palette,
        } = game;
        let url = format!("https://cdn.runecall.invalid/steam/{slug}.jpg");
        let image = register_plugin_art(state, "steam", &url, seed, (240, 360), palette);
        items.push(GridItem {
            id: slug.to_owned(),
            title: title.to_owned(),
            subtitle: Some(subtitle.to_owned()),
            image,
            badge: badge.map(|(label, tone)| Accessory {
                text: Some(label.to_owned()),
                tone,
                ..Accessory::default()
            }),
            detail: None,
            actions: Some(ActionPanel {
                sections: vec![ActionSection {
                    title: Some("Game".into()),
                    actions: vec![
                        action(
                            "play",
                            "Play",
                            Tone::Success,
                            ActionKind::OpenUri {
                                uri: format!("steam://run/{slug}"),
                            },
                            None,
                        ),
                        action(
                            "properties",
                            "Properties",
                            Tone::Neutral,
                            ActionKind::Callback {
                                payload: serde_json::json!({"game": slug}),
                            },
                            None,
                        ),
                        action(
                            "uninstall",
                            "Uninstall",
                            Tone::Danger,
                            ActionKind::Callback {
                                payload: serde_json::json!({"uninstall": slug}),
                            },
                            Some(ConfirmDialog {
                                title: format!("Uninstall {title}?"),
                                message: Some(
                                    "This removes the game files from this computer.".into(),
                                ),
                                confirm_label: "Uninstall".into(),
                                cancel_label: "Cancel".into(),
                                destructive: true,
                            }),
                        ),
                    ],
                }],
            }),
            keywords: vec!["game".into(), "steam".into(), title.to_ascii_lowercase()],
        });
    }
    let view = GridView {
        id: "library".into(),
        title: "Game Library".into(),
        search_placeholder: Some("Search your Steam library...".into()),
        client_filtering: true,
        columns: 4,
        aspect: GridAspect::Portrait2x3,
        filter_dropdown: Some(FilterDropdown {
            id: "filter".into(),
            placeholder: Some("Filter games".into()),
            value: Some("all".into()),
            options: vec![
                FilterOption {
                    id: "all".into(),
                    label: "All games".into(),
                },
                FilterOption {
                    id: "installed".into(),
                    label: "Installed".into(),
                },
                FilterOption {
                    id: "recent".into(),
                    label: "Recent".into(),
                },
                FilterOption {
                    id: "soundtracks".into(),
                    label: "Soundtracks".into(),
                },
            ],
        }),
        sections: vec![GridSection {
            title: Some("All games".into()),
            subtitle: Some("8 titles in your library".into()),
            items,
        }],
        root_actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Library".into()),
                actions: vec![
                    action(
                        "sort",
                        "Sort by recent",
                        Tone::Accent,
                        ActionKind::Callback {
                            payload: serde_json::json!({"sort": "recent"}),
                        },
                        None,
                    ),
                    action(
                        "verify",
                        "Verify downloads",
                        Tone::Neutral,
                        ActionKind::Callback {
                            payload: serde_json::json!({"verify": true}),
                        },
                        None,
                    ),
                ],
            }],
        }),
        ..GridView::default()
    };
    let _ = plugin_demo_state(
        state,
        "steam",
        "Steam",
        "library",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Grid(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
    if let Some(entry) = state
        .plugin_view
        .as_mut()
        .and_then(|plugin| plugin.top_mut())
    {
        entry.selected_index = 1;
    }
}

pub fn scene_plugin_detail(state: &mut AppState) {
    apply_demo(state);
    let hero_url = "https://cdn.runecall.invalid/steam/hades-ii-banner.jpg";
    let hero = register_plugin_art(
        state,
        "steam",
        hero_url,
        41,
        (480, 360),
        ([28, 12, 48], [236, 78, 52]),
    );
    let view = DetailView {
        id: "hades-ii".into(),
        title: "Hades II".into(),
        is_loading: false,
        content: DetailContent {
            markdown: Some(
                "# Hades II\n\nBattle beyond the Underworld using dark sorcery to take on the Titan of Time in this bewitching sequel to the award-winning rogue-like dungeon crawler.\n\n## Highlights\n\n- **New locations** across the moonlit surface and the depths below.\n- **Staff and torches** with distinct attack patterns and boons.\n- **Cross-save** between desktop and handheld play.\n\n> \"Fast, fierce, and endlessly replayable - every run reveals another secret.\"\n\n### About this session\n\nUse `Enter` to launch, or open the action drawer with `Ctrl+K` to copy the store link. Visit the [official site](https://www.supergiantgames.com/) for the latest patch notes.\n\n```text\nRun 14  -  Night 03  -  Best clear: 27:42\n```".to_owned(),
            ),
            image: Some(hero),
            metadata: vec![
                MetadataItem::Label {
                    title: "Developer".into(),
                    value: "Supergiant Games".into(),
                    tone: Tone::Accent,
                },
                MetadataItem::Label {
                    title: "Release".into(),
                    value: "Early Access · 2024".into(),
                    tone: Tone::Neutral,
                },
                MetadataItem::Label {
                    title: "User score".into(),
                    value: "98% Overwhelmingly Positive".into(),
                    tone: Tone::Success,
                },
                MetadataItem::TagList {
                    title: "Tags".into(),
                    tags: vec![
                        Accessory {
                            tag: Some("Action Roguelike".into()),
                            tone: Tone::Accent,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Mythology".into()),
                            tone: Tone::Success,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Great Soundtrack".into()),
                            tone: Tone::Warning,
                            ..Accessory::default()
                        },
                        Accessory {
                            tag: Some("Singleplayer".into()),
                            tone: Tone::Muted,
                            ..Accessory::default()
                        },
                    ],
                },
                MetadataItem::Link {
                    title: "Store page".into(),
                    text: "Open Steam store page".into(),
                    url: "https://store.steampowered.com/app/1145350/Hades_II/".into(),
                },
                MetadataItem::Separator,
                MetadataItem::Label {
                    title: "Play time".into(),
                    value: "42.6 hours".into(),
                    tone: Tone::Warning,
                },
            ],
            markdown_first: false,
            separate_boxes: true,
        },
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Game".into()),
                actions: vec![
                    action(
                        "play",
                        "Play Hades II",
                        Tone::Success,
                        ActionKind::OpenUri {
                            uri: "steam://run/1145350".into(),
                        },
                        None,
                    ),
                    action(
                        "link",
                        "Copy store link",
                        Tone::Neutral,
                        ActionKind::CopyText {
                            text: "https://store.steampowered.com/app/1145350/".into(),
                            conceal: false,
                        },
                        None,
                    ),
                ],
            }],
        }),
    };
    let _ = plugin_demo_state(
        state,
        "steam",
        "Steam",
        "game-detail",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Detail(view)),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );
}

pub fn scene_plugin_form(state: &mut AppState) {
    apply_demo(state);
    let view = FormView {
        id: "connect".into(),
        title: "Connect account".into(),
        is_loading: false,
        submit_label: "Save account".into(),
        fields: vec![
            FormField {
                id: "display_name".into(),
                label: "Display name".into(),
                description: Some("Shown on your profile and shared playlists.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Text {
                    value: "Alex Rivera".into(),
                    placeholder: Some("Your name".into()),
                },
            },
            FormField {
                id: "api_key".into(),
                label: "API key".into(),
                description: Some(
                    "Stored in the encrypted plugin secret store and never shown in logs.".into(),
                ),
                required: true,
                error: None,
                kind: FormFieldKind::Password {
                    value: "sk_live_51N8xQ2v9".into(),
                    placeholder: Some("Paste your API key".into()),
                },
            },
            FormField {
                id: "server_url".into(),
                label: "Sync server".into(),
                description: Some("HTTPS endpoint used to sync saved tracks.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Text {
                    value: "   ".into(),
                    placeholder: Some("https://sync.example.com".into()),
                },
            },
            FormField {
                id: "region".into(),
                label: "Region".into(),
                description: Some("Closest data center for playback metadata.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Dropdown {
                    value: Some("eu".into()),
                    options: vec![
                        FilterOption {
                            id: "eu".into(),
                            label: "Europe (Frankfurt)".into(),
                        },
                        FilterOption {
                            id: "us".into(),
                            label: "United States (Virginia)".into(),
                        },
                        FilterOption {
                            id: "ap".into(),
                            label: "Asia Pacific (Tokyo)".into(),
                        },
                    ],
                },
            },
            FormField {
                id: "sync_enabled".into(),
                label: "Background sync".into(),
                description: Some("Refresh library changes while Runecall is open.".into()),
                required: true,
                error: None,
                kind: FormFieldKind::Checkbox {
                    value: true,
                    checkbox_label: Some("Keep my library in sync".into()),
                },
            },
        ],
        actions: Some(ActionPanel {
            sections: vec![ActionSection {
                title: Some("Account".into()),
                actions: vec![action(
                    "test",
                    "Test connection",
                    Tone::Accent,
                    ActionKind::Callback {
                        payload: serde_json::json!({"test": true}),
                    },
                    None,
                )],
            }],
        }),
    };
    let _ = plugin_demo_state(
        state,
        "spotify",
        "Spotify",
        "connect",
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(view)),
            toast: Some(Toast {
                title: "Account not connected".into(),
                message: Some("Fix the highlighted field and save again.".into()),
                style: ToastStyle::Error,
            }),
            search_text: None,
            status_bar: None,
        },
    );
    if let Some(plugin) = state.plugin_view.as_mut() {
        let _ = plugin.validate_form();
    }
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
    ("preview-window", scene_preview_window),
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
    ("settings-plugins", scene_settings_plugins),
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
    ("onboarding-plugins", scene_onboarding_plugins),
    ("onboarding-type", scene_onboarding_type),
    ("onboarding-views", scene_onboarding_views),
    ("onboarding-actions", scene_onboarding_actions),
    ("onboarding-emoji", scene_onboarding_emoji),
    ("onboarding-settings", scene_onboarding_settings),
    ("emoji", scene_emoji),
    ("emoji-18", scene_emoji_18),
    ("emoticons", scene_emoticons),
    ("emoticons-category-menu", scene_emoticons_category_menu),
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
    ("weather-card", scene_weather_card),
    ("weather-view", scene_weather_view),
    ("weather-roll", scene_weather_roll),
    ("weather-city-search", scene_weather_city_search),
    ("patch-notes", scene_patch_notes),
    ("dependencies", scene_dependencies),
    ("gen", scene_gen),
    ("commands", scene_commands),
    ("update", scene_update),
    ("alias", scene_alias),
    ("plugin-list", scene_plugin_list),
    ("plugin-grid", scene_plugin_grid),
    ("plugin-detail", scene_plugin_detail),
    ("plugin-form", scene_plugin_form),
];
