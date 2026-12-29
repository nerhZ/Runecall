pub use crate::proto::ui::*;

use serde_json::Value;

pub trait IntoView {
    fn into_view(self) -> View;
}

impl IntoView for View {
    fn into_view(self) -> View {
        self
    }
}

impl IntoView for ListView {
    fn into_view(self) -> View {
        View::List(self)
    }
}

impl IntoView for GridView {
    fn into_view(self) -> View {
        View::Grid(self)
    }
}

impl IntoView for DetailView {
    fn into_view(self) -> View {
        View::Detail(self)
    }
}

impl IntoView for FormView {
    fn into_view(self) -> View {
        View::Form(self)
    }
}

pub trait RenderFrameBuilder: Sized {
    fn replace(view: impl IntoView) -> Self;
    fn push(view: impl IntoView) -> Self;
    fn pop() -> Self;
    fn pop_to_root() -> Self;
    fn close_overlay() -> Self;
    fn noop() -> Self;
    fn with_toast(self, toast: Toast) -> Self;
    fn with_search_text(self, text: impl Into<String>) -> Self;
    fn with_status_bar(self, bar: StatusBar) -> Self;
    fn clear_status_bar(self) -> Self;
}

impl RenderFrameBuilder for RenderFrame {
    fn replace(view: impl IntoView) -> Self {
        Self {
            nav: NavDirective::Replace,
            view: Some(view.into_view()),
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn push(view: impl IntoView) -> Self {
        Self {
            nav: NavDirective::Push,
            view: Some(view.into_view()),
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn pop() -> Self {
        Self {
            nav: NavDirective::Pop,
            view: None,
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn pop_to_root() -> Self {
        Self {
            nav: NavDirective::PopToRoot,
            view: None,
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn close_overlay() -> Self {
        Self {
            nav: NavDirective::CloseOverlay,
            view: None,
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn noop() -> Self {
        Self {
            nav: NavDirective::Noop,
            view: None,
            toast: None,
            search_text: None,
            status_bar: None,
        }
    }

    fn with_toast(mut self, toast: Toast) -> Self {
        self.toast = Some(toast);
        self
    }

    fn with_search_text(mut self, text: impl Into<String>) -> Self {
        self.search_text = Some(text.into());
        self
    }

    fn with_status_bar(mut self, bar: StatusBar) -> Self {
        self.status_bar = Some(StatusBarUpdate::Set(bar));
        self
    }

    fn clear_status_bar(mut self) -> Self {
        self.status_bar = Some(StatusBarUpdate::Clear);
        self
    }
}

pub trait RenderFrameRetainExt: Sized {
    /// Build a same-view refresh that retains content while loading.
    fn retain(view: impl IntoView) -> Self;
}

impl RenderFrameRetainExt for RenderFrame {
    fn retain(view: impl IntoView) -> Self {
        Self {
            nav: NavDirective::Retain,
            ..Self::replace(view)
        }
    }
}

pub trait StatusBarBuilder: Sized {
    fn icon(self, icon: IconRef) -> Self;
    fn subtitle(self, subtitle: impl Into<String>) -> Self;
    fn badge(self, badge: Accessory) -> Self;
    fn progress(self, progress: f32) -> Self;
    fn progress_per_sec(self, rate: f32) -> Self;
    fn elapsed_secs(self, secs: u64) -> Self;
    fn total_secs(self, secs: u64) -> Self;
    fn activity(self, activity: StatusActivity) -> Self;
    fn action(self, action: Action) -> Self;
    fn actions(self, actions: Vec<Action>) -> Self;
}

impl StatusBarBuilder for StatusBar {
    fn icon(mut self, icon: IconRef) -> Self {
        self.icon = Some(icon);
        self
    }

    fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    fn badge(mut self, badge: Accessory) -> Self {
        self.badge = Some(badge);
        self
    }

    fn progress(mut self, progress: f32) -> Self {
        self.progress = Some(progress);
        self
    }

    fn progress_per_sec(mut self, rate: f32) -> Self {
        self.progress_per_sec = Some(rate);
        self
    }

    fn elapsed_secs(mut self, secs: u64) -> Self {
        self.elapsed_secs = Some(secs);
        self
    }

    fn total_secs(mut self, secs: u64) -> Self {
        self.total_secs = Some(secs);
        self
    }

    fn activity(mut self, activity: StatusActivity) -> Self {
        self.activity = Some(activity);
        self
    }

    fn action(mut self, action: Action) -> Self {
        self.actions.push(action);
        self
    }

    fn actions(mut self, actions: Vec<Action>) -> Self {
        self.actions = actions;
        self
    }
}

pub trait ListViewBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn placeholder(self, placeholder: impl Into<String>) -> Self;
    fn loading(self, loading: bool) -> Self;
    fn showing_detail(self, showing_detail: bool) -> Self;
    fn client_filtering(self, enabled: bool) -> Self;
    fn pagination(self, has_more: bool, next_cursor: Option<String>) -> Self;
    fn filter(self, filter: FilterDropdown) -> Self;
    fn section(self, section: ListSection) -> Self;
    fn item(self, item: ListItem) -> Self;
    fn empty_state(self, empty_state: EmptyState) -> Self;
    fn root_actions(self, root_actions: ActionPanel) -> Self;
}

impl ListViewBuilder for ListView {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.search_placeholder = Some(placeholder.into());
        self
    }

    fn loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    fn showing_detail(mut self, showing_detail: bool) -> Self {
        self.showing_detail = showing_detail;
        self
    }

    fn client_filtering(mut self, enabled: bool) -> Self {
        self.client_filtering = enabled;
        self
    }

    fn pagination(mut self, has_more: bool, next_cursor: Option<String>) -> Self {
        self.has_more = has_more;
        self.next_cursor = next_cursor;
        self
    }

    fn filter(mut self, filter: FilterDropdown) -> Self {
        self.filter_dropdown = Some(filter);
        self
    }

    fn section(mut self, section: ListSection) -> Self {
        self.sections.push(section);
        self
    }

    fn item(mut self, item: ListItem) -> Self {
        if let Some(section) = self.sections.last_mut() {
            section.items.push(item);
        } else {
            self.sections.push(ListSection {
                title: None,
                subtitle: None,
                items: vec![item],
            });
        }
        self
    }

    fn empty_state(mut self, empty_state: EmptyState) -> Self {
        self.empty_state = Some(empty_state);
        self
    }

    fn root_actions(mut self, root_actions: ActionPanel) -> Self {
        self.root_actions = Some(root_actions);
        self
    }
}

pub trait ListItemBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn subtitle(self, subtitle: impl Into<String>) -> Self;
    fn icon(self, icon: IconRef) -> Self;
    fn accessory(self, accessory: Accessory) -> Self;
    fn detail(self, detail: DetailContent) -> Self;
    fn actions(self, actions: ActionPanel) -> Self;
    fn keywords<I, S>(self, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>;
}

impl ListItemBuilder for ListItem {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    fn icon(mut self, icon: IconRef) -> Self {
        self.icon = Some(icon);
        self
    }

    fn accessory(mut self, accessory: Accessory) -> Self {
        self.accessories.push(accessory);
        self
    }

    fn detail(mut self, detail: DetailContent) -> Self {
        self.detail = Some(detail);
        self
    }

    fn actions(mut self, actions: ActionPanel) -> Self {
        self.actions = Some(actions);
        self
    }

    fn keywords<I, S>(mut self, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }
}

pub trait GridViewBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn columns(self, columns: u8) -> Self;
    fn aspect(self, aspect: GridAspect) -> Self;
    fn fit(self, fit: ImageFit) -> Self;
    fn placeholder(self, placeholder: impl Into<String>) -> Self;
    fn loading(self, loading: bool) -> Self;
    fn showing_detail(self, showing_detail: bool) -> Self;
    fn client_filtering(self, enabled: bool) -> Self;
    fn pagination(self, has_more: bool, next_cursor: Option<String>) -> Self;
    fn filter(self, filter: FilterDropdown) -> Self;
    fn section(self, section: GridSection) -> Self;
    fn item(self, item: GridItem) -> Self;
    fn empty_state(self, empty_state: EmptyState) -> Self;
    fn root_actions(self, root_actions: ActionPanel) -> Self;
}

impl GridViewBuilder for GridView {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            columns: Self::DEFAULT_COLUMNS,
            ..Self::default()
        }
    }

    fn columns(mut self, columns: u8) -> Self {
        self.columns = columns;
        self
    }

    fn aspect(mut self, aspect: GridAspect) -> Self {
        self.aspect = aspect;
        self
    }

    fn fit(mut self, fit: ImageFit) -> Self {
        self.fit = fit;
        self
    }

    fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.search_placeholder = Some(placeholder.into());
        self
    }

    fn loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    fn showing_detail(mut self, showing_detail: bool) -> Self {
        self.showing_detail = showing_detail;
        self
    }

    fn client_filtering(mut self, enabled: bool) -> Self {
        self.client_filtering = enabled;
        self
    }

    fn pagination(mut self, has_more: bool, next_cursor: Option<String>) -> Self {
        self.has_more = has_more;
        self.next_cursor = next_cursor;
        self
    }

    fn filter(mut self, filter: FilterDropdown) -> Self {
        self.filter_dropdown = Some(filter);
        self
    }

    fn section(mut self, section: GridSection) -> Self {
        self.sections.push(section);
        self
    }

    fn item(mut self, item: GridItem) -> Self {
        if let Some(section) = self.sections.last_mut() {
            section.items.push(item);
        } else {
            self.sections.push(GridSection {
                title: None,
                subtitle: None,
                items: vec![item],
            });
        }
        self
    }

    fn empty_state(mut self, empty_state: EmptyState) -> Self {
        self.empty_state = Some(empty_state);
        self
    }

    fn root_actions(mut self, root_actions: ActionPanel) -> Self {
        self.root_actions = Some(root_actions);
        self
    }
}

pub trait GridItemBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>, image: IconRef) -> Self;
    fn subtitle(self, subtitle: impl Into<String>) -> Self;
    fn badge(self, badge: Accessory) -> Self;
    fn detail(self, detail: DetailContent) -> Self;
    fn actions(self, actions: ActionPanel) -> Self;
    fn keywords<I, S>(self, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>;
}

impl GridItemBuilder for GridItem {
    fn new(id: impl Into<String>, title: impl Into<String>, image: IconRef) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            image,
            ..Self::default()
        }
    }

    fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    fn badge(mut self, badge: Accessory) -> Self {
        self.badge = Some(badge);
        self
    }

    fn detail(mut self, detail: DetailContent) -> Self {
        self.detail = Some(detail);
        self
    }

    fn actions(mut self, actions: ActionPanel) -> Self {
        self.actions = Some(actions);
        self
    }

    fn keywords<I, S>(mut self, keywords: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.keywords = keywords.into_iter().map(Into::into).collect();
        self
    }
}

pub trait IntoMetadataItems {
    fn into_metadata_items(self) -> Vec<MetadataItem>;
}

impl IntoMetadataItems for MetadataItem {
    fn into_metadata_items(self) -> Vec<MetadataItem> {
        vec![self]
    }
}

impl IntoMetadataItems for Vec<MetadataItem> {
    fn into_metadata_items(self) -> Vec<MetadataItem> {
        self
    }
}

impl<const N: usize> IntoMetadataItems for [MetadataItem; N] {
    fn into_metadata_items(self) -> Vec<MetadataItem> {
        self.into_iter().collect()
    }
}

pub trait DetailViewBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn loading(self, loading: bool) -> Self;
    fn markdown(self, markdown: impl Into<String>) -> Self;
    fn image(self, image: IconRef) -> Self;
    fn metadata<M: IntoMetadataItems>(self, metadata: M) -> Self;
    fn actions(self, actions: ActionPanel) -> Self;
}

impl DetailViewBuilder for DetailView {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    fn loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    fn markdown(mut self, markdown: impl Into<String>) -> Self {
        self.content.markdown = Some(markdown.into());
        self
    }

    fn image(mut self, image: IconRef) -> Self {
        self.content.image = Some(image);
        self
    }

    fn metadata<M: IntoMetadataItems>(mut self, metadata: M) -> Self {
        self.content.metadata.extend(metadata.into_metadata_items());
        self
    }

    fn actions(mut self, actions: ActionPanel) -> Self {
        self.actions = Some(actions);
        self
    }
}

pub trait FormViewBuilder: Sized {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn submit_label(self, submit_label: impl Into<String>) -> Self;
    fn loading(self, loading: bool) -> Self;
    fn field(self, field: FormField) -> Self;
    fn actions(self, actions: ActionPanel) -> Self;
}

impl FormViewBuilder for FormView {
    fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }

    fn submit_label(mut self, submit_label: impl Into<String>) -> Self {
        self.submit_label = submit_label.into();
        self
    }

    fn loading(mut self, loading: bool) -> Self {
        self.is_loading = loading;
        self
    }

    fn field(mut self, field: FormField) -> Self {
        self.fields.push(field);
        self
    }

    fn actions(mut self, actions: ActionPanel) -> Self {
        self.actions = Some(actions);
        self
    }
}

pub trait ActionPanelBuilder: Sized {
    fn new() -> Self;
    fn section(self, section: ActionSection) -> Self;
    fn action(self, action: Action) -> Self;
}

impl ActionPanelBuilder for ActionPanel {
    fn new() -> Self {
        Self::default()
    }

    fn section(mut self, section: ActionSection) -> Self {
        self.sections.push(section);
        self
    }

    fn action(mut self, action: Action) -> Self {
        if let Some(section) = self.sections.last_mut() {
            section.actions.push(action);
        } else {
            self.sections.push(ActionSection {
                title: None,
                actions: vec![action],
            });
        }
        self
    }
}

pub trait ActionBuilder: Sized {
    fn callback(id: impl Into<String>, title: impl Into<String>, payload: impl Into<Value>)
    -> Self;
    fn open_uri(id: impl Into<String>, title: impl Into<String>, uri: impl Into<String>) -> Self;
    fn copy_text(
        id: impl Into<String>,
        title: impl Into<String>,
        text: impl Into<String>,
        conceal: bool,
    ) -> Self;
    fn paste_text(id: impl Into<String>, title: impl Into<String>, text: impl Into<String>)
    -> Self;
    fn pop(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn pop_to_root(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn toggle_detail(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn submit_form(id: impl Into<String>, title: impl Into<String>) -> Self;
    fn icon(self, icon: IconRef) -> Self;
    fn shortcut(self, shortcut: impl Into<String>) -> Self;
    /// Opt in to a `<shortcut> <title>` hint in the host footer bar for
    /// this action (shown beyond the primary/secondary pair).
    fn footer_hint(self, show: bool) -> Self;
    fn tone(self, tone: Tone) -> Self;
    fn confirm(self, dialog: ConfirmDialog) -> Self;
}

fn base_action(id: impl Into<String>, title: impl Into<String>, kind: ActionKind) -> Action {
    Action {
        id: id.into(),
        title: title.into(),
        kind,
        ..Action::default()
    }
}

impl ActionBuilder for Action {
    fn callback(
        id: impl Into<String>,
        title: impl Into<String>,
        payload: impl Into<Value>,
    ) -> Self {
        base_action(
            id,
            title,
            ActionKind::Callback {
                payload: payload.into(),
            },
        )
    }

    fn open_uri(id: impl Into<String>, title: impl Into<String>, uri: impl Into<String>) -> Self {
        base_action(id, title, ActionKind::OpenUri { uri: uri.into() })
    }

    fn copy_text(
        id: impl Into<String>,
        title: impl Into<String>,
        text: impl Into<String>,
        conceal: bool,
    ) -> Self {
        base_action(
            id,
            title,
            ActionKind::CopyText {
                text: text.into(),
                conceal,
            },
        )
    }

    fn paste_text(
        id: impl Into<String>,
        title: impl Into<String>,
        text: impl Into<String>,
    ) -> Self {
        base_action(id, title, ActionKind::PasteText { text: text.into() })
    }

    fn pop(id: impl Into<String>, title: impl Into<String>) -> Self {
        base_action(id, title, ActionKind::Pop)
    }

    fn pop_to_root(id: impl Into<String>, title: impl Into<String>) -> Self {
        base_action(id, title, ActionKind::PopToRoot)
    }

    fn toggle_detail(id: impl Into<String>, title: impl Into<String>) -> Self {
        base_action(id, title, ActionKind::ToggleDetail)
    }

    fn submit_form(id: impl Into<String>, title: impl Into<String>) -> Self {
        base_action(id, title, ActionKind::SubmitForm)
    }

    fn icon(mut self, icon: IconRef) -> Self {
        self.icon = Some(icon);
        self
    }

    fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    fn footer_hint(mut self, show: bool) -> Self {
        self.footer_hint = show;
        self
    }

    fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    fn confirm(mut self, dialog: ConfirmDialog) -> Self {
        self.confirm = Some(dialog);
        self
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn icon(name: &str) -> IconRef {
        IconRef {
            source: IconSource::Named(name.into()),
            ..IconRef::default()
        }
    }

    #[test]
    fn render_frame_builders_have_sensible_defaults() {
        let list = ListView::new("search", "Search");
        let retained = RenderFrame::retain(list.clone());
        assert_eq!(retained.nav, NavDirective::Retain);
        assert_eq!(retained.view, Some(View::List(list.clone())));
        let frame = RenderFrame::replace(list.clone());
        assert_eq!(frame.nav, NavDirective::Replace);
        assert_eq!(frame.view, Some(View::List(list)));
        assert_eq!(frame.toast, None);
        assert_eq!(frame.search_text, None);

        let toast = Toast {
            title: "Done".into(),
            message: Some("Saved".into()),
            style: ToastStyle::Success,
        };
        let frame = RenderFrame::push(DetailView::new("detail", "Detail"))
            .with_toast(toast.clone())
            .with_search_text("filter text");
        assert_eq!(frame.nav, NavDirective::Push);
        assert_eq!(
            frame.view,
            Some(View::Detail(DetailView::new("detail", "Detail")))
        );
        assert_eq!(frame.toast, Some(toast));
        assert_eq!(frame.search_text.as_deref(), Some("filter text"));

        assert_eq!(RenderFrame::pop().nav, NavDirective::Pop);
        assert_eq!(RenderFrame::pop().view, None);
        assert_eq!(RenderFrame::pop_to_root().nav, NavDirective::PopToRoot);
        assert_eq!(RenderFrame::close_overlay().nav, NavDirective::CloseOverlay);
        assert_eq!(RenderFrame::noop().nav, NavDirective::Noop);
        assert_eq!(RenderFrame::noop().view, None);
        assert_eq!(RenderFrame::noop().search_text, None);
    }

    #[test]
    fn list_view_builder_defaults_and_chaining() {
        let view = ListView::new("search", "Search");
        assert_eq!(view.id, "search");
        assert_eq!(view.title, "Search");
        assert_eq!(view.search_placeholder, None);
        assert!(!view.is_loading);
        assert!(!view.client_filtering);
        assert!(!view.has_more);
        assert_eq!(view.next_cursor, None);
        assert_eq!(view.filter_dropdown, None);
        assert!(!view.showing_detail);
        assert!(view.sections.is_empty());
        assert_eq!(view.empty_state, None);
        assert_eq!(view.root_actions, None);

        let filter = FilterDropdown {
            id: "type".into(),
            placeholder: Some("Filter".into()),
            value: Some("all".into()),
            options: vec![FilterOption {
                id: "all".into(),
                label: "All".into(),
            }],
        };
        let actions = ActionPanel::new().action(Action::pop("back", "Back"));
        let view = ListView::new("search", "Search")
            .placeholder("Search...")
            .loading(true)
            .showing_detail(true)
            .client_filtering(true)
            .pagination(true, Some("cursor-1".into()))
            .filter(filter.clone())
            .item(ListItem::new("first", "First"))
            .section(ListSection {
                title: Some("Second Section".into()),
                subtitle: None,
                items: Vec::new(),
            })
            .item(ListItem::new("second", "Second"))
            .empty_state(EmptyState {
                title: "Empty".into(),
                description: None,
                icon: None,
            })
            .root_actions(actions.clone());
        assert_eq!(view.search_placeholder.as_deref(), Some("Search..."));
        assert!(view.is_loading);
        assert!(view.showing_detail);
        assert!(view.client_filtering);
        assert!(view.has_more);
        assert_eq!(view.next_cursor.as_deref(), Some("cursor-1"));
        assert_eq!(view.filter_dropdown, Some(filter));
        assert_eq!(view.sections.len(), 2);
        assert_eq!(view.sections[0].title, None);
        assert_eq!(view.sections[0].items[0].id, "first");
        assert_eq!(view.sections[1].title.as_deref(), Some("Second Section"));
        assert_eq!(view.sections[1].items[0].id, "second");
        assert_eq!(
            view.empty_state,
            Some(EmptyState {
                title: "Empty".into(),
                description: None,
                icon: None,
            })
        );
        assert_eq!(view.root_actions, Some(actions));
    }

    #[test]
    fn list_item_builder_chains_fields() {
        let detail = DetailContent {
            markdown: Some("Details".into()),
            ..DetailContent::default()
        };
        let actions = ActionPanel::new().action(Action::pop("back", "Back"));
        let item = ListItem::new("id", "Title")
            .subtitle("Subtitle")
            .icon(icon("music"))
            .accessory(Accessory {
                text: Some("3:42".into()),
                ..Accessory::default()
            })
            .detail(detail.clone())
            .actions(actions.clone())
            .keywords(["one", "two"]);
        assert_eq!(item.id, "id");
        assert_eq!(item.title, "Title");
        assert_eq!(item.subtitle.as_deref(), Some("Subtitle"));
        assert_eq!(item.icon, Some(icon("music")));
        assert_eq!(item.accessories.len(), 1);
        assert_eq!(item.detail, Some(detail));
        assert_eq!(item.actions, Some(actions));
        assert_eq!(item.keywords, vec!["one".to_string(), "two".to_string()]);
    }

    #[test]
    fn grid_builders_have_sensible_defaults_and_chaining() {
        let view = GridView::new("grid", "Grid");
        assert_eq!(view.columns, 4);
        assert_eq!(view.aspect, GridAspect::Square);
        assert_eq!(view.fit, ImageFit::Cover);
        assert_eq!(view.search_placeholder, None);
        assert!(!view.is_loading);
        assert!(!view.client_filtering);
        assert!(!view.has_more);
        assert_eq!(view.next_cursor, None);
        assert!(!view.showing_detail);
        assert!(view.sections.is_empty());

        let item = GridItem::new("album", "Album", icon("album"))
            .subtitle("Artist")
            .badge(Accessory {
                tag: Some("New".into()),
                ..Accessory::default()
            })
            .detail(DetailContent::default())
            .actions(ActionPanel::new().action(Action::toggle_detail("detail", "Detail")))
            .keywords(["album", "music"]);
        assert_eq!(item.id, "album");
        assert_eq!(item.title, "Album");
        assert_eq!(item.image, icon("album"));
        assert_eq!(item.subtitle.as_deref(), Some("Artist"));
        assert_eq!(
            item.badge.as_ref().and_then(|badge| badge.tag.as_deref()),
            Some("New")
        );
        assert!(item.detail.is_some());
        assert!(item.actions.is_some());
        assert_eq!(
            item.keywords,
            vec!["album".to_string(), "music".to_string()]
        );

        let view = GridView::new("grid", "Grid")
            .columns(6)
            .aspect(GridAspect::Portrait2x3)
            .fit(ImageFit::Contain)
            .placeholder("Search albums")
            .loading(true)
            .showing_detail(true)
            .client_filtering(true)
            .pagination(true, Some("cursor-2".into()))
            .filter(FilterDropdown::default())
            .item(item.clone())
            .section(GridSection {
                title: Some("More".into()),
                subtitle: None,
                items: Vec::new(),
            })
            .item(GridItem::new("second", "Second", icon("album")))
            .empty_state(EmptyState::default())
            .root_actions(ActionPanel::new());
        assert_eq!(view.columns, 6);
        assert_eq!(view.aspect, GridAspect::Portrait2x3);
        assert_eq!(view.fit, ImageFit::Contain);
        assert_eq!(view.search_placeholder.as_deref(), Some("Search albums"));
        assert!(view.is_loading);
        assert!(view.showing_detail);
        assert!(view.client_filtering);
        assert!(view.has_more);
        assert_eq!(view.next_cursor.as_deref(), Some("cursor-2"));
        assert!(view.filter_dropdown.is_some());
        assert_eq!(view.sections.len(), 2);
        assert_eq!(view.sections[0].items, vec![item]);
        assert_eq!(view.sections[1].items[0].id, "second");
        assert!(view.empty_state.is_some());
        assert!(view.root_actions.is_some());
    }

    #[test]
    fn detail_view_builder_defaults_and_chaining() {
        let view = DetailView::new("detail", "Detail");
        assert_eq!(view.id, "detail");
        assert_eq!(view.title, "Detail");
        assert!(!view.is_loading);
        assert_eq!(view.content, DetailContent::default());
        assert_eq!(view.actions, None);

        let metadata = vec![
            MetadataItem::Label {
                title: "Album".into(),
                value: "Discovery".into(),
                tone: Tone::Accent,
            },
            MetadataItem::Separator,
        ];
        let actions = ActionPanel::new().action(Action::pop("back", "Back"));
        let view = DetailView::new("detail", "Detail")
            .loading(true)
            .markdown("# Title")
            .image(icon("cover"))
            .metadata(metadata.clone())
            .metadata(MetadataItem::Link {
                title: "Source".into(),
                text: "Open".into(),
                url: "https://example.invalid".into(),
            })
            .actions(actions.clone());
        assert!(view.is_loading);
        assert_eq!(view.content.markdown.as_deref(), Some("# Title"));
        assert_eq!(view.content.image, Some(icon("cover")));
        assert_eq!(view.content.metadata.len(), 3);
        assert_eq!(&view.content.metadata[..2], &metadata[..]);
        assert!(matches!(
            view.content.metadata[2],
            MetadataItem::Link { .. }
        ));
        assert_eq!(view.actions, Some(actions));
    }

    #[test]
    fn form_view_builder_defaults_and_chaining() {
        let view = FormView::new("form", "Form");
        assert_eq!(view.id, "form");
        assert_eq!(view.title, "Form");
        assert_eq!(view.submit_label, "Submit");
        assert!(!view.is_loading);
        assert!(view.fields.is_empty());
        assert_eq!(view.actions, None);

        let field = FormField {
            id: "name".into(),
            label: "Name".into(),
            kind: FormFieldKind::Text {
                value: "value".into(),
                placeholder: None,
            },
            ..FormField::default()
        };
        let actions = ActionPanel::new().action(Action::submit_form("save", "Save"));
        let view = FormView::new("form", "Form")
            .submit_label("Save")
            .loading(true)
            .field(field.clone())
            .actions(actions.clone());
        assert_eq!(view.submit_label, "Save");
        assert!(view.is_loading);
        assert_eq!(view.fields, vec![field]);
        assert_eq!(view.actions, Some(actions));
    }

    #[test]
    fn action_panel_and_action_builders() {
        let empty = ActionPanel::new();
        assert!(empty.sections.is_empty());

        let panel = ActionPanel::new()
            .action(Action::pop("back", "Back"))
            .section(ActionSection {
                title: Some("Open".into()),
                actions: Vec::new(),
            })
            .action(Action::open_uri("play", "Play", "spotify:track:1"));
        assert_eq!(panel.sections.len(), 2);
        assert_eq!(panel.sections[0].title, None);
        assert_eq!(panel.sections[0].actions[0].id, "back");
        assert_eq!(panel.sections[0].actions[0].confirm, None);
        assert_eq!(panel.sections[1].title.as_deref(), Some("Open"));
        assert_eq!(panel.sections[1].actions[0].id, "play");

        let dialog = ConfirmDialog {
            title: "Run callback".into(),
            message: Some("Proceed?".into()),
            confirm_label: "Run".into(),
            cancel_label: "Cancel".into(),
            destructive: true,
        };
        let callback = Action::callback("cb", "Callback", json!({"id": 1}))
            .icon(icon("star"))
            .shortcut("Ctrl+Enter")
            .tone(Tone::Accent)
            .confirm(dialog.clone());
        assert_eq!(callback.id, "cb");
        assert_eq!(callback.title, "Callback");
        assert_eq!(callback.icon, Some(icon("star")));
        assert_eq!(callback.shortcut.as_deref(), Some("Ctrl+Enter"));
        assert_eq!(callback.tone, Tone::Accent);
        assert_eq!(callback.confirm, Some(dialog));
        assert_eq!(
            callback.kind,
            ActionKind::Callback {
                payload: json!({"id": 1})
            }
        );

        assert_eq!(
            Action::open_uri("open", "Open", "https://example.invalid").kind,
            ActionKind::OpenUri {
                uri: "https://example.invalid".into()
            }
        );
        assert_eq!(
            Action::copy_text("copy", "Copy", "secret", true).kind,
            ActionKind::CopyText {
                text: "secret".into(),
                conceal: true
            }
        );
        assert_eq!(
            Action::paste_text("paste", "Paste", "text").kind,
            ActionKind::PasteText {
                text: "text".into()
            }
        );
        assert_eq!(Action::pop("pop", "Pop").kind, ActionKind::Pop);
        assert_eq!(
            Action::pop_to_root("root", "Root").kind,
            ActionKind::PopToRoot
        );
        assert_eq!(
            Action::toggle_detail("toggle", "Toggle").kind,
            ActionKind::ToggleDetail
        );
        assert_eq!(
            Action::submit_form("submit", "Submit").kind,
            ActionKind::SubmitForm
        );
    }

    #[test]
    fn status_bar_and_render_frame_builders() {
        let bar = StatusBar::new("Now Playing")
            .icon(icon("music"))
            .subtitle("Artist · 01:00 / 03:00")
            .badge(Accessory {
                text: Some("Playing".into()),
                tone: Tone::Success,
                ..Accessory::default()
            })
            .progress(0.33)
            .progress_per_sec(1.0 / 180.0)
            .activity(StatusActivity::Equalizer { active: true })
            .action(Action::callback("toggle", "Pause", json!({})).shortcut("Alt+1"));
        let frame = RenderFrame::noop().with_status_bar(bar.clone());
        assert_eq!(frame.status_bar, Some(StatusBarUpdate::Set(bar)));

        let cleared = RenderFrame::noop().clear_status_bar();
        assert_eq!(cleared.status_bar, Some(StatusBarUpdate::Clear));
    }
}
