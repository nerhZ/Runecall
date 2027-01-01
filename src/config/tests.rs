use std::fs;
use std::path::PathBuf;

use crate::model::{LaunchTarget, Settings};

use super::paths::*;
use super::*;

fn paths(dir: &tempfile::TempDir) -> AppPaths {
    AppPaths::from_roots(dir.path().join("config"), dir.path().join("data"))
}

#[cfg(target_os = "linux")]
#[test]
fn regression_linux_atomic_write_preserves_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("secret");
    std::fs::write(&path, b"old").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    write_atomic_bytes(&path, b"new").unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn detects_existing_install_from_config_or_legacy_folder() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    assert!(!has_existing_install(&paths));
    ensure_default_files(&paths);
    assert!(has_existing_install(&paths));

    let legacy_root = dir.path().join("legacy");
    let legacy_config = legacy_root.join("config").join("rune-command");
    fs::create_dir_all(&legacy_config).unwrap();
    let legacy_paths = AppPaths::from_roots(
        legacy_root.join("config").join("runecall"),
        legacy_root.join("data").join("runecall"),
    );
    assert!(has_existing_install(&legacy_paths));
}

#[test]
fn templates_are_created_once_and_parse_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    let issues = ensure_default_files(&paths);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(paths.settings.is_file());
    assert!(paths.commands.is_file());
    let raw = fs::read_to_string(&paths.commands).unwrap();
    assert!(raw.contains("Deploy blog"));
    let parsed = parse_commands(&raw);
    assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
    assert!(
        parsed.commands.is_empty(),
        "template examples are commented out"
    );

    // User edits survive a second ensure pass.
    fs::write(&paths.settings, "hotkey = \"ctrl+alt+space\"\n").unwrap();
    assert!(ensure_default_files(&paths).is_empty());
    assert!(
        fs::read_to_string(&paths.settings)
            .unwrap()
            .contains("ctrl+alt+space")
    );
}

#[test]
fn legacy_rune_command_folders_migrate_on_first_run() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy_config = root.join("config").join("rune-command");
    let legacy_data = root.join("data").join("rune-command");
    fs::create_dir_all(&legacy_config).unwrap();
    fs::create_dir_all(legacy_data.join("clipboard-images")).unwrap();
    fs::write(
        legacy_config.join("config.toml"),
        "hotkey = \"ctrl+shift+k\"\n",
    )
    .unwrap();
    fs::write(legacy_config.join("commands.toml"), "# custom\n").unwrap();
    fs::write(legacy_data.join("clipboard.json"), "{\"entries\":[]}").unwrap();
    fs::write(legacy_data.join("clipboard-images").join("a.png"), b"png").unwrap();

    let new_config = root.join("config").join(APP_DIR_NAME);
    let new_data = root.join("data").join(APP_DIR_NAME);
    let paths = AppPaths::from_roots(new_config.clone(), new_data.clone());
    let issues = ensure_default_files(&paths);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!legacy_config.exists());
    assert!(!legacy_data.exists());
    assert_eq!(
        fs::read_to_string(&paths.settings).unwrap(),
        "hotkey = \"ctrl+shift+k\"\n"
    );
    assert_eq!(fs::read_to_string(&paths.commands).unwrap(), "# custom\n");
    assert_eq!(
        fs::read_to_string(&paths.clipboard).unwrap(),
        "{\"entries\":[]}"
    );
    assert_eq!(
        fs::read(paths.clipboard_images.join("a.png")).unwrap(),
        b"png"
    );
}

#[test]
fn migration_keeps_existing_new_folder_and_legacy_backup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let legacy_config = root.join("config").join("rune-command");
    let new_config = root.join("config").join(APP_DIR_NAME);
    let legacy_data = root.join("data").join("rune-command");
    let new_data = root.join("data").join(APP_DIR_NAME);
    fs::create_dir_all(&legacy_config).unwrap();
    fs::create_dir_all(&new_config).unwrap();
    fs::create_dir_all(&legacy_data).unwrap();
    fs::create_dir_all(&new_data).unwrap();
    fs::write(legacy_config.join("config.toml"), "old\n").unwrap();
    fs::write(new_config.join("config.toml"), "new\n").unwrap();
    fs::write(legacy_data.join("usage.json"), "old\n").unwrap();
    fs::write(new_data.join("usage.json"), "new\n").unwrap();

    let paths = AppPaths::from_roots(new_config.clone(), new_data.clone());
    let issues = ensure_default_files(&paths);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(fs::read_to_string(&paths.settings).unwrap(), "new\n");
    assert_eq!(fs::read_to_string(&paths.usage).unwrap(), "new\n");
    assert!(legacy_config.join("config.toml").is_file());
    assert!(legacy_data.join("usage.json").is_file());
}

#[test]
fn fresh_installs_default_auto_update_on() {
    assert!(Settings::default().auto_update);
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    ensure_default_files(&paths);
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(
        settings.auto_update,
        "fresh installs should check for updates by default"
    );

    // Older config files that predate the setting also inherit the on-by-default value.
    fs::write(&paths.settings, "hotkey = \"alt+space\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(
        settings.auto_update,
        "missing auto_update should default to on"
    );
}

#[test]
fn config_load_and_save_preserve_values() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    ensure_default_files(&paths);
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty());
    assert_eq!(settings, Settings::default());

    let changed = Settings {
        hotkey: "ctrl+alt+space".into(),
        clipboard_hotkey: "ctrl+shift+v".into(),
        clipboard_history: false,
        clipboard_denylist: vec!["keepass".into()],
        include_start_menu_noise: true,
        file_search: false,
        file_search_index_drives: true,
        file_search_disabled_drives: Vec::new(),
        file_search_specific_folders: false,
        file_search_roots: vec!["C:/dev".into()],
        file_search_include_system: true,
        file_search_excludes: vec!["C:/flutter".into()],
        ocr_images: false,
        web_fallback: false,
        run_command_fallback: true,
        close_on_focus_loss: true,
        reduced_motion: true,
        auto_update: false,
        auto_update_plugins: false,
        theme: "ocean".into(),
        panel_opacity: 80,
        font_scale: 120,
        acrylic_material: false,
        evaluation: crate::eval::EngineConfig::default(),
        plugin_dev_paths: vec!["C:/dev/my-plugin".into()],
        plugin_registry_url: "https://example.com/plugins/index.json".into(),
    };
    save_settings(&paths.settings, &changed).unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty());
    assert_eq!(loaded, changed);
    let raw = fs::read_to_string(&paths.settings).unwrap();
    assert!(raw.contains("ctrl+alt+space"));
    assert!(raw.contains("clipboard_history = false"));
    assert!(raw.contains("file_search_index_drives = true"));
    assert!(raw.contains("file_search_include_system = true"));
    assert!(raw.contains("file_search_excludes = [\"C:/flutter\"]"));
    assert!(raw.contains("theme = \"ocean\""));
}

#[test]
fn file_search_exclude_and_system_fields_default_when_omitted() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    fs::create_dir_all(&paths.config_dir).unwrap();
    fs::write(&paths.settings, "hotkey = \"alt+space\"\n").unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!loaded.file_search_index_drives);
    assert!(loaded.file_search_specific_folders);
    assert!(!loaded.file_search_include_system);
    assert!(loaded.file_search_excludes.is_empty());
}

#[test]
fn legacy_custom_file_roots_enable_specific_folder_mode() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    fs::create_dir_all(&paths.config_dir).unwrap();
    fs::write(
        &paths.settings,
        "hotkey = \"alt+space\"\nfile_search = true\nfile_search_roots = [\"C:/dev\"]\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(loaded.file_search_disabled_drives.is_empty());
    assert!(
        loaded.file_search_specific_folders,
        "legacy configured folders stay active"
    );
    assert_eq!(loaded.file_search_roots, vec!["C:/dev"]);

    fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_specific_folders = false\nfile_search_roots = [\"C:/dev\"]\n",
        )
        .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(
        loaded.file_search_specific_folders,
        "pre-upgrade configs without file_search_index_drives migrate to specific folders"
    );
    assert!(!loaded.file_search_index_drives);

    fs::write(
            &paths.settings,
            "hotkey = \"alt+space\"\nfile_search_index_drives = true\nfile_search_specific_folders = false\nfile_search_roots = [\"C:/dev\"]\n",
        )
        .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(!loaded.file_search_specific_folders);
    assert!(loaded.file_search_index_drives);

    fs::write(
        &paths.settings,
        "hotkey = \"alt+space\"\nfile_search_entire_system = false\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(
        loaded.file_search_disabled_drives.len(),
        crate::platform::system_index_roots().len(),
        "legacy entire-system off maps to every current drive disabled"
    );
    assert!(
        loaded.file_search_specific_folders,
        "legacy entire-system off keeps the default user folders indexed"
    );
    assert!(!loaded.file_search_index_drives);

    fs::write(
        &paths.settings,
        "hotkey = \"alt+space\"\nfile_search_entire_system = true\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(
        !loaded.file_search_index_drives,
        "pre-upgrade entire-system on migrates to the user-folder default"
    );
    assert!(loaded.file_search_specific_folders);
}

#[test]
fn invalid_config_falls_back_without_overwriting() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    fs::create_dir_all(&paths.config_dir).unwrap();
    let original = "hotkey = [not valid\n";
    fs::write(&paths.settings, original).unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert_eq!(settings, Settings::default());
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("config.toml"));
    assert!(!issues[0].contains('\n'));
    assert_eq!(
        fs::read_to_string(&paths.settings).unwrap(),
        original,
        "invalid file is left for the user to fix"
    );

    fs::write(
        &paths.settings,
        "hotkey = \"  \"\nclipboard_history = false\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert_eq!(settings.hotkey, "alt+space");
    assert!(!settings.clipboard_history);
    assert_eq!(issues.len(), 1);
}

#[test]
fn invalid_hotkeys_and_unknown_settings_fall_back_with_an_issue() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    fs::create_dir_all(&paths.config_dir).unwrap();

    fs::write(
        &paths.settings,
        "hotkey = \"ctrl+alt+\"\nclipboard_history = false\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert_eq!(settings.hotkey, "alt+space");
    assert!(!settings.clipboard_history);
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("invalid hotkey"), "issue: {}", issues[0]);
    assert!(!issues[0].contains('\n'));

    fs::write(&paths.settings, "hotkey = \"k\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert_eq!(
        settings.hotkey, "alt+space",
        "a bare printable key is not a legal global hotkey"
    );
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("invalid hotkey"), "issue: {}", issues[0]);

    fs::write(
        &paths.settings,
        "hotkey = \"alt+space\"\nclipboard_histroy = true\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&paths.settings, &mut issues);
    assert_eq!(settings, Settings::default());
    assert_eq!(issues.len(), 1);
    assert!(issues[0].contains("config.toml"), "issue: {}", issues[0]);
}

#[test]
fn commands_parse_all_action_types_and_keep_keywords() {
    let dir = tempfile::tempdir().unwrap();
    let workdir = dir.path().join("project");
    fs::create_dir_all(&workdir).unwrap();
    let notepad = dir.path().join("tool.exe");
    fs::write(&notepad, "").unwrap();
    let raw = format!(
        r#"
[[commands]]
name = "Open GitHub"
subtitle = "  Repositories  "
keywords = [" git ", "web", "git"]
action = {{ type = "url", url = "https://github.com" }}

[[commands]]
name = "Run tool"
action = {{ type = "app", path = "{notepad}", args = ["--flag", "value with spaces"] }}

[[commands]]
name = "Deploy blog"
keywords = ["ship"]
action = {{ type = "script", program = "pwsh", args = ["-NoProfile", "-File", "deploy.ps1"], cwd = "{cwd}" }}
"#,
        notepad = notepad.display().to_string().replace('\\', "/"),
        cwd = workdir.display().to_string().replace('\\', "/"),
    );
    let parsed = parse_commands(&raw);
    assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
    assert_eq!(parsed.commands.len(), 3);
    let github = &parsed.commands[0];
    assert_eq!(github.id, "cmd:open-github");
    assert_eq!(github.name, "Open GitHub");
    assert_eq!(github.subtitle, "Repositories");
    assert_eq!(github.keywords, vec!["git", "web"]);
    assert_eq!(
        github.target,
        LaunchTarget::Url("https://github.com/".into())
    );
    assert!(
        matches!(&parsed.commands[1].target, LaunchTarget::App { args, .. } if args.len() == 2)
    );
    assert!(
        matches!(&parsed.commands[2].target, LaunchTarget::Script { program, cwd: Some(cwd), .. } if program == "pwsh" && cwd == &workdir)
    );
}

#[test]
fn invalid_commands_are_skipped_with_precise_issues() {
    let dir = tempfile::tempdir().unwrap();
    let raw = r#"
[[commands]]
name = "Bad scheme"
action = { type = "url", url = "ftp://example.com/file" }

[[commands]]
name = "Missing host"
action = { type = "url", url = "https://" }

[[commands]]
name = "No url"
action = { type = "url" }

[[commands]]
name = "URL with args"
action = { type = "url", url = "https://example.com", args = ["x"] }

[[commands]]
name = "Missing app"
action = { type = "app", path = "C:/definitely/not/here/app.exe" }

[[commands]]
name = "Missing cwd"
action = { type = "script", program = "pwsh", cwd = "C:/definitely/not/here" }

[[commands]]
name = "Typo field"
action = { type = "script", program = "pwsh", programm = "oops" }

[[commands]]
name = "Unknown type"
action = { type = "magic" }

[[commands]]
name = "   "
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Good"
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Good"
action = { type = "url", url = "https://example.org" }
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.commands.len(), 2, "two valid entries survive");
    assert_eq!(parsed.commands[0].id, "cmd:good");
    assert_eq!(parsed.commands[1].id, "cmd:good-2");
    assert_eq!(parsed.issues.len(), 9, "{:#?}", parsed.issues);
    let joined = parsed.issues.join("\n");
    assert!(joined.contains("command #1 (\"Bad scheme\")"));
    assert!(joined.contains("http:// or https://"));
    assert!(joined.contains("invalid url `https://`") || joined.contains("has no host"));
    assert!(joined.contains("url is required"));
    assert!(joined.contains("do not accept `args`"));
    assert!(joined.contains("app path does not exist"));
    assert!(joined.contains("script.cwd is not a directory"));
    assert!(joined.contains("unknown field `programm`"));
    assert!(joined.contains("unknown action.type `magic`"));
    assert!(joined.contains("name cannot be empty"));
    assert!(parsed.issues.iter().all(|issue| !issue.contains('\n')));
    let _ = dir;
}

#[test]
fn syntax_error_and_bad_root_are_reported_without_panicking() {
    let parsed = parse_commands("[[commands]\nname = \"broken\"");
    assert!(parsed.commands.is_empty());
    assert_eq!(parsed.issues.len(), 1);
    assert!(parsed.issues[0].contains("commands.toml"));
    assert!(!parsed.issues[0].contains('\n'));

    let parsed = parse_commands("commands = \"nope\"");
    assert!(parsed.commands.is_empty());
    assert!(parsed.issues[0].contains("array"));

    let parsed = parse_commands("");
    assert!(parsed.commands.is_empty());
    assert!(parsed.issues.is_empty());
}

#[test]
fn missing_commands_file_is_created_from_template() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    let state_paths = paths.state_paths();
    let loaded = load_commands_from_paths(&state_paths);
    assert!(loaded.commands.is_empty());
    assert!(loaded.issues.is_empty(), "{:?}", loaded.issues);
    assert!(loaded.mtime.is_some());
    assert!(paths.commands.is_file());
    let raw = fs::read_to_string(&paths.commands).unwrap();
    assert!(raw.contains("# [[commands]]"));
}

#[test]
fn reload_commands_if_changed_tracks_mtime_and_updates_catalog() {
    use crate::app::{AppState, StateInit};
    use crate::platform::fake::FakeHost;
    use crate::usage::Usage;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    let dir = tempfile::tempdir().unwrap();
    let paths = paths(&dir);
    ensure_default_files(&paths);
    let state_paths = paths.state_paths();
    let mut state = AppState::new(StateInit {
        host: Box::new(FakeHost::new()),
        clipboard: Arc::new(crate::clipboard::ClipboardStore::new(Vec::new())),
        paused_signal: Arc::new(AtomicBool::new(false)),
        visible_signal: Arc::new(AtomicBool::new(false)),
        catalog: crate::model::Catalog::default(),
        usage: Usage::default(),
        paths: state_paths,
        paused: false,
        startup_warning: None,
        boot_tasks_pending: false,
        config_issues: Vec::new(),
        settings: crate::model::Settings::default(),
        local: crate::model::LocalPrefs::default(),
        search_service: None,
        live_eval_service: None,
        weather_service: None,
        icons: std::collections::HashMap::new(),
        timers: crate::timers::TimerState::default(),
        timer_service: None,
        settings_window: None,
        preview_window: None,
    });
    reload_commands_if_changed(&mut state);
    assert!(state.catalog.data.commands.is_empty());
    assert!(state.catalog.commands_mtime.is_some());

    fs::write(
            &paths.commands,
            "[[commands]]\nname = \"Docs\"\naction = { type = \"url\", url = \"https://doc.rust-lang.org\" }\n",
        )
        .unwrap();
    // Force the comparison even on filesystems with coarse timestamps.
    state.catalog.commands_mtime = Some(std::time::UNIX_EPOCH);
    reload_commands_if_changed(&mut state);
    assert_eq!(state.catalog.data.commands.len(), 1);
    assert_eq!(state.catalog.data.commands[0].name, "Docs");
    assert!(state.catalog.data.issues.is_empty());

    fs::write(&paths.commands, "commands = 7").unwrap();
    state.catalog.commands_mtime = Some(std::time::UNIX_EPOCH);
    reload_commands_if_changed(&mut state);
    assert_eq!(
        state.catalog.data.commands.len(),
        1,
        "broken commands.toml keeps last-good commands"
    );
    assert_eq!(state.catalog.data.issues.len(), 1);

    // Save/load roundtrip preserves Unicode format chars without Debug `\u{...}` syntax.
    let tricky = Settings {
        hotkey: "alt+space".into(),
        file_search_roots: vec!["\u{202a}C:/dev".into()],
        ..Settings::default()
    };
    save_settings(&paths.settings, &tricky).unwrap();
    let mut issues = Vec::new();
    let reloaded = load_settings(&paths.settings, &mut issues);
    assert!(issues.is_empty(), "issues: {issues:?}");
    assert_eq!(reloaded.file_search_roots, vec!["\u{202a}C:/dev"]);

    let typo = parse_commands("[[command]]\nname = \"Oops\"\n");
    assert!(
        typo.issues
            .iter()
            .any(|i| i.contains("unknown top-level key"))
    );
}

#[test]
fn quicklinks_and_snippets_parse_with_validation() {
    let raw = r#"
[[commands]]
name = "GitHub Search"
keywords = ["gh"]
action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }

[[commands]]
name = "Bad quicklink"
action = { type = "quicklink", pattern = "gq {query}", url = "ftp://example.com/?q={query}" }

[[commands]]
name = "Bad pattern"
action = { type = "quicklink", pattern = "gp {query} extra", url = "https://example.com/?q={query}" }

[[snippets]]
name = "Today's date"
keyword = ";date"
text = "{date}"

[[snippets]]
name = "Email sign-off"
keyword = "  ;sig  "
text = "Best,\nAlex{cursor}"

[[snippets]]
name = "No text"
text = "   "
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
    let link = parsed.commands[0]
        .quicklink
        .as_ref()
        .expect("quicklink field populated");
    assert_eq!(link.pattern, "gh {query}");
    assert_eq!(link.url_template, "https://github.com/search?q={query}");
    assert_eq!(parsed.snippets.len(), 2, "issues: {:?}", parsed.issues);
    assert_eq!(parsed.snippets[0].id, "snippet:today-s-date");
    assert_eq!(parsed.snippets[0].keyword.as_deref(), Some(";date"));
    assert_eq!(parsed.snippets[1].keyword.as_deref(), Some(";sig"));
    assert!(parsed.snippets[1].text.contains("{cursor}"));
    assert_eq!(parsed.issues.len(), 3, "{:#?}", parsed.issues);
    let joined = parsed.issues.join("\n");
    assert!(joined.contains("quicklink url") || joined.contains("http:// or https://"));
    assert!(joined.contains("quicklink pattern"));
    assert!(joined.contains("snippet #3") && joined.contains("text cannot be empty"));
}

#[test]
fn snippet_patterns_and_placeholders_validate_and_roundtrip() {
    let raw = r#"
[[snippets]]
name = "Intro"
pattern = ";intro {name} {role}"
text = "Hi {name}, the {role}! {uuid} {random:8} {datetime:iso}"

[[snippets]]
name = "Unused arg"
pattern = ";unused {name}"
text = "No placeholder here"

[[snippets]]
name = "Reserved arg"
pattern = ";res {date}"
text = "{date}"

[[snippets]]
name = "Keyword mismatch"
keyword = ";other"
pattern = ";mismatch {name}"
text = "{name}"

[[snippets]]
name = "No args"
pattern = ";plain"
text = "plain"

[[snippets]]
name = "Missing placeholder"
pattern = ";miss {name} {role}"
text = "{name}"
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.snippets.len(), 1, "issues: {:?}", parsed.issues);
    let snippet = &parsed.snippets[0];
    assert_eq!(snippet.keyword.as_deref(), Some(";intro"));
    assert_eq!(snippet.pattern.as_deref(), Some(";intro {name} {role}"));
    let joined = parsed.issues.join("\n");
    assert!(joined.contains("must use {name}"), "{joined}");
    assert!(joined.contains("reserved placeholder `{date}`"), "{joined}");
    assert!(joined.contains("must match the first word"), "{joined}");
    assert!(
        joined.contains("must include at least one placeholder"),
        "{joined}"
    );
    assert!(joined.contains("must use {role}"), "{joined}");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("pattern = \";intro {name} {role}\""));
    assert!(!saved.contains("keyword = "));
    let reloaded = parse_commands(&saved);
    assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
    assert_eq!(reloaded.snippets, parsed.snippets);
}

#[test]
fn workflow_commands_validate_and_roundtrip() {
    let raw = r#"
[[commands]]
name = "Morning setup"
subtitle = "Open docs, snap, and start a timer"
action = { type = "workflow", on_error = "continue", steps = [
    { type = "url", url = "https://example.com" },
    { type = "app", path = "notepad.exe", args = ["--new"] },
    { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "setup.ps1"], cwd = "." },
    { type = "snap", action = "top right" },
    { type = "snap", action = "left third" },
    { type = "timer", duration = "15m", label = "tea" },
    { type = "wait", ms = 250 }
] }

[[commands]]
name = "Empty workflow"
action = { type = "workflow", steps = [] }

[[commands]]
name = "Bad on_error"
action = { type = "workflow", on_error = "explode", steps = [{ type = "url", url = "https://example.com" }] }

[[commands]]
name = "Bad step type"
action = { type = "workflow", steps = [{ type = "shell", program = "pwsh" }] }

[[commands]]
name = "Bad snap"
action = { type = "workflow", steps = [{ type = "snap", action = "diagonal" }] }

[[commands]]
name = "Too long wait"
action = { type = "workflow", steps = [{ type = "wait", ms = 9000 }] }

[[commands]]
name = "Captured script"
action = { type = "workflow", steps = [{ type = "script", program = "pwsh", output = "panel" }] }

[[commands]]
name = "Bad timer"
action = { type = "workflow", steps = [{ type = "timer", duration = "99h" }] }

[[commands]]
name = "Extra step field"
action = { type = "workflow", steps = [{ type = "url", url = "https://example.com", path = "x" }] }

[[commands]]
name = "Extra action field"
action = { type = "workflow", url = "https://example.com", steps = [{ type = "wait", ms = 1 }] }

[[commands]]
name = "Too many steps"
action = { type = "workflow", steps = [
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 },
    { type = "wait", ms = 1 }, { type = "wait", ms = 1 }, { type = "wait", ms = 1 }
] }
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
    let crate::model::LaunchTarget::Workflow(workflow) = &parsed.commands[0].target else {
        panic!("expected workflow target");
    };
    assert_eq!(workflow.on_error, crate::model::WorkflowOnError::Continue);
    assert_eq!(workflow.steps.len(), 7);
    assert!(matches!(
        &workflow.steps[3],
        crate::model::WorkflowStep::Snap(crate::model::SystemAction::SnapTopRight)
    ));
    assert!(matches!(
        &workflow.steps[4],
        crate::model::WorkflowStep::Snap(crate::model::SystemAction::SnapLeftThird)
    ));
    assert!(matches!(
        &workflow.steps[5],
        crate::model::WorkflowStep::Timer { duration_secs: 900, label } if label == "tea"
    ));
    let joined = parsed.issues.join("\n");
    assert!(
        joined.contains("must include at least one step"),
        "{joined}"
    );
    assert!(joined.contains("on_error must be"), "{joined}");
    assert!(joined.contains("unknown step type `shell`"), "{joined}");
    assert!(
        joined.contains("unknown snap action `diagonal`"),
        "{joined}"
    );
    assert!(joined.contains("limited to 5000 ms"), "{joined}");
    assert!(joined.contains("run silently"), "{joined}");
    assert!(joined.contains("invalid timer duration `99h`"), "{joined}");
    assert!(
        joined.contains("`url` steps do not accept `path`"),
        "{joined}"
    );
    assert!(
        joined.contains("`workflow` actions do not accept `url`"),
        "{joined}"
    );
    assert!(joined.contains("limited to 32 steps"), "{joined}");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    let reloaded = parse_commands(&saved);
    assert!(reloaded.issues.is_empty(), "{:?}\n{saved}", reloaded.issues);
    assert_eq!(reloaded.commands, parsed.commands);
}

#[test]
fn multi_placeholder_quicklinks_validate_and_roundtrip() {
    let raw = r#"
[[commands]]
name = "Repo Search"
action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }

[[commands]]
name = "Unknown placeholder"
action = { type = "quicklink", pattern = "x {query}", url = "https://example.com/?q={query}&p={page}" }

[[commands]]
name = "Duplicate placeholder"
action = { type = "quicklink", pattern = "dup {a} {a}", url = "https://example.com/{a}" }

[[commands]]
name = "Unused pattern arg"
action = { type = "quicklink", pattern = "unused {a}", url = "https://example.com" }
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.commands.len(), 1, "issues: {:?}", parsed.issues);
    let link = parsed.commands[0]
        .quicklink
        .as_ref()
        .expect("quicklink field populated");
    assert_eq!(link.pattern, "ghrepo {owner} {repo} {query}");
    assert_eq!(
        link.url_template,
        "https://github.com/{owner}/{repo}/search?q={query}"
    );
    let joined = parsed.issues.join("\n");
    assert!(joined.contains("must appear in the pattern"));
    assert!(joined.contains("duplicate placeholder"));
    assert!(joined.contains("must contain {a}"));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let reloaded = parse_commands(&fs::read_to_string(&path).unwrap());
    assert_eq!(reloaded.commands.len(), 1, "issues: {:?}", reloaded.issues);
    let reloaded_link = reloaded.commands[0].quicklink.as_ref().unwrap();
    assert_eq!(reloaded_link.pattern, "ghrepo {owner} {repo} {query}");
    assert_eq!(
        reloaded_link.url_template,
        "https://github.com/{owner}/{repo}/search?q={query}"
    );
}

#[test]
fn script_commands_parse_pattern_and_output_modes() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    fs::create_dir_all(&cwd).unwrap();
    let raw = format!(
        r#"
[[commands]]
name = "Silent script"
action = {{ type = "script", program = "pwsh", args = ["-File", "build.ps1"] }}

[[commands]]
name = "Deploy service"
action = {{ type = "script", program = "pwsh", args = ["-File", "deploy.ps1", "{{env}}", "{{query}}"], cwd = "{}", pattern = "deploy {{env}} {{query}}", output = "toast" }}

[[commands]]
name = "Panel script"
action = {{ type = "script", program = "cmd.exe", args = ["/C", "echo {{name}}"], pattern = "hello {{name}}", output = "panel" }}

[[commands]]
name = "Bad output"
action = {{ type = "script", program = "cmd.exe", args = [], output = "loud" }}

[[commands]]
name = "Unused pattern placeholder"
action = {{ type = "script", program = "cmd.exe", args = ["{{a}}"], pattern = "unused {{a}} {{b}}" }}

[[commands]]
name = "Unknown arg placeholder"
action = {{ type = "script", program = "cmd.exe", args = ["{{b}}"], pattern = "unknown {{a}}" }}

[[commands]]
name = "Empty pattern"
action = {{ type = "script", program = "cmd.exe", args = [], pattern = "empty" }}

[[commands]]
name = "Output on url"
action = {{ type = "url", url = "https://example.com", output = "toast" }}
"#,
        cwd.to_string_lossy().replace('\\', "/")
    );
    let parsed = parse_commands(&raw);
    assert_eq!(parsed.commands.len(), 3, "issues: {:?}", parsed.issues);
    assert!(matches!(
        &parsed.commands[0].target,
        LaunchTarget::Script {
            output: crate::model::ScriptOutputMode::Silent,
            pattern: None,
            ..
        }
    ));
    match &parsed.commands[1].target {
        LaunchTarget::Script {
            program,
            args,
            cwd: Some(parsed_cwd),
            output,
            pattern,
        } => {
            assert_eq!(program, "pwsh");
            assert_eq!(args, &["-File", "deploy.ps1", "{env}", "{query}"]);
            assert_eq!(parsed_cwd, &cwd);
            assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
            assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
        }
        other => panic!("unexpected target: {other:?}"),
    }
    assert!(matches!(
        &parsed.commands[2].target,
        LaunchTarget::Script {
            output: crate::model::ScriptOutputMode::Panel,
            pattern: Some(pattern),
            ..
        } if pattern == "hello {name}"
    ));
    let joined = parsed.issues.join("\n");
    assert!(joined.contains("script.output must be"), "{joined}");
    assert!(joined.contains("script args must use {b}"), "{joined}");
    assert!(
        joined.contains("script args placeholder {b} must appear in the pattern"),
        "{joined}"
    );
    assert!(joined.contains("script.pattern must include"), "{joined}");
    assert!(joined.contains("do not accept `output`"), "{joined}");

    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    let reloaded = parse_commands(&saved);
    assert_eq!(reloaded.commands.len(), 3, "issues: {:?}", reloaded.issues);
    match &reloaded.commands[1].target {
        LaunchTarget::Script {
            output,
            pattern,
            args,
            ..
        } => {
            assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
            assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
            assert_eq!(args, &["-File", "deploy.ps1", "{env}", "{query}"]);
        }
        other => panic!("unexpected target: {other:?}"),
    }
    assert!(matches!(
        &reloaded.commands[2].target,
        LaunchTarget::Script {
            output: crate::model::ScriptOutputMode::Panel,
            ..
        }
    ));
}

#[test]
fn settings_roundtrip_preserves_new_optional_fields() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let settings = Settings {
        hotkey: "alt+space".into(),
        clipboard_hotkey: "ctrl+shift+v".into(),
        clipboard_history: true,
        clipboard_denylist: vec!["KeePassXC".into(), "1Password".into()],
        include_start_menu_noise: true,
        file_search: false,
        file_search_index_drives: true,
        file_search_disabled_drives: Vec::new(),
        file_search_specific_folders: false,
        file_search_roots: vec!["C:/dev".into()],
        file_search_include_system: true,
        file_search_excludes: vec!["C:/flutter".into(), "D:/Games".into()],
        ocr_images: false,
        web_fallback: false,
        run_command_fallback: true,
        close_on_focus_loss: false,
        reduced_motion: true,
        auto_update: false,
        auto_update_plugins: true,
        theme: "violet".into(),
        panel_opacity: 88,
        font_scale: 110,
        acrylic_material: false,
        evaluation: crate::eval::EngineConfig {
            enable_sun: false,
            enable_air_quality: false,
            enable_holidays: false,
            enable_dns: false,
            ..Default::default()
        },
        plugin_dev_paths: vec!["C:/dev/plugins/one".into(), "C:/dev/plugins/two".into()],
        plugin_registry_url: crate::model::default_plugin_registry_url(),
    };
    save_settings(&path, &settings).unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(loaded, settings);
    assert_eq!(
        loaded.plugin_dev_paths,
        vec![
            "C:/dev/plugins/one".to_string(),
            "C:/dev/plugins/two".to_string()
        ]
    );
    assert!(!loaded.evaluation.enable_sun);
    assert!(!loaded.evaluation.enable_air_quality);
    assert!(!loaded.evaluation.enable_holidays);
    assert!(!loaded.evaluation.enable_dns);
}

#[test]
fn legacy_config_without_plugin_dev_paths_uses_empty_vec() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "hotkey = \"alt+space\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert!(settings.auto_update_plugins);
    assert!(settings.plugin_dev_paths.is_empty());
    assert_eq!(
        settings.plugin_registry_url,
        crate::model::DEFAULT_PLUGIN_REGISTRY_URL
    );

    std::fs::write(&path, "plugin_registry_url = \"   \"\n").unwrap();
    let settings = load_settings(&path, &mut issues);
    assert_eq!(
        settings.plugin_registry_url,
        crate::model::DEFAULT_PLUGIN_REGISTRY_URL
    );

    let mut bad_issues = Vec::new();
    std::fs::write(
        &path,
        "plugin_registry_url = \"http://example.com/index.json\"\n",
    )
    .unwrap();
    let settings = load_settings(&path, &mut bad_issues);
    assert!(!bad_issues.is_empty());
    assert_eq!(
        settings.plugin_registry_url,
        crate::model::DEFAULT_PLUGIN_REGISTRY_URL
    );
}

#[test]
fn invalid_appearance_values_fall_back_with_issues() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        "accent = \"neon\"\npanel_opacity = 10\nfont_scale = 200\nacrylic_material = false\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert_eq!(settings.theme, "warm");
    assert_eq!(settings.panel_opacity, 92);
    assert_eq!(settings.font_scale, 100);
    assert!(!settings.acrylic_material);
    assert_eq!(issues.len(), 3, "{issues:?}");
    assert!(issues.iter().any(|issue| issue.contains("unknown theme")));
    assert!(issues.iter().any(|issue| issue.contains("panel_opacity")));
    assert!(issues.iter().any(|issue| issue.contains("font_scale")));

    // Missing appearance keys inherit defaults for older config files.
    fs::write(&path, "hotkey = \"alt+space\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert!(issues.is_empty());
    assert_eq!(settings.theme, "warm");
    assert_eq!(settings.panel_opacity, 92);
    assert_eq!(settings.font_scale, 100);
    assert!(settings.acrylic_material);

    // Legacy `accent` values map to full themes, and `theme` wins when written back.
    fs::write(&path, "accent = \"blue\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(settings.theme, "ocean");
    save_settings(&path, &settings).unwrap();
    let raw = fs::read_to_string(&path).unwrap();
    assert!(raw.contains("theme = \"ocean\""), "{raw}");
    assert!(!raw.contains("accent ="), "{raw}");

    fs::write(&path, "theme = \"paper\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(settings.theme, "paper");

    // When both the new and legacy keys exist, `theme` wins without a duplicate-field error.
    fs::write(&path, "accent = \"ocean\"\ntheme = \"paper\"\n").unwrap();
    let mut issues = Vec::new();
    let settings = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(settings.theme, "paper");

    // Frutiger Aero canonical key and aliases load cleanly without issues.
    for raw_theme in ["aero", "frutiger aero", "frutiger", "aqua", "water"] {
        fs::write(&path, format!("theme = \"{raw_theme}\"\n")).unwrap();
        let mut issues = Vec::new();
        let settings = load_settings(&path, &mut issues);
        assert!(issues.is_empty(), "{raw_theme}: {issues:?}");
        assert_eq!(settings.theme, "aero", "{raw_theme}");
    }
}

#[test]
fn hotkey_labels_are_friendly() {
    assert_eq!(hotkey_label("alt+space"), "Alt+Space");
    assert_eq!(hotkey_label("ctrl+alt+space"), "Ctrl+Alt+Space");
    assert_eq!(
        hotkey_label("win+shift+k"),
        if cfg!(target_os = "linux") {
            "Super+Shift+K"
        } else {
            "Win+Shift+K"
        }
    );
    assert_eq!(hotkey_label("f13"), "F13");
    assert_eq!(hotkey_label(""), "");
}

#[test]
fn quicklink_validation_blocks_local_traversal_and_bad_paths() {
    let url = build_quicklink("gh {query}", "https://github.com/search?q={query}").unwrap();
    assert_eq!(url.pattern, "gh {query}");
    let local = build_quicklink("open {name}", r"C:\safe\{name}.txt").unwrap();
    assert_eq!(local.url_template, r"C:\safe\{name}.txt");
    assert!(build_quicklink("go {name}", r"C:\safe\..\evil\{name}").is_err());
    assert!(build_quicklink("go {name}", "1:foo/{name}").is_err());
    assert!(build_quicklink("go {name}", r"\\.\pipe\{name}").is_err());
    assert!(build_quicklink("go {name}", r"\\./PhysicalDrive0\{name}").is_err());
    assert!(build_quicklink("go {name}", r"\\?/GlobalRoot\{name}").is_err());
    assert!(build_quicklink("go {name}", r"\\server\share\*.txt").is_err());
    assert!(build_quicklink("go {name}", r"\\server").is_err());
    assert!(build_quicklink("go {name}", "//server/share/{name}").is_ok());
    assert!(build_quicklink("go {query}", "file:///{query}").is_err());

    assert!(validate_local_quicklink_component("..").is_err());
    assert!(validate_local_quicklink_component(r"..\evil.exe").is_err());
    assert!(validate_local_quicklink_component("C:\\evil").is_err());
    assert!(validate_local_quicklink_component("sub/file.txt").is_err());
    assert!(validate_local_quicklink_component("CON").is_err());
    assert!(validate_local_quicklink_component("ok file.txt").is_ok());

    let parsed = parse_commands(
        r#"
[[commands]]
name = "Bad local"
action = { type = "quicklink", pattern = "go {name}", url = "C:/safe/../{name}" }
"#,
    );
    assert!(parsed.commands.is_empty());
    assert!(parsed.issues[0].contains("cannot contain `..`"));
}

#[test]
fn invalid_rem_base_is_sanitised_and_never_serialised_out_of_range() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(
        &path,
        "hotkey = \"alt+space\"\n[evaluation]\nrem_base_px = 0.0\n",
    )
    .unwrap();
    let mut issues = Vec::new();
    let loaded = load_settings(&path, &mut issues);
    assert_eq!(loaded.evaluation.rem_base_px, 16.0);
    assert!(issues.iter().any(|issue| issue.contains("rem_base_px")));

    let mut settings = Settings::default();
    settings.evaluation.rem_base_px = f64::NAN;
    save_settings(&path, &settings).unwrap();
    let mut issues = Vec::new();
    let reloaded = load_settings(&path, &mut issues);
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(reloaded.evaluation.rem_base_px, 16.0);
}

#[test]
fn command_and_snippet_hotkeys_validate_and_roundtrip() {
    let raw = r#"
[[commands]]
name = "Deploy"
hotkey = "ctrl+alt+d"
action = { type = "url", url = "https://example.com" }

[[commands]]
name = "Bad hotkey"
hotkey = "ctrl+alt+"
action = { type = "url", url = "https://example.com" }

[[snippets]]
name = "Sign off"
keyword = ";sig"
hotkey = "ctrl+alt+s"
text = "Best"

[[snippets]]
name = "Bare key"
hotkey = "k"
text = "nope"
"#;
    let parsed = parse_commands(raw);
    assert_eq!(parsed.commands.len(), 1, "{:?}", parsed.issues);
    assert_eq!(parsed.commands[0].hotkey, "ctrl+alt+d");
    assert_eq!(parsed.snippets.len(), 1, "{:?}", parsed.issues);
    assert_eq!(parsed.snippets[0].hotkey, "ctrl+alt+s");
    assert!(
        parsed
            .issues
            .iter()
            .any(|issue| issue.contains("Bad hotkey") && issue.contains("invalid hotkey"))
    );
    assert!(
        parsed
            .issues
            .iter()
            .any(|issue| issue.contains("Bare key") && issue.contains("invalid hotkey"))
    );

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    assert!(saved.contains("hotkey = \"ctrl+alt+d\""));
    assert!(saved.contains("hotkey = \"ctrl+alt+s\""));
    let reloaded = parse_commands(&saved);
    assert_eq!(reloaded.commands[0].hotkey, "ctrl+alt+d");
    assert_eq!(reloaded.snippets[0].hotkey, "ctrl+alt+s");
    assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
}

#[test]
fn regression_shortcut_and_packaged_targets_roundtrip() {
    let raw = r#"
[[commands]]
name = "Shortcut"
action = { type = "shortcut", path = "C:/not/required/to/exist.lnk" }

[[commands]]
name = "Packaged"
action = { type = "packaged_app", app_id = "Vendor.App_123!App", name = "Packaged App", icon_key = "icon-key" }
"#;
    let parsed = parse_commands(raw);
    assert!(parsed.issues.is_empty(), "{:?}", parsed.issues);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("commands.toml");
    save_commands_file(&path, &parsed.commands, &parsed.snippets).unwrap();
    let saved = fs::read_to_string(&path).unwrap();
    let reloaded = parse_commands(&saved);
    assert!(reloaded.issues.is_empty(), "{:?}", reloaded.issues);
    assert_eq!(reloaded.commands[0].target, parsed.commands[0].target);
    assert_eq!(reloaded.commands[1].target, parsed.commands[1].target);
    assert_eq!(
        reloaded.commands[0].target,
        LaunchTarget::Shortcut(PathBuf::from("C:/not/required/to/exist.lnk"))
    );
    assert_eq!(
        reloaded.commands[1].target,
        LaunchTarget::PackagedApp {
            app_id: "Vendor.App_123!App".into(),
            name: "Packaged App".into(),
            icon_key: Some("icon-key".into()),
        }
    );
}
