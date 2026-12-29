
use super::*;

fn action_with_icon(name: &str) -> Action {
    Action {
        id: name.to_owned(),
        title: name.to_owned(),
        icon: Some(IconRef {
            source: IconSource::Named(name.to_owned()),
            tint: None,
            rounded: false,
        }),
        shortcut: None,
        footer_hint: false,
        tone: Tone::default(),
        confirm: None,
        kind: ActionKind::Callback {
            payload: serde_json::Value::Null,
        },
    }
}

#[test]
fn status_bar_shortcut_label_strips_alt_when_requested() {
    assert_eq!(status_bar_shortcut_label("Alt+1", true), "1");
    assert_eq!(status_bar_shortcut_label("Alt+2", true), "2");
    assert_eq!(status_bar_shortcut_label("Alt+Left", true), "←");
    assert_eq!(status_bar_shortcut_label("Alt+Right", true), "→");
    assert_eq!(status_bar_shortcut_label("Alt+Up", true), "↑");
    assert_eq!(status_bar_shortcut_label("Alt+Down", true), "↓");
    assert_eq!(status_bar_shortcut_label("Alt+=", true), "+");
    assert_eq!(status_bar_shortcut_label("Alt+-", true), "-");
    assert_eq!(status_bar_shortcut_label(" Ctrl+P ", true), "Ctrl+P");
}

#[test]
fn status_bar_shortcut_label_keeps_alt_when_not_stripped() {
    assert_eq!(status_bar_shortcut_label("Alt+1", false), "Alt+1");
    assert_eq!(status_bar_shortcut_label("Alt+Left", false), "Alt+←");
    assert_eq!(status_bar_shortcut_label("Alt+Right", false), "Alt+→");
    assert_eq!(status_bar_shortcut_label("Alt+=", false), "Alt+=");
}

#[test]
fn status_bar_action_group_classifies_icons() {
    assert_eq!(status_bar_action_group(&action_with_icon("play")), 0);
    assert_eq!(status_bar_action_group(&action_with_icon("PAUSE")), 0);
    assert_eq!(status_bar_action_group(&action_with_icon("skip-back")), 0);
    assert_eq!(
        status_bar_action_group(&action_with_icon("skip-forward")),
        0
    );
    assert_eq!(status_bar_action_group(&action_with_icon("rewind-15")), 1);
    assert_eq!(status_bar_action_group(&action_with_icon("forward-15")), 1);
    assert_eq!(status_bar_action_group(&action_with_icon("volume-down")), 2);
    assert_eq!(status_bar_action_group(&action_with_icon("volume-up")), 2);
    assert_eq!(status_bar_action_group(&action_with_icon("repeat")), 3);
    assert_eq!(status_bar_action_group(&action_with_icon("repeat-one")), 3);
    assert_eq!(status_bar_action_group(&action_with_icon("repeat-off")), 3);
    assert_eq!(status_bar_action_group(&action_with_icon("shuffle")), 3);
    assert_eq!(status_bar_action_group(&action_with_icon("volume-mute")), 2);
    assert_eq!(status_bar_action_group(&action_with_icon("star")), 4);
}

#[test]
fn common_plugin_named_icons_resolve() {
    for name in [
        "plug",
        "search",
        "refresh",
        "plus",
        "trash",
        "check",
        "x",
        "external-link",
        "heart",
        "star",
        "download",
        "upload",
        "globe",
        "lock",
        "shuffle",
        "volume-mute",
        "music",
        "repeat",
        "repeat-one",
        "repeat-off",
    ] {
        let key = named_icon_key(name).unwrap_or_else(|| panic!("missing icon key for {name}"));
        let _ = crate::ui_icons::icon(key, 16.0, theme::ink());
    }
}
