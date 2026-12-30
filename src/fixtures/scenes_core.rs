use super::*;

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
    state.search.scope = Scope::Windows;
    state.set_query_text("");
}

pub fn scene_windows_search(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Windows;
    state.set_query_text("rust");
}

pub fn scene_clipboard(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
}

pub fn scene_clipboard_search(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("fox");
}

/// Multi-line clipboard entry selected so the split preview shows wrapped text.
pub fn scene_clipboard_preview(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    state.search.selected = 1;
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
    let mut entries = state.clipboard.store.read().entries.clone();
    entries.insert(0, long);
    state.clipboard.store.replace_all(entries);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    state.search.selected = 0;
    state.refresh_overlays();
}

pub fn scene_clipboard_color(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    if let Some(index) = state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-4")
    {
        state.search.selected = index;
    }
    state.refresh_overlays();
}

pub fn scene_clipboard_image(state: &mut AppState) {
    apply_demo(state);
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    if let Some(index) = state
        .search
        .results
        .iter()
        .position(|r| r.id == "clip-demo-image")
    {
        state.search.selected = index;
    }
    state.refresh_overlays();
    state
        .clipboard
        .thumbs
        .insert("clip-demo-image".to_owned(), demo_image_pixels());
    state.clipboard.preview = Some(("clip-demo-image".to_owned(), demo_image_pixels()));
}

pub fn scene_action_panel(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("terminal");
    if let Some(index) = state
        .search
        .results
        .iter()
        .position(|r| r.kind == RowKind::Window)
    {
        state.search.selected = index;
    }
    state.refresh_overlays();
    state.overlays.panel_open = true;
    state.overlays.panel_selected = 0;
    state.refresh_overlays();
}

pub fn scene_context_menu(state: &mut AppState) {
    apply_demo(state);
    state.set_query_text("visual");
    state.refresh_overlays();
    state.overlays.context_menu = Some(crate::app::ContextMenuState {
        x: 310.0,
        y: 122.0,
        selected: 3,
    });
    state.overlays.context_menu_target_id = state.selected_row().map(|row| row.id.clone());
    state.search.query.focused = false;
    state.refresh_overlays();
}

pub fn scene_context_menu_paper(state: &mut AppState) {
    scene_theme(state, "paper");
    state.set_query_text("visual");
    state.refresh_overlays();
    state.overlays.context_menu = Some(crate::app::ContextMenuState {
        x: 310.0,
        y: 122.0,
        selected: 3,
    });
    state.overlays.context_menu_target_id = state.selected_row().map(|row| row.id.clone());
    state.search.query.focused = false;
    state.refresh_overlays();
}

pub(super) fn open_settings_scene(state: &mut AppState, tab: crate::model::SettingsTab) {
    state.visible = false;
    state.entered = false;
    state.focused_once = false;
    state.search.query.focused = false;
    state.settings_ui.window_open = true;
    state.settings_ui.tab = tab;
    let key = state.settings_initial_focus_key();
    state.settings_ui.pending_focus = Some(key);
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
    state.files.index.entries = std::sync::Arc::new(demo_files());
    state.files.index.loading = false;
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
    state.plugins.installed = vec![crate::plugins::DiscoveredPlugin {
        manifest,
        plugin_dir: std::path::PathBuf::from("C:/plugins/demo-ui"),
        executable_path: std::path::PathBuf::from("C:/plugins/demo-ui/demo-ui.exe"),
        is_dev: false,
    }];
    state.plugins.settings.subtab = crate::model::PluginSettingsSubTab::Installed;
    open_settings_scene(state, crate::model::SettingsTab::Plugins);
}

pub(super) fn scene_theme(state: &mut AppState, key: &str) {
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
    state.appearance.raw_scene = crate::aero::AeroRawScene::Base;
}

pub fn scene_aero_backdrop(state: &mut AppState) {
    scene_theme(state, "aero");
    state.settings.panel_opacity = 100;
    crate::theme::set_appearance("aero", 100, 100, false);
    state.appearance.raw_scene = crate::aero::AeroRawScene::FirstFrame;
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
    state.search.scope = Scope::Clipboard;
    state.set_query_text("");
    state.overlays.modal = Modal::ClearClipboard;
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
    state.search.emoji_category = crate::emoji::EmojiCategory::All;
    state.search.emoji_menu = None;
    state.search.emoji_menu_index = 0;
    state.overlays.panel_open = false;
    state.search.scope = Scope::Emoji;
    state.search.selected = 0;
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
    state.search.emoji_category = crate::emoji::EmojiCategory::All;
    state.search.emoji_menu = None;
    state.search.emoji_menu_index = 0;
    state.overlays.panel_open = false;
    state.local.emoji_skin_tone = 3;
    state.search.scope = Scope::Emoji;
    state.search.selected = 0;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_overlays();
}

pub fn scene_emoticons(state: &mut AppState) {
    apply_demo(state);
    state.search.emoji_tab = crate::emoji::EmojiTab::Emoticons;
    state.search.emoticon_category = crate::kaomoji::EmoticonCategory::All;
    state.search.emoji_menu = None;
    state.search.emoji_menu_index = 0;
    state.overlays.panel_open = false;
    state.search.scope = Scope::Emoji;
    state.search.selected = 0;
    state.invalidate_snapshot();
    state.set_query_text("");
    state.refresh_overlays();
}

/// Emoticons tab with the category dropdown open, showing the display order (Classic ASCII last).
pub fn scene_emoticons_category_menu(state: &mut AppState) {
    scene_emoticons(state);
    state.search.emoji_menu = Some(crate::emoji::EmojiDropdown::Category);
    state.search.emoji_menu_index = 0;
    state.refresh_overlays();
}

pub(super) fn scene_onboarding_slide(state: &mut AppState, slide: usize) {
    apply_demo(state);
    state.local.onboarding_complete = Some(false);
    state.overlays.modal = Modal::Onboarding;
    state.onboarding.slide = slide.min(crate::onboarding::SLIDE_COUNT - 1);
    state.onboarding.direction = 0;
    state.onboarding.motion_started = None;
    state.onboarding.pulse.set(1.0);
    state.onboarding.caret.set(1.0);
    state.onboarding.hotkey_ok = false;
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
    state.overlays.subview = Some(SubView::HiddenPinned);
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
    state.files.index.entries = std::sync::Arc::new(demo_files());
    state.settings.file_search_roots = vec!["C:/dev".into(), "C:/Users/you/Documents".into()];
    state.set_query_text("f report");
    if let Some(path) = state.selected_row().and_then(|row| match &row.action {
        crate::model::Action::OpenFile { path } => Some(path.clone()),
        _ => None,
    }) {
        state.files.preview.current = Some(FilePreview {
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
