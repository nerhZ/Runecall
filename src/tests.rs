//! Runtime-driven UI tests plus state-level checks against real Rune layout.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use rune::{Env, Key, KeyEvent, Mods, Runtime};

use crate::app::ScriptRunStatus;
use crate::app::{AppState, EscLayer, StateInit, StatePaths};
use crate::clipboard::ClipboardStore;
use crate::fixtures;
use crate::model::{
    Catalog, ClipKind, CommandEntry, LaunchTarget, LocalPrefs, Modal, NewEntryKind, NoticeTone,
    PanelAction, Quicklink, RowKind, Scope, ScriptOutputMode, Settings, SubView, WindowEntry,
};
use crate::platform::ScriptRunResult;
use crate::platform::UiHost;
use crate::platform::fake::FakeHost;
use crate::theme;
use crate::usage::Usage;
use crate::view;

mod action_panel;
mod backup_and_onboarding;
mod builders;
mod clipboard;
mod commands_and_converters;
mod concise_audit;
mod emoji;
mod files;
mod fixtures_and_timers;
mod focus_and_keyboard;
mod generators;
mod harness;
mod hotkeys_and_appearance;
mod launch_search;
mod library_and_tools;
mod live_eval;
mod plugin_actions;
mod plugin_builders;
mod plugin_keywords;
mod plugin_marketplace;
mod plugin_navigation;
mod plugin_permissions;
mod plugin_routing;
mod plugin_runtime;
mod plugin_settings;
mod plugin_updates;
mod plugin_views;
mod settings;
mod settings_keyboard;
mod system_controls;
mod updates_and_modals;
mod visual;
mod weather;

use builders::*;
use harness::*;
use plugin_builders::*;

#[test]
fn plugin_frame_arriving_while_drawer_open_restores_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let form_frame = |value: &str| RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::Form(FormView {
            id: "async-form".into(),
            title: "Setup".into(),
            fields: vec![FormField {
                id: "token".into(),
                label: "Token".into(),
                kind: FormFieldKind::Text {
                    value: value.into(),
                    placeholder: None,
                },
                ..FormField::default()
            }],
            actions: Some(ActionPanel {
                sections: vec![ActionSection {
                    title: None,
                    actions: vec![Action {
                        id: "copy".into(),
                        title: "Copy".into(),
                        kind: ActionKind::CopyText {
                            text: "d1".into(),
                            conceal: false,
                        },
                        ..Action::default()
                    }],
                }],
            }),
            ..FormView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, form_frame(""));

    // Focus the field and open the drawer.
    rt.update(|_, tx| tx.focus("plugin-form-input-token", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("plugin-form-input-token"));
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));

    // An async frame arrives while the drawer is open (same form id, server refresh).
    send_demo_frame(&mut rt, 0, form_frame("server-value"));
    assert!(
        !rt.state.plugin_view.as_ref().unwrap().action_panel_open,
        "the frame closes the drawer"
    );
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "focus must return to the pre-drawer field, not be orphaned"
    );

    // The next keystroke must edit the field, not tear down the plugin session.
    send(&mut rt, key(Key::Text("x".into())));
    assert!(
        rt.state.plugin_view.is_some(),
        "typing after an async frame must not close the plugin"
    );
    assert_eq!(rt.state.query.text, "");
    let values = &rt
        .state
        .plugin_view
        .as_ref()
        .unwrap()
        .top()
        .unwrap()
        .form_values;
    assert_eq!(
        values["token"],
        serde_json::json!("x"),
        "the keystroke lands in the restored field (same-form refresh preserves user values)"
    );
}

#[test]
fn plugin_drawer_submit_action_keeps_validation_error_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, FormField, FormFieldKind, FormView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    send_demo_frame(
        &mut rt,
        0,
        RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::Form(FormView {
                id: "submit-form".into(),
                title: "Setup".into(),
                fields: vec![
                    FormField {
                        id: "token".into(),
                        label: "Token".into(),
                        required: true,
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                    FormField {
                        id: "note".into(),
                        label: "Note".into(),
                        kind: FormFieldKind::Text {
                            value: String::new(),
                            placeholder: None,
                        },
                        ..FormField::default()
                    },
                ],
                actions: Some(ActionPanel {
                    sections: vec![ActionSection {
                        title: None,
                        actions: vec![Action {
                            id: "submit".into(),
                            title: "Submit".into(),
                            kind: ActionKind::SubmitForm,
                            ..Action::default()
                        }],
                    }],
                }),
                ..FormView::default()
            })),
            toast: None,
            search_text: None,
            status_bar: None,
        },
    );

    // Focus the second field, open the drawer, and activate the Submit action.
    rt.update(|_, tx| tx.focus("plugin-form-input-note", true));
    rt.frame(1.0 / 60.0);
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send(&mut rt, key(Key::Enter));

    // Validation fails on the required empty token field: focus must stay on the
    // error field, not jump back to the pre-drawer control.
    assert_eq!(
        rt.presented_focus_key(),
        Some("plugin-form-input-token"),
        "validation error focus must not be overridden by the drawer restore"
    );
    assert_eq!(
        rt.state
            .plugin_view
            .as_ref()
            .unwrap()
            .top()
            .unwrap()
            .form_focus_index,
        0
    );
}

#[test]
fn plugin_list_nav_frame_while_drawer_open_restores_query_focus() {
    use runecall_plugin_proto::ui::{
        Action, ActionKind, ActionPanel, ActionSection, ListItem, ListSection, ListView,
        NavDirective, RenderFrame, View,
    };

    let (mut rt, _host) = runtime();
    open_demo_plugin(&mut rt);
    let list_frame = |nav: NavDirective, id: &str| RenderFrame {
        nav,
        view: Some(View::List(ListView {
            id: id.into(),
            title: "List".into(),
            sections: vec![ListSection {
                items: vec![ListItem {
                    id: "i1".into(),
                    title: "One".into(),
                    actions: Some(ActionPanel {
                        sections: vec![ActionSection {
                            title: None,
                            actions: vec![Action {
                                id: "copy".into(),
                                title: "Copy".into(),
                                kind: ActionKind::CopyText {
                                    text: "d1".into(),
                                    conceal: false,
                                },
                                ..Action::default()
                            }],
                        }],
                    }),
                    ..ListItem::default()
                }],
                ..ListSection::default()
            }],
            ..ListView::default()
        })),
        toast: None,
        search_text: None,
        status_bar: None,
    };
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Replace, "level-1"));
    assert_eq!(rt.presented_focus_key(), Some("query"));

    // Open the drawer from the query, then an async navigation frame arrives.
    send(&mut rt, with_mods(Key::Command('k'), ctrl()));
    assert_eq!(rt.presented_focus_key(), Some("plugin-action-drawer"));
    send_demo_frame(&mut rt, 0, list_frame(NavDirective::Push, "level-2"));
    assert!(
        !rt.state.plugin_view.as_ref().unwrap().action_panel_open,
        "the navigation frame closes the drawer"
    );
    assert_eq!(rt.state.plugin_view.as_ref().unwrap().stack.len(), 2);
    assert_eq!(
        rt.presented_focus_key(),
        Some("query"),
        "list-to-list navigation must restore the pre-drawer query focus, not orphan it"
    );

    // Typing reaches the query, matching pre-drawer behavior.
    send(&mut rt, key(Key::Text("a".into())));
    assert_eq!(rt.state.query.text, "a");
    assert!(rt.state.plugin_view.is_some());
}

// === Item 10 navigation audit: regression tests for probed arrow behavior ===

#[test]
fn emoji_mode_tabs_arrow_keys_switch_tabs() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    // Roving arrow movement on the mode tab strip auto-activates the focused tab
    // (framework default for role="tab" items) and set_emoji_tab returns focus to the query.
    rt.update(|_, tx| tx.focus("emoji-tab-emoji", false));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("emoji-tab-emoji"));
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Left));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    assert_eq!(rt.presented_focus_key(), Some("query"));
    // Manual activation: Enter on a focused inactive pill switches the tab.
    rt.update(|_, tx| tx.focus("emoji-tab-emoticons", false));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoji);
    send(&mut rt, key(Key::Enter));
    assert_eq!(rt.state.emoji_tab, crate::emoji::EmojiTab::Emoticons);
    assert_eq!(rt.presented_focus_key(), Some("query"));
}

#[test]
fn eval_history_arrow_keys_move_between_entries() {
    let (mut rt, _host) = runtime();
    rt.update(|s, _| {
        for (i, q) in ["2+2", "3*3", "4*4"].iter().enumerate() {
            s.eval_history.record_raw(
                crate::eval::EvalModule::Math,
                q,
                q,
                "4",
                "4",
                s.now + i as u64,
            );
        }
    });
    rt.update(|s, tx| s.open_subview(SubView::EvalHistory, tx));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-0"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-1"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-2"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.presented_focus_key(), Some("eval-hist-1"));
}

#[test]
fn emoticon_grid_arrow_keys_move_by_row() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "em ");
    rt.update(|s, _| s.emoji_tab = crate::emoji::EmojiTab::Emoticons);
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    assert_eq!(rt.state.selected, 0);
    send(&mut rt, key(Key::Right));
    assert_eq!(rt.state.selected, 1);
    // Emoticon grids render 3 columns, so Down moves by one row of three.
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 4);
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, 7);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, 4);
}

#[test]
fn action_panel_arrow_keys_move_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "visual code");
    rt.update(|s, _| {
        let end = s.query.text.len();
        s.query.anchor = end;
        s.query.focus = end;
    });
    rt.frame(1.0 / 60.0);
    send(&mut rt, key(Key::Right));
    assert!(rt.state.panel_open);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    // The panel is a combobox: the filter keeps focus while arrows move the selection.
    let start = rt.state.panel_selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.panel_selected, start + 1);
    assert_eq!(rt.presented_focus_key(), Some("panel-filter"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.panel_selected, start + 2);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.panel_selected, start + 1);
}

#[test]
fn settings_overlay_arrow_keys_move_through_controls() {
    let (mut rt, _host) = runtime();
    send(&mut rt, with_mods(Key::Command(','), ctrl()));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.presented_focus_key(), Some("toggle-startup"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.presented_focus_key(), Some("toggle-ocr-images"));
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.presented_focus_key(), Some("toggle-clipboard"));
}

#[test]
fn clipboard_scope_arrow_keys_move_selection() {
    let (mut rt, _host) = runtime();
    paste(&mut rt, "cargo");
    rt.update(|s, tx| s.set_scope(Scope::Clipboard, tx));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.results.is_empty());
    let start = rt.state.selected;
    send(&mut rt, key(Key::Down));
    assert_eq!(rt.state.selected, start + 1);
    send(&mut rt, key(Key::Up));
    assert_eq!(rt.state.selected, start);
}
