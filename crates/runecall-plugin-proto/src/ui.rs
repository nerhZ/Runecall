use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RenderFrame {
    pub nav: NavDirective,
    pub view: Option<View>,
    pub toast: Option<Toast>,
    pub search_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_bar: Option<StatusBarUpdate>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum StatusBarUpdate {
    Set(StatusBar),
    Clear,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusBar {
    pub icon: Option<IconRef>,
    pub title: String,
    pub subtitle: Option<String>,
    pub badge: Option<Accessory>,
    pub progress: Option<f32>,
    pub progress_per_sec: Option<f32>,
    pub elapsed_secs: Option<u64>,
    pub total_secs: Option<u64>,
    pub activity: Option<StatusActivity>,
    pub actions: Vec<Action>,
}

impl StatusBar {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StatusActivity {
    Equalizer { active: bool },
    Dot { tone: Tone },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NavDirective {
    Noop,
    #[default]
    Replace,
    /// Refresh the same view without whole-view animation. Loading frames retain
    /// the previous content; the final loaded frame replaces it in place.
    Retain,
    Push,
    Pop,
    PopToRoot,
    CloseOverlay,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum View {
    List(ListView),
    Grid(GridView),
    Detail(DetailView),
    Form(FormView),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListView {
    pub id: String,
    pub title: String,
    pub search_placeholder: Option<String>,
    pub is_loading: bool,
    pub client_filtering: bool,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub filter_dropdown: Option<FilterDropdown>,
    pub showing_detail: bool,
    pub sections: Vec<ListSection>,
    pub empty_state: Option<EmptyState>,
    pub root_actions: Option<ActionPanel>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListSection {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub items: Vec<ListItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ListItem {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: Option<IconRef>,
    pub accessories: Vec<Accessory>,
    pub detail: Option<DetailContent>,
    pub actions: Option<ActionPanel>,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridView {
    pub id: String,
    pub title: String,
    pub search_placeholder: Option<String>,
    pub is_loading: bool,
    pub client_filtering: bool,
    pub has_more: bool,
    pub next_cursor: Option<String>,
    pub columns: u8,
    pub aspect: GridAspect,
    pub fit: ImageFit,
    pub showing_detail: bool,
    pub filter_dropdown: Option<FilterDropdown>,
    pub sections: Vec<GridSection>,
    pub empty_state: Option<EmptyState>,
    pub root_actions: Option<ActionPanel>,
}

impl GridView {
    pub const DEFAULT_COLUMNS: u8 = 4;
}

impl Default for GridView {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            search_placeholder: None,
            is_loading: false,
            client_filtering: false,
            has_more: false,
            next_cursor: None,
            columns: Self::DEFAULT_COLUMNS,
            aspect: GridAspect::default(),
            fit: ImageFit::default(),
            showing_detail: false,
            filter_dropdown: None,
            sections: Vec::new(),
            empty_state: None,
            root_actions: None,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GridAspect {
    #[default]
    Square,
    #[serde(rename = "portrait_2x3")]
    Portrait2x3,
    #[serde(rename = "landscape_16x9")]
    Landscape16x9,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImageFit {
    #[default]
    Cover,
    Contain,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridSection {
    pub title: Option<String>,
    pub subtitle: Option<String>,
    pub items: Vec<GridItem>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GridItem {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub image: IconRef,
    pub badge: Option<Accessory>,
    pub detail: Option<DetailContent>,
    pub actions: Option<ActionPanel>,
    pub keywords: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailView {
    pub id: String,
    pub title: String,
    pub is_loading: bool,
    pub content: DetailContent,
    pub actions: Option<ActionPanel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailContent {
    pub markdown: Option<String>,
    pub image: Option<IconRef>,
    pub metadata: Vec<MetadataItem>,
    /// When true, the split-detail pane renders the markdown block above the
    /// metadata block instead of below it. Defaults to false so existing
    /// plugins (for example Spotify) keep their current layout.
    pub markdown_first: bool,
    /// When true (the default), the split-detail pane renders the markdown
    /// and metadata as two separate stacked cards and drops the pane's outer
    /// container chrome, instead of embedding both inside one bordered
    /// container. Plugins built against older SDKs omit the field and pick
    /// up the new default automatically; set false to keep the legacy
    /// embedded look.
    pub separate_boxes: bool,
}

impl Default for DetailContent {
    fn default() -> Self {
        Self {
            markdown: None,
            image: None,
            metadata: Vec::new(),
            markdown_first: false,
            // The two-card layout is the default so plugins built against
            // older SDKs (which omit the field) pick it up automatically.
            separate_boxes: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MetadataItem {
    Label {
        #[serde(default)]
        title: String,
        #[serde(default)]
        value: String,
        #[serde(default)]
        tone: Tone,
    },
    TagList {
        #[serde(default)]
        title: String,
        #[serde(default)]
        tags: Vec<Accessory>,
    },
    Link {
        #[serde(default)]
        title: String,
        #[serde(default)]
        text: String,
        #[serde(default)]
        url: String,
    },
    Separator,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormView {
    pub id: String,
    pub title: String,
    pub is_loading: bool,
    pub submit_label: String,
    pub fields: Vec<FormField>,
    pub actions: Option<ActionPanel>,
}

impl FormView {
    pub const DEFAULT_SUBMIT_LABEL: &str = "Submit";
}

impl Default for FormView {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            is_loading: false,
            submit_label: Self::DEFAULT_SUBMIT_LABEL.to_string(),
            fields: Vec::new(),
            actions: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FormField {
    pub id: String,
    pub label: String,
    pub description: Option<String>,
    pub required: bool,
    pub error: Option<String>,
    pub kind: FormFieldKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FormFieldKind {
    Text {
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: Option<String>,
    },
    Password {
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: Option<String>,
    },
    TextArea {
        #[serde(default)]
        value: String,
        #[serde(default)]
        placeholder: Option<String>,
    },
    Checkbox {
        #[serde(default)]
        value: bool,
        #[serde(default)]
        checkbox_label: Option<String>,
    },
    Dropdown {
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        options: Vec<FilterOption>,
    },
}

impl Default for FormFieldKind {
    fn default() -> Self {
        Self::Text {
            value: String::new(),
            placeholder: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterDropdown {
    pub id: String,
    pub placeholder: Option<String>,
    pub value: Option<String>,
    pub options: Vec<FilterOption>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterOption {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EmptyState {
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<IconRef>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionPanel {
    pub sections: Vec<ActionSection>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionSection {
    pub title: Option<String>,
    pub actions: Vec<Action>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub icon: Option<IconRef>,
    pub shortcut: Option<String>,
    /// When true, the host renders this action as a `<shortcut> <title>`
    /// hint in the footer bar, beyond the primary/secondary pair. Only
    /// actions carrying a shortcut are shown; opt-in so plugin footers
    /// stay uncluttered by default.
    pub footer_hint: bool,
    pub tone: Tone,
    pub confirm: Option<ConfirmDialog>,
    pub kind: ActionKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ConfirmDialog {
    pub title: String,
    pub message: Option<String>,
    pub confirm_label: String,
    pub cancel_label: String,
    pub destructive: bool,
}

impl Default for ConfirmDialog {
    fn default() -> Self {
        Self {
            title: String::new(),
            message: None,
            confirm_label: "Confirm".to_string(),
            cancel_label: "Cancel".to_string(),
            destructive: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ActionKind {
    Callback {
        #[serde(default)]
        payload: Value,
    },
    OpenUri {
        #[serde(default)]
        uri: String,
    },
    CopyText {
        #[serde(default)]
        text: String,
        #[serde(default)]
        conceal: bool,
    },
    PasteText {
        #[serde(default)]
        text: String,
    },
    Pop,
    PopToRoot,
    ToggleDetail,
    SubmitForm,
}

impl Default for ActionKind {
    fn default() -> Self {
        Self::Callback {
            payload: Value::Null,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Accessory {
    pub text: Option<String>,
    pub tag: Option<String>,
    pub icon: Option<IconRef>,
    pub tone: Tone,
    pub tooltip: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IconRef {
    pub source: IconSource,
    pub tint: Option<Tone>,
    pub rounded: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum IconSource {
    Named(String),
    File(String),
    Url(String),
    Emoji(String),
}

impl Default for IconSource {
    fn default() -> Self {
        Self::Named(String::new())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Neutral,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Toast {
    pub title: String,
    pub message: Option<String>,
    pub style: ToastStyle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToastStyle {
    #[default]
    Info,
    Success,
    Error,
    Loading,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn round_trip<T>(value: &T)
    where
        T: Serialize + for<'de> Deserialize<'de> + PartialEq + std::fmt::Debug,
    {
        let json = serde_json::to_value(value).unwrap();
        let decoded: T = serde_json::from_value(json).unwrap();
        assert_eq!(&decoded, value);
    }

    fn sample_actions() -> ActionPanel {
        ActionPanel {
            sections: vec![ActionSection {
                title: Some("Primary".into()),
                actions: vec![Action {
                    id: "callback".into(),
                    title: "Callback".into(),
                    icon: Some(IconRef {
                        source: IconSource::Named("play".into()),
                        tint: Some(Tone::Accent),
                        rounded: true,
                    }),
                    shortcut: Some("Enter".into()),
                    footer_hint: false,
                    tone: Tone::Success,
                    confirm: Some(ConfirmDialog {
                        title: "Play track".into(),
                        message: Some("Start playback now?".into()),
                        confirm_label: "Play".into(),
                        cancel_label: "Cancel".into(),
                        destructive: false,
                    }),
                    kind: ActionKind::Callback {
                        payload: json!({"track": "abc"}),
                    },
                }],
            }],
        }
    }

    fn sample_detail() -> DetailContent {
        DetailContent {
            markdown: Some("# Heading".into()),
            image: Some(IconRef {
                source: IconSource::Url("https://example.invalid/art.png".into()),
                tint: Some(Tone::Warning),
                rounded: true,
            }),
            metadata: vec![
                MetadataItem::Label {
                    title: "Album".into(),
                    value: "Discovery".into(),
                    tone: Tone::Accent,
                },
                MetadataItem::TagList {
                    title: "Genres".into(),
                    tags: vec![Accessory {
                        text: Some("Electronic".into()),
                        tag: Some("genre".into()),
                        icon: Some(IconRef {
                            source: IconSource::Emoji("🎵".into()),
                            tint: None,
                            rounded: false,
                        }),
                        tone: Tone::Muted,
                        tooltip: Some("Genre tag".into()),
                    }],
                },
                MetadataItem::Link {
                    title: "Source".into(),
                    text: "Open".into(),
                    url: "https://example.invalid".into(),
                },
                MetadataItem::Separator,
            ],
            markdown_first: false,
            separate_boxes: true,
        }
    }

    #[test]
    fn round_trips_every_view_variant() {
        round_trip(&View::List(ListView {
            id: "list".into(),
            title: "List".into(),
            search_placeholder: Some("Search...".into()),
            is_loading: false,
            client_filtering: true,
            has_more: true,
            next_cursor: Some("cursor-2".into()),
            filter_dropdown: Some(FilterDropdown {
                id: "type".into(),
                placeholder: Some("Filter".into()),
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
                ],
            }),
            showing_detail: true,
            sections: vec![ListSection {
                title: Some("Tracks".into()),
                subtitle: Some("Top results".into()),
                items: vec![ListItem {
                    id: "item-1".into(),
                    title: "Item One".into(),
                    subtitle: Some("Artist".into()),
                    icon: Some(IconRef {
                        source: IconSource::File("assets/item.png".into()),
                        tint: None,
                        rounded: false,
                    }),
                    accessories: vec![Accessory {
                        text: Some("3:42".into()),
                        tag: None,
                        icon: None,
                        tone: Tone::Muted,
                        tooltip: None,
                    }],
                    detail: Some(sample_detail()),
                    actions: Some(sample_actions()),
                    keywords: vec!["one".into(), "track".into()],
                }],
            }],
            empty_state: Some(EmptyState {
                title: "Nothing here".into(),
                description: Some("Try a search".into()),
                icon: Some(IconRef {
                    source: IconSource::Named("search".into()),
                    tint: None,
                    rounded: false,
                }),
            }),
            root_actions: Some(sample_actions()),
        }));

        round_trip(&View::Grid(GridView {
            id: "grid".into(),
            title: "Grid".into(),
            search_placeholder: Some("Find album...".into()),
            is_loading: true,
            client_filtering: true,
            has_more: true,
            next_cursor: Some("cursor-3".into()),
            columns: 5,
            aspect: GridAspect::Portrait2x3,
            fit: ImageFit::Contain,
            showing_detail: true,
            filter_dropdown: Some(FilterDropdown {
                id: "market".into(),
                placeholder: None,
                value: None,
                options: vec![FilterOption {
                    id: "us".into(),
                    label: "US".into(),
                }],
            }),
            sections: vec![GridSection {
                title: Some("Albums".into()),
                subtitle: None,
                items: vec![GridItem {
                    id: "album-1".into(),
                    title: "Album One".into(),
                    subtitle: Some("Artist".into()),
                    image: IconRef {
                        source: IconSource::Url("https://example.invalid/a.jpg".into()),
                        tint: None,
                        rounded: true,
                    },
                    badge: Some(Accessory {
                        text: None,
                        tag: Some("New".into()),
                        icon: None,
                        tone: Tone::Accent,
                        tooltip: None,
                    }),
                    detail: Some(sample_detail()),
                    actions: Some(sample_actions()),
                    keywords: vec!["album".into()],
                }],
            }],
            empty_state: None,
            root_actions: Some(sample_actions()),
        }));

        round_trip(&View::Detail(DetailView {
            id: "detail".into(),
            title: "Details".into(),
            is_loading: false,
            content: sample_detail(),
            actions: Some(sample_actions()),
        }));

        round_trip(&View::Form(FormView {
            id: "form".into(),
            title: "Settings".into(),
            is_loading: true,
            submit_label: "Save".into(),
            fields: vec![
                FormField {
                    id: "name".into(),
                    label: "Name".into(),
                    description: Some("Display name".into()),
                    required: true,
                    error: None,
                    kind: FormFieldKind::Text {
                        value: "Spotify".into(),
                        placeholder: Some("Name".into()),
                    },
                },
                FormField {
                    id: "secret".into(),
                    label: "Secret".into(),
                    description: None,
                    required: false,
                    error: Some("Required".into()),
                    kind: FormFieldKind::Password {
                        value: "hunter2".into(),
                        placeholder: None,
                    },
                },
                FormField {
                    id: "notes".into(),
                    label: "Notes".into(),
                    description: None,
                    required: false,
                    error: None,
                    kind: FormFieldKind::TextArea {
                        value: "Some notes".into(),
                        placeholder: Some("Write notes".into()),
                    },
                },
                FormField {
                    id: "agree".into(),
                    label: "Agree".into(),
                    description: None,
                    required: true,
                    error: None,
                    kind: FormFieldKind::Checkbox {
                        value: true,
                        checkbox_label: Some("I agree".into()),
                    },
                },
                FormField {
                    id: "market".into(),
                    label: "Market".into(),
                    description: None,
                    required: false,
                    error: None,
                    kind: FormFieldKind::Dropdown {
                        value: Some("US".into()),
                        options: vec![FilterOption {
                            id: "US".into(),
                            label: "United States".into(),
                        }],
                    },
                },
            ],
            actions: Some(sample_actions()),
        }));
    }

    #[test]
    fn round_trips_every_action_kind() {
        let kinds = [
            ActionKind::Callback {
                payload: json!({"id": 42, "nested": ["a", "b"]}),
            },
            ActionKind::OpenUri {
                uri: "steam://run/440".into(),
            },
            ActionKind::CopyText {
                text: "hello".into(),
                conceal: true,
            },
            ActionKind::PasteText {
                text: "pasted".into(),
            },
            ActionKind::Pop,
            ActionKind::PopToRoot,
            ActionKind::ToggleDetail,
            ActionKind::SubmitForm,
        ];
        for kind in kinds {
            round_trip(&kind);
            round_trip(&Action {
                id: "action".into(),
                title: "Action".into(),
                icon: None,
                shortcut: Some("Ctrl+Enter".into()),
                footer_hint: true,
                tone: Tone::Danger,
                confirm: None,
                kind,
            });
        }
    }

    #[test]
    fn round_trips_every_icon_source_and_metadata_item() {
        let sources = [
            IconSource::Named("music".into()),
            IconSource::File("assets/icon.png".into()),
            IconSource::Url("https://example.invalid/icon.png".into()),
            IconSource::Emoji("🎧".into()),
        ];
        for source in sources {
            round_trip(&source);
            round_trip(&IconRef {
                source,
                tint: Some(Tone::Success),
                rounded: true,
            });
        }
        for item in sample_detail().metadata {
            round_trip(&item);
        }
    }

    #[test]
    fn round_trips_every_form_field_kind() {
        let kinds = [
            FormFieldKind::Text {
                value: "text".into(),
                placeholder: Some("placeholder".into()),
            },
            FormFieldKind::Password {
                value: "password".into(),
                placeholder: None,
            },
            FormFieldKind::TextArea {
                value: "area".into(),
                placeholder: Some("placeholder".into()),
            },
            FormFieldKind::Checkbox {
                value: true,
                checkbox_label: Some("Check".into()),
            },
            FormFieldKind::Dropdown {
                value: Some("a".into()),
                options: vec![FilterOption {
                    id: "a".into(),
                    label: "A".into(),
                }],
            },
        ];
        for kind in kinds {
            round_trip(&kind);
        }
    }

    #[test]
    fn render_frame_tolerates_unknown_fields() {
        let input = json!({
            "nav": "replace",
            "future_frame_field": {"x": 1},
            "view": {
                "kind": "list",
                "id": "search",
                "title": "Test",
                "future_view_field": true,
                "sections": [{
                    "title": "Section",
                    "future_section_field": 1,
                    "items": [{
                        "id": "a",
                        "title": "A",
                        "future_item_field": "ignored",
                        "detail": {
                            "markdown": "hi",
                            "future_detail_field": 1,
                            "metadata": [{"type": "separator", "future_meta": 2}]
                        }
                    }]
                }]
            },
            "toast": {
                "title": "Hi",
                "style": "success",
                "future_toast_field": true
            }
        });
        let frame: RenderFrame = serde_json::from_value(input).unwrap();
        assert_eq!(frame.nav, NavDirective::Replace);
        assert_eq!(
            frame.toast,
            Some(Toast {
                title: "Hi".into(),
                message: None,
                style: ToastStyle::Success,
            })
        );
        let Some(View::List(list)) = frame.view else {
            panic!("expected list view");
        };
        assert_eq!(list.id, "search");
        assert_eq!(list.sections.len(), 1);
        assert_eq!(list.sections[0].items[0].id, "a");
        assert_eq!(
            list.sections[0].items[0].detail,
            Some(DetailContent {
                markdown: Some("hi".into()),
                image: None,
                metadata: vec![MetadataItem::Separator],
                markdown_first: false,
                separate_boxes: true,
            })
        );
    }

    #[test]
    fn retain_nav_direction_round_trips() {
        let frame = RenderFrame {
            nav: NavDirective::Retain,
            ..RenderFrame::default()
        };
        let value = serde_json::to_value(&frame).unwrap();
        assert_eq!(value["nav"], "retain");
        round_trip(&frame);
    }

    #[test]
    fn round_trips_v1_1_additions() {
        let frame = RenderFrame {
            nav: NavDirective::Replace,
            view: Some(View::List(ListView {
                client_filtering: true,
                has_more: true,
                next_cursor: Some("cursor-2".into()),
                ..ListView::default()
            })),
            toast: None,
            search_text: Some("search override".into()),
            status_bar: None,
        };
        round_trip(&frame);

        let grid = GridView {
            client_filtering: true,
            has_more: true,
            next_cursor: Some("cursor-3".into()),
            ..GridView::default()
        };
        round_trip(&grid);

        let confirm = ConfirmDialog {
            title: "Uninstall plugin".into(),
            message: Some("This cannot be undone".into()),
            confirm_label: "Remove".into(),
            cancel_label: "Keep".into(),
            destructive: true,
        };
        round_trip(&confirm);

        let action = Action {
            id: "remove".into(),
            title: "Remove".into(),
            confirm: Some(confirm),
            kind: ActionKind::Callback {
                payload: json!({"id": "spotify"}),
            },
            ..Action::default()
        };
        round_trip(&action);

        let dialog: ConfirmDialog = serde_json::from_value(json!({
            "title": "Delete?",
            "future_field": {"ignored": true},
            "confirm_label": "Delete",
            "cancel_label": "Cancel",
            "destructive": true
        }))
        .unwrap();
        assert_eq!(dialog.title, "Delete?");
        assert_eq!(dialog.message, None);
        assert_eq!(dialog.confirm_label, "Delete");
        assert_eq!(dialog.cancel_label, "Cancel");
        assert!(dialog.destructive);
    }

    #[test]
    fn serde_defaults_match_spec() {
        let frame: RenderFrame = serde_json::from_str("{}").unwrap();
        assert_eq!(frame, RenderFrame::default());
        assert_eq!(frame.nav, NavDirective::Replace);
        assert!(frame.view.is_none());
        assert_eq!(frame.search_text, None);

        let list: ListView = serde_json::from_str("{}").unwrap();
        assert!(!list.client_filtering);
        assert!(!list.has_more);
        assert_eq!(list.next_cursor, None);

        let grid: GridView = serde_json::from_str("{}").unwrap();
        assert_eq!(grid.columns, GridView::DEFAULT_COLUMNS);
        assert_eq!(grid.columns, 4);
        assert_eq!(grid.aspect, GridAspect::Square);
        assert_eq!(grid.fit, ImageFit::Cover);
        assert!(!grid.client_filtering);
        assert!(!grid.has_more);
        assert_eq!(grid.next_cursor, None);

        let form: FormView = serde_json::from_str("{}").unwrap();
        assert_eq!(form.submit_label, "Submit");

        let confirm: ConfirmDialog = serde_json::from_str("{}").unwrap();
        assert_eq!(confirm.title, "");
        assert_eq!(confirm.message, None);
        assert_eq!(confirm.confirm_label, "Confirm");
        assert_eq!(confirm.cancel_label, "Cancel");
        assert!(!confirm.destructive);

        let action: Action = serde_json::from_str("{}").unwrap();
        assert_eq!(action.confirm, None);

        let toast: Toast = serde_json::from_str("{}").unwrap();
        assert_eq!(toast.style, ToastStyle::Info);

        let accessory: Accessory = serde_json::from_str("{}").unwrap();
        assert_eq!(accessory.tone, Tone::Neutral);

        assert_eq!(
            serde_json::to_string(&GridAspect::Portrait2x3).unwrap(),
            "\"portrait_2x3\""
        );
        assert_eq!(
            serde_json::to_string(&GridAspect::Landscape16x9).unwrap(),
            "\"landscape_16x9\""
        );
    }

    #[test]
    fn status_bar_round_trips_and_omits_none() {
        let empty = RenderFrame::default();
        let serialized = serde_json::to_value(&empty).unwrap();
        assert!(serialized.get("status_bar").is_none());

        let with_bar = RenderFrame {
            status_bar: Some(StatusBarUpdate::Set(StatusBar {
                icon: Some(IconRef {
                    source: IconSource::Url("https://example.invalid/cover.jpg".into()),
                    tint: None,
                    rounded: true,
                }),
                title: "Track Title".into(),
                subtitle: Some("Artist · 01:23 / 03:45".into()),
                badge: Some(Accessory {
                    text: Some("Playing".into()),
                    tone: Tone::Success,
                    ..Accessory::default()
                }),
                progress: Some(0.37),
                progress_per_sec: Some(1.0 / 225.0),
                elapsed_secs: Some(83),
                total_secs: Some(225),
                activity: Some(StatusActivity::Equalizer { active: true }),
                actions: vec![Action {
                    id: "toggle".into(),
                    title: "Pause".into(),
                    shortcut: Some("Alt+1".into()),
                    kind: ActionKind::Callback { payload: json!({}) },
                    ..Action::default()
                }],
            })),
            ..RenderFrame::default()
        };
        round_trip(&with_bar);

        let cleared = RenderFrame {
            status_bar: Some(StatusBarUpdate::Clear),
            ..RenderFrame::default()
        };
        round_trip(&cleared);
        assert_eq!(
            serde_json::to_value(&cleared).unwrap()["status_bar"],
            json!({ "op": "clear" })
        );

        let dot = StatusActivity::Dot { tone: Tone::Accent };
        round_trip(&dot);
    }
}
