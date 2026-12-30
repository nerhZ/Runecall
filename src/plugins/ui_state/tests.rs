use runecall_plugin_proto::ui::{
    Action, ActionKind, ActionPanel, ActionSection, ConfirmDialog, FormField, FormFieldKind,
    FormView, GridItem, GridSection, GridView, ListItem, ListSection, ListView, NavDirective,
    RenderFrame, Toast, View,
};
use serde_json::json;

use super::*;

fn list_view(id: &str, title: &str, items: &[(&str, &str)]) -> ListView {
    ListView {
        id: id.into(),
        title: title.into(),
        sections: vec![ListSection {
            title: Some("Section".into()),
            subtitle: None,
            items: items
                .iter()
                .map(|(id, title)| ListItem {
                    id: (*id).into(),
                    title: (*title).into(),
                    ..ListItem::default()
                })
                .collect(),
        }],
        ..ListView::default()
    }
}

fn form_view() -> FormView {
    FormView {
        id: "form-view".into(),
        title: "Form".into(),
        fields: vec![
            FormField {
                id: "name".into(),
                label: "Name".into(),
                required: true,
                kind: FormFieldKind::Text {
                    value: String::new(),
                    placeholder: None,
                },
                ..FormField::default()
            },
            FormField {
                id: "market".into(),
                label: "Market".into(),
                required: true,
                kind: FormFieldKind::Dropdown {
                    value: None,
                    options: vec![
                        runecall_plugin_proto::ui::FilterOption {
                            id: "US".into(),
                            label: "United States".into(),
                        },
                        runecall_plugin_proto::ui::FilterOption {
                            id: "GB".into(),
                            label: "United Kingdom".into(),
                        },
                    ],
                },
                ..FormField::default()
            },
            FormField {
                id: "agree".into(),
                label: "Agree".into(),
                required: true,
                kind: FormFieldKind::Checkbox {
                    value: false,
                    checkbox_label: Some("I agree".into()),
                },
                ..FormField::default()
            },
        ],
        ..FormView::default()
    }
}

#[test]
fn applies_all_nav_directives_and_propagates_search_text() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Replace,
        view: Some(View::List(list_view("root", "Root", &[("a", "Alpha")]))),
        toast: None,
        search_text: Some("typed".into()),
        status_bar: None,
    });
    assert_eq!(effect.search_text.as_deref(), Some("typed"));
    assert!(!effect.exit_plugin_view);
    assert!(!effect.close_overlay);
    assert!(!state.loading);
    assert_eq!(state.stack.len(), 1);
    assert_eq!(state.top().unwrap().query, "typed");

    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        view: None,
        toast: Some(Toast {
            title: "Hi".into(),
            ..Toast::default()
        }),
        search_text: None,
        status_bar: None,
    });
    assert_eq!(state.toast.as_ref().unwrap().title, "Hi");
    assert_eq!(state.stack.len(), 1);

    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Push,
        view: Some(View::List(list_view("child", "Child", &[("b", "Beta")]))),
        toast: None,
        search_text: None,
        status_bar: None,
    });
    assert_eq!(state.stack.len(), 2);
    assert_eq!(state.top().unwrap().view_id_for_test(), "child");
    assert!(!effect.exit_plugin_view);

    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::PopToRoot,
        view: None,
        toast: None,
        search_text: None,
        status_bar: None,
    });
    assert_eq!(state.stack.len(), 1);
    assert!(!effect.exit_plugin_view);

    state.apply_frame(RenderFrame {
        nav: NavDirective::Push,
        view: Some(View::List(list_view("child2", "Child 2", &[]))),
        toast: None,
        search_text: None,
        status_bar: None,
    });
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Pop,
        view: None,
        toast: None,
        search_text: None,
        status_bar: None,
    });
    assert_eq!(state.stack.len(), 1);
    assert!(!effect.exit_plugin_view);
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Pop,
        view: None,
        toast: None,
        search_text: None,
        status_bar: None,
    });
    assert!(effect.exit_plugin_view);
    assert!(state.stack.is_empty());

    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::CloseOverlay,
        view: None,
        toast: None,
        search_text: None,
        status_bar: None,
    });
    assert!(effect.close_overlay);
}

trait ViewIdForTest {
    fn view_id_for_test(&self) -> &str;
}

impl ViewIdForTest for PluginNavEntry {
    fn view_id_for_test(&self) -> &str {
        view_id(&self.view)
    }
}

#[test]
fn replace_preserves_state_for_same_id_and_resets_for_new_id() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::List(list_view(
        "root",
        "Root",
        &[("a", "Alpha"), ("b", "Beta")],
    ))));
    state.stack[0].selected_index = 1;
    state.stack[0].showing_detail = true;
    state.stack[0].scroll.update_viewport(42.0, 100.0);
    state.apply_frame(frame_with_view(View::List(list_view(
        "root",
        "Root Reloaded",
        &[("a", "Alpha")],
    ))));
    let entry = state.top().unwrap();
    assert_eq!(entry.selected_index, 0);
    assert!(entry.showing_detail);
    assert_eq!(entry.scroll.offset(), 42.0);
    assert_eq!(entry.scroll.max(), 100.0);
    assert!(entry.scroll.measured());
    assert!(entry.scroll.fades().top);

    state.apply_frame(frame_with_view(View::List(list_view(
        "other",
        "Other",
        &[("x", "X"), ("y", "Y")],
    ))));
    let entry = state.top().unwrap();
    assert_eq!(entry.selected_index, 0);
    assert!(!entry.showing_detail);
    assert_eq!(entry.scroll.offset(), 0.0);
    assert!(!entry.scroll.measured());
    assert!(!entry.scroll.fades().top);
}

#[test]
fn client_filtering_matches_mixed_case_and_keeps_section_structure() {
    let mut view = list_view("root", "Root", &[("a", "Alpha Track"), ("b", "Beta Song")]);
    view.client_filtering = true;
    view.sections.push(ListSection {
        title: Some("Empty".into()),
        subtitle: None,
        items: vec![ListItem {
            id: "z".into(),
            title: "Zebra".into(),
            keywords: vec!["animal".into()],
            ..ListItem::default()
        }],
    });
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::List(view)));
    state.stack[0].query = "ALPHA".into();
    let filtered = state.filtered_list_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].items.len(), 1);
    assert_eq!(filtered[0].items[0].id, "a");
    assert_eq!(filtered[0].title.as_deref(), Some("Section"));

    state.stack[0].query = "animal".into();
    let filtered = state.filtered_list_items();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0].items[0].id, "z");
}

#[test]
fn grid_navigation_handles_columns_and_load_more_slot() {
    let grid = GridView {
        id: "grid".into(),
        title: "Grid".into(),
        columns: 2,
        has_more: true,
        sections: vec![GridSection {
            title: None,
            subtitle: None,
            items: (0..5)
                .map(|index| GridItem {
                    id: format!("item-{index}"),
                    title: format!("Item {index}"),
                    ..GridItem::default()
                })
                .collect(),
        }],
        ..GridView::default()
    };
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::Grid(grid)));
    state.move_grid_selection(0, 1);
    assert_eq!(state.top().unwrap().selected_index, 1);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 3);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 4);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 5);
    assert!(state.selected_is_load_more());
    state.move_grid_selection(0, 1);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 5);
}

#[test]
fn multi_section_grid_navigation_crosses_ragged_sections() {
    let grid = GridView {
        id: "ragged".into(),
        title: "Ragged".into(),
        columns: 3,
        has_more: true,
        sections: vec![
            GridSection {
                title: Some("First".into()),
                subtitle: None,
                items: (0..2)
                    .map(|index| GridItem {
                        id: format!("a-{index}"),
                        title: format!("A {index}"),
                        ..GridItem::default()
                    })
                    .collect(),
            },
            GridSection {
                title: Some("Second".into()),
                subtitle: None,
                items: (0..4)
                    .map(|index| GridItem {
                        id: format!("b-{index}"),
                        title: format!("B {index}"),
                        ..GridItem::default()
                    })
                    .collect(),
            },
        ],
        ..GridView::default()
    };
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::Grid(grid)));
    // Visual rows: [0,1] (len 2), [2,3,4] (len 3), [5] (len 1), [6=load_more] (len 1)
    state.move_grid_selection(0, 1);
    assert_eq!(state.top().unwrap().selected_index, 1);
    state.move_grid_selection(0, 1);
    assert_eq!(state.top().unwrap().selected_index, 2);
    state.move_grid_selection(0, -1);
    assert_eq!(state.top().unwrap().selected_index, 1);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 3);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 5);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 6);
    assert!(state.selected_is_load_more());
}

#[test]
fn apply_frame_respects_view_is_loading_and_initial_query() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.initial_query = Some("portal".into());
    let mut list = list_view("root", "Root", &[("a", "Alpha")]);
    list.is_loading = true;
    state.apply_frame(frame_with_view(View::List(list)));
    assert!(state.loading);
    assert_eq!(state.top().unwrap().query, "portal");
    assert!(state.initial_query.is_none());

    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        view: None,
        toast: Some(Toast {
            title: "Still loading".into(),
            ..Toast::default()
        }),
        search_text: None,
        status_bar: None,
    });
    assert!(state.loading);

    let done = list_view("root", "Root", &[("a", "Alpha")]);
    state.apply_frame(frame_with_view(View::List(done)));
    assert!(!state.loading);
}

#[test]
fn retain_frames_preserve_content_until_the_final_stationary_swap() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::List(list_view(
        "root",
        "Root",
        &[("a", "Alpha"), ("b", "Beta")],
    ))));
    {
        let entry = state.top_mut().unwrap();
        entry.selected_index = 1;
        entry.scroll.update_viewport(42.0, 100.0);
    }
    state.action_panel_open = true;
    state.action_panel_index = 1;

    let mut loading = list_view("root", "Loading", &[]);
    loading.is_loading = true;
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Retain,
        ..frame_with_view(View::List(loading))
    });
    assert!(effect.stationary);
    assert!(state.loading);
    assert!(state.retained_loading);
    assert!(state.action_panel_open);
    let entry = state.top().unwrap();
    assert_eq!(entry.view_id(), "root");
    assert_eq!(entry.selected_index, 1);
    assert_eq!(entry.scroll.offset(), 42.0);
    let View::List(view) = &entry.view else {
        panic!("list");
    };
    assert_eq!(view.title, "Root");
    assert_eq!(view.sections[0].items.len(), 2);

    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        ..RenderFrame::default()
    });
    assert!(effect.stationary);
    assert!(state.loading);
    assert!(state.retained_loading);

    let done = list_view("root", "Root", &[("c", "Gamma"), ("d", "Delta")]);
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Retain,
        search_text: Some("new query".into()),
        ..frame_with_view(View::List(done))
    });
    assert!(effect.stationary);
    assert!(!state.loading);
    assert!(!state.retained_loading);
    assert!(!state.action_panel_open);
    assert_eq!(state.action_panel_index, 0);
    let entry = state.top().unwrap();
    assert_eq!(entry.query, "new query");
    assert_eq!(entry.selected_index, 1);
    assert_eq!(entry.scroll.offset(), 42.0);
    let View::List(view) = &entry.view else {
        panic!("list");
    };
    assert_eq!(view.sections[0].items[0].title, "Gamma");

    let mut other = list_view("other", "Other", &[]);
    other.is_loading = true;
    let effect = state.apply_frame(RenderFrame {
        nav: NavDirective::Retain,
        ..frame_with_view(View::List(other))
    });
    assert!(!effect.stationary);
    assert!(state.loading);
    assert!(!state.retained_loading);
    assert_eq!(state.top().unwrap().view_id(), "other");
}

#[test]
fn noop_clears_transient_loading_when_top_view_is_not_loading() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    let loaded = list_view("root", "Root", &[("a", "Alpha")]);
    state.apply_frame(frame_with_view(View::List(loaded)));
    assert!(!state.loading);
    state.loading = true;
    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        view: None,
        toast: Some(Toast {
            title: "Done".into(),
            ..Toast::default()
        }),
        search_text: None,
        status_bar: None,
    });
    assert!(!state.loading);

    let mut still_loading = list_view("root", "Root", &[("a", "Alpha")]);
    still_loading.is_loading = true;
    state.apply_frame(frame_with_view(View::List(still_loading)));
    assert!(state.loading);
    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        view: None,
        toast: Some(Toast {
            title: "Working".into(),
            ..Toast::default()
        }),
        search_text: None,
        status_bar: None,
    });
    assert!(state.loading);
}

#[test]
fn same_id_form_replace_preserves_checkbox_and_dropdown_values_in_view() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::Form(form_view())));
    state.toggle_form_checkbox("agree");
    state.cycle_form_dropdown("market", 1);
    state.set_form_value("name", json!("Alice"));

    state.apply_frame(frame_with_view(View::Form(form_view())));
    let View::Form(form) = &state.top().unwrap().view else {
        panic!("expected form");
    };
    let name = match &form.fields[0].kind {
        FormFieldKind::Text { value, .. } => value.as_str(),
        _ => panic!("expected text"),
    };
    let market = match &form.fields[1].kind {
        FormFieldKind::Dropdown { value, .. } => value.as_deref(),
        _ => panic!("expected dropdown"),
    };
    let agree = match &form.fields[2].kind {
        FormFieldKind::Checkbox { value, .. } => *value,
        _ => panic!("expected checkbox"),
    };
    assert_eq!(name, "Alice");
    assert_eq!(market, Some("GB"));
    assert!(agree);
}

#[test]
fn action_panel_flattening_and_confirm_gating() {
    let panel = ActionPanel {
        sections: vec![
            ActionSection {
                title: Some("Primary".into()),
                actions: vec![
                    Action {
                        id: "first".into(),
                        title: "First".into(),
                        kind: ActionKind::Pop,
                        ..Action::default()
                    },
                    Action {
                        id: "second".into(),
                        title: "Second".into(),
                        confirm: Some(ConfirmDialog {
                            title: "Sure?".into(),
                            ..ConfirmDialog::default()
                        }),
                        kind: ActionKind::OpenUri {
                            uri: "https://example.com".into(),
                        },
                        ..Action::default()
                    },
                ],
            },
            ActionSection {
                title: Some("More".into()),
                actions: vec![Action {
                    id: "third".into(),
                    title: "Third".into(),
                    kind: ActionKind::PopToRoot,
                    ..Action::default()
                }],
            },
        ],
    };
    let mut view = list_view("root", "Root", &[("a", "Alpha")]);
    view.sections[0].items[0].actions = Some(panel);
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::List(view)));
    assert_eq!(state.primary_action().unwrap().id, "first");
    assert_eq!(state.secondary_action().unwrap().id, "second");
    let flat = state.flattened_actions();
    assert_eq!(flat.len(), 3);
    assert_eq!(flat[0].section_title.as_deref(), Some("Primary"));
    assert_eq!(flat[1].section_title.as_deref(), Some("Primary"));
    assert_eq!(flat[2].section_title.as_deref(), Some("More"));

    assert!(!state.gate_action(
        "a",
        &Action {
            id: "x".into(),
            title: "X".into(),
            kind: ActionKind::Pop,
            ..Action::default()
        }
    ));
    assert!(state.pending_confirm.is_none());
    let action = state.secondary_action().unwrap();
    assert!(state.gate_action("a", &action));
    assert_eq!(state.pending_confirm.as_ref().unwrap().action.id, "second");
    assert_eq!(
        state.pending_confirm.as_ref().unwrap().dialog.title,
        "Sure?"
    );
}

#[test]
fn form_seeding_mutation_and_validation() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::Form(form_view())));
    let entry = state.top().unwrap();
    assert_eq!(entry.form_values["name"], json!(""));
    assert_eq!(entry.form_values["market"], json!("US"));
    assert_eq!(entry.form_values["agree"], json!(false));

    state.set_form_value("name", json!("Spotify"));
    state.cycle_form_dropdown("market", 1);
    state.toggle_form_checkbox("agree");
    assert_eq!(state.top().unwrap().form_values["name"], json!("Spotify"));
    assert_eq!(state.top().unwrap().form_values["market"], json!("GB"));
    assert_eq!(state.top().unwrap().form_values["agree"], json!(true));
    let values = state.validate_form().unwrap();
    assert_eq!(values["name"], json!("Spotify"));

    state.set_form_value("name", json!("   "));
    state.toggle_form_checkbox("agree");
    let error = state.validate_form().unwrap_err();
    assert_eq!(error, 0);
    assert_eq!(state.top().unwrap().form_focus_index, 0);
    let View::Form(form) = &state.top().unwrap().view else {
        panic!("form");
    };
    assert_eq!(
        form.fields[0].error.as_deref(),
        Some("This field is required")
    );
    assert_eq!(
        form.fields[2].error.as_deref(),
        Some("Please check this box")
    );
    assert!(state.secondary_action().unwrap().kind == ActionKind::SubmitForm);
}

fn frame_with_view(view: View) -> RenderFrame {
    RenderFrame {
        nav: NavDirective::Replace,
        view: Some(view),
        toast: None,
        search_text: None,
        status_bar: None,
    }
}

#[test]
fn status_bar_set_preserve_clear_and_progress_clamping() {
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    let bar = StatusBar {
        title: "Song".into(),
        progress: Some(0.8),
        progress_per_sec: Some(0.05),
        elapsed_secs: Some(179),
        total_secs: Some(180),
        activity: Some(StatusActivity::Equalizer { active: true }),
        ..StatusBar::default()
    };
    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        status_bar: Some(StatusBarUpdate::Set(bar.clone())),
        ..RenderFrame::default()
    });
    assert_eq!(state.status_bar, Some(bar));
    assert!(state.status_bar_needs_ticker(false));
    assert!(state.status_bar_needs_ticker(true));
    assert_eq!(state.effective_status_progress(), Some(0.8));
    assert_eq!(
        state.effective_status_time_label().as_deref(),
        Some("02:59 / 03:00")
    );

    state.status_bar_progress_offset = 0.5;
    state.status_bar_elapsed_offset_secs = 5.0;
    assert_eq!(state.effective_status_progress(), Some(1.0));
    assert_eq!(
        state.effective_status_time_label().as_deref(),
        Some("03:00 / 03:00")
    );

    // Frame without status_bar leaves existing bar and offset intact.
    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        status_bar: None,
        ..RenderFrame::default()
    });
    assert!(state.status_bar.is_some());
    assert_eq!(state.status_bar_progress_offset, 0.5);

    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        status_bar: Some(StatusBarUpdate::Clear),
        ..RenderFrame::default()
    });
    assert!(state.status_bar.is_none());
    assert_eq!(state.status_bar_progress_offset, 0.0);
    assert!(!state.status_bar_needs_ticker(false));
    assert_eq!(state.effective_status_progress(), None);
}

#[test]
fn status_bar_elapsed_past_end_triggers_once_and_resets_on_set() {
    let mut state = PluginViewState::new("spotify", "Spotify", "library");
    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        status_bar: Some(StatusBarUpdate::Set(StatusBar {
            title: "Looped Track".to_owned(),
            progress: Some(0.99),
            progress_per_sec: Some(0.01),
            elapsed_secs: Some(179),
            total_secs: Some(180),
            ..StatusBar::default()
        })),
        ..RenderFrame::default()
    });
    assert!(!state.status_bar_elapsed_past_end());
    state.status_bar_elapsed_offset_secs = 1.5;
    assert!(!state.status_bar_elapsed_past_end());
    state.status_bar_elapsed_offset_secs = 2.0;
    assert!(state.status_bar_elapsed_past_end());
    state.status_bar_end_notified = true;
    assert!(!state.status_bar_elapsed_past_end());

    state.apply_frame(RenderFrame {
        nav: NavDirective::Noop,
        status_bar: Some(StatusBarUpdate::Set(StatusBar {
            title: "Looped Track".to_owned(),
            progress: Some(0.0),
            progress_per_sec: Some(0.01),
            elapsed_secs: Some(0),
            total_secs: Some(180),
            ..StatusBar::default()
        })),
        ..RenderFrame::default()
    });
    assert!(!state.status_bar_end_notified);
    assert!(!state.status_bar_elapsed_past_end());
}

#[test]
fn grid_columns_clamp_to_supported_range_and_navigate_eight_columns() {
    assert_eq!(effective_grid_columns(0), 2);
    assert_eq!(effective_grid_columns(1), 2);
    assert_eq!(effective_grid_columns(7), 7);
    assert_eq!(effective_grid_columns(8), 8);
    assert_eq!(effective_grid_columns(12), 8);

    let items = (0..16)
        .map(|index| GridItem {
            id: format!("g-{index}"),
            title: format!("Game {index}"),
            ..GridItem::default()
        })
        .collect();
    let grid = GridView {
        id: "dense".into(),
        title: "Dense".into(),
        columns: 8,
        sections: vec![GridSection {
            title: None,
            subtitle: None,
            items,
        }],
        ..GridView::default()
    };
    let mut state = PluginViewState::new("steam", "Steam", "library");
    state.apply_frame(frame_with_view(View::Grid(grid)));
    assert_eq!(state.top().unwrap().selected_index, 0);
    state.move_grid_selection(1, 0);
    assert_eq!(state.top().unwrap().selected_index, 8);
    state.move_grid_selection(0, 1);
    assert_eq!(state.top().unwrap().selected_index, 9);
    state.move_grid_selection(-1, 0);
    assert_eq!(state.top().unwrap().selected_index, 1);
}

#[test]
fn jump_section_selection_moves_across_list_and_grid_sections() {
    let list = ListView {
        id: "search".into(),
        title: "Search".into(),
        sections: vec![
            ListSection {
                title: Some("Tracks".into()),
                items: vec![
                    ListItem {
                        id: "t0".into(),
                        title: "T0".into(),
                        ..ListItem::default()
                    },
                    ListItem {
                        id: "t1".into(),
                        title: "T1".into(),
                        ..ListItem::default()
                    },
                ],
                ..ListSection::default()
            },
            ListSection {
                title: Some("Albums".into()),
                items: vec![
                    ListItem {
                        id: "a0".into(),
                        title: "A0".into(),
                        ..ListItem::default()
                    },
                    ListItem {
                        id: "a1".into(),
                        title: "A1".into(),
                        ..ListItem::default()
                    },
                    ListItem {
                        id: "a2".into(),
                        title: "A2".into(),
                        ..ListItem::default()
                    },
                ],
                ..ListSection::default()
            },
            ListSection {
                title: Some("Artists".into()),
                items: vec![
                    ListItem {
                        id: "ar0".into(),
                        title: "AR0".into(),
                        ..ListItem::default()
                    },
                    ListItem {
                        id: "ar1".into(),
                        title: "AR1".into(),
                        ..ListItem::default()
                    },
                ],
                ..ListSection::default()
            },
        ],
        ..ListView::default()
    };
    let mut state = PluginViewState::new("spotify", "Spotify", "search");
    state.apply_frame(frame_with_view(View::List(list)));
    assert_eq!(state.top().unwrap().selected_index, 0);

    state.jump_section_selection(1);
    assert_eq!(state.top().unwrap().selected_index, 2);

    // From middle of Albums section, jumping forward lands on Artists start.
    state.top_mut().unwrap().selected_index = 4;
    state.jump_section_selection(1);
    assert_eq!(state.top().unwrap().selected_index, 5);

    // From middle of last section, jumping forward does NOT move backward.
    state.top_mut().unwrap().selected_index = 6;
    state.jump_section_selection(1);
    assert_eq!(state.top().unwrap().selected_index, 6);

    // Jumping backward from last section lands on Albums start, then Tracks start.
    state.jump_section_selection(-1);
    assert_eq!(state.top().unwrap().selected_index, 2);
    state.jump_section_selection(-1);
    assert_eq!(state.top().unwrap().selected_index, 0);
    state.jump_section_selection(-1);
    assert_eq!(state.top().unwrap().selected_index, 0);

    let grid = GridView {
        id: "albums".into(),
        title: "Albums".into(),
        columns: 4,
        sections: vec![
            GridSection {
                title: Some("Recent".into()),
                items: vec![GridItem {
                    id: "g0".into(),
                    title: "G0".into(),
                    ..GridItem::default()
                }],
                ..GridSection::default()
            },
            GridSection {
                title: Some("Saved".into()),
                items: vec![
                    GridItem {
                        id: "g1".into(),
                        title: "G1".into(),
                        ..GridItem::default()
                    },
                    GridItem {
                        id: "g2".into(),
                        title: "G2".into(),
                        ..GridItem::default()
                    },
                ],
                ..GridSection::default()
            },
        ],
        ..GridView::default()
    };
    state.apply_frame(frame_with_view(View::Grid(grid)));
    state.jump_section_selection(1);
    assert_eq!(state.top().unwrap().selected_index, 1);
    state.jump_section_selection(-1);
    assert_eq!(state.top().unwrap().selected_index, 0);
}

#[test]
fn list_cache_handles_500_items_with_filtering_and_replace() {
    let items: Vec<(String, String)> = (0..500)
        .map(|i| {
            if i == 377 {
                (format!("t{i}"), "Bixby Special".to_owned())
            } else {
                (format!("t{i}"), format!("Track {i}"))
            }
        })
        .collect();
    let pairs: Vec<(&str, &str)> = items
        .iter()
        .map(|(id, title)| (id.as_str(), title.as_str()))
        .collect();
    let mut view = list_view("pl", "Vibes", &pairs);
    view.client_filtering = true;
    view.has_more = true;

    let mut state = PluginViewState::new("sp", "Spotify", "library");
    state.apply_frame(frame_with_view(View::List(view.clone())));
    assert_eq!(state.top().unwrap().list_item_indices().len(), 500);
    // 1 section header + 500 items + 1 load more row.
    assert_eq!(state.top().unwrap().list_slots().len(), 502);
    assert_eq!(state.selected_list_item().unwrap().id, "t0");

    if let Some(entry) = state.top_mut() {
        entry.query = "bixby".into();
        entry.refresh_list_cache();
    }
    assert_eq!(state.top().unwrap().list_item_indices().len(), 1);
    assert_eq!(state.selected_list_item().unwrap().id, "t377");

    // Replacing the view preserves the query and updates the cache automatically.
    view.has_more = false;
    state.apply_frame(frame_with_view(View::List(view)));
    assert_eq!(state.top().unwrap().list_item_indices().len(), 1);
    assert_eq!(state.top().unwrap().list_slots().len(), 2);
    assert_eq!(state.selected_list_item().unwrap().id, "t377");
}

#[test]
fn unfiltered_grid_keeps_empty_titled_sections_and_filtering_hides_them() {
    use runecall_plugin_proto::ui::{GridItem, GridSection, GridView, IconRef, IconSource};
    let grid = GridView {
        id: "g".into(),
        title: "Grid".into(),
        sections: vec![
            GridSection {
                title: Some("Empty".into()),
                subtitle: None,
                items: Vec::new(),
            },
            GridSection {
                title: Some("Filled".into()),
                subtitle: None,
                items: vec![GridItem {
                    id: "i1".into(),
                    title: "Alpha".into(),
                    subtitle: None,
                    image: IconRef {
                        source: IconSource::Named("star".into()),
                        tint: None,
                        rounded: false,
                    },
                    badge: None,
                    keywords: Vec::new(),
                    actions: None,
                    detail: None,
                }],
            },
        ],
        client_filtering: true,
        ..Default::default()
    };
    let mut state = PluginViewState::new("p", "Plugin", "cmd");
    state.apply_frame(frame_with_view(View::Grid(grid)));
    let ranges = state.top().unwrap().grid_section_ranges();
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0], (0, 0, 0));
    assert_eq!(ranges[1], (1, 0, 1));

    if let Some(entry) = state.top_mut() {
        entry.query = "alpha".into();
        entry.refresh_list_cache();
    }
    let filtered = state.top().unwrap().grid_section_ranges();
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0], (1, 0, 1));
}
