use super::*;
use crate::eval::color::parse_hex_color;
use crate::model::{LocalPrefs, Settings};
use crate::usage::Usage;

const NOW: u64 = 1_800_000_000;

fn app(name: &str) -> AppEntry {
    AppEntry::shortcut(
        format!("app:{}", name.to_lowercase().replace(' ', "-")),
        name.to_owned(),
        format!("C:/Start Menu/{name}.lnk").into(),
        vec![],
    )
}

fn noisy_app(name: &str) -> AppEntry {
    let mut app = app(name);
    app.tier = AppTier::Noise;
    app
}

fn tool_app(name: &str) -> AppEntry {
    let mut app = app(name);
    app.tier = AppTier::Tool;
    app
}

fn command(name: &str, subtitle: &str, keywords: &[&str], target: LaunchTarget) -> CommandEntry {
    CommandEntry {
        id: format!("cmd:{}", name.to_lowercase().replace(' ', "-")),
        name: name.to_owned(),
        subtitle: subtitle.to_owned(),
        keywords: keywords.iter().map(|s| (*s).to_owned()).collect(),
        target,
        quicklink: None,
        hotkey: String::new(),
    }
}

fn clip(id: &str, text: &str, ago_secs: u64) -> ClipEntry {
    ClipEntry::from_text(id.to_owned(), text.to_owned(), NOW - ago_secs)
}

fn window(hwnd: isize, title: &str, app: &str) -> WindowEntry {
    WindowEntry {
        hwnd,
        title: title.to_owned(),
        app: app.to_owned(),
        pid: hwnd as u32,
        minimized: false,
        icon_key: None,
    }
}

fn catalog() -> Catalog {
    Catalog {
        apps: vec![
            app("Visual Studio Code"),
            app("Microsoft Edge"),
            app("Calculator"),
            app("Terminal"),
            noisy_app("Uninstall Tool"),
            noisy_app("Calculator Help"),
        ],
        commands: vec![
            command(
                "Deploy blog",
                "Publish and purge cache",
                &["ship", "release"],
                LaunchTarget::Script {
                    program: "pwsh".into(),
                    args: vec!["-File".into(), "deploy.ps1".into()],
                    cwd: None,
                    output: crate::model::ScriptOutputMode::Silent,
                    pattern: None,
                },
            ),
            command(
                "Open GitHub",
                "Repositories and pull requests",
                &["git", "web"],
                LaunchTarget::Url("https://github.com".into()),
            ),
            command(
                "GitHub Search",
                "Search GitHub repositories",
                &["gh"],
                LaunchTarget::Url("https://github.com/".into()),
            )
            .with_quicklink("gh {query}", "https://github.com/search?q={query}"),
        ],
        snippets: vec![],
        issues: vec![],
        scan_issues: vec![],
        apps_loaded: true,
    }
}

trait CommandExt {
    fn with_quicklink(self, pattern: &str, url: &str) -> Self;
}
impl CommandExt for CommandEntry {
    fn with_quicklink(mut self, pattern: &str, url: &str) -> Self {
        self.target = LaunchTarget::Url(url.to_owned());
        self.quicklink = Some(crate::model::Quicklink {
            pattern: pattern.to_owned(),
            url_template: url.to_owned(),
        });
        self
    }
}

fn windows() -> Vec<WindowEntry> {
    vec![
        window(101, "Runecall - Visual Studio Code", "Code"),
        window(202, "Rust Documentation - Microsoft Edge", "Edge"),
        window(303, "Windows Terminal", "WindowsTerminal"),
    ]
}

fn clips() -> Vec<ClipEntry> {
    vec![
        clip("clip-1", "git rebase -i HEAD~3", 30),
        clip(
            "clip-2",
            "The quick brown fox jumps over the lazy dog.\nSecond line with https://example.com",
            600,
        ),
        clip("clip-3", "cargo test --all-targets", 7_200),
        clip("clip-4", "#7c88ff", 30_000),
    ]
}

struct Fixture {
    catalog: Catalog,
    windows: Vec<WindowEntry>,
    clipboard: Vec<ClipEntry>,
    usage: Usage,
    paused: bool,
    pinned: Vec<String>,
    hidden: Vec<String>,
    aliases: BTreeMap<String, String>,
    clip_filter: ClipFilter,
    eval_history: Vec<crate::eval::EvalHistoryEntry>,
    currency: crate::eval::CurrencyRates,
    eval_config: crate::eval::EngineConfig,
    locale: crate::eval::LocaleFormat,
    live_eval: Option<crate::eval::EvaluationResult>,
    options: SearchOptions,
    files: Vec<FileEntry>,
    timers: crate::timers::TimerState,
    brightness: BrightnessState,
    system_status: SystemStatusInfo,
    audio: AudioState,
    media: MediaState,
    emoji_tab: crate::emoji::EmojiTab,
    emoji_category: crate::emoji::EmojiCategory,
    emoticon_category: crate::kaomoji::EmoticonCategory,
    emoji_skin_tone: u8,
    view_keywords: BTreeMap<String, String>,
    plugin_keywords: BTreeMap<String, String>,
    plugins: Vec<DiscoveredPlugin>,
    plugin_indices: HashMap<String, Vec<IndexEntry>>,
}

impl Default for Fixture {
    fn default() -> Self {
        Self {
            catalog: catalog(),
            windows: windows(),
            clipboard: clips(),
            usage: Usage::default(),
            paused: false,
            pinned: vec![],
            hidden: vec![],
            aliases: BTreeMap::new(),
            clip_filter: ClipFilter::All,
            eval_history: Vec::new(),
            currency: crate::eval::CurrencyRates::default(),
            eval_config: crate::eval::EngineConfig::default(),
            locale: crate::eval::LocaleFormat::for_tag("en-US"),
            live_eval: None,
            options: SearchOptions::default(),
            files: vec![],
            timers: crate::timers::TimerState::default(),
            brightness: BrightnessState::Supported(crate::brightness::BrightnessInfo {
                percent: 60,
                min: 0,
                max: 100,
            }),
            system_status: crate::system_status::sample(),
            audio: AudioState::Ready(AudioInfo {
                outputs: vec![
                    AudioDevice {
                        id: "out:speakers".into(),
                        name: "Speakers".into(),
                        is_default: true,
                    },
                    AudioDevice {
                        id: "out:headphones".into(),
                        name: "Headphones".into(),
                        is_default: false,
                    },
                ],
                inputs: vec![AudioDevice {
                    id: "in:microphone".into(),
                    name: "Microphone".into(),
                    is_default: true,
                }],
                volume: 60,
                muted: false,
            }),
            media: MediaState::Ready(crate::media::MediaInfo {
                title: "Midnight City".into(),
                artist: "M83".into(),
                album: "Hurry Up, We're Dreaming".into(),
                app: "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify".into(),
                playback: crate::media::MediaPlayback::Playing,
            }),
            emoji_tab: crate::emoji::EmojiTab::Emoji,
            emoji_category: crate::emoji::EmojiCategory::All,
            emoticon_category: crate::kaomoji::EmoticonCategory::All,
            emoji_skin_tone: 0,
            view_keywords: BTreeMap::new(),
            plugin_keywords: BTreeMap::new(),
            plugins: Vec::new(),
            plugin_indices: HashMap::new(),
        }
    }
}

impl Fixture {
    fn run(&self, query: &str, scope: Scope) -> SearchOutput {
        self.run_with_max(query, scope, MAX_ROWS)
    }

    fn input<'a>(&'a self, query: &'a str, scope: Scope, max_rows: usize) -> SearchInput<'a> {
        SearchInput {
            query,
            scope,
            cancel: None,
            catalog: &self.catalog,
            windows: &self.windows,
            clipboard: &self.clipboard,
            usage: &self.usage,
            paused: self.paused,
            now: NOW,
            max_rows,
            pinned: &self.pinned,
            hidden: &self.hidden,
            aliases: &self.aliases,
            clip_filter: self.clip_filter,
            eval_history: &self.eval_history,
            currency: &self.currency,
            eval_config: &self.eval_config,
            locale: &self.locale,
            live_eval: self.live_eval.as_ref(),
            options: &self.options,
            files: &self.files,
            timers: &self.timers,
            brightness: &self.brightness,
            system_status: &self.system_status,
            audio: &self.audio,
            media: &self.media,
            paste_stack: &[],
            emoji_tab: self.emoji_tab,
            emoji_category: self.emoji_category,
            emoticon_category: self.emoticon_category,
            emoji_skin_tone: self.emoji_skin_tone,
            view_keywords: &self.view_keywords,
            plugin_keywords: &self.plugin_keywords,
            plugins: &self.plugins,
            plugin_indices: &self.plugin_indices,
        }
    }

    fn run_with_max(&self, query: &str, scope: Scope, max_rows: usize) -> SearchOutput {
        search(&self.input(query, scope, max_rows))
    }
}

#[test]
fn fuzzy_search_ranks_apps_and_commands() {
    let f = Fixture::default();
    let out = f.run("code", Scope::All);
    assert_eq!(out.rows[0].title, "Visual Studio Code");
    assert_eq!(out.rows[0].kind, RowKind::App);
    assert!(!out.rows[0].spans.is_empty());
    let title = &out.rows[0].title;
    for &(start, end) in &out.rows[0].spans {
        assert!(title.is_char_boundary(start) && title.is_char_boundary(end));
        assert!(start < end);
    }

    let out = f.run("ship", Scope::All);
    assert_eq!(out.rows[0].title, "Deploy blog");
    assert_eq!(out.rows[0].subtitle, "Publish and purge cache");

    let out = f.run("visual code", Scope::All);
    assert_eq!(out.rows[0].title, "Visual Studio Code");
}

#[test]
fn frecency_and_pins_reorder_matches_but_never_invent_them() {
    let mut f = Fixture::default();
    for _ in 0..20 {
        f.usage.record("app:terminal", NOW);
    }
    let out = f.run("code", Scope::All);
    assert!(out.rows.iter().all(|r| r.title != "Terminal"));
    for _ in 0..20 {
        f.usage.record("app:calculator", NOW);
    }
    let out = f.run("calc", Scope::All);
    assert_eq!(out.rows[0].title, "Calculator");

    // Pinned match moves into the Pinned section.
    f.pinned = vec!["app:microsoft-edge".into()];
    let out = f.run("e", Scope::All);
    let edge = out
        .rows
        .iter()
        .find(|r| r.title == "Microsoft Edge")
        .unwrap();
    assert!(edge.pinned);
    assert_eq!(edge.section, Section::Pinned);
}

#[test]
fn calculator_is_inline_and_explicit_mode_is_exclusive() {
    let f = Fixture::default();
    let out = f.run("2+2", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Calculator);
    assert_eq!(out.rows[0].title, "4");
    assert_eq!(out.rows[0].enter_hint(), "Copy");
    assert_eq!(out.rows[0].section, Section::Top);
    assert_eq!(
        out.rows
            .iter()
            .filter(|r| r.kind == RowKind::Calculator)
            .count(),
        1
    );

    let out = f.run("= sqrt(144)", Scope::All);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].title, "12");
    assert!(out.calc_error.is_none());

    let out = f.run("=2+", Scope::All);
    assert!(out.rows.is_empty());
    assert_eq!(out.calc_error.as_deref(), Some("Keep typing an expression"));

    let out = f.run("=1/0", Scope::All);
    assert_eq!(out.calc_error.as_deref(), Some("Division by zero"));
}

#[test]
fn calculator_is_not_injected_outside_all_scope() {
    let f = Fixture::default();
    let out = f.run("2+2", Scope::Windows);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
}

#[test]
fn typed_urls_create_a_dynamic_row_above_ranked_matches() {
    let f = Fixture::default();
    let out = f.run("github.com/rust-lang", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Url);
    assert_eq!(out.rows[0].section, Section::Top);
    assert_eq!(out.rows[0].title, "github.com/rust-lang");
    assert!(matches!(
        &out.rows[0].action,
        Action::Launch { target: LaunchTarget::Url(url), .. } if url == "https://github.com/rust-lang"
    ));
    let out = f.run("github.com", Scope::Windows);
    assert!(out.rows.iter().all(|r| r.kind != RowKind::Url));
}

#[test]
fn scopes_filter_sources() {
    let f = Fixture::default();
    let out = f.run("", Scope::Windows);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
    assert_eq!(out.rows.len(), 3);

    let out = f.run("", Scope::Clipboard);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::Clipboard));
    assert_eq!(out.rows[0].title, "git rebase -i HEAD~3");
    assert!(out.rows[1].subtitle.contains("2 lines"));
    assert_eq!(out.rows[3].subtitle.split(' ').next(), Some("Colour"));

    let out = f.run("edge", Scope::Windows);
    assert_eq!(out.rows[0].kind, RowKind::Window);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::Window));
    assert!(
        out.rows
            .iter()
            .any(|r| r.title.contains("Rust Documentation"))
    );

    let out = f.run("cargo", Scope::Clipboard);
    assert_eq!(out.rows[0].title, "cargo test --all-targets");
    assert_eq!(out.rows[0].spans.first().map(|s| s.0), Some(0));
}

#[test]
fn sections_group_query_results_in_order() {
    let f = Fixture::default();
    let out = f.run("code", Scope::All);
    let sections: Vec<Section> = out.rows.iter().map(|r| r.section).collect();
    // Applications before Open Windows before Commands/Actions.
    let first_window = sections.iter().position(|s| *s == Section::OpenWindows);
    let first_app = sections.iter().position(|s| *s == Section::Applications);
    assert!(first_app.is_some());
    if let Some(w) = first_window {
        assert!(first_app.unwrap() < w);
    }
    // Sections are contiguous.
    let mut seen: Vec<Section> = Vec::new();
    for s in sections {
        if seen.last() != Some(&s) {
            assert!(!seen.contains(&s), "section {s:?} appears twice");
            seen.push(s);
        }
    }
}

#[test]
fn clipboard_matches_body_text_and_ui_paste_verb() {
    let f = Fixture::default();
    let out = f.run("lazy dog", Scope::Clipboard);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].id, "clip-2");
    assert_eq!(out.rows[0].enter_hint(), "Paste");
    assert!(
        out.rows[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("Second line")
    );
}

#[test]
fn tool_shortcuts_stay_hidden_until_specifically_searched() {
    let mut f = Fixture::default();
    f.catalog.apps.extend([
        app("HWiNFO 64"),
        app("Node.js"),
        app("PowerShell 7 (x64)"),
        app("Zen"),
        tool_app("ODBC Data Sources (64-bit)"),
        tool_app("x64 Native Tools Command Prompt for VS"),
        tool_app("Node.js command prompt"),
        tool_app("Windows PowerShell ISE 5.1"),
        tool_app("Zen Private Browsing"),
    ]);

    // Idle hides all tools.
    let idle = f.run("", Scope::All);
    assert!(idle.rows.iter().all(|r| !r.title.contains("ODBC")));
    assert!(idle.rows.iter().all(|r| !r.title.contains("Native Tools")));
    assert!(
        idle.rows
            .iter()
            .all(|r| !r.title.contains("Private Browsing"))
    );

    // Broad query "64" shows genuine apps only.
    let q64 = f.run("64", Scope::All);
    let titles64: Vec<&str> = q64.rows.iter().map(|r| r.title.as_str()).collect();
    assert!(titles64.contains(&"HWiNFO 64"));
    assert!(titles64.contains(&"PowerShell 7 (x64)"));
    assert!(!titles64.contains(&"ODBC Data Sources (64-bit)"));
    assert!(!titles64.contains(&"x64 Native Tools Command Prompt for VS"));

    // "vs" hides VS developer command prompt.
    let qvs = f.run("vs", Scope::All);
    assert!(
        qvs.rows
            .iter()
            .all(|r| !r.title.contains("Command Prompt for VS"))
    );

    // Single-word matches that already match a genuine app hide sibling tool wrappers.
    let qnode = f.run("node", Scope::All);
    assert!(qnode.rows.iter().any(|r| r.title == "Node.js"));
    assert!(
        qnode
            .rows
            .iter()
            .all(|r| r.title != "Node.js command prompt")
    );
    let qps = f.run("powershell", Scope::All);
    assert!(qps.rows.iter().any(|r| r.title == "PowerShell 7 (x64)"));
    assert!(
        qps.rows
            .iter()
            .all(|r| r.title != "Windows PowerShell ISE 5.1")
    );

    // Private Browsing stays hidden on "zen" and appears on "private".
    let qzen = f.run("zen", Scope::All);
    assert!(qzen.rows.iter().any(|r| r.title == "Zen"));
    assert!(qzen.rows.iter().all(|r| r.title != "Zen Private Browsing"));
    let qpriv = f.run("private", Scope::All);
    assert!(qpriv.rows.iter().any(|r| r.title == "Zen Private Browsing"));

    // Specific single-word or multi-word tool queries reveal them.
    assert!(
        f.run("odbc", Scope::All)
            .rows
            .iter()
            .any(|r| r.title == "ODBC Data Sources (64-bit)")
    );
    assert!(
        f.run("x64 native", Scope::All)
            .rows
            .iter()
            .any(|r| r.title == "x64 Native Tools Command Prompt for VS")
    );
    assert!(
        f.run("powershell ise", Scope::All)
            .rows
            .iter()
            .any(|r| r.title == "Windows PowerShell ISE 5.1")
    );
}

#[test]
fn hidden_rows_are_excluded_and_noise_is_filtered_by_default() {
    let mut f = Fixture::default();
    let idle = f.run("", Scope::All);
    assert!(idle.rows.iter().all(|r| !r.title.contains("Uninstall")));
    assert!(idle.rows.iter().all(|r| !r.title.contains("Help")));

    // Explicitly searching a noise kind reveals it.
    let noisy = f.run("uninstall", Scope::All);
    assert!(noisy.rows.iter().any(|r| r.title == "Uninstall Tool"));

    // Opting in reveals noise for ordinary queries.
    f.options.include_noise = true;
    let out = f.run("calculator", Scope::All);
    assert!(out.rows.iter().any(|r| r.title == "Calculator Help"));

    f.hidden = vec!["app:terminal".into(), "clip-3".into()];
    let out = f.run("terminal", Scope::All);
    assert!(out.rows.iter().all(|r| r.id != "app:terminal"));
    let out = f.run("", Scope::Clipboard);
    assert!(out.rows.iter().all(|r| r.id != "clip-3"));
}

#[test]
fn idle_state_is_curated_without_maintenance_commands() {
    let mut f = Fixture::default();
    let idle = f.run("", Scope::All);
    assert!(idle.rows.len() >= 8);
    assert!(idle.rows.len() <= SUGGESTION_LIMIT);
    for row in &idle.rows {
        if row.id.starts_with("view:") || matches!(row.id.as_str(), "tool:settings" | "tool:guide")
        {
            continue;
        }
        assert!(
            !matches!(row.action.builtin(), Some(b) if b.maintenance()),
            "idle rows must not contain maintenance commands: {}",
            row.title
        );
    }
    let sections: Vec<Section> = idle.rows.iter().map(|r| r.section).collect();
    // Option 4 dashboard: Tools & Views then Commands. No Open Windows/Clipboard/app fill.
    let view_ids: Vec<&str> = idle
        .rows
        .iter()
        .filter(|r| r.id.starts_with("view:"))
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(
        view_ids,
        [
            "view:clipboard",
            "view:files",
            "view:windows",
            "view:emoji",
            "view:system",
            "view:commands"
        ]
    );
    assert!(sections.iter().all(|s| matches!(
        s,
        Section::ToolsAndViews | Section::Commands | Section::Recent | Section::Pinned
    )));
    let first_views = sections
        .iter()
        .position(|s| *s == Section::ToolsAndViews)
        .expect("views section");
    let first_command = sections
        .iter()
        .position(|s| *s == Section::Commands)
        .expect("commands section");
    assert!(first_views < first_command);
    let view_aliases: Vec<&str> = idle
        .rows
        .iter()
        .filter(|r| r.id.starts_with("view:"))
        .filter_map(|r| r.alias.as_deref())
        .collect();
    assert_eq!(view_aliases, ["cb", "f", "win", "em", "sys", "cmd"]);
    let tool_ids: Vec<&str> = idle
        .rows
        .iter()
        .filter(|r| r.id.starts_with("tool:"))
        .map(|r| r.id.as_str())
        .collect();
    assert_eq!(tool_ids, ["tool:settings", "tool:guide"]);

    // Usage adds apps to Recent (capped at two), ahead of Tools & Views and Commands.
    for _ in 0..5 {
        f.usage.record("app:terminal", NOW);
    }
    f.usage.record("app:microsoft-edge", NOW);
    let idle = f.run("", Scope::All);
    assert_eq!(idle.rows[0].title, "Terminal");
    assert_eq!(idle.rows[0].section, Section::Recent);
    assert_eq!(idle.rows[1].title, "Microsoft Edge");
    assert_eq!(idle.rows[1].section, Section::Recent);
    assert_eq!(idle.rows[2].section, Section::ToolsAndViews);

    // Pinned items lead.
    f.pinned = vec!["app:calculator".into()];
    let idle = f.run("", Scope::All);
    assert_eq!(idle.rows[0].title, "Calculator");
    assert_eq!(idle.rows[0].section, Section::Pinned);
}

#[test]
fn idle_weather_follows_active_timers_and_reminders() {
    let mut f = Fixture::default();
    f.timers.start_countdown("tea".to_owned(), 60, NOW);
    f.live_eval = Some(crate::eval::EvaluationResult::new(
        crate::eval::EvalModule::Weather,
        "weather",
        "weather",
        "9°C · Overcast",
        "",
        None,
        Vec::new(),
    ));
    let out = f.run("", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Timer);
    assert_eq!(out.rows[0].section, Section::Timers);
    assert_eq!(
        out.rows[1].eval.as_ref().map(|eval| eval.module),
        Some(crate::eval::EvalModule::Weather)
    );
    assert_eq!(out.rows[1].section, Section::Recent);
    assert!(out.rows[2..].iter().any(|row| row.eval.is_none()));
}

#[test]
fn idle_weather_does_not_outrank_pinned_items() {
    let f = Fixture {
        live_eval: Some(crate::eval::EvaluationResult::new(
            crate::eval::EvalModule::Weather,
            "weather",
            "weather",
            "9°C · Overcast",
            "",
            None,
            Vec::new(),
        )),
        pinned: vec!["app:calculator".into()],
        ..Default::default()
    };
    let out = f.run("", Scope::All);
    assert_eq!(out.rows[0].section, Section::Pinned);
    assert_eq!(
        out.rows[1].eval.as_ref().map(|eval| eval.module),
        Some(crate::eval::EvalModule::Weather)
    );
}

#[test]
fn quicklinks_expand_argument_and_encode_it() {
    let f = Fixture::default();
    let out = f.run("gh rust lang", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Quicklink);
    assert_eq!(out.rows[0].title, "GitHub Search");
    match &out.rows[0].action {
        Action::Launch {
            target: LaunchTarget::Url(url),
            ..
        } => assert_eq!(url, "https://github.com/search?q=rust%20lang"),
        other => panic!("unexpected action {other:?}"),
    }
    assert_eq!(crate::quicklink::query_rest("gh", "gh foo"), Some(" foo"));
    assert_eq!(crate::quicklink::query_rest("gh", "github"), None);
    assert_eq!(crate::quicklink::query_rest("gh", "?"), None);
    let by_title = f.run("github search", Scope::All);
    let gh_rows: Vec<_> = by_title
        .rows
        .iter()
        .filter(|r| r.title == "GitHub Search")
        .collect();
    assert_eq!(gh_rows.len(), 1, "quicklink must not emit duplicate rows");
    assert_eq!(gh_rows[0].kind, RowKind::Quicklink);
    assert!(
        !f.run("f", Scope::All).rows.is_empty(),
        "bare 'f' must not hijack Scope::All"
    );
    assert!(
        !f.run("file", Scope::All).rows.is_empty(),
        "bare 'file' must not hijack Scope::All"
    );
    let encoded = crate::quicklink::expand_template("https://x.test/?q={query}", |name| {
        (name == "query").then(|| crate::search::url::encode_component("a&b"))
    })
    .unwrap();
    assert_eq!(encoded, "https://x.test/?q=a%26b");
}

#[test]
fn multi_placeholder_quicklinks_expand_each_argument() {
    let mut f = Fixture::default();
    f.catalog.commands.push(
        command(
            "GitHub Repo Search",
            "Search inside a repository",
            &["ghrepo"],
            LaunchTarget::Url("https://github.com/".into()),
        )
        .with_quicklink(
            "ghrepo {owner} {repo} {query}",
            "https://github.com/{owner}/{repo}/search?q={query}&ref=main",
        ),
    );
    let out = f.run("ghrepo rust-lang runecall find docs", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Quicklink);
    assert_eq!(out.rows[0].title, "GitHub Repo Search");
    assert_eq!(out.rows[0].subtitle, "rust-lang runecall find docs");
    match &out.rows[0].action {
        Action::Launch {
            target: LaunchTarget::Url(url),
            ..
        } => assert_eq!(
            url,
            "https://github.com/rust-lang/runecall/search?q=find%20docs&ref=main"
        ),
        other => panic!("unexpected action {other:?}"),
    }

    let partial = f.run("ghrepo rust-lang", Scope::All);
    assert_eq!(partial.rows[0].kind, RowKind::Quicklink);
    assert_eq!(partial.rows[0].subtitle, "ghrepo {owner} {repo} {query}");
    let parsed =
        crate::quicklink::parse_input("ghrepo {owner} {repo} {query}", "ghrepo rust-lang").unwrap();
    assert!(!parsed.is_complete());
    assert_eq!(parsed.missing_index(), Some(1));
}

#[test]
fn script_commands_match_prefix_pattern_and_expand_args() {
    let mut f = Fixture::default();
    f.catalog.commands.push(command(
        "Deploy service",
        "Publish a service",
        &["deploy"],
        LaunchTarget::Script {
            program: "pwsh".into(),
            args: vec![
                "-File".into(),
                "deploy.ps1".into(),
                "{env}".into(),
                "{query}".into(),
            ],
            cwd: None,
            output: crate::model::ScriptOutputMode::Toast,
            pattern: Some("deploy {env} {query}".into()),
        },
    ));
    let out = f.run("deploy prod rollback now", Scope::All);
    let row = out
        .rows
        .iter()
        .find(|row| row.title == "Deploy service")
        .expect("script row");
    assert_eq!(row.kind, RowKind::Command);
    assert_eq!(row.subtitle, "prod rollback now");
    match &row.action {
        Action::Launch {
            target:
                LaunchTarget::Script {
                    args,
                    output,
                    pattern,
                    ..
                },
            ..
        } => {
            assert_eq!(args, &["-File", "deploy.ps1", "prod", "rollback now"]);
            assert_eq!(*output, crate::model::ScriptOutputMode::Toast);
            assert_eq!(pattern.as_deref(), Some("deploy {env} {query}"));
        }
        other => panic!("unexpected action {other:?}"),
    }

    let partial = f.run("deploy prod", Scope::All);
    let row = partial
        .rows
        .iter()
        .find(|row| row.title == "Deploy service")
        .expect("partial script row");
    assert_eq!(row.subtitle, "Publish a service");
    let parsed = crate::quicklink::parse_input("deploy {env} {query}", "deploy prod").unwrap();
    assert!(!parsed.is_complete());
    assert_eq!(parsed.missing_index(), Some(1));

    // Fuzzy title matches still surface the command when not in keyword form.
    let title = f.run("publish service", Scope::All);
    assert!(title.rows.iter().any(|row| row.title == "Deploy service"));
}

#[test]
fn settings_query_puts_runecall_settings_above_settings_app() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Settings"));
    f.catalog.apps.push(app("Settings Plus"));
    for query in ["settings", "Settings", "setting", "sett", "stgs"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:settings",
            "query {query:?} should put Runecall settings first"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert!(matches!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenSettings)
        ));
        assert!(
            out.rows.iter().any(|row| row.id == "app:settings"),
            "the Windows Settings app should remain available below"
        );
    }
    // Once a different application legitimately outranks Settings, do not force the
    // Runecall built-in into Top.
    let out = f.run("settings plus", Scope::All);
    assert_ne!(out.rows[0].id, "builtin:settings");
    assert_eq!(out.rows[0].id, "app:settings-plus");

    // Any app whose name contains the word Settings triggers the same promotion.
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Settings Companion"));
    for query in ["setting", "sett"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:settings",
            "query {query:?} should promote Runecall settings for Settings Companion"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert!(
            out.rows
                .iter()
                .any(|row| row.id == "app:settings-companion")
        );
    }

    // Settings can appear anywhere in the app name, such as WSL Settings or My Settings.
    for name in ["WSL Settings", "My Settings"] {
        let mut f = Fixture::default();
        f.catalog.apps.push(app(name));
        let out = f.run("setting", Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:settings",
            "{name} should trigger the promotion"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert!(out.rows.iter().any(|row| row.title == name));
    }
}

#[test]
fn maintenance_commands_are_searchable() {
    let f = Fixture::default();
    for query in ["quit", "reload", "commands.toml", "settings"] {
        let out = f.run(query, Scope::All);
        assert!(!out.rows.is_empty(), "query {query} should find a command");
    }
    let out = f.run("quit", Scope::All);
    assert_eq!(out.rows[0].title, "Quit Runecall");
    assert!(out.rows[0].action.destructive());
}

#[test]
fn near_command_hints_show_almost_badge_and_keep_web_fallback() {
    let f = Fixture::default();
    let out = f.run("time in", Scope::All);
    assert_eq!(out.rows[0].id, "eval-predict:time ");
    assert_eq!(out.rows[0].section, Section::Top);
    assert!(out.rows[0].almost);
    assert!(matches!(
        &out.rows[0].action,
        Action::CompleteQuery { query } if query == "time in "
    ));
    let web_pos = out
        .rows
        .iter()
        .position(|row| matches!(row.action, Action::SearchWeb { .. }))
        .expect("web fallback should stay visible below the near command");
    assert!(web_pos > 0);
    assert_eq!(out.rows[web_pos].section, Section::Fallbacks);
    assert_eq!(out.rows[web_pos].subtitle, "Search with browser default");

    // The hint stays visible while typing an unfinished argument and preserves the typed text.
    let partial = f.run("time in mi", Scope::All);
    assert_eq!(partial.rows[0].id, "eval-predict:time ");
    assert!(partial.rows[0].almost);
    assert!(matches!(
        &partial.rows[0].action,
        Action::CompleteQuery { query } if query == "time in mi"
    ));
    assert!(
        partial
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );
    let trailing = f.run("time in zzz ", Scope::All);
    assert_eq!(trailing.rows[0].id, "eval-predict:time ");
    assert!(matches!(
        &trailing.rows[0].action,
        Action::CompleteQuery { query } if query == "time in zzz "
    ));

    // Provisional hints sit below the strongest local result, then promote to Top Result.
    let local = Fixture {
        windows: vec![window(98765, "Time Machine - Movie", "Movie")],
        ..Default::default()
    };
    let provisional = local.run("time m", Scope::All);
    assert_eq!(provisional.rows[0].section, Section::OpenWindows);
    assert_eq!(provisional.rows[1].id, "eval-predict:time ");
    assert_eq!(provisional.rows[1].section, Section::Commands);
    assert!(provisional.rows[1].almost);
    assert!(matches!(
        &provisional.rows[1].action,
        Action::CompleteQuery { query } if query == "time m"
    ));
    assert!(
        provisional
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );
    let promoted = local.run("time min", Scope::All);
    assert_eq!(promoted.rows[0].id, "eval-predict:time ");
    assert_eq!(promoted.rows[0].section, Section::Top);
    assert_eq!(promoted.rows[1].section, Section::OpenWindows);
    let tight = local.run_with_max("time m", Scope::All, 1);
    assert_eq!(tight.rows.len(), 1);
    assert_eq!(tight.rows[0].section, Section::OpenWindows);
    let tight_pair = local.run_with_max("time m", Scope::All, 2);
    assert_eq!(tight_pair.rows.len(), 2);
    assert_eq!(tight_pair.rows[0].section, Section::OpenWindows);
    assert_eq!(tight_pair.rows[1].id, "eval-predict:time ");

    // Other exact incomplete hints stay available once their evaluator stops erroring.
    let weather = f.run("weather in", Scope::All);
    assert_eq!(weather.rows[0].id, "eval-predict:weather ");
    assert!(weather.rows[0].almost);
    assert!(
        weather
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );
    let json_minify = f.run("json minify", Scope::All);
    assert_eq!(json_minify.rows[0].id, "eval-predict:json minify ");
    assert!(json_minify.rows[0].almost);
    assert!(
        json_minify
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );
    let long_exact = f.run("percentage difference between", Scope::All);
    assert_eq!(
        long_exact.rows[0].id,
        "eval-predict:percentage difference between "
    );
    assert!(long_exact.rows[0].almost);
    let verbose = f.run("what is the time in london", Scope::All);
    assert!(
        verbose
            .rows
            .iter()
            .all(|row| !row.id.starts_with("eval-predict:") && row.kind != RowKind::Calculator),
        "verbose what-is time phrase must not produce an eval hint or card"
    );

    let typo = f.run("tiem in", Scope::All);
    assert_eq!(typo.rows[0].id, "eval-predict:time ");
    assert!(typo.rows[0].almost);
    assert!(
        typo.rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );

    // Ordinary words do not get typo-hinted, and real candidates outrank typo suggestions.
    for query in [
        "contract", "desk", "unset", "todays", "tie in", "aq in", "url code",
    ] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| !row.almost),
            "{query} must not produce an ALMOST typo hint"
        );
    }
    let mut app_match = Fixture::default();
    app_match.catalog.apps.push(app("Weatherly"));
    let out = app_match.run("weathr", Scope::All);
    assert!(out.rows.iter().all(|row| !row.almost));
    assert!(
        out.rows
            .iter()
            .any(|row| row.title == "Weatherly" && row.section == Section::Applications)
    );

    // A typo of a zero-arg keyword stays an ALMOST suggestion instead of becoming a full card.
    let toady = f.run("toady", Scope::All);
    assert!(toady.rows.iter().all(|row| row.kind != RowKind::Calculator));
    assert!(toady.rows.iter().any(|row| row.almost));

    let decode = f.run("base64 decode", Scope::All);
    assert_eq!(decode.rows[0].id, "eval-predict:base64 decode ");
    assert!(decode.rows[0].almost);
    assert!(
        decode
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );

    let mut off = Fixture::default();
    off.eval_config.enable_dns = false;
    let dns = off.run("dns", Scope::All);
    assert!(
        dns.rows
            .iter()
            .all(|row| !row.id.starts_with("eval-predict:"))
    );
    assert!(
        dns.rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );
}

#[test]
fn mid_command_incomplete_eval_hints_keep_web_fallback() {
    let f = Fixture::default();
    for (query, id, title) in [
        ("45 yen in", "eval-hint:currency", "45 yen in <currency>"),
        ("45 yen to", "eval-hint:currency", "45 yen to <currency>"),
        ("10 km to", "eval-hint:unit-target", "10 km to <unit>"),
        (
            "2 inches in px at",
            "eval-hint:unit-resolution",
            "2 inches in px at <ppi> ppi",
        ),
        (
            "2rem in px at",
            "eval-hint:unit-css-base",
            "2rem in px at <px base>",
        ),
        (
            "2rem in px at 18p",
            "eval-hint:unit-css-base",
            "2rem in px at <px base>",
        ),
        (
            "10 mm to poi at 72 ppi",
            "eval-hint:unit-resolution",
            "10 mm to poi at <ppi> ppi",
        ),
        (
            "10 km to nautical mi",
            "eval-hint:unit-target",
            "10 km to <unit>",
        ),
        ("45 yen in te", "eval-hint:currency", "45 yen in <currency>"),
        (
            "45 yen in pol",
            "eval-hint:currency",
            "45 yen in <currency>",
        ),
        (
            "#ff6363 to",
            "eval-hint:color-format",
            "#ff6363 to <format>",
        ),
        ("3pm to", "eval-hint:datetime-timezone", "3pm to <timezone>"),
        (
            "3pm to Europe/Lo",
            "eval-hint:datetime-timezone",
            "3pm to <timezone>",
        ),
        (
            "3pm to America/New",
            "eval-hint:datetime-timezone",
            "3pm to <timezone>",
        ),
        ("now to", "eval-hint:datetime-epoch", "now to <format>"),
        ("255 to", "eval-hint:math-base", "255 to <base>"),
        (
            "3.14159 to nearest",
            "eval-hint:math-rounding",
            "3.14159 to nearest <precision>",
        ),
        ("2 power", "eval-hint:math-power", "2 power <exponent>"),
        ("52% of", "eval-hint:math-percentage", "52% of <value>"),
        ("1994 to ro", "eval-hint:dev-roman", "1994 to roman"),
        ("forecast for", "eval-predict:forecast ", "forecast <city>"),
        ("weather for", "eval-predict:weather ", "weather <city>"),
        (
            "route from London",
            "eval-predict:route ",
            "route <a> to <b>",
        ),
        ("holiday in", "eval-predict:holiday ", "holiday <country>"),
    ] {
        let out = f.run(query, Scope::All);
        let pos = out
            .rows
            .iter()
            .position(|row| row.id == id)
            .unwrap_or_else(|| {
                panic!(
                    "query {query} missing hint {id}; got {:?}",
                    out.rows
                        .iter()
                        .map(|row| row.id.as_str())
                        .collect::<Vec<_>>()
                )
            });
        assert!(pos <= 1, "query {query} hint pos {pos}");
        let hint = &out.rows[pos];
        assert!(hint.almost, "query {query}");
        assert_eq!(
            hint.section,
            if pos == 0 {
                Section::Top
            } else {
                Section::Commands
            },
            "query {query}"
        );
        assert_eq!(hint.title, title, "query {query}");
        assert!(
            out.rows
                .iter()
                .any(|row| matches!(row.action, Action::SearchWeb { .. })),
            "query {query} should keep web fallback"
        );
    }

    let currency = f.run("45 yen in gb", Scope::All);
    assert_eq!(currency.rows[0].id, "eval-hint:currency");
    assert!(currency.rows[0].almost);
    assert!(matches!(
        &currency.rows[0].action,
        Action::CompleteQuery { query } if query == "45 yen in gb"
    ));
    assert!(
        currency
            .rows
            .iter()
            .any(|row| matches!(row.action, Action::SearchWeb { .. }))
    );

    for query in [
        "45 yen in gbp",
        "10 km to mi",
        "#ff6363 to rgb",
        "3pm to minnesota",
        "255 to hex",
        "3.14159 to nearest hundredth",
        "MCMXCIV to number",
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(out.rows[0].kind, RowKind::Calculator, "query {query}");
        assert!(!out.rows[0].almost, "query {query}");
    }
    let spaced = f.run("time  at mi", Scope::All);
    assert_eq!(spaced.rows[0].id, "eval-hint:datetime-location");
    assert!(matches!(
        &spaced.rows[0].action,
        Action::CompleteQuery { query } if query == "time  at mi"
    ));
    assert_eq!(spaced.rows[0].title, "time  at <location>");
    for query in [
        "hello in",
        "45 yen in extra words",
        "10 km to x y",
        "go to r",
        "how to ro",
        "did to n",
        "dim to n",
        "20% off sale",
        "50% of people",
        "2 power rangers",
        "2 to the power of love",
        "52% of a",
        "20% off a",
        "2 power x",
        "gold to silver",
        "red to green",
        "green to blue",
        "black to white",
        "gold to go",
        "red to london",
        "3pm to 5pm",
        "3pm to 5",
        "3pm to home",
        "3pm in home",
        "14:30 in londonn",
        "3pm to europe/lo",
        "3pm to europe/london",
        "3pm to america/new_york",
        "45 yen in london",
        "10 km to london",
        "10 km to x y",
        "2rem in px at banana",
    ] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| !row.almost),
            "query {query} must not produce an ALMOST hint"
        );
    }
}

#[test]
fn weak_matches_offer_web_and_optional_run_fallback() {
    let mut f = Fixture::default();
    let out = f.run("zzzqqq nonexistent thing", Scope::All);
    assert!(out.rows.iter().any(|r| r.section == Section::Fallbacks));
    assert!(
        out.rows
            .iter()
            .any(|r| matches!(r.action, Action::SearchWeb { .. }))
    );
    assert!(
        out.rows
            .iter()
            .all(|r| !matches!(r.action, Action::RunCommand { .. }))
    );

    f.options.run_command_fallback = true;
    let out = f.run("zzzqqq nonexistent thing", Scope::All);
    assert!(
        out.rows
            .iter()
            .any(|r| matches!(r.action, Action::RunCommand { .. }))
    );

    f.options.web_fallback = false;
    let out = f.run("zzzqqq nonexistent thing", Scope::All);
    assert!(
        out.rows
            .iter()
            .all(|r| !matches!(r.action, Action::SearchWeb { .. }))
    );
    assert!(
        out.rows
            .iter()
            .any(|r| matches!(r.action, Action::RunCommand { .. }))
    );

    f.options.run_command_fallback = false;
    let out = f.run("zzzqqq nonexistent thing", Scope::All);
    assert!(out.rows.iter().all(|r| r.section != Section::Fallbacks));
}

#[test]
fn web_alias_and_always_offered_web_option() {
    let mut f = Fixture::default();
    // Bare `web ` prompts cleanly even when passive web fallback is off.
    f.options.web_fallback = false;
    let prompt = f.run("web ", Scope::All);
    assert_eq!(prompt.rows.len(), 1);
    assert_eq!(prompt.rows[0].section, Section::Top);
    assert!(matches!(
        prompt.rows[0].action,
        Action::CompleteQuery { .. }
    ));

    // Explicit `web <query>` routes directly to SearchWeb.
    for prefix in ["web ", "search ", "g "] {
        let out = f.run(&format!("{prefix}rust async"), Scope::All);
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows[0].action,
            Action::SearchWeb {
                query: "rust async".into()
            }
        );
    }

    // Bare word without whitespace (`website`) is not hijacked.
    let bare = f.run("website", Scope::All);
    assert!(bare.rows.iter().all(|r| r.id != "web:prompt"));

    // With web_fallback on, web search appears even alongside a strong local match.
    f.options.web_fallback = true;
    let strong = f.run("terminal", Scope::All);
    assert!(strong.rows.iter().any(|r| r.section != Section::Fallbacks));
    assert!(
        strong.rows.iter().any(
            |r| matches!(r.action, Action::SearchWeb { .. }) && r.section == Section::Fallbacks
        )
    );
    // And when nothing matches locally, web search is the sole row with the empty-match hint.
    let none = f.run("zzzqqq nonexistent thing", Scope::All);
    assert!(matches!(
        none.rows.first().map(|r| &r.action),
        Some(Action::SearchWeb { .. })
    ));
    assert!(none.rows[0].subtitle.contains("No local matches"));

    // Direct domains open the exact site both bare and via `web <domain>`.
    for (input, expected) in [
        ("youtube.com", "https://youtube.com/"),
        ("roblox.com", "https://roblox.com/"),
        ("www.youtube.com", "https://www.youtube.com/"),
        ("web youtube.com", "https://youtube.com/"),
        ("g roblox.com", "https://roblox.com/"),
    ] {
        let out = f.run(input, Scope::All);
        assert!(
            matches!(
                out.rows.first().map(|r| &r.action),
                Some(Action::Launch { target: LaunchTarget::Url(url), .. }) if url == expected
            ),
            "expected {input:?} to open {expected:?}, got {:?}",
            out.rows.first().map(|r| &r.action)
        );
    }

    // Clipboard matches appear last, strictly below the web search row.
    f.clipboard
        .push(clip("clip-order-test", "zxqvcliponly phrase", 5));
    let clip_query = f.run("zxqvcliponly", Scope::All);
    let web_pos = clip_query
        .rows
        .iter()
        .position(|r| matches!(r.action, Action::SearchWeb { .. }))
        .expect("web search row should be present");
    let clip_pos = clip_query
        .rows
        .iter()
        .position(|r| r.section == Section::Clipboard)
        .expect("clipboard row should be present");
    assert!(
        web_pos < clip_pos,
        "expected web search ({web_pos}) before clipboard ({clip_pos})"
    );
    assert_eq!(
        clip_query.rows.last().map(|r| r.section),
        Some(Section::Clipboard)
    );
    assert!(section_order(Section::Fallbacks) < section_order(Section::Clipboard));
}

#[test]
fn pause_action_label_tracks_state_and_explicit_search_finds_it() {
    let mut f = Fixture::default();
    let out = f.run("pause", Scope::All);
    assert_eq!(out.rows[0].title, "Pause clipboard history");
    f.paused = true;
    let out = f.run("resume", Scope::All);
    assert_eq!(out.rows[0].title, "Resume clipboard history");
    assert_eq!(
        out.rows[0].action.builtin(),
        Some(BuiltinAction::ToggleClipboard)
    );
}

#[test]
fn paused_empty_clipboard_scope_offers_resume_row() {
    let mut f = Fixture::default();
    f.clipboard.clear();
    f.paused = true;
    let out = f.run("", Scope::Clipboard);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].title, "Resume clipboard history");
    f.paused = false;
    let out = f.run("", Scope::Clipboard);
    assert!(out.rows.is_empty());
}

#[test]
fn pinned_clipboard_entries_sort_first() {
    let f = Fixture {
        pinned: vec!["clip-3".into()],
        ..Fixture::default()
    };
    let out = f.run("", Scope::Clipboard);
    assert_eq!(out.rows[0].id, "clip-3");
    assert!(out.rows[0].pinned);
}

#[test]
fn result_cap_is_respected() {
    let f = Fixture::default();
    let windows_many: Vec<WindowEntry> = (0..120)
        .map(|i| window(i + 1, &format!("Document {i}"), "Editor"))
        .collect();
    let out = search(&SearchInput {
        query: "",
        scope: Scope::Windows,
        cancel: None,
        catalog: &f.catalog,
        windows: &windows_many,
        clipboard: &[],
        usage: &f.usage,
        paused: false,
        now: NOW,
        max_rows: 12,
        pinned: &[],
        hidden: &[],
        aliases: &f.aliases,
        clip_filter: ClipFilter::All,
        eval_history: &f.eval_history,
        currency: &f.currency,
        eval_config: &f.eval_config,
        locale: &f.locale,
        live_eval: None,
        options: &f.options,
        files: &f.files,
        timers: &f.timers,
        brightness: &f.brightness,
        system_status: &f.system_status,
        audio: &f.audio,
        media: &f.media,
        paste_stack: &[],
        emoji_tab: crate::emoji::EmojiTab::Emoji,
        emoji_category: crate::emoji::EmojiCategory::All,
        emoticon_category: crate::kaomoji::EmoticonCategory::All,
        emoji_skin_tone: 0,
        view_keywords: &f.view_keywords,
        plugin_keywords: &f.plugin_keywords,
        plugins: &f.plugins,
        plugin_indices: &f.plugin_indices,
    });
    assert_eq!(out.rows.len(), 12);
}

#[test]
fn aliases_section_prefixes_clip_filter_and_system_commands() {
    let mut f = Fixture::default();
    f.aliases
        .insert("app:visual-studio-code".into(), "v".into());
    let aliased = f.run("v", Scope::All);
    assert_eq!(aliased.rows[0].id, "app:visual-studio-code");
    assert_eq!(aliased.rows[0].section, Section::Top);
    assert_eq!(aliased.rows[0].alias.as_deref(), Some("v"));

    // Exact view keyword `cb` puts the clipboard view prompt at Top Result.
    let cb = f.run("cb", Scope::All);
    assert_eq!(cb.rows[0].id, "view-prompt:clipboard");
    assert_eq!(
        cb.rows[0].action,
        Action::Builtin(BuiltinAction::SwitchScope(Scope::Clipboard))
    );
    assert_eq!(cb.rows[0].alias.as_deref(), Some("cb"));
    assert_eq!(cb.rows[0].category(), "View");

    // Clipboard view lists only clipboard items; its own filter narrows within it.
    let cb_list = f.run("", Scope::Clipboard);
    assert!(!cb_list.rows.is_empty());
    assert!(cb_list.rows.iter().all(|r| r.kind == RowKind::Clipboard));
    let cb_git = f.run("git", Scope::Clipboard);
    assert!(cb_git.rows.iter().all(|r| r.kind == RowKind::Clipboard));
    assert!(cb_git.rows.iter().any(|r| r.title.contains("git rebase")));

    // Bare `win` keeps WinRAR searchable below the Windows view prompt.
    f.catalog.apps.push(app("WinRAR"));
    let win_bare = f.run("win", Scope::All);
    assert_eq!(win_bare.rows[0].id, "view-prompt:windows");
    assert!(
        win_bare
            .rows
            .iter()
            .any(|r| r.id == "app:winrar" || r.title == "WinRAR")
    );
    let win_scoped = f.run("", Scope::Windows);
    assert!(!win_scoped.rows.is_empty());
    assert!(win_scoped.rows.iter().all(|r| r.kind == RowKind::Window));

    // Clipboard type filter restricts Clipboard view entries.
    f.clip_filter = ClipFilter::Color;
    let colors = f.run("", Scope::Clipboard);
    assert_eq!(colors.rows.len(), 1);
    assert!(colors.rows[0].title.contains("#7c88ff"));
    f.clip_filter = ClipFilter::All;

    // System view exposes the complete built-in catalogue and filters within it.
    let all_sys = f.run("", Scope::System);
    assert!(
        all_sys.rows.len() >= system_command_count(false, true, &[]),
        "System view must not clip the built-in command catalogue"
    );
    assert!(
        all_sys
            .rows
            .iter()
            .all(|r| r.kind == RowKind::Action && r.section == Section::Actions)
    );
    let sys = f.run("lock", Scope::System);
    assert!(
        sys.rows
            .iter()
            .any(|r| r.action == Action::Builtin(BuiltinAction::System(SystemAction::LockScreen)))
    );
    let dark = f.run("dark mode", Scope::All);
    assert!(dark.rows.iter().any(|r| {
        r.action == Action::Builtin(BuiltinAction::System(SystemAction::ToggleDarkMode))
    }));
}

fn assert_alias_query_life(f: &Fixture, id: &str) {
    for query in ["sp", "spo", "spot", "spoti", "spotif", "sptoif", "sptoify"] {
        let out = f.run(query, Scope::All);
        let row = out
            .rows
            .iter()
            .find(|row| row.id == id)
            .unwrap_or_else(|| panic!("missing {id} for alias query {query:?}"));
        assert_eq!(row.section, Section::Top, "alias query {query:?}");
        assert_eq!(
            out.rows[0].id,
            id,
            "alias query {query:?} should keep {id} first; got {:?}",
            out.rows
                .iter()
                .map(|row| row.id.as_str())
                .collect::<Vec<_>>()
        );
    }
    for query in [
        "spzzz",
        "spaghetti",
        "s p",
        "sp o",
        "sp ot",
        "sp spotify",
        "unrelated",
    ] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| row.id != id || row.section != Section::Top),
            "unrelated or multi-token query {query:?} must not boost {id}: {:?}",
            out.rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn app_alias_stays_top_through_prefixes_and_typos() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Spotify"));
    f.aliases.insert("app:spotify".into(), "sp".into());
    assert_alias_query_life(&f, "app:spotify");
    assert!(
        UserAliasMatch::Exact.score() > UserAliasMatch::Prefix.score()
            && UserAliasMatch::Prefix.score() > UserAliasMatch::Fuzzy.score()
    );
}

#[test]
fn single_keystroke_alias_prefix_requires_target_relevance() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Figma"));
    f.aliases.insert("app:figma".into(), "sp".into());

    let unrelated = f.run("s", Scope::All);
    assert!(
        unrelated
            .rows
            .iter()
            .all(|row| row.id != "app:figma" || row.section != Section::Top),
        "one keystroke must not pin an unrelated aliased app: {:?}",
        unrelated
            .rows
            .iter()
            .map(|row| (row.id.as_str(), row.section))
            .collect::<Vec<_>>()
    );

    // An exact alias remains an intentional Top match, even for an unrelated target.
    let exact = f.run("sp", Scope::All);
    assert_eq!(
        exact
            .rows
            .iter()
            .find(|row| row.id == "app:figma")
            .map(|row| row.section),
        Some(Section::Top)
    );

    // A relevant target can still use the alias while the user types its first character.
    f.catalog.apps.push(app("Spotify"));
    f.aliases.insert("app:spotify".into(), "sp".into());
    let relevant = f.run("s", Scope::All);
    assert_eq!(
        relevant
            .rows
            .iter()
            .find(|row| row.id == "app:spotify")
            .map(|row| row.section),
        Some(Section::Top)
    );
}

#[test]
fn command_alias_stays_top_through_prefixes_and_typos() {
    let mut f = Fixture::default();
    f.catalog.commands.push(command(
        "Spotify",
        "Open Spotify",
        &["music"],
        LaunchTarget::Url("https://spotify.com".into()),
    ));
    f.aliases.insert("cmd:spotify".into(), "sp".into());
    assert_alias_query_life(&f, "cmd:spotify");
}

#[test]
fn plugin_command_alias_stays_top_through_prefixes_and_typos() {
    let mut f = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "spotify".into();
    plugin.manifest.name = "Spotify".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "open".into();
    plugin.manifest.commands[0].title = "Open Spotify".into();
    plugin.manifest.commands[0].mode = CommandMode::NoView;
    plugin.manifest.commands[0].keyword = None;
    plugin.manifest.commands[0].keywords = vec!["music".into()];
    f.plugins.push(plugin);
    f.aliases.insert("plugin:spotify:open".into(), "sp".into());
    assert_alias_query_life(&f, "plugin:spotify:open");
}

#[test]
fn plugin_view_keyword_stays_top_through_intermediate_prefixes() {
    let mut f = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "spotify".into();
    plugin.manifest.name = "Spotify".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "library".into();
    plugin.manifest.commands[0].title = "Spotify".into();
    plugin.manifest.commands[0].subtitle =
        Some("Search, browse, and control Spotify and Spotifast".into());
    plugin.manifest.commands[0].mode = CommandMode::View;
    plugin.manifest.commands[0].keyword = Some("sp".into());
    plugin.manifest.commands[0].keywords =
        vec!["spotify".into(), "spotifast".into(), "music".into()];
    f.plugins.push(plugin);

    for query in ["spo", "spot", "spoti", "spotif", "sptoif", "sptoify"] {
        let out = f.run(query, Scope::All);
        let row = out
            .rows
            .iter()
            .find(|row| row.id == "plugin:spotify:library")
            .unwrap_or_else(|| panic!("missing plugin row for keyword query {query:?}"));
        assert_eq!(row.section, Section::Top, "plugin keyword query {query:?}");
        assert_eq!(
            out.rows[0].id, "plugin:spotify:library",
            "plugin keyword query {query:?} should keep the plugin first"
        );
    }

    let exact = f.run("sp", Scope::All);
    assert_eq!(exact.rows[0].id, "plugin-prompt:spotify:library");
    assert_eq!(exact.rows[0].section, Section::Top);

    // Full-field searches keep their established ordinary section placement.
    let full = f.run("spotify", Scope::All);
    let full_row = full
        .rows
        .iter()
        .find(|row| row.id == "plugin:spotify:library")
        .unwrap();
    assert_eq!(full_row.section, Section::ToolsAndViews);

    for query in ["spzzz", "spaghetti", "sp spotify"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| { row.id != "plugin:spotify:library" || row.section != Section::Top }),
            "unrelated or multi-token query {query:?} must not boost the plugin"
        );
    }

    // An explicit empty override disables both the keyword pill and approximate boost.
    f.plugin_keywords
        .insert("spotify:library".into(), String::new());
    for query in ["spo", "spot"] {
        let out = f.run(query, Scope::All);
        let row = out
            .rows
            .iter()
            .find(|row| row.id == "plugin:spotify:library")
            .unwrap();
        assert_eq!(row.section, Section::ToolsAndViews);
        assert_eq!(row.alias, None);
    }
}

#[test]
fn one_character_plugin_keyword_requires_independent_target_relevance() {
    let mut f = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "deezer".into();
    plugin.manifest.name = "Deezer".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "library".into();
    plugin.manifest.commands[0].title = "Deezer".into();
    plugin.manifest.commands[0].subtitle = None;
    plugin.manifest.commands[0].mode = CommandMode::View;
    plugin.manifest.commands[0].keyword = Some("sp".into());
    plugin.manifest.commands[0].keywords = vec!["music".into()];
    f.plugins.push(plugin);

    for query in ["s", "spo"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| { row.id != "plugin:deezer:library" || row.section != Section::Top }),
            "keyword {query:?} supplied its own relevance evidence"
        );
    }

    f.plugins[0].manifest.name = "Spotify".into();
    f.plugins[0].manifest.commands[0].title = "Spotify".into();
    f.plugins[0].manifest.commands[0].keywords = vec!["spotify".into()];
    let relevant = f.run("s", Scope::All);
    let row = relevant
        .rows
        .iter()
        .find(|row| row.id == "plugin:deezer:library")
        .unwrap();
    assert_eq!(row.section, Section::Top);
}

#[test]
fn plugin_keyword_full_field_suppression_includes_keyword() {
    let mut f = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "deezer".into();
    plugin.manifest.name = "Deezer".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "library".into();
    plugin.manifest.commands[0].title = "Deezer Radio".into();
    plugin.manifest.commands[0].subtitle = None;
    plugin.manifest.commands[0].mode = CommandMode::View;
    plugin.manifest.commands[0].keyword = Some("now-playing".into());
    plugin.manifest.commands[0].keywords = Vec::new();
    f.plugins.push(plugin);

    for query in ["nowplaying", "now-playing!"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| { row.id != "plugin:deezer:library" || row.section != Section::Top }),
            "normalized exact keyword {query:?} must keep ordinary placement"
        );
    }

    f.plugins[0].manifest.commands[0].keyword = Some("music".into());
    let mut second = f.plugins[0].manifest.commands[0].clone();
    second.id = "second".into();
    second.title = "Deezer Second".into();
    f.plugins[0].manifest.commands.push(second);
    let duplicate = f.run("music", Scope::All);
    assert_eq!(duplicate.rows[0].id, "plugin-prompt:deezer:library");
    assert!(
        duplicate
            .rows
            .iter()
            .all(|row| { row.id != "plugin:deezer:second" || row.section != Section::Top }),
        "a duplicate keyword must not boost the non-prompt command"
    );
}

#[test]
fn one_character_custom_alias_ignores_plugin_keyword_field() {
    let mut f = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "deezer".into();
    plugin.manifest.name = "Deezer".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "library".into();
    plugin.manifest.commands[0].title = "Deezer".into();
    plugin.manifest.commands[0].subtitle = None;
    plugin.manifest.commands[0].mode = CommandMode::View;
    plugin.manifest.commands[0].keyword = Some("sp".into());
    plugin.manifest.commands[0].keywords = vec!["music".into()];
    f.plugins.push(plugin);
    f.aliases
        .insert("plugin:deezer:library".into(), "sp".into());

    let unrelated = f.run("s", Scope::All);
    assert!(
        unrelated
            .rows
            .iter()
            .all(|row| { row.id != "plugin:deezer:library" || row.section != Section::Top }),
        "the plugin keyword must not prove a custom alias relevant"
    );

    f.plugins[0].manifest.name = "Spotify".into();
    f.plugins[0].manifest.commands[0].title = "Spotify".into();
    f.plugins[0].manifest.commands[0].keywords = vec!["spotify".into()];
    let relevant = f.run("s", Scope::All);
    let row = relevant
        .rows
        .iter()
        .find(|row| row.id == "plugin:deezer:library")
        .unwrap();
    assert_eq!(row.section, Section::Top);
}

#[test]
fn plugin_index_alias_stays_top_through_prefixes_and_typos() {
    let mut f = Fixture::default();
    f.plugin_indices.insert(
        "spotify".into(),
        vec![IndexEntry {
            id: "now-playing".into(),
            title: "Spotify Now Playing".into(),
            subtitle: None,
            keywords: vec!["music".into()],
            icon: None,
            action: Default::default(),
        }],
    );
    f.aliases
        .insert("plugin-index:spotify:now-playing".into(), "sp".into());
    assert_alias_query_life(&f, "plugin-index:spotify:now-playing");
}

#[test]
fn snippet_aliases_use_approximate_grades() {
    let mut snippets = Fixture::default();
    snippets.catalog.snippets.push(crate::model::SnippetEntry {
        id: "snip:spotify".into(),
        name: "Spotify".into(),
        keyword: Some("music".into()),
        pattern: None,
        text: "Open Spotify".into(),
        hotkey: String::new(),
    });
    snippets.aliases.insert("snip:spotify".into(), "sp".into());
    assert_alias_query_life(&snippets, "snip:spotify");
}

#[test]
fn builtin_alias_uses_prefix_and_typo_grades() {
    let mut f = Fixture::default();
    f.aliases.insert("builtin:patch-notes".into(), "pa".into());
    for query in ["pa", "pat", "patc", "patch", "patdh"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id,
            "builtin:patch-notes",
            "query {query:?}: {:?}",
            out.rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );
        assert_eq!(out.rows[0].section, Section::Top, "query {query:?}");
    }
    for query in ["paaaa", "p a", "pa tch", "patch notes unrelated"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| { row.id != "builtin:patch-notes" || row.section != Section::Top }),
            "query {query:?} must not inherit the alias boost"
        );
    }
}

#[test]
fn emoji_calc_history_currency_and_window_snaps() {
    let mut f = Fixture::default();
    // Emoji view via `em ` / `emoji ` routing (search-side: Scope::Emoji).
    let em = f.run("rocket", Scope::Emoji);
    assert!(!em.rows.is_empty());
    assert_eq!(em.rows[0].kind, RowKind::Emoji);
    assert!(em.rows[0].title.contains('🚀'));
    let em_prompt = f.run("em", Scope::All);
    assert_eq!(em_prompt.rows[0].id, "view-prompt:emoji");
    assert_eq!(
        em_prompt.rows[0].action,
        Action::Builtin(BuiltinAction::SwitchScope(Scope::Emoji))
    );

    // Calc history via empty `=` and `calc `.
    f.eval_history.push(crate::eval::EvalHistoryEntry {
        id: "evalhist:1".into(),
        module: crate::eval::EvalModule::Math,
        raw_input: "2+2".into(),
        normalized_expression: "2+2".into(),
        formatted_output: "4".into(),
        copy_value: "4".into(),
        evaluated_at: NOW,
    });
    let eq = f.run("=", Scope::All);
    assert_eq!(eq.rows[0].title, "4");
    assert_eq!(eq.rows[0].subtitle, "2+2");
    let calc = f.run("calc ", Scope::All);
    assert_eq!(calc.rows[0].title, "4");

    // Currency conversion (offline baseline).
    let fx = f.run("100 usd to gbp", Scope::All);
    assert!(fx.rows[0].title.contains("79.00 GBP"));

    // Window snap commands inside the System view.
    let snap = f.run("left", Scope::System);
    assert!(
        snap.rows
            .iter()
            .any(|r| r.action == Action::Builtin(BuiltinAction::System(SystemAction::SnapLeft)))
    );
}

#[test]
fn highlight_spans_handle_unicode_graphemes_and_no_match() {
    let mut matcher = Matcher::new(Config::DEFAULT);
    let spans = highlight_spans("Café Notes", "cafe", &mut matcher);
    for &(start, end) in &spans {
        assert!("Café Notes".is_char_boundary(start));
        assert!("Café Notes".is_char_boundary(end));
    }
    let spans_ok = highlight_spans("Café Notes", "caf", &mut matcher);
    assert_eq!(
        spans_ok.first().map(|s| &"Café Notes"[s.0..s.1]),
        Some("Caf")
    );
    // A match on a combining-mark grapheme widens to the whole cluster.
    let text = "e\u{301}clair";
    let spans = highlight_spans(text, "e", &mut matcher);
    assert_eq!(spans.first().map(|s| &text[s.0..s.1]), Some("e\u{301}"));
}

#[test]
fn snapshot_and_sync_search_agree() {
    let f = Fixture::default();
    let snapshot = SearchSnapshot {
        catalog: Arc::new(f.catalog.clone()),
        windows: f.windows.clone(),
        clipboard: Arc::new(f.clipboard.clone()),
        usage: Arc::new(f.usage.clone()),
        paused: f.paused,
        now: NOW,
        max_rows: MAX_ROWS,
        pinned: f.pinned.clone(),
        hidden: f.hidden.clone(),
        aliases: f.aliases.clone(),
        clip_filter: f.clip_filter,
        eval_history: Arc::new(f.eval_history.clone()),
        currency: f.currency.clone(),
        eval_config: f.eval_config.clone(),
        locale: f.locale.clone(),
        live_eval: None,
        options: f.options.clone(),
        files: Arc::new(f.files.clone()),
        timers: f.timers.clone(),
        brightness: f.brightness.clone(),
        system_status: f.system_status.clone(),
        audio: f.audio.clone(),
        media: f.media.clone(),
        paste_stack: Vec::new(),
        emoji_tab: crate::emoji::EmojiTab::Emoji,
        emoji_category: f.emoji_category,
        emoticon_category: crate::kaomoji::EmoticonCategory::All,
        emoji_skin_tone: f.emoji_skin_tone,
        view_keywords: f.view_keywords.clone(),
        plugin_keywords: f.plugin_keywords.clone(),
        plugins: Arc::new(f.plugins.clone()),
        plugin_indices: Arc::new(f.plugin_indices.clone()),
    };
    let a = search_snapshot(&snapshot, "code", Scope::All);
    let b = f.run("code", Scope::All);
    assert_eq!(a.rows, b.rows);
}

#[test]
fn converters_appear_as_top_calculator_cards() {
    let f = Fixture::default();
    let out = f.run("10 km to mi", Scope::All);
    assert_eq!(out.rows[0].kind, RowKind::Calculator);
    assert_eq!(out.rows[0].title, "6.2137 mi");
    assert_eq!(out.rows[0].subtitle, "10 km to mi");
    assert_eq!(out.rows[0].section, Section::Top);
    assert!(matches!(
        out.rows[0].action,
        Action::CopyCalculator { ref value, .. } if value == "6.2137 mi"
    ));

    let out = f.run("#7c88ff to rgb", Scope::All);
    assert_eq!(out.rows[0].title, "rgb(124, 136, 255)");
    let out = f.run("1700000000 to utc", Scope::All);
    assert_eq!(out.rows[0].title, "2023-11-14 22:13:20 UTC");
    let out = f.run("14:30 utc to jst", Scope::All);
    assert!(
        out.rows[0].title.contains("23:30"),
        "{:?}",
        out.rows[0].title
    );

    // Unrecognised target falls back gracefully to normal search (no calculator row).
    let out = f.run("10 km to zzz", Scope::All);
    assert!(out.rows.iter().all(|r| r.kind != RowKind::Calculator));
    assert!(out.calc_error.is_none());
}

#[test]
fn file_prefix_searches_only_indexed_files() {
    let f = Fixture {
        files: vec![
            FileEntry::from_path("C:/dev/report/final-report.md".into()),
            FileEntry::from_path("C:/dev/src/main.rs".into()),
            FileEntry::from_path("C:/dev/docs/report-notes.txt".into()),
        ],
        ..Fixture::default()
    };
    let out = f.run("f report", Scope::All);
    assert_eq!(out.rows.len(), 2);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::File));
    assert_eq!(out.rows[0].section, Section::Files);
    assert!(out.rows.iter().any(|r| r.title.contains("report")));
    assert!(
        out.rows
            .iter()
            .all(|r| matches!(r.action, Action::OpenFile { .. }))
    );
    assert!(
        out.rows.iter().any(|r| matches!(
            &r.action,
            Action::OpenFile { path } if path.ends_with("final-report.md")
        )),
        "every matching report file is offered"
    );
    assert!(!out.rows[0].spans.is_empty());

    let out = f.run("f ", Scope::All);
    assert!(
        out.rows.is_empty(),
        "empty file prefix waits for a follow-up query instead of listing every file"
    );
    let out = f.run("file report", Scope::All);
    assert!(
        out.rows.iter().all(|r| r.kind != RowKind::File),
        "only the f keyword triggers file search"
    );
    let out = f.run("f main", Scope::All);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].title, "main.rs");
    // Without the prefix, files never leak into normal results.
    let out = f.run("main", Scope::All);
    assert!(out.rows.iter().all(|r| r.kind != RowKind::File));

    // Scope::Files waits for a query before listing files, then filters matching files.
    let files_view = f.run("", Scope::Files);
    assert!(files_view.rows.is_empty());
    let files_filtered = f.run("report", Scope::Files);
    assert_eq!(files_filtered.rows.len(), 2);
    assert!(files_filtered.rows.iter().all(|r| r.kind == RowKind::File));

    // Idle main screen lists Files under Tools & Views with its `f` badge.
    let idle = f.run("", Scope::All);
    let files_entry = idle
        .rows
        .iter()
        .find(|r| {
            matches!(
                r.action,
                Action::Builtin(BuiltinAction::SwitchScope(Scope::Files))
            )
        })
        .expect("Files view row in Tools & Views");
    assert_eq!(files_entry.section, Section::ToolsAndViews);
    assert_eq!(files_entry.alias.as_deref(), Some("f"));
}

#[test]
fn file_search_matches_tokens_paths_and_ranks_exact_names_first() {
    let f = Fixture {
        files: vec![
            FileEntry::from_path("C:/dev/report.txt".into()),
            FileEntry::from_path("C:/dev/report-final.txt".into()),
            FileEntry::from_path("C:/dev/my-report.txt".into()),
            FileEntry::from_path("C:/dev/blog/2026/release-report.md".into()),
            FileEntry::from_path("C:/dev/src/main.rs".into()),
            FileEntry::from_path("C:/dev/other.txt".into()),
        ],
        ..Fixture::default()
    };

    let ranked = f.run("f report", Scope::All);
    let titles: Vec<&str> = ranked.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(
        &titles[..3],
        &["report.txt", "report-final.txt", "my-report.txt"],
        "exact, prefix, and word-boundary names rank in order"
    );

    let path = f.run("f src main", Scope::All);
    assert_eq!(path.rows.len(), 1);
    assert_eq!(path.rows[0].title, "main.rs");

    let tokens = f.run("f report 2026", Scope::All);
    assert!(
        tokens
            .rows
            .iter()
            .any(|row| row.title == "release-report.md")
    );
    assert!(
        tokens.rows.iter().all(|row| row.title != "report.txt"),
        "every token must match the name or path"
    );

    let fuzzy = f.run("f repot", Scope::All);
    assert!(
        fuzzy.rows.iter().any(|row| row.title == "report.txt"),
        "fuzzy fallback still finds sparse typo matches"
    );
}

#[test]
fn pinned_path_only_file_match_survives_full_basename_heap() {
    let pinned = FileEntry::from_path("C:/Reports/2026/archive.csv".into());
    let pinned_id = pinned.id();
    let mut files: Vec<FileEntry> = (0..MAX_ROWS + 6)
        .map(|index| FileEntry::from_path(format!("C:/dev/report-{index:02}.txt").into()))
        .collect();
    files.push(pinned);
    let f = Fixture {
        files,
        pinned: vec![pinned_id],
        ..Fixture::default()
    };
    let out = f.run("f report", Scope::All);
    assert!(
        out.rows.len() <= MAX_ROWS,
        "file results stay bounded to the row cap"
    );
    assert_eq!(
        out.rows[0].title, "archive.csv",
        "a pinned path-only match is kept above full basename hits"
    );
    assert!(out.rows[0].pinned);
}

#[test]
fn file_search_can_abandon_a_stale_generation() {
    let f = Fixture {
        files: vec![FileEntry::from_path("C:/dev/report.txt".into())],
        ..Fixture::default()
    };
    let snapshot = SearchSnapshot {
        catalog: Arc::new(f.catalog.clone()),
        windows: f.windows.clone(),
        clipboard: Arc::new(f.clipboard.clone()),
        usage: Arc::new(f.usage.clone()),
        paused: f.paused,
        now: NOW,
        max_rows: MAX_ROWS,
        pinned: f.pinned.clone(),
        hidden: f.hidden.clone(),
        aliases: f.aliases.clone(),
        clip_filter: f.clip_filter,
        eval_history: Arc::new(f.eval_history.clone()),
        currency: f.currency.clone(),
        eval_config: f.eval_config.clone(),
        locale: f.locale.clone(),
        live_eval: None,
        options: f.options.clone(),
        files: Arc::new(f.files.clone()),
        timers: f.timers.clone(),
        brightness: f.brightness.clone(),
        system_status: f.system_status.clone(),
        audio: f.audio.clone(),
        media: f.media.clone(),
        paste_stack: Vec::new(),
        emoji_tab: crate::emoji::EmojiTab::Emoji,
        emoji_category: f.emoji_category,
        emoticon_category: crate::kaomoji::EmoticonCategory::All,
        emoji_skin_tone: f.emoji_skin_tone,
        view_keywords: f.view_keywords.clone(),
        plugin_keywords: f.plugin_keywords.clone(),
        plugins: Arc::new(f.plugins.clone()),
        plugin_indices: Arc::new(f.plugin_indices.clone()),
    };
    let latest = std::sync::atomic::AtomicU64::new(2);
    let cancelled =
        search_snapshot_with_cancel(&snapshot, "f report", Scope::All, Some((&latest, 1)));
    assert!(
        cancelled.rows.is_empty(),
        "a stale file search stops before delivering rows"
    );
}

#[test]
fn file_search_ranks_useful_files_before_generated_blobs_but_keeps_them_searchable() {
    let f = Fixture {
        files: vec![
            FileEntry::from_path("C:/Users/me/Documents/Game/Profiles/0000000000A5A0E.bin".into()),
            FileEntry::from_path("C:/Users/me/Documents/Game/Profiles/0000000000B6B1F.bin".into()),
            FileEntry::from_path("C:/Users/me/Documents/final-notes.txt".into()),
            FileEntry::from_path("C:/Users/me/Pictures/family-photo.png".into()),
        ],
        ..Fixture::default()
    };
    let out = f.run("f .", Scope::All);
    let titles: Vec<&str> = out.rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles[0], "family-photo.png");
    assert_eq!(titles[1], "final-notes.txt");
    assert!(titles.iter().any(|title| title.ends_with(".bin")));
    assert!(
        titles
            .iter()
            .position(|title| title.ends_with(".bin"))
            .unwrap()
            > 1
    );

    let out = f.run("f 0000000000A5A0E.bin", Scope::All);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].title, "0000000000A5A0E.bin");
}

#[test]
fn file_search_boosts_recently_opened_files_and_demotes_app_assets() {
    let alpha = FileEntry::from_path("C:/Users/me/Documents/alpha-notes.txt".into());
    let zebra = FileEntry::from_path("C:/Users/me/Documents/zebra-notes.txt".into());
    let app_asset =
        FileEntry::from_path("C:/Program Files/obs-studio/data/obs-studio/themes/notes.png".into());
    let mut usage = Usage::default();
    usage.record(&zebra.id(), NOW);
    let f = Fixture {
        files: vec![app_asset, alpha, zebra],
        usage,
        ..Fixture::default()
    };
    let out = f.run("f notes", Scope::All);
    assert_eq!(out.rows[0].title, "zebra-notes.txt");
    assert_eq!(out.rows[1].title, "alpha-notes.txt");
    assert_eq!(out.rows[2].title, "notes.png");

    // Bare "f " intentionally does not enumerate every indexed file.
    assert!(f.run("f ", Scope::All).rows.is_empty());

    // Direct empty-needle ranking surfaces recently opened files first.
    let empty = file_search_with_needle(&f.input("", Scope::All, MAX_ROWS), "");
    assert_eq!(empty.rows[0].title, "zebra-notes.txt");
}

#[test]
fn file_search_boosts_recently_modified_files() {
    let old = FileEntry::from_path_with_meta(
        "C:/Users/me/Documents/alpha-notes.txt".into(),
        None,
        NOW.saturating_sub(365 * 86_400),
    );
    let recent = FileEntry::from_path_with_meta(
        "C:/Users/me/Documents/zebra-notes.txt".into(),
        None,
        NOW.saturating_sub(3_600),
    );
    let f = Fixture {
        files: vec![old, recent],
        ..Fixture::default()
    };
    let out = f.run("f notes", Scope::All);
    assert_eq!(out.rows[0].title, "zebra-notes.txt");
    assert_eq!(out.rows[1].title, "alpha-notes.txt");
}

#[test]
fn direct_path_queries_browse_directories_without_index() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sub")).unwrap();
    std::fs::write(dir.path().join("notes.txt"), "hello").unwrap();
    let f = Fixture::default();
    let query = crate::path_browse::dir_query(dir.path());
    let out = f.run(&query, Scope::All);
    assert_eq!(out.rows.len(), 2);
    assert!(out.rows.iter().all(|r| r.kind == RowKind::File));
    assert_eq!(out.rows[0].title, "sub");
    assert_eq!(out.rows[0].subtitle, "Folder");
    assert!(matches!(out.rows[0].action, Action::BrowseFolder { .. }));
    assert_eq!(out.rows[0].section, Section::Files);
    assert_eq!(out.rows[1].title, "notes.txt");
    assert_eq!(out.rows[1].subtitle, "File · 5 B");
    assert!(matches!(out.rows[1].action, Action::OpenFile { .. }));

    let file_query = crate::path_browse::file_query(&dir.path().join("notes.txt"));
    let out = f.run(&file_query, Scope::All);
    assert_eq!(out.rows.len(), 1);
    assert_eq!(out.rows[0].title, "notes.txt");
    assert!(matches!(
        &out.rows[0].action,
        Action::OpenFile { path } if path.ends_with("notes.txt")
    ));

    let missing = crate::path_browse::file_query(&dir.path().join("missing"));
    let out = f.run(&missing, Scope::All);
    assert!(out.rows.is_empty());
}

#[test]
fn window_subtitles_hide_redundant_app_names_and_keep_minimised() {
    assert!(title_ends_with_app(
        "Runecall - Visual Studio Code",
        "Visual Studio Code"
    ));
    assert!(title_ends_with_app("Windows Terminal", "Windows Terminal"));
    assert!(!title_ends_with_app("Weekly planning notes", "Notepad"));
    assert!(!title_ends_with_app("MyNotepad", "Notepad"));
    let make = |title: &str, app: &str, minimized: bool| WindowEntry {
        hwnd: 7,
        title: title.to_owned(),
        app: app.to_owned(),
        pid: 70,
        minimized,
        icon_key: Some("exe:c:\\program files\\app.exe".into()),
    };
    assert_eq!(
        window_subtitle(&make("Windows Terminal", "Windows Terminal", false)),
        ""
    );
    assert_eq!(
        window_subtitle(&make("Weekly planning notes", "Notepad", true)),
        "Notepad · Minimised"
    );
    assert_eq!(
        window_subtitle(&make("Release notes - Notepad", "Notepad", true)),
        "Minimised"
    );
    let row = window_row(&make("Windows Terminal", "Windows Terminal", false), false);
    assert_eq!(row.subtitle, "");
    assert_eq!(
        row.icon_key.as_deref(),
        Some("exe:c:\\program files\\app.exe")
    );
}

#[test]
fn us_and_uk_spellings_return_the_same_results() {
    let f = Fixture::default();
    for (us, uk) in [
        ("pick a color", "pick a colour"),
        ("pick color", "pick colour"),
        ("color picker", "colour picker"),
        ("color pick", "colour pick"),
    ] {
        assert_eq!(
            f.run(us, Scope::All).rows,
            f.run(uk, Scope::All).rows,
            "US {us:?} and UK {uk:?} should return the same search results"
        );
    }
    for (us, uk) in [("center", "centre"), ("maximize", "maximise")] {
        let us_rows = f.run(us, Scope::All).rows;
        let uk_rows = f.run(uk, Scope::All).rows;
        let find_command = |rows: &[ResultRow]| {
            rows.iter()
                .find(|row| row.kind == RowKind::Action)
                .map(|row| {
                    (
                        row.id.clone(),
                        row.title.clone(),
                        row.subtitle.clone(),
                        row.action.clone(),
                    )
                })
        };
        let us_command = find_command(&us_rows);
        let uk_command = find_command(&uk_rows);
        assert!(
            us_command.is_some(),
            "US {us:?} should surface a command row"
        );
        assert_eq!(
            us_command, uk_command,
            "US {us:?} and UK {uk:?} should surface the same command row"
        );
    }
}

#[test]
fn default_settings_are_unchanged_and_parse_optional_fields() {
    let defaults = Settings::default();
    assert!(defaults.web_fallback);
    assert!(!defaults.run_command_fallback);
    assert!(defaults.clipboard_denylist.is_empty());
    assert!(parse_hex_color("#abcdef").is_some());
    let _ = LocalPrefs::default();
}

#[test]
fn new_scope_tabs_return_only_their_items_in_requested_order() {
    assert_eq!(
        Scope::ALL,
        [
            Scope::All,
            Scope::Applications,
            Scope::Windows,
            Scope::Clipboard,
            Scope::System,
            Scope::Commands,
            Scope::Emoji,
            Scope::Files,
        ]
    );
    let f = Fixture::default();
    let apps = f.run("", Scope::Applications);
    assert!(!apps.rows.is_empty());
    assert!(apps.rows.iter().all(|r| r.kind == RowKind::App));
    let apps_filtered = f.run("terminal", Scope::Applications);
    assert_eq!(apps_filtered.rows.len(), 1);
    assert_eq!(apps_filtered.rows[0].kind, RowKind::App);
    assert!(apps_filtered.rows[0].title.contains("Terminal"));
    let sys = f.run("", Scope::System);
    assert!(!sys.rows.is_empty());
    assert!(sys.rows.iter().all(|r| r.kind == RowKind::Action));
    let cmds = f.run("", Scope::Commands);
    assert!(!cmds.rows.is_empty());
    assert!(cmds.rows.iter().all(|r| matches!(
        r.kind,
        RowKind::Command | RowKind::Quicklink | RowKind::Snippet
    )));
    let emojis = f.run("rocket", Scope::Emoji);
    assert!(!emojis.rows.is_empty());
    assert_eq!(emojis.rows[0].kind, RowKind::Emoji);
    assert!(emojis.rows[0].title.contains('🚀'));
}

#[test]
fn applications_view_includes_tool_and_noise_tier_apps() {
    let mut f = Fixture::default();
    f.catalog.apps.push(tool_app("Windows PowerShell ISE"));
    f.catalog.apps.push(noisy_app("ReadMe Website"));
    let all = f.run("", Scope::Applications);
    assert!(
        all.rows
            .iter()
            .any(|row| row.title.contains("PowerShell ISE")),
        "Tool-tier apps are listed in the Applications view"
    );
    assert!(
        all.rows
            .iter()
            .any(|row| row.title.contains("ReadMe Website")),
        "Noise-tier apps are listed in the Applications view"
    );
    let short = f.run("ise", Scope::Applications);
    assert!(
        short
            .rows
            .iter()
            .any(|row| row.title.contains("PowerShell ISE")),
        "short filters still find Tool-tier apps in the Applications view"
    );
    let all_scope = f.run("", Scope::All);
    assert!(
        all_scope
            .rows
            .iter()
            .all(|row| !row.title.contains("ReadMe Website")),
        "root All search still suppresses Noise-tier shortcuts"
    );
}

#[test]
fn early_builtin_rows_use_shared_ids_and_respect_hidden_pin_and_alias() {
    let mut f = Fixture::default();
    let picker = f.run("eyedropper", Scope::All);
    assert_eq!(picker.rows.len(), 1);
    assert_eq!(picker.rows[0].id, "builtin:color-picker");
    assert_eq!(picker.rows[0].alias.as_deref(), Some("PICK"));
    let ocr = f.run("screen ocr", Scope::All);
    assert_eq!(ocr.rows[0].id, "builtin:screen-ocr");
    assert_eq!(ocr.rows[0].alias.as_deref(), Some("TXT"));
    assert_eq!(ocr.rows[0].title, "Text from Screen");

    f.aliases.insert("builtin:color-picker".into(), "pc".into());
    f.pinned.push("builtin:color-picker".into());
    let aliased = f.run("eyedropper", Scope::All);
    assert_eq!(aliased.rows[0].alias.as_deref(), Some("pc"));
    assert!(aliased.rows[0].pinned);

    f.hidden.push("builtin:color-picker".into());
    let hidden = f.run("eyedropper", Scope::All);
    assert!(
        hidden
            .rows
            .iter()
            .all(|row| row.id != "builtin:color-picker"),
        "hidden built-in must not be resurrected by the early keyword path"
    );
}

#[test]
fn colour_palette_keywords_use_the_shared_early_builtin_row() {
    let mut f = Fixture::default();
    for (us, uk) in [
        ("show colors", "show colours"),
        ("all colors", "all colours"),
        ("colors", "colours"),
        ("color list", "colour list"),
        ("color palette", "colour palette"),
        ("css colors", "css colours"),
        ("color names", "colour names"),
        ("list colors", "list colours"),
        ("color chart", "colour chart"),
    ] {
        let us_out = f.run(us, Scope::All);
        let uk_out = f.run(uk, Scope::All);
        assert_eq!(us_out.rows.len(), 1, "{us:?}");
        assert_eq!(us_out.rows, uk_out.rows, "US {us:?} and UK {uk:?}");
        assert_eq!(us_out.rows[0].id, "builtin:color-palette");
        assert_eq!(us_out.rows[0].title, "All Colours");
        assert_eq!(
            us_out.rows[0].action,
            crate::model::Action::Builtin(BuiltinAction::ColorPalette)
        );
        assert_eq!(us_out.rows[0].alias.as_deref(), Some("COL"));
    }

    let system = f.run("SHOW  COLOURS", Scope::System);
    assert_eq!(system.rows.len(), 1);
    assert_eq!(system.rows[0].id, "builtin:color-palette");
    let fuzzy = f.run("palette", Scope::All);
    assert!(
        fuzzy
            .rows
            .iter()
            .any(|row| row.id == "builtin:color-palette"),
        "fuzzy palette queries should still surface the built-in"
    );

    f.aliases
        .insert("builtin:color-palette".into(), "cl".into());
    f.pinned.push("builtin:color-palette".into());
    let aliased = f.run("show colours", Scope::All);
    assert_eq!(aliased.rows[0].alias.as_deref(), Some("cl"));
    assert!(aliased.rows[0].pinned);

    f.hidden.push("builtin:color-palette".into());
    let hidden = f.run("show colours", Scope::All);
    assert!(
        hidden
            .rows
            .iter()
            .all(|row| row.id != "builtin:color-palette"),
        "hidden built-in must not be resurrected by the early keyword path"
    );
}

#[test]
fn audio_timer_and_file_outputs_respect_row_caps_and_aliases() {
    let mut f = Fixture::default();
    if let AudioState::Ready(info) = &mut f.audio {
        for i in 0..8 {
            info.outputs.push(crate::audio::AudioDevice {
                id: format!("out:extra-{i}"),
                name: format!("Extra {i}"),
                is_default: false,
            });
        }
    }
    let audio = f.run_with_max("output devices", Scope::All, 3);
    assert_eq!(audio.rows.len(), 3);
    assert!(audio.rows.iter().all(|row| row.kind == RowKind::Audio));

    for i in 0..8 {
        f.timers.start_countdown(format!("task {i}"), 60, NOW);
    }
    let timers = f.run_with_max("timer", Scope::All, 2);
    assert_eq!(timers.rows.len(), 2);
    assert!(timers.rows.iter().all(|row| row.kind == RowKind::Timer));

    let file = FileEntry::from_path(std::path::PathBuf::from(r"C:\docs\report.txt"));
    let file_id = file.id();
    f.files.push(file);
    f.aliases.insert(file_id.clone(), "rep".to_owned());
    let files = f.run("f report", Scope::All);
    let row = files
        .rows
        .iter()
        .find(|row| row.id == file_id)
        .expect("indexed file row");
    assert_eq!(row.alias.as_deref(), Some("rep"));
}

#[test]
fn system_scope_shows_every_counted_builtin_including_quit() {
    let f = Fixture::default();
    let count = system_command_count(false, true, &[]);
    assert!(count > 48, "expected >48 built-ins, got {count}");
    let out = f.run("", Scope::System);
    assert_eq!(out.rows.len(), count);
    assert!(out.rows.iter().any(|row| row.id == "builtin:quit"));
}

#[test]
fn appearance_and_theme_queries_open_appearance_above_apps() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Theme Park"));
    f.catalog.apps.push(app("Appearance"));
    for query in [
        "appearance",
        "Appearance",
        "theme",
        "themes",
        "appearance settings",
        "theme settings",
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:appearance",
            "query {query:?} should open Appearance first"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenAppearance)
        );
    }
}

#[test]
fn guide_and_hotkeys_queries_open_their_screens_above_apps() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Help"));
    f.catalog.apps.push(app("Docs"));
    for query in [
        "help",
        "Help",
        "?",
        "guide",
        "docs",
        "documentation",
        "manual",
        "tutorial",
        "shortcuts",
        "keyboard shortcuts",
        "how to",
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:guide",
            "query {query:?} should open the Guide first"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenGuide)
        );
    }
    for query in ["hotkeys", "global hotkeys", "keybindings", "bindings"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:hotkeys",
            "query {query:?} should open Hotkeys first"
        );
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenHotkeys)
        );
    }
    for query in ["plugin", "plugins", "marketplace"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:plugins",
            "query {query:?} should open Plugins first"
        );
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenPlugins)
        );
    }
    // Similar prefix queries still surface the Guide as a normal built-in match.
    let out = f.run("hel", Scope::All);
    assert!(out.rows.iter().any(|row| row.id == "builtin:guide"));
}

#[test]
fn system_status_queries_render_instant_cards() {
    let f = Fixture::default();
    let battery = f.run("battery", Scope::All);
    assert_eq!(battery.rows.len(), 1);
    assert_eq!(battery.rows[0].kind, RowKind::Calculator);
    assert_eq!(battery.rows[0].title, "82% · Charging");
    assert_eq!(battery.rows[0].section, Section::Top);

    let disks = f.run("disk", Scope::All);
    assert_eq!(disks.rows.len(), 2, "disk lists every volume");
    assert_eq!(disks.rows[0].title, "C: · 211 GB free of 500 GB");
    assert_eq!(disks.rows[1].title, "D: · 400 GB free of 1000 GB");
    assert!(disks.rows.iter().all(|row| row.kind == RowKind::Calculator));

    let uptime = f.run("uptime", Scope::All);
    assert_eq!(uptime.rows[0].title, "3d 4h 12m");
    let local = f.run("local ip", Scope::All);
    assert_eq!(local.rows[0].title, "192.168.1.42");
    let memory = f.run("memory", Scope::All);
    assert_eq!(memory.rows[0].title, "9.00 GB free of 16.0 GB");
    assert_eq!(memory.rows[0].kind, RowKind::Calculator);
    let system_scope = f.run("disk", Scope::System);
    assert_eq!(system_scope.rows.len(), 2);
}

#[test]
fn window_builtins_include_corner_snaps_and_always_on_top() {
    let f = Fixture::default();
    for (query, expected) in [
        ("snap top left", SystemAction::SnapTopLeft),
        ("snap top right", SystemAction::SnapTopRight),
        ("snap bottom left", SystemAction::SnapBottomLeft),
        ("snap bottom right", SystemAction::SnapBottomRight),
        ("snap left third", SystemAction::SnapLeftThird),
        ("snap center third", SystemAction::SnapCenterThird),
        ("snap right third", SystemAction::SnapRightThird),
        ("always on top", SystemAction::ToggleAlwaysOnTop),
    ] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .any(|row| row.action == Action::Builtin(BuiltinAction::System(expected))),
            "query {query:?} should surface {expected:?}"
        );
    }
}

#[test]
fn dev_commands_evaluate_through_the_shared_engine() {
    let f = Fixture::default();
    let b64 = f.run("base64 hello", Scope::All);
    assert_eq!(b64.rows[0].title, "aGVsbG8=");
    let roman = f.run("1994 to roman", Scope::All);
    assert_eq!(roman.rows[0].title, "MCMXCIV");
    let unicode = f.run("unicode snowman", Scope::All);
    assert_eq!(unicode.rows[0].title, "☃");
    let json = f.run(r#"json {"a":1}"#, Scope::All);
    assert_eq!(json.rows[0].title, r#"{"a":1}"#);
}

#[test]
fn patch_notes_queries_open_the_changelog_above_apps() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Changelog"));
    for query in [
        "patch notes",
        "Patch Notes",
        "what's new",
        "whats new",
        "changelog",
        "release notes",
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:patch-notes",
            "query {query:?} should open Patch Notes first"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::OpenPatchNotes)
        );
    }
    let partial = f.run("patch n", Scope::All);
    assert!(
        partial
            .rows
            .iter()
            .any(|row| row.id == "builtin:patch-notes")
    );
}

#[test]
fn app_update_queries_are_distinct_from_patch_notes_and_windows_update() {
    let mut f = Fixture::default();
    for query in ["update", "updates", "check for updates"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:check-for-updates",
            "query {query:?} should check Runecall first"
        );
        assert_eq!(out.rows[0].section, Section::Top);
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::CheckForUpdates)
        );
        assert!(
            out.rows.iter().all(|row| {
                row.id != "builtin:patch-notes" && row.id != "builtin:sys:windows-update"
            }),
            "generic app-update query {query:?} must not collide with other update actions"
        );
    }

    let patch = f.run("patch notes", Scope::All);
    assert_eq!(patch.rows[0].id, "builtin:patch-notes");
    assert_eq!(
        patch.rows[0].action,
        Action::Builtin(BuiltinAction::OpenPatchNotes)
    );
    assert!(patch.rows.iter().all(|row| {
        row.id != "builtin:check-for-updates" && row.id != "builtin:sys:windows-update"
    }));
    for query in ["windows update", "system updates"] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id, "builtin:sys:windows-update",
            "query {query:?} should keep the OS update action distinct"
        );
        assert_eq!(
            out.rows[0].action,
            Action::Builtin(BuiltinAction::System(SystemAction::WindowsUpdate))
        );
        assert!(
            out.rows.iter().all(|row| {
                row.id != "builtin:check-for-updates" && row.id != "builtin:patch-notes"
            }),
            "explicit OS-update query {query:?} must not collide with app updates"
        );
    }

    let partial = f.run("upd", Scope::All);
    assert!(
        partial
            .rows
            .iter()
            .any(|row| row.id == "builtin:check-for-updates"),
        "deliberate update prefixes remain discoverable"
    );
    let unrelated = f.run("code", Scope::All);
    assert!(
        unrelated
            .rows
            .iter()
            .all(|row| row.id != "builtin:check-for-updates"),
        "scattered letters in the update title must not match unrelated queries"
    );

    let idle = f.run("", Scope::All);
    assert!(
        idle.rows
            .iter()
            .all(|row| row.id != "builtin:check-for-updates"),
        "maintenance actions stay out of the idle dashboard"
    );
    f.usage.record("builtin:check-for-updates", NOW);
    let recent = f.run("", Scope::All);
    assert!(
        recent
            .rows
            .iter()
            .any(|row| { row.id == "builtin:check-for-updates" && row.section == Section::Recent }),
        "the action follows the existing recent-search convention"
    );
}

#[test]
fn state_time_lookups_and_clock_conversions_render_cards() {
    let f = Fixture::default();
    let verbose = f.run("what is the time in minnesota", Scope::All);
    assert!(
        verbose
            .rows
            .iter()
            .all(|row| row.kind != RowKind::Calculator),
        "verbose what-is time phrase should not render a card"
    );
    let minnesota = f.run("time in minnesota", Scope::All);
    assert_eq!(minnesota.rows[0].kind, RowKind::Calculator);
    assert!(
        minnesota.rows[0].title.contains("CST"),
        "{:?}",
        minnesota.rows[0].title
    );
    let california = f.run("time in california", Scope::All);
    assert!(california.rows[0].title.contains("PST"));
    let local_to_minn = f.run("3pm to minnesota", Scope::All);
    assert!(local_to_minn.rows[0].title.contains("CST"));
    let london_to_minn = f.run("3pm london to minnesota", Scope::All);
    assert!(
        london_to_minn.rows[0].title.contains("09:00"),
        "{:?}",
        london_to_minn.rows[0].title
    );
    assert!(london_to_minn.rows[0].title.contains("CST"));
    let unknown = f.run("time in atlantis", Scope::All);
    assert!(
        unknown
            .rows
            .iter()
            .all(|row| row.kind != RowKind::Calculator)
    );
}

fn steam_like_plugin() -> DiscoveredPlugin {
    use runecall_plugin_proto::manifest::{ExecutableSpec, PermissionsSpec, PluginManifest};
    use std::path::PathBuf;
    DiscoveredPlugin {
        manifest: PluginManifest {
            id: "steam".into(),
            name: "Steam".into(),
            version: "0.1.0".into(),
            protocol: runecall_plugin_proto::PROTOCOL_VERSION,
            description: "Browse and launch installed Steam games".into(),
            author: "Runecall".into(),
            homepage: None,
            icon: None,
            executable: ExecutableSpec::Single("runecall-steam.exe".into()),
            commands: vec![
                CommandSpec {
                    id: "library".into(),
                    title: "Steam Library".into(),
                    subtitle: Some("Browse and launch installed Steam games".into()),
                    mode: CommandMode::View,
                    keyword: Some("ste".into()),
                    keywords: vec!["steam".into(), "games".into(), "play".into()],
                    placeholder: Some("Search Steam games...".into()),
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "sync-library".into(),
                    title: "Sync Steam Library".into(),
                    subtitle: Some("Refresh installed Steam games".into()),
                    mode: CommandMode::Index,
                    keyword: None,
                    keywords: Vec::new(),
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
                CommandSpec {
                    id: "open-steam".into(),
                    title: "Open Steam".into(),
                    subtitle: Some("Bring Steam to the front".into()),
                    mode: CommandMode::NoView,
                    keyword: None,
                    keywords: vec!["steam".into(), "store".into()],
                    placeholder: None,
                    icon: None,
                    default_hotkey: None,
                },
            ],
            preferences: Vec::new(),
            permissions: PermissionsSpec::default(),
            keep_loaded: false,
            launch_on_startup: false,
        },
        plugin_dir: PathBuf::from("C:/plugins/runecall-steam"),
        executable_path: PathBuf::from("C:/plugins/runecall-steam/runecall-steam.exe"),
        is_dev: true,
    }
}

#[test]
fn plugin_view_commands_get_top_prompt_alias_pill_and_tools_section() {
    let mut f = Fixture::default();
    f.catalog.apps.push(app("Steam"));
    f.plugins.push(steam_like_plugin());

    // 1. Bare exact keyword promotes the plugin prompt to Top without duplicating the row.
    let ste = f.run("ste", Scope::All);
    assert_eq!(ste.rows[0].id, "plugin-prompt:steam:library");
    assert_eq!(ste.rows[0].section, Section::Top);
    assert_eq!(ste.rows[0].alias.as_deref(), Some("ste"));
    assert!(
        ste.rows.iter().all(|row| row.id != "plugin:steam:library"),
        "exact keyword prompt must not duplicate the regular plugin row"
    );
    assert!(
        ste.rows.iter().any(|row| row.title == "Steam"),
        "Steam app stays searchable below the exact keyword prompt"
    );

    // 2. Searching "steam" puts view command in Tools & Views above Commands with its keyword
    // pill, while no-view stays in Commands with no pill.
    let steam = f.run("steam", Scope::All);
    let lib_pos = steam
        .rows
        .iter()
        .position(|row| row.id == "plugin:steam:library")
        .expect("Steam Library row");
    let open_pos = steam
        .rows
        .iter()
        .position(|row| row.id == "plugin:steam:open-steam")
        .expect("Open Steam row");
    assert_eq!(steam.rows[lib_pos].section, Section::ToolsAndViews);
    assert_eq!(steam.rows[lib_pos].alias.as_deref(), Some("ste"));
    assert_eq!(steam.rows[open_pos].section, Section::Commands);
    assert_eq!(steam.rows[open_pos].alias, None);
    assert!(lib_pos < open_pos);
    if let Some(fb_pos) = steam
        .rows
        .iter()
        .position(|row| row.section == Section::Fallbacks)
    {
        assert!(lib_pos < fb_pos);
    }

    // 3. Idle dashboard includes view commands with alias pills and omits no-view/index.
    let idle = f.run("", Scope::All);
    let idle_lib = idle
        .rows
        .iter()
        .find(|row| row.id == "plugin:steam:library")
        .expect("Steam Library on idle dashboard");
    assert_eq!(idle_lib.section, Section::ToolsAndViews);
    assert_eq!(idle_lib.alias.as_deref(), Some("ste"));
    assert!(idle.rows.iter().all(
            |row| row.id != "plugin:steam:open-steam" && row.id != "plugin:steam:sync-library"
        ));

    // 4. Overrides change the effective keyword; empty override disables prompt and pill.
    f.plugin_keywords
        .insert("steam:library".to_owned(), "gm".to_owned());
    let gm = f.run("gm", Scope::All);
    assert_eq!(gm.rows[0].id, "plugin-prompt:steam:library");
    assert_eq!(gm.rows[0].alias.as_deref(), Some("gm"));
    let ste_after_override = f.run("ste", Scope::All);
    assert!(
        ste_after_override
            .rows
            .iter()
            .all(|row| row.id != "plugin-prompt:steam:library")
    );
    let steam_override = f.run("steam", Scope::All);
    let lib_override = steam_override
        .rows
        .iter()
        .find(|row| row.id == "plugin:steam:library")
        .unwrap();
    assert_eq!(lib_override.alias.as_deref(), Some("gm"));

    f.plugin_keywords
        .insert("steam:library".to_owned(), String::new());
    let gm_disabled = f.run("gm", Scope::All);
    assert!(
        gm_disabled
            .rows
            .iter()
            .all(|row| row.id != "plugin-prompt:steam:library")
    );
    let steam_disabled = f.run("steam", Scope::All);
    let lib_disabled = steam_disabled
        .rows
        .iter()
        .find(|row| row.id == "plugin:steam:library")
        .unwrap();
    assert_eq!(lib_disabled.alias, None);

    // 5. Built-in view keywords win over colliding plugin keywords.
    f.plugin_keywords.clear();
    f.plugins[0].manifest.commands[0].keyword = Some("cb".into());
    let cb = f.run("cb", Scope::All);
    assert_eq!(cb.rows[0].id, "view-prompt:clipboard");

    // 6. Hidden plugin view commands stay out of Top prompt, search, and idle dashboard.
    f.plugins[0].manifest.commands[0].keyword = Some("ste".into());
    f.hidden.push("plugin:steam:library".to_owned());
    let ste_hidden = f.run("ste", Scope::All);
    assert!(
        ste_hidden
            .rows
            .iter()
            .all(|row| row.id != "plugin-prompt:steam:library" && row.id != "plugin:steam:library")
    );
    let steam_hidden = f.run("steam", Scope::All);
    assert!(
        steam_hidden
            .rows
            .iter()
            .all(|row| row.id != "plugin:steam:library")
    );
    let idle_hidden = f.run("", Scope::All);
    assert!(
        idle_hidden
            .rows
            .iter()
            .all(|row| row.id != "plugin:steam:library")
    );
}

#[test]
fn recent_section_prioritizes_most_recently_used_across_all_item_kinds() {
    let mut f = Fixture::default();
    f.plugins.push(steam_like_plugin());
    let quicklink_id = f
        .catalog
        .commands
        .iter()
        .find(|c| c.quicklink.is_some())
        .expect("fixture quicklink")
        .id
        .clone();
    let snippet_id = "snip:sig".to_owned();
    f.catalog.snippets.push(crate::model::SnippetEntry {
        id: snippet_id.clone(),
        name: "Signature".into(),
        keyword: Some(";sig".into()),
        pattern: None,
        text: "Best regards".into(),
        hotkey: String::new(),
    });

    for _ in 0..10 {
        f.usage.record("app:terminal", NOW - 3_600);
    }
    f.usage.record("plugin:steam:library", NOW - 10);
    f.usage.record("view:files", NOW - 5);
    f.usage.record(&snippet_id, NOW - 2);
    f.usage.record(&quicklink_id, NOW);

    let idle = f.run("", Scope::All);
    let recent_ids: Vec<&str> = idle
        .rows
        .iter()
        .filter(|row| row.section == Section::Recent)
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(
        recent_ids,
        vec![
            quicklink_id.as_str(),
            snippet_id.as_str(),
            "view:files",
            "plugin:steam:library",
        ]
    );
    assert!(
        idle.rows
            .iter()
            .all(|row| row.section != Section::ToolsAndViews
                || (row.id != "view:files" && row.id != "plugin:steam:library")),
        "items already shown in Recent must not be duplicated in Tools & Views"
    );
}

#[test]
fn hidden_builtin_ids_hide_tools_and_views_entries() {
    let f = Fixture {
        hidden: vec!["builtin:settings".into(), "builtin:guide".into()],
        ..Fixture::default()
    };

    let idle = f.run("", Scope::All);
    assert!(
        idle.rows.iter().all(|row| row.id != "tool:settings"
            && row.id != "builtin:settings"
            && row.id != "tool:guide"
            && row.id != "builtin:guide"),
        "hidden builtin ids must suppress their Tools & Views aliases"
    );
}

#[test]
fn idle_tools_and_views_shows_all_installed_plugins_past_max_rows() {
    let mut plugins = Vec::new();
    for i in 1..=6 {
        let mut plugin = steam_like_plugin();
        plugin.manifest.id = format!("demo-{i}");
        plugin.manifest.name = format!("Demo {i}");
        plugin.manifest.commands = vec![CommandSpec {
            id: "open".into(),
            title: format!("Demo Plugin {i}"),
            subtitle: Some(format!("Open demo {i}")),
            mode: CommandMode::View,
            keyword: Some(format!("d{i}")),
            keywords: Vec::new(),
            placeholder: None,
            icon: None,
            default_hotkey: None,
        }];
        plugins.push(plugin);
    }
    let f = Fixture {
        plugins,
        ..Fixture::default()
    };
    let idle = f.run("", Scope::All);
    for i in 1..=6 {
        let row = idle
            .rows
            .iter()
            .find(|r| r.id == format!("plugin:demo-{i}:open"))
            .unwrap_or_else(|| panic!("plugin demo-{i} missing from idle Tools & Views"));
        assert_eq!(row.section, Section::ToolsAndViews);
        let expected_kw = format!("d{i}");
        assert_eq!(row.alias.as_deref(), Some(expected_kw.as_str()));
    }
    assert!(idle.rows.iter().any(|r| r.id == "tool:settings"));
    assert!(idle.rows.iter().any(|r| r.id == "tool:guide"));
}

#[test]
fn regression_bare_quicklink_arguments() {
    let mut f = Fixture::default();
    f.catalog.commands.push(
        command(
            "ZZ Fixed",
            "",
            &[],
            LaunchTarget::Url("https://example.com".into()),
        )
        .with_quicklink("zzfixed", "https://example.com"),
    );
    let rejected = f.run("zzfixed unrelated", Scope::All);
    assert!(!rejected.rows.iter().any(|row| row.id == "cmd:zz-fixed"));
    let exact = f.run("zzfixed", Scope::All);
    assert!(exact.rows.iter().any(|row| row.id == "cmd:zz-fixed"));
}

#[test]
fn built_in_views_stay_top_through_every_prefix_step_without_hijacking_apps() {
    let mut f = Fixture::default();
    for name in [
        "Apple",
        "Chrome",
        "Claude",
        "Code",
        "Emote",
        "Emma Notes",
        "Figma",
        "FileZilla",
        "Firefox",
        "FL Studio",
        "Microsoft Edge",
        "WinRAR",
    ] {
        f.catalog.apps.push(app(name));
    }

    let cases: &[(&str, &[&str])] = &[
        (
            "view-prompt:emoji",
            &[
                "em",
                "emo",
                "emoj",
                "emoji",
                "emojis",
                "emoij",
                "emot",
                "emoti",
                "emotic",
                "emotico",
                "emoticon",
                "emoticons",
                "emoticns",
                "sym",
                "symb",
                "symbo",
                "symbol",
                "symbols",
            ],
        ),
        (
            "view-prompt:files",
            &["f", "fi", "fil", "file", "files", "fiels"],
        ),
        (
            "view-prompt:clipboard",
            &[
                "cb",
                "cli",
                "clip",
                "clipb",
                "clipbo",
                "clipboa",
                "clipboar",
                "clipboard",
                "clipborad",
            ],
        ),
        (
            "view-prompt:windows",
            &["win", "wind", "windo", "window", "windows", "windwos"],
        ),
        (
            "view-prompt:system",
            &["sys", "syst", "syste", "system", "systme"],
        ),
        (
            "view-prompt:commands",
            &[
                "cmd", "com", "comm", "comma", "comman", "command", "commands", "comands",
            ],
        ),
        (
            "view-prompt:applications",
            &[
                "app",
                "appl",
                "appli",
                "applic",
                "applica",
                "applicat",
                "applicati",
                "applicatio",
                "application",
                "applications",
                "apps",
            ],
        ),
    ];

    for &(expected_id, queries) in cases {
        for &query in queries {
            let out = f.run(query, Scope::All);
            assert!(
                !out.rows.is_empty(),
                "expected {expected_id} for query {query:?}"
            );
            assert_eq!(
                out.rows[0].id,
                expected_id,
                "query {query:?} should keep {expected_id} first; got {:?}",
                out.rows
                    .iter()
                    .map(|row| (row.id.as_str(), row.section))
                    .collect::<Vec<_>>()
            );
            assert_eq!(out.rows[0].section, Section::Top, "query {query:?}");
        }
    }

    // Exact and approximate clipboard/windows view prompts must not duplicate builtin:scope-*.
    for query in ["cb", "clip", "clipboard", "clipb"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows
                .iter()
                .all(|row| row.id != "builtin:scope-clipboard"),
            "query {query:?} duplicated builtin:scope-clipboard"
        );
    }
    for query in ["win", "wind", "windows"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| row.id != "builtin:scope-windows"),
            "query {query:?} duplicated builtin:scope-windows"
        );
    }

    // Competing apps and longer unrelated words stay unhijacked.
    for (query, expected_app) in [
        ("e", "app:emote"),
        ("emma", "app:emma-notes"),
        ("fig", "app:figma"),
        ("fir", "app:firefox"),
        ("filez", "app:filezilla"),
        ("filezilla", "app:filezilla"),
        ("fl", "app:fl-studio"),
        ("apple", "app:apple"),
        ("winrar", "app:winrar"),
        ("cl", "app:claude"),
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(
            out.rows[0].id,
            expected_app,
            "query {query:?} must not be hijacked by a view prompt; got {:?}",
            out.rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );
    }

    // Custom view keywords keep both exact custom entry and long-form continuity.
    f.view_keywords
        .insert(Scope::Emoji.key().into(), "ej".into());
    for query in ["ej", "emo", "emoj", "emoji", "emojis"] {
        let out = f.run(query, Scope::All);
        assert_eq!(out.rows[0].id, "view-prompt:emoji", "query {query:?}");
        assert_eq!(out.rows[0].section, Section::Top, "query {query:?}");
    }
    let unrelated_custom = f.run("ejo", Scope::All);
    assert!(
        unrelated_custom
            .rows
            .iter()
            .all(|row| row.id != "view-prompt:emoji"),
        "unrelated extension of custom keyword must not promote emoji view"
    );

    // Hiding a view hides both exact and approximate view prompts.
    f.hidden.push("view:emoji".into());
    for query in ["ej", "emo", "emoji"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| row.id != "view-prompt:emoji"),
            "hidden view:emoji must stay hidden for {query:?}"
        );
    }
}

#[test]
fn builtin_commands_and_generators_stay_top_through_intermediate_prefixes() {
    let mut f = Fixture::default();
    for name in [
        "Code",
        "Chrome",
        "Microsoft Edge",
        "Settings Plus",
        "Theme Park",
        "Cold Turkey",
        "Column",
    ] {
        f.catalog.apps.push(app(name));
    }

    let builtin_cases: &[(&str, &[&str])] = &[
        (
            "builtin:color-palette",
            &[
                "col",
                "colo",
                "color",
                "colou",
                "colour",
                "colors",
                "colours",
                "all col",
                "all colors",
                "show col",
                "show colours",
                "color pa",
                "color palette",
                "pale",
                "palet",
                "palett",
                "palette",
            ],
        ),
        (
            "builtin:color-picker",
            &[
                "pic",
                "pick",
                "pick c",
                "pick co",
                "pick col",
                "pick colo",
                "pick color",
                "pick colour",
                "color pi",
                "color pic",
                "color pick",
                "color picke",
                "color picker",
                "eye",
                "eyed",
                "eyedrop",
                "eyedroppe",
                "eyedropper",
            ],
        ),
        (
            "builtin:screen-ocr",
            &[
                "txt",
                "ocr",
                "screen o",
                "screen oc",
                "screen ocr",
                "screenshot",
                "screenshot t",
                "text from s",
                "text in scr",
                "copy text in scr",
            ],
        ),
        (
            "builtin:settings",
            &["sett", "setti", "settin", "setting", "settings"],
        ),
        (
            "builtin:appearance",
            &[
                "appe",
                "appea",
                "appear",
                "appearanc",
                "appearance",
                "them",
                "theme",
                "themes",
            ],
        ),
        (
            "builtin:guide",
            &[
                "hel",
                "help",
                "?",
                "gui",
                "guid",
                "guide",
                "doc",
                "docs",
                "docu",
                "documentatio",
                "documentation",
                "short",
                "shortcuts",
            ],
        ),
        (
            "builtin:hotkeys",
            &[
                "hotk",
                "hotke",
                "hotkey",
                "hotkeys",
                "keyb",
                "keybindings",
                "bind",
                "bindings",
            ],
        ),
        (
            "builtin:plugins",
            &[
                "plug",
                "plugi",
                "plugin",
                "plugins",
                "marke",
                "marketplace",
                "exte",
                "extensions",
            ],
        ),
        (
            "builtin:patch-notes",
            &[
                "patc",
                "patch",
                "patch n",
                "patch note",
                "patch notes",
                "chan",
                "changelog",
                "relea",
                "release notes",
                "whats",
                "whats new",
            ],
        ),
        (
            "builtin:check-for-updates",
            &[
                "upd",
                "upda",
                "updat",
                "update",
                "updates",
                "check f",
                "check for updates",
            ],
        ),
        (
            "builtin:sys:windows-update",
            &[
                "windows u",
                "windows upda",
                "windows updat",
                "windows update",
            ],
        ),
        (
            "builtin:brightness",
            &[
                "brig",
                "brigh",
                "bright",
                "brightn",
                "brightne",
                "brightnes",
            ],
        ),
        ("builtin:volume", &["volu", "volum"]),
        (
            "builtin:audio-outputs",
            &["outp", "outpu", "output", "output d", "output devic"],
        ),
        (
            "builtin:audio-inputs",
            &[
                "inpu",
                "input",
                "input d",
                "input devic",
                "microp",
                "microphone",
            ],
        ),
        (
            "builtin:now-playing",
            &["now p", "now pl", "now playin", "medi"],
        ),
        (
            "builtin:media-play-pause",
            &["media p", "media pl", "media pa", "media t"],
        ),
        (
            "builtin:media-next",
            &["media n", "media ne", "media nex", "media s"],
        ),
        (
            "builtin:media-previous",
            &["media pr", "media pre", "media previ"],
        ),
        (
            "builtin:stopwatch",
            &["stopw", "stopwa", "stopwat", "stopwatc"],
        ),
        ("builtin:pomodoro", &["pomo", "pomod", "pomodo", "pomodor"]),
    ];

    for &(expected_id, queries) in builtin_cases {
        for &query in queries {
            let out = f.run(query, Scope::All);
            assert!(
                !out.rows.is_empty(),
                "expected {expected_id} for query {query:?}"
            );
            assert_eq!(
                out.rows[0].id,
                expected_id,
                "query {query:?} should keep {expected_id} first; got {:?}",
                out.rows
                    .iter()
                    .map(|row| (row.id.as_str(), row.section))
                    .collect::<Vec<_>>()
            );
            assert_eq!(out.rows[0].section, Section::Top, "query {query:?}");
        }
    }

    // Generator catalogue stays populated continuously from `gen` through `generators`.
    for query in [
        "gen",
        "gene",
        "gener",
        "genera",
        "generat",
        "generato",
        "generator",
        "generators",
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(out.rows.len(), 13, "query {query:?}");
        assert!(
            out.rows.iter().all(|row| row.kind == RowKind::Generator),
            "query {query:?} should list generators"
        );
    }

    // Ambiguous short prefixes and unrelated words stay unhijacked.
    assert_eq!(f.run("co", Scope::All).rows[0].id, "app:code");
    assert_eq!(f.run("cold", Scope::All).rows[0].id, "app:cold-turkey");
    assert_eq!(f.run("column", Scope::All).rows[0].id, "app:column");
    assert_eq!(f.run("micro", Scope::All).rows[0].id, "app:microsoft-edge");
    assert_eq!(
        f.run("settings plus", Scope::All).rows[0].id,
        "app:settings-plus"
    );
    assert_eq!(f.run("theme park", Scope::All).rows[0].id, "app:theme-park");
    assert!(
        f.run("text", Scope::All)
            .rows
            .iter()
            .all(|row| row.id != "builtin:screen-ocr" || row.section != Section::Top)
    );
    assert!(
        f.run("extract text", Scope::All)
            .rows
            .iter()
            .all(|row| row.id != "builtin:screen-ocr" || row.section != Section::Top)
    );
    assert!(
        f.run("copy text", Scope::All)
            .rows
            .iter()
            .all(|row| row.id != "builtin:screen-ocr" || row.section != Section::Top)
    );
    assert!(
        f.run("general", Scope::All)
            .rows
            .iter()
            .all(|row| row.kind != RowKind::Generator)
    );
    assert_eq!(
        f.run("pick tea", Scope::All).rows[0].id,
        "eval:generator:pick tea"
    );
    assert_eq!(
        f.run("pick tea coffee", Scope::All).rows[0].id,
        "eval:generator:pick tea coffee"
    );

    // Conservative typos work uniformly across built-in commands and the generator catalogue.
    for (typo, expected_id) in [
        ("colros", "builtin:color-palette"),
        ("colur", "builtin:color-palette"),
        ("palete", "builtin:color-palette"),
        ("eyedroper", "builtin:color-picker"),
        ("color pikcer", "builtin:color-picker"),
        ("scren ocr", "builtin:screen-ocr"),
        ("setings", "builtin:settings"),
        ("settnigs", "builtin:settings"),
        ("hokteys", "builtin:hotkeys"),
        ("plguins", "builtin:plugins"),
        ("patch noets", "builtin:patch-notes"),
        ("upadte", "builtin:check-for-updates"),
        ("windwos update", "builtin:sys:windows-update"),
        ("brigtness", "builtin:brightness"),
        ("vloume", "builtin:volume"),
        ("stopwtach", "builtin:stopwatch"),
        ("pomdoro", "builtin:pomodoro"),
    ] {
        let out = f.run(typo, Scope::All);
        assert_eq!(
            out.rows[0].id,
            expected_id,
            "typo {typo:?} should keep {expected_id} first; got {:?}",
            out.rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );
        assert_eq!(out.rows[0].section, Section::Top, "typo {typo:?}");
    }
    for gen_typo in ["genertor", "genertors"] {
        let out = f.run(gen_typo, Scope::All);
        assert_eq!(out.rows.len(), 13, "typo {gen_typo:?}");
        assert!(
            out.rows.iter().all(|row| row.kind == RowKind::Generator),
            "typo {gen_typo:?} should list generators"
        );
    }

    // Extra-character queries must not promote unrelated commands or Sleep.
    for query in [
        "sleepy",
        "styles",
        "themed",
        "updated",
        "references",
        "systems",
    ] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| row.section != Section::Top),
            "extra-character query {query:?} must not promote anything to Top; got {:?}",
            out.rows
                .iter()
                .map(|row| (row.id.as_str(), row.section))
                .collect::<Vec<_>>()
        );
    }
    // `flies` is a single adjacent transposition of `files` (`i`/`l` swap), not an extra char.
    assert_eq!(f.run("flies", Scope::All).rows[0].id, "view-prompt:files");

    // Compact spaceless forms stay promoted alongside their spaced counterparts.
    for (query, expected_id) in [
        ("checkforupdates", "builtin:check-for-updates"),
        ("checkupdates", "builtin:check-for-updates"),
        ("appupdate", "builtin:check-for-updates"),
        ("runecallupdate", "builtin:check-for-updates"),
        ("windowsupdate", "builtin:sys:windows-update"),
        ("systemupdates", "builtin:sys:windows-update"),
        ("systemupdate", "builtin:sys:windows-update"),
        ("patchnotes", "builtin:patch-notes"),
        ("whatsnew", "builtin:patch-notes"),
        ("whatisnew", "builtin:patch-notes"),
        ("releasenotes", "builtin:patch-notes"),
        ("nowplaying", "media:status"),
    ] {
        let out = f.run(query, Scope::All);
        assert_eq!(out.rows[0].id, expected_id, "compact query {query:?}");
        assert_eq!(out.rows[0].section, Section::Top, "compact query {query:?}");
    }

    // Filtering stays limited to exact generator keywords so multi-word queries stay unhijacked.
    for query in ["gen cron", "generator cron", "generators cron"] {
        let out = f.run(query, Scope::All);
        assert_eq!(out.rows.len(), 1, "filtered generator query {query:?}");
        assert_eq!(out.rows[0].title, "Cron preview");
        assert_eq!(out.rows[0].section, Section::Generators);
    }
    for query in ["gene pool", "gene cron"] {
        let out = f.run(query, Scope::All);
        assert!(
            out.rows.iter().all(|row| row.kind != RowKind::Generator),
            "multi-word query {query:?} must not open the generator catalogue"
        );
    }

    // Custom view and plugin keywords beat non-exact generator prefixes/typos.
    let mut custom_view = Fixture::default();
    custom_view
        .view_keywords
        .insert(Scope::Emoji.key().into(), "gene".into());
    let view_out = custom_view.run("gene", Scope::All);
    assert_eq!(view_out.rows[0].id, "view-prompt:emoji");
    assert_eq!(view_out.rows[0].section, Section::Top);

    let mut custom_plugin = Fixture::default();
    let mut plugin = steam_like_plugin();
    plugin.manifest.id = "gene-tool".into();
    plugin.manifest.name = "Gene Tool".into();
    plugin.manifest.commands.truncate(1);
    plugin.manifest.commands[0].id = "open".into();
    plugin.manifest.commands[0].title = "Gene Tool".into();
    plugin.manifest.commands[0].mode = CommandMode::View;
    plugin.manifest.commands[0].keyword = Some("gene".into());
    custom_plugin.plugins.push(plugin);
    let plugin_out = custom_plugin.run("gene", Scope::All);
    assert_eq!(plugin_out.rows[0].id, "plugin-prompt:gene-tool:open");
    assert_eq!(plugin_out.rows[0].section, Section::Top);

    let mut custom_typo_view = Fixture::default();
    custom_typo_view
        .view_keywords
        .insert(Scope::Commands.key().into(), "genertor".into());
    let typo_view_out = custom_typo_view.run("genertor", Scope::All);
    assert_eq!(typo_view_out.rows[0].id, "view-prompt:commands");
    assert_eq!(typo_view_out.rows[0].section, Section::Top);
}
