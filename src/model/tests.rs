use super::*;

#[test]
fn view_keyword_routing_is_root_only_and_word_bounded() {
    use crate::model::{
        RootFilter, Scope, VIEW_KEYWORDS, clean_view_keyword, exact_view_keyword,
        route_root_filter, route_view_prefix, view_keyword_conflict, view_keyword_for,
    };
    let none = BTreeMap::new();

    assert_eq!(
        route_view_prefix("sys lock", &none),
        Some((Scope::System, "lock"))
    );
    assert_eq!(route_view_prefix("sys ", &none), Some((Scope::System, "")));
    assert_eq!(
        route_view_prefix("  Clipboard  cargo ", &none),
        Some((Scope::Clipboard, "cargo "))
    );
    assert_eq!(
        route_view_prefix("Sys lock", &none),
        Some((Scope::System, "lock"))
    );
    assert_eq!(route_view_prefix("sys", &none), None);
    assert_eq!(route_view_prefix("systematic", &none), None);
    assert_eq!(route_view_prefix("winrar", &none), None);
    assert_eq!(route_view_prefix("emma", &none), None);
    assert_eq!(exact_view_keyword("winrar", &none), None);
    assert_eq!(
        route_view_prefix("app edge", &none),
        Some((Scope::Applications, "edge"))
    );
    assert_eq!(
        route_view_prefix("apps code", &none),
        Some((Scope::Applications, "code"))
    );
    assert_eq!(
        route_view_prefix("emojis rocket", &none),
        Some((Scope::Emoji, "rocket"))
    );
    assert_eq!(exact_view_keyword("emojis", &none), Some(Scope::Emoji));
    assert_eq!(
        route_view_prefix("emoticons shrug", &none),
        Some((Scope::Emoji, "shrug"))
    );
    assert_eq!(exact_view_keyword("emoticon", &none), Some(Scope::Emoji));
    assert_eq!(exact_view_keyword("emoticons", &none), Some(Scope::Emoji));
    assert_eq!(route_view_prefix("apple", &none), None);
    assert_eq!(exact_view_keyword("app", &none), Some(Scope::Applications));
    assert_eq!(route_view_prefix("f ", &none), Some((Scope::Files, "")));
    assert_eq!(
        route_view_prefix("f report", &none),
        Some((Scope::Files, "report"))
    );
    assert_eq!(exact_view_keyword("f", &none), Some(Scope::Files));
    for keyword in ["app", "cb", "f", "win", "em", "sys", "cmd"] {
        assert!(
            VIEW_KEYWORDS.iter().any(|&(k, _)| k == keyword),
            "primary keyword {keyword} missing"
        );
    }
    assert_eq!(route_root_filter("snip "), Some((RootFilter::Snippets, "")));
    assert_eq!(
        route_root_filter("snippets tea"),
        Some((RootFilter::Snippets, "tea"))
    );
    assert_eq!(route_root_filter("snippy"), None);

    let mut custom = BTreeMap::new();
    custom.insert(Scope::System.key().to_owned(), "s".to_owned());
    assert_eq!(
        route_view_prefix("s brightness", &custom),
        Some((Scope::System, "brightness"))
    );
    assert_eq!(route_view_prefix("sys brightness", &custom), None);
    assert_eq!(
        route_view_prefix("system brightness", &custom),
        Some((Scope::System, "brightness"))
    );
    assert_eq!(view_keyword_for(Scope::System, &custom), "s");
    assert_eq!(
        view_keyword_conflict(Scope::Commands, "s", &custom),
        Some(Scope::System)
    );
    assert_eq!(
        view_keyword_conflict(Scope::Commands, "system", &custom),
        Some(Scope::System)
    );
    assert_eq!(
        view_keyword_conflict(Scope::Commands, "cmds", &custom),
        None
    );
    assert!(clean_view_keyword("My View").is_err());
    assert!(clean_view_keyword("snip").is_err());
    assert!(clean_view_keyword("gen").is_err());
    assert!(clean_view_keyword("generators").is_err());
    assert_eq!(clean_view_keyword(" Cmds ").unwrap(), "cmds");
}

#[test]
fn scope_cycles_both_ways() {
    assert_eq!(Scope::All.next(), Scope::Applications);
    assert_eq!(Scope::Applications.next(), Scope::Windows);
    assert_eq!(Scope::Windows.next(), Scope::Clipboard);
    assert_eq!(Scope::Clipboard.next(), Scope::System);
    assert_eq!(Scope::System.next(), Scope::Commands);
    assert_eq!(Scope::Commands.next(), Scope::Emoji);
    assert_eq!(Scope::Emoji.next(), Scope::Files);
    assert_eq!(Scope::Files.next(), Scope::All);
    assert_eq!(Scope::All.previous(), Scope::Files);
    for scope in Scope::ALL {
        assert_eq!(Scope::from_index(scope.index()), scope);
    }
}

#[test]
fn relative_age_buckets() {
    assert_eq!(format_relative_age(0), "just now");
    assert_eq!(format_relative_age(44), "just now");
    assert_eq!(format_relative_age(45), "1m ago");
    assert_eq!(format_relative_age(59 * 60), "59m ago");
    assert_eq!(format_relative_age(3600), "1h ago");
    assert_eq!(format_relative_age(86_400), "1d ago");
    assert_eq!(format_relative_age(8 * 86_400), "1w ago");
    assert_eq!(format_relative_age(31 * 86_400), "1mo ago");
    assert_eq!(format_relative_age(366 * 86_400), "1y ago");
}

#[test]
fn clip_collapsed_preview_collapses_whitespace_and_truncates() {
    let clip = ClipEntry::from_text(
        "clip:1".into(),
        "  first line\n\n second\tline   with     spaces and more text".into(),
        10,
    );
    let short = clip.collapsed(24);
    assert_eq!(
        short.chars().count(),
        25,
        "24 chars plus ellipsis: {short:?}"
    );
    assert!(short.ends_with('…'));
    assert!(!short.contains('\n'));
    assert!(!short.contains("  "));
    assert_eq!(clip.lines, 3);
    let full = ClipEntry::from_text("clip:2".into(), "hello world".into(), 10);
    assert_eq!(full.collapsed(24), "hello world");
}

#[test]
fn clip_preview_limits_lines_and_marks_overflow() {
    let clip = ClipEntry::from_text("clip:3".into(), "a\nb\nc\nd\ne".into(), 10);
    assert_eq!(clip.preview(3, 10), "a\nb\nc\n…");
    let long = ClipEntry::from_text("clip:4".into(), "0123456789abcdef".into(), 10);
    assert_eq!(long.preview(3, 6), "012345…");
    let files = ClipEntry::from_files(
        "clip:5".into(),
        vec![r"C:\very-long-file-name.txt".into(), r"C:\b.txt".into()],
        10,
    );
    assert_eq!(files.preview(1, 10), "C:\\very-lo…\n…");
}

#[test]
fn text_classification_detects_urls_colours_and_plain_text() {
    assert_eq!(
        ClipEntry::from_text("a".into(), "#7c88ff".into(), 1).kind,
        ClipKind::Color
    );
    assert_eq!(
        ClipEntry::from_text("b".into(), "rgb(124, 136, 255)".into(), 1).kind,
        ClipKind::Color
    );
    assert_eq!(
        ClipEntry::from_text("c".into(), "https://example.com/a".into(), 1).kind,
        ClipKind::Url
    );
    assert_eq!(
        ClipEntry::from_text("d".into(), "hello world".into(), 1).kind,
        ClipKind::Text
    );
    assert_eq!(
        ClipEntry::from_text("e".into(), "yellow green".into(), 1).kind,
        ClipKind::Color
    );
    assert_eq!(
        ClipEntry::from_text("f".into(), "notacolor".into(), 1).kind,
        ClipKind::Text
    );
    assert_eq!(
        crate::eval::color::parse_hex_color("#fff"),
        Some([255, 255, 255, 255])
    );
    assert_eq!(
        crate::eval::color::parse_hex_color("#102030"),
        Some([16, 32, 48, 255])
    );
    assert_eq!(crate::eval::color::parse_hex_color("#nope"), None);
    assert_eq!(
        crate::eval::color::parse_rgb_literal("rgba(1, 2, 3, 0.5)"),
        Some([1, 2, 3, 128])
    );
}

#[test]
fn clipboard_split_metadata_helpers() {
    let image = ClipEntry::from_image("i".into(), "img.png".into(), 738, 620, 100);
    assert_eq!(image.row_title(84), "Image 738×620");
    let text = ClipEntry::from_text("t".into(), "hello world".into(), 100);
    assert_eq!(text.row_title(5), "hello…");
    assert_eq!(format_short_age(0), "now");
    assert_eq!(format_short_age(59), "now");
    assert_eq!(format_short_age(60), "1m");
    assert_eq!(format_short_age(3_600), "1h");
    assert_eq!(format_short_age(86_400), "1d");
    assert_eq!(format_short_age(7 * 86_400), "1w");
    assert_eq!(format_short_age(30 * 86_400), "1mo");
    assert_eq!(format_short_age(365 * 86_400), "1y");
    assert_eq!(text.short_age(100 + 5 * 60), "5m");
    assert_eq!(format_count(0), "0");
    assert_eq!(format_count(999), "999");
    assert_eq!(format_count(1_000), "1,000");
    assert_eq!(format_count(1_234_567), "1,234,567");
    let sourced = text.with_source_app(Some("Zen Browser".into()));
    assert_eq!(
        sourced.preview_header(100 + 3600),
        "TEXT · 1h ago · Zen Browser"
    );
}

#[test]
fn code_detection_distinguishes_code_and_markdown_from_prose() {
    assert!(looks_like_code("fn main() {\n    println!(\"hi\");\n}"));
    assert!(looks_like_code("# Title\n\n- one\n- two"));
    assert!(looks_like_code("{\n  \"name\": \"rune\"\n}"));
    assert!(looks_like_code("key = value\nother = second"));
    assert!(!looks_like_code(
        "The quick brown fox jumps over the lazy dog.\nPack my box with five dozen liquor jugs."
    ));
    assert!(!looks_like_code("git rebase -i HEAD~3"));
    assert!(!looks_like_code("https://github.com/anomalyco/rune"));
}

#[test]
fn prefs_toggle_and_report_state() {
    let mut prefs = LocalPrefs::default();
    assert!(prefs.toggle_pin("app:a"));
    assert!(prefs.is_pinned("app:a"));
    assert!(!prefs.toggle_pin("app:a"));
    assert!(!prefs.is_pinned("app:a"));
    assert!(prefs.toggle_hidden("app:b"));
    assert!(prefs.is_hidden("app:b"));
    assert!(!prefs.toggle_hidden("app:b"));
}

#[test]
fn destructive_actions_and_maintenance_classification() {
    assert!(Action::Builtin(BuiltinAction::Quit).destructive());
    assert!(BuiltinAction::Quit.maintenance());
    assert!(!BuiltinAction::ToggleClipboard.maintenance());
    assert_eq!(
        Action::FocusWindow {
            hwnd: 1,
            pid: 2,
            title: "x".into()
        }
        .primary_verb(),
        "Switch"
    );
}

#[test]
fn file_entry_ids_ignore_windows_separator_style() {
    #[cfg(windows)]
    {
        let forward = FileEntry::from_path(PathBuf::from(r"C:/Temp/Notes/report.pdf"));
        let native = FileEntry::from_path(PathBuf::from(r"C:\Temp\Notes\report.pdf"));
        assert_eq!(forward.id(), native.id());
        assert_eq!(forward.id(), r"file:C:\Temp\Notes\report.pdf");
        assert_eq!(forward.search, native.search);
    }
    let entry = FileEntry::from_path(PathBuf::from("note.txt"));
    assert_eq!(entry.id(), "file:note.txt");
    assert_eq!(entry.name, "note.txt");
}

#[test]
fn clip_age_display_bucket_tracks_relative_and_short_age_transitions() {
    assert_ne!(clip_age_display_bucket(44), clip_age_display_bucket(45));
    assert_eq!(format_relative_age(44), "just now");
    assert_eq!(format_relative_age(45), "1m ago");
    assert_ne!(clip_age_display_bucket(59), clip_age_display_bucket(60));
    assert_eq!(format_short_age(59), "now");
    assert_eq!(format_short_age(60), "1m");
    assert_eq!(clip_age_display_bucket(58), clip_age_display_bucket(59));
    assert_ne!(clip_age_display_bucket(119), clip_age_display_bucket(120));
    assert_ne!(
        clip_age_display_bucket(3_599),
        clip_age_display_bucket(3_600)
    );
}
