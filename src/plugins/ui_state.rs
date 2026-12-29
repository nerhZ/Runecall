use std::borrow::Cow;
use std::collections::BTreeMap;

use nucleo_matcher::{Config, Matcher as NucleoMatcher, Utf32Str};
use runecall_plugin_proto::ui::{
    Action, ActionKind, ActionPanel, ConfirmDialog, FilterDropdown, FormField, FormFieldKind,
    GridItem, GridSection, ListItem, ListSection, NavDirective, RenderFrame, StatusActivity,
    StatusBar, StatusBarUpdate, Tone, View,
};
use serde_json::Value;

use crate::app::ScrollFades;

fn format_hms(secs: u64) -> String {
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes:02}:{seconds:02}")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginFrameEffect {
    pub exit_plugin_view: bool,
    pub close_overlay: bool,
    pub search_text: Option<String>,
    pub stationary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginListSlot {
    SectionHeader {
        section_index: usize,
        has_subtitle: bool,
    },
    Item {
        section_index: usize,
        item_index: usize,
        global_index: usize,
    },
    LoadMore,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginNavEntry {
    pub view: View,
    pub query: String,
    pub selected_index: usize,
    pub filter_id: Option<String>,
    pub showing_detail: bool,
    pub auto_loading: bool,
    pub auto_loading_query: Option<String>,
    cached_list_query: Option<String>,
    cached_list_slots: Vec<PluginListSlot>,
    cached_list_items: Vec<(usize, usize)>,
    pub form_values: BTreeMap<String, Value>,
    pub form_focus_index: usize,
    pub scroll_offset: f32,
    pub scroll_max: f32,
    pub scroll_measured: bool,
    pub scroll_fades: ScrollFades,
    pub split_detail_scroll_offset: f32,
    pub split_detail_scroll_max: f32,
    pub split_detail_scroll_measured: bool,
    pub split_detail_scroll_fades: ScrollFades,
    /// Whether keyboard focus sits in the split detail pane (Right arrow
    /// from the list, Left arrow returns) instead of the list itself.
    pub split_detail_focused: bool,
    pub detail_meta_focused: bool,
    pub detail_meta_scroll_offset: f32,
    pub detail_meta_scroll_max: f32,
    pub detail_meta_scroll_measured: bool,
    pub detail_meta_scroll_fades: ScrollFades,
}

pub const MIN_GRID_COLUMNS: u8 = 2;
pub const MAX_GRID_COLUMNS: u8 = 8;
pub const MAX_PLUGIN_NAV_DEPTH: usize = 16;

/// Clamp a plugin grid's requested column count to the range supported by the host UI and nav.
pub fn effective_grid_columns(columns: u8) -> usize {
    columns.clamp(MIN_GRID_COLUMNS, MAX_GRID_COLUMNS) as usize
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingPluginConfirm {
    pub view_id: String,
    pub item_id: String,
    pub action: Action,
    pub dialog: ConfirmDialog,
    pub focus_cancel: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PluginActionRow {
    pub section_title: Option<String>,
    pub action: Action,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginViewState {
    pub plugin_id: String,
    pub plugin_name: String,
    pub command_id: String,
    pub stack: Vec<PluginNavEntry>,
    pub toast: Option<runecall_plugin_proto::ui::Toast>,
    pub action_panel_open: bool,
    pub action_panel_index: usize,
    pub action_panel_scroll_fades: ScrollFades,
    /// Focus key to restore when the drawer closes (the control that held focus before it opened).
    pub action_panel_return_focus: Option<String>,
    pub pending_confirm: Option<PendingPluginConfirm>,
    pub loading: bool,
    /// True when loading comes from a retained frame rather than the mounted view.
    pub retained_loading: bool,
    pub pending_status_action_id: Option<String>,
    pub error: Option<String>,
    pub initial_query: Option<String>,
    pub session_id: u64,
    pub generation: u64,
    pub status_bar: Option<StatusBar>,
    pub status_bar_progress_offset: f32,
    pub status_bar_elapsed_offset_secs: f32,
    pub status_bar_end_notified: bool,
}

impl Default for PluginNavEntry {
    fn default() -> Self {
        new_entry(View::List(Default::default()))
    }
}

impl PluginNavEntry {
    pub fn view_id(&self) -> &str {
        view_id(&self.view)
    }

    pub fn client_filtering(&self) -> bool {
        match &self.view {
            View::List(view) => view.client_filtering,
            View::Grid(view) => view.client_filtering,
            View::Detail(_) | View::Form(_) => false,
        }
    }

    pub fn is_grid(&self) -> bool {
        matches!(self.view, View::Grid(_))
    }

    pub fn has_more(&self) -> bool {
        match &self.view {
            View::List(view) => view.has_more,
            View::Grid(view) => view.has_more,
            View::Detail(_) | View::Form(_) => false,
        }
    }

    pub fn next_cursor(&self) -> Option<String> {
        match &self.view {
            View::List(view) => view.next_cursor.clone(),
            View::Grid(view) => view.next_cursor.clone(),
            View::Detail(_) | View::Form(_) => None,
        }
    }

    pub fn filter_id(&self) -> Option<String> {
        self.filter_id.clone()
    }

    pub fn refresh_list_cache(&mut self) {
        let (slots, items) = build_list_cache(&self.view, &self.query);
        self.cached_list_slots = slots;
        self.cached_list_items = items;
        self.cached_list_query = Some(self.query.clone());
    }

    pub fn list_slots(&self) -> Cow<'_, [PluginListSlot]> {
        if self.cached_list_query.as_deref() == Some(self.query.as_str()) {
            Cow::Borrowed(&self.cached_list_slots)
        } else {
            Cow::Owned(build_list_cache(&self.view, &self.query).0)
        }
    }

    pub fn list_item_indices(&self) -> Cow<'_, [(usize, usize)]> {
        if self.cached_list_query.as_deref() == Some(self.query.as_str()) {
            Cow::Borrowed(&self.cached_list_items)
        } else {
            Cow::Owned(build_list_cache(&self.view, &self.query).1)
        }
    }
}

fn build_list_cache(view: &View, query: &str) -> (Vec<PluginListSlot>, Vec<(usize, usize)>) {
    let View::List(list) = view else {
        return (Vec::new(), Vec::new());
    };
    let filtering = list.client_filtering && !query.trim().is_empty();
    let mut matcher = filtering.then(TextMatcher::new);
    let mut slots = Vec::new();
    let mut items = Vec::new();
    for (section_index, section) in list.sections.iter().enumerate() {
        let has_title = section
            .title
            .as_deref()
            .is_some_and(|title| !title.trim().is_empty());
        let has_subtitle = section
            .subtitle
            .as_deref()
            .is_some_and(|subtitle| !subtitle.trim().is_empty());
        let mut header_slot_index = None;
        for (item_index, item) in section.items.iter().enumerate() {
            let matched = match matcher.as_mut() {
                Some(m) => list_item_matches(item, query, m),
                None => true,
            };
            if !matched {
                continue;
            }
            if has_title && header_slot_index.is_none() {
                header_slot_index = Some(slots.len());
                slots.push(PluginListSlot::SectionHeader {
                    section_index,
                    has_subtitle,
                });
            }
            let global_index = items.len();
            items.push((section_index, item_index));
            slots.push(PluginListSlot::Item {
                section_index,
                item_index,
                global_index,
            });
        }
    }
    if list.has_more && !items.is_empty() {
        slots.push(PluginListSlot::LoadMore);
    }
    (slots, items)
}

fn view_id(view: &View) -> &str {
    match view {
        View::List(view) => &view.id,
        View::Grid(view) => &view.id,
        View::Detail(view) => &view.id,
        View::Form(view) => &view.id,
    }
}

fn view_filter(view: &View) -> Option<&FilterDropdown> {
    match view {
        View::List(view) => view.filter_dropdown.as_ref(),
        View::Grid(view) => view.filter_dropdown.as_ref(),
        View::Detail(_) | View::Form(_) => None,
    }
}

fn view_showing_detail(view: &View) -> bool {
    match view {
        View::List(view) => view.showing_detail,
        View::Grid(view) => view.showing_detail,
        View::Detail(_) | View::Form(_) => false,
    }
}

fn view_is_loading(view: &View) -> bool {
    match view {
        View::List(view) => view.is_loading,
        View::Grid(view) => view.is_loading,
        View::Detail(view) => view.is_loading,
        View::Form(view) => view.is_loading,
    }
}

fn init_form_values(view: &View) -> BTreeMap<String, Value> {
    let View::Form(form) = view else {
        return BTreeMap::new();
    };
    let mut values = BTreeMap::new();
    for field in &form.fields {
        let value = match &field.kind {
            FormFieldKind::Text { value, .. }
            | FormFieldKind::Password { value, .. }
            | FormFieldKind::TextArea { value, .. } => Value::String(value.clone()),
            FormFieldKind::Checkbox { value, .. } => Value::Bool(*value),
            FormFieldKind::Dropdown { value, options } => Value::String(
                value
                    .clone()
                    .or_else(|| options.first().map(|option| option.id.clone()))
                    .unwrap_or_default(),
            ),
        };
        values.insert(field.id.clone(), value);
    }
    values
}

fn new_entry(view: View) -> PluginNavEntry {
    let filter_id = view_filter(&view).and_then(|filter| filter.value.clone());
    let form_values = init_form_values(&view);
    let showing_detail = view_showing_detail(&view);
    let mut entry = PluginNavEntry {
        view,
        query: String::new(),
        selected_index: 0,
        filter_id,
        showing_detail,
        auto_loading: false,
        auto_loading_query: None,
        cached_list_query: None,
        cached_list_slots: Vec::new(),
        cached_list_items: Vec::new(),
        form_values,
        form_focus_index: 0,
        scroll_offset: 0.0,
        scroll_max: 0.0,
        scroll_measured: false,
        scroll_fades: ScrollFades::default(),
        split_detail_scroll_offset: 0.0,
        split_detail_scroll_max: 0.0,
        split_detail_scroll_measured: false,
        split_detail_scroll_fades: ScrollFades::default(),
        split_detail_focused: false,
        detail_meta_focused: false,
        detail_meta_scroll_offset: 0.0,
        detail_meta_scroll_max: 0.0,
        detail_meta_scroll_measured: false,
        detail_meta_scroll_fades: ScrollFades::default(),
    };
    entry.refresh_list_cache();
    entry
}

fn lower_for_match(text: &str) -> Cow<'_, str> {
    if text.is_ascii() {
        let mut lowered = text.to_owned();
        lowered.make_ascii_lowercase();
        Cow::Owned(lowered)
    } else {
        Cow::Owned(text.to_lowercase())
    }
}

struct TextMatcher {
    matcher: NucleoMatcher,
    hay_buf: Vec<char>,
    needle_buf: Vec<char>,
}

impl TextMatcher {
    fn new() -> Self {
        Self {
            matcher: NucleoMatcher::new(Config::DEFAULT),
            hay_buf: Vec::new(),
            needle_buf: Vec::new(),
        }
    }

    fn fuzzy(&mut self, haystack: &str, needle_lower: &str) -> bool {
        if needle_lower.is_empty() {
            return true;
        }
        let hay = lower_for_match(haystack);
        self.hay_buf.clear();
        self.needle_buf.clear();
        let hay_utf = Utf32Str::new(&hay, &mut self.hay_buf);
        let needle_utf = Utf32Str::new(needle_lower, &mut self.needle_buf);
        self.matcher.fuzzy_match(hay_utf, needle_utf).is_some()
    }

    fn matches_fields(&mut self, fields: &[&str], query: &str) -> bool {
        let query = query.trim();
        if query.is_empty() {
            return true;
        }
        let needle_lower = lower_for_match(query);
        needle_lower
            .split_whitespace()
            .all(|token| fields.iter().any(|field| self.fuzzy(field, token)))
    }
}

fn list_item_matches(item: &ListItem, query: &str, matcher: &mut TextMatcher) -> bool {
    let mut fields: Vec<&str> = vec![&item.title];
    if let Some(subtitle) = &item.subtitle {
        fields.push(subtitle);
    }
    fields.extend(item.keywords.iter().map(String::as_str));
    matcher.matches_fields(&fields, query)
}

fn grid_item_matches(item: &GridItem, query: &str, matcher: &mut TextMatcher) -> bool {
    let mut fields: Vec<&str> = vec![&item.title];
    if let Some(subtitle) = &item.subtitle {
        fields.push(subtitle);
    }
    fields.extend(item.keywords.iter().map(String::as_str));
    matcher.matches_fields(&fields, query)
}

fn form_value_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

impl PluginViewState {
    pub fn new(
        plugin_id: impl Into<String>,
        plugin_name: impl Into<String>,
        command_id: impl Into<String>,
    ) -> Self {
        Self {
            plugin_id: plugin_id.into(),
            plugin_name: plugin_name.into(),
            command_id: command_id.into(),
            stack: Vec::new(),
            toast: None,
            action_panel_open: false,
            action_panel_index: 0,
            action_panel_scroll_fades: ScrollFades::default(),
            action_panel_return_focus: None,
            pending_confirm: None,
            loading: true,
            retained_loading: false,
            pending_status_action_id: None,
            error: None,
            initial_query: None,
            session_id: 0,
            generation: 0,
            status_bar: None,
            status_bar_progress_offset: 0.0,
            status_bar_elapsed_offset_secs: 0.0,
            status_bar_end_notified: false,
        }
    }

    pub fn status_bar_elapsed_past_end(&self) -> bool {
        let Some(bar) = &self.status_bar else {
            return false;
        };
        if self.status_bar_end_notified {
            return false;
        }
        let Some(rate) = bar.progress_per_sec else {
            return false;
        };
        if rate <= 0.0 {
            return false;
        }
        let (Some(elapsed_base), Some(total)) = (bar.elapsed_secs, bar.total_secs) else {
            return false;
        };
        if total == 0 {
            return false;
        }
        (elapsed_base as f32 + self.status_bar_elapsed_offset_secs) >= (total as f32 + 1.0)
    }

    pub fn status_bar_needs_ticker(&self, reduced_motion: bool) -> bool {
        if !reduced_motion
            && (self.loading
                || self.top().is_some_and(|entry| entry.auto_loading)
                || self.pending_status_action_id.is_some())
        {
            return true;
        }
        let Some(bar) = &self.status_bar else {
            return false;
        };
        let rate_active = bar.progress_per_sec.is_some_and(|rate| rate > 0.0);
        (!reduced_motion
            && matches!(
                bar.activity,
                Some(StatusActivity::Equalizer { active: true })
            ))
            || (rate_active && (bar.progress.is_some() || bar.elapsed_secs.is_some()))
    }

    pub fn effective_status_progress(&self) -> Option<f32> {
        let bar = self.status_bar.as_ref()?;
        bar.progress
            .map(|progress| (progress + self.status_bar_progress_offset).clamp(0.0, 1.0))
    }

    pub fn effective_status_time_label(&self) -> Option<String> {
        let bar = self.status_bar.as_ref()?;
        let elapsed_base = bar.elapsed_secs?;
        let mut elapsed = elapsed_base
            .saturating_add(self.status_bar_elapsed_offset_secs.max(0.0).floor() as u64);
        if let Some(total) = bar.total_secs {
            elapsed = elapsed.min(total);
            Some(format!("{} / {}", format_hms(elapsed), format_hms(total)))
        } else {
            Some(format_hms(elapsed))
        }
    }

    pub fn top(&self) -> Option<&PluginNavEntry> {
        self.stack.last()
    }

    pub fn top_mut(&mut self) -> Option<&mut PluginNavEntry> {
        self.stack.last_mut()
    }

    pub fn active_view_id(&self) -> Option<&str> {
        self.stack.last().map(PluginNavEntry::view_id)
    }

    pub(crate) fn refresh_loading_from_top(&mut self) {
        self.retained_loading = false;
        self.loading = self.top().is_some_and(|entry| view_is_loading(&entry.view));
    }

    pub fn selected_item_id(&self) -> String {
        if self.selected_is_load_more() {
            return String::new();
        }
        if let Some(item) = self.selected_list_item() {
            return item.id;
        }
        if let Some(item) = self.selected_grid_item() {
            return item.id;
        }
        String::new()
    }

    pub fn apply_frame(&mut self, frame: RenderFrame) -> PluginFrameEffect {
        let retain = matches!(frame.nav, NavDirective::Retain);
        let was_retained_loading = self.retained_loading;
        self.retained_loading = false;
        let mut effect = PluginFrameEffect {
            search_text: frame.search_text.clone(),
            ..PluginFrameEffect::default()
        };
        self.toast = frame.toast;
        self.pending_status_action_id = None;
        self.error = None;
        if let Some(update) = frame.status_bar {
            match update {
                StatusBarUpdate::Set(bar) => {
                    self.status_bar = Some(bar);
                    self.status_bar_progress_offset = 0.0;
                    self.status_bar_elapsed_offset_secs = 0.0;
                    self.status_bar_end_notified = false;
                }
                StatusBarUpdate::Clear => {
                    self.status_bar = None;
                    self.status_bar_progress_offset = 0.0;
                    self.status_bar_elapsed_offset_secs = 0.0;
                    self.status_bar_end_notified = false;
                }
            }
        }
        let search_text = frame.search_text.clone();
        let mut suppress_search_text = false;
        match frame.nav {
            NavDirective::Noop => {
                if was_retained_loading {
                    self.retained_loading = true;
                    effect.stationary = true;
                    return effect;
                }
                self.loading = self
                    .stack
                    .last()
                    .is_some_and(|entry| view_is_loading(&entry.view));
                if !self.loading
                    && let Some(entry) = self.stack.last_mut()
                {
                    entry.auto_loading = false;
                    entry.auto_loading_query = None;
                }
            }
            NavDirective::Replace | NavDirective::Retain => {
                let Some(view) = frame.view else {
                    self.loading = false;
                    effect.stationary = retain;
                    return effect;
                };
                self.loading = view_is_loading(&view);
                let same_id = self
                    .stack
                    .last()
                    .is_some_and(|entry| view_id(&entry.view) == view_id(&view));
                if retain && same_id {
                    effect.stationary = true;
                    if self.loading {
                        self.retained_loading = true;
                        return effect;
                    }
                }
                if let Some(entry) = self.stack.last_mut() {
                    let selected = entry.selected_index;
                    let showing_detail = entry.showing_detail;
                    let filter_id = entry.filter_id.clone();
                    let scroll_offset = entry.scroll_offset;
                    let scroll_max = entry.scroll_max;
                    let scroll_measured = entry.scroll_measured;
                    let scroll_fades = entry.scroll_fades;
                    let split_detail_scroll_offset = entry.split_detail_scroll_offset;
                    let split_detail_scroll_max = entry.split_detail_scroll_max;
                    let split_detail_scroll_measured = entry.split_detail_scroll_measured;
                    let split_detail_scroll_fades = entry.split_detail_scroll_fades;
                    let split_detail_focused = entry.split_detail_focused;
                    let detail_meta_focused = entry.detail_meta_focused;
                    let detail_meta_scroll_offset = entry.detail_meta_scroll_offset;
                    let detail_meta_scroll_max = entry.detail_meta_scroll_max;
                    let detail_meta_scroll_measured = entry.detail_meta_scroll_measured;
                    let detail_meta_scroll_fades = entry.detail_meta_scroll_fades;
                    let old_form_values = entry.form_values.clone();
                    let is_same_form =
                        matches!((&entry.view, &view), (View::Form(_), View::Form(_)));
                    let new_query = search_text.clone().unwrap_or_else(|| entry.query.clone());
                    entry.view = view;
                    if same_id {
                        entry.selected_index = selected;
                        entry.showing_detail = showing_detail;
                        entry.filter_id = filter_id;
                        entry.scroll_offset = scroll_offset;
                        entry.scroll_max = scroll_max;
                        entry.scroll_measured = scroll_measured;
                        entry.scroll_fades = scroll_fades;
                        entry.split_detail_scroll_offset = split_detail_scroll_offset;
                        entry.split_detail_scroll_max = split_detail_scroll_max;
                        entry.split_detail_scroll_measured = split_detail_scroll_measured;
                        entry.split_detail_scroll_fades = split_detail_scroll_fades;
                        entry.split_detail_focused = split_detail_focused;
                        entry.detail_meta_focused = detail_meta_focused;
                        entry.detail_meta_scroll_offset = detail_meta_scroll_offset;
                        entry.detail_meta_scroll_max = detail_meta_scroll_max;
                        entry.detail_meta_scroll_measured = detail_meta_scroll_measured;
                        entry.detail_meta_scroll_fades = detail_meta_scroll_fades;
                        if is_same_form {
                            let initial_values = init_form_values(&entry.view);
                            entry.form_values = old_form_values;
                            if let View::Form(form) = &mut entry.view {
                                for field in &mut form.fields {
                                    if let Some(value) = entry.form_values.get(&field.id) {
                                        apply_value_to_field(field, value);
                                    } else if let Some(initial) = initial_values.get(&field.id) {
                                        entry.form_values.insert(field.id.clone(), initial.clone());
                                    }
                                }
                            }
                        } else {
                            entry.form_values = init_form_values(&entry.view);
                        }
                    } else {
                        entry.query = String::new();
                        entry.selected_index = 0;
                        entry.showing_detail = view_showing_detail(&entry.view);
                        entry.filter_id =
                            view_filter(&entry.view).and_then(|filter| filter.value.clone());
                        entry.form_values = init_form_values(&entry.view);
                        entry.form_focus_index = 0;
                        entry.scroll_offset = 0.0;
                        entry.scroll_max = 0.0;
                        entry.scroll_measured = false;
                        entry.scroll_fades = ScrollFades::default();
                        entry.split_detail_scroll_offset = 0.0;
                        entry.split_detail_scroll_max = 0.0;
                        entry.split_detail_scroll_measured = false;
                        entry.split_detail_scroll_fades = ScrollFades::default();
                        entry.split_detail_focused = false;
                        entry.detail_meta_focused = false;
                        entry.detail_meta_scroll_offset = 0.0;
                        entry.detail_meta_scroll_max = 0.0;
                        entry.detail_meta_scroll_measured = false;
                        entry.detail_meta_scroll_fades = ScrollFades::default();
                    }
                    let was_auto_loading = entry.auto_loading;
                    if same_id && was_auto_loading && !(retain && was_retained_loading) {
                        suppress_search_text = true;
                    } else if search_text.is_some() {
                        entry.query = new_query;
                    }
                    entry.auto_loading = false;
                    entry.auto_loading_query = None;
                    entry.refresh_list_cache();
                    self.initial_query = None;
                } else {
                    let mut entry = new_entry(view);
                    if let Some(text) = &search_text {
                        entry.query = text.clone();
                        self.initial_query = None;
                    } else if let Some(init) = self.initial_query.take() {
                        entry.query = init;
                    }
                    entry.refresh_list_cache();
                    self.stack.push(entry);
                }
                self.reset_transient_overlays();
                self.clamp_selection();
            }
            NavDirective::Push => {
                if let Some(view) = frame.view {
                    self.loading = view_is_loading(&view);
                    let was_empty = self.stack.is_empty();
                    let duplicate_top = self
                        .stack
                        .last()
                        .is_some_and(|entry| view_id(&entry.view) == view_id(&view));
                    if duplicate_top || self.stack.len() >= MAX_PLUGIN_NAV_DEPTH {
                        if let Some(entry) = self.stack.last_mut() {
                            entry.view = view;
                            if let Some(text) = &search_text {
                                entry.query = text.clone();
                            }
                            entry.auto_loading = false;
                            entry.auto_loading_query = None;
                            entry.form_values = init_form_values(&entry.view);
                            entry.refresh_list_cache();
                        }
                        self.initial_query = None;
                        self.reset_transient_overlays();
                        self.clamp_selection();
                    } else {
                        let mut entry = new_entry(view);
                        if let Some(text) = &search_text {
                            entry.query = text.clone();
                            self.initial_query = None;
                        } else if was_empty {
                            if let Some(init) = self.initial_query.take() {
                                entry.query = init;
                            }
                        } else {
                            self.initial_query = None;
                        }
                        entry.refresh_list_cache();
                        self.stack.push(entry);
                        self.reset_transient_overlays();
                    }
                }
            }
            NavDirective::Pop => {
                self.stack.pop();
                self.initial_query = None;
                self.loading = self
                    .stack
                    .last()
                    .is_some_and(|entry| view_is_loading(&entry.view));
                self.reset_transient_overlays();
                if self.stack.is_empty() {
                    effect.exit_plugin_view = true;
                } else {
                    self.clamp_selection();
                }
            }
            NavDirective::PopToRoot => {
                self.stack.truncate(1);
                self.initial_query = None;
                self.loading = self
                    .stack
                    .last()
                    .is_some_and(|entry| view_is_loading(&entry.view));
                self.reset_transient_overlays();
                self.clamp_selection();
            }
            NavDirective::CloseOverlay => {
                self.initial_query = None;
                self.loading = false;
                self.reset_transient_overlays();
                effect.close_overlay = true;
            }
        }
        if !suppress_search_text
            && let Some(text) = &search_text
            && let Some(entry) = self.stack.last_mut()
        {
            entry.query = text.clone();
            entry.refresh_list_cache();
        }
        self.clamp_selection();
        effect
    }

    fn reset_transient_overlays(&mut self) {
        self.action_panel_open = false;
        self.action_panel_index = 0;
        self.action_panel_scroll_fades = ScrollFades::default();
        self.action_panel_return_focus = None;
        self.pending_confirm = None;
    }

    fn clamp_selection(&mut self) {
        let count = self.current_item_count();
        let Some(entry) = self.stack.last_mut() else {
            return;
        };
        if count == 0 {
            entry.selected_index = 0;
        } else {
            entry.selected_index = entry.selected_index.min(count - 1);
        }
        if let View::Form(form) = &entry.view
            && !form.fields.is_empty()
        {
            entry.form_focus_index = entry.form_focus_index.min(form.fields.len() - 1);
        }
    }

    pub fn current_item_count(&self) -> usize {
        let Some(entry) = self.stack.last() else {
            return 0;
        };
        match &entry.view {
            View::List(view) => {
                let count = entry.list_item_indices().len();
                count + usize::from(view.has_more)
            }
            View::Grid(view) => {
                let count: usize = self
                    .filtered_grid_items()
                    .iter()
                    .map(|section| section.items.len())
                    .sum();
                count + usize::from(view.has_more)
            }
            View::Detail(_) | View::Form(_) => 0,
        }
    }

    pub fn selected_is_load_more(&self) -> bool {
        let Some(entry) = self.stack.last() else {
            return false;
        };
        let (has_more, item_count) = match &entry.view {
            View::List(view) => (view.has_more, entry.list_item_indices().len()),
            View::Grid(view) => (
                view.has_more,
                self.filtered_grid_items()
                    .iter()
                    .map(|section| section.items.len())
                    .sum::<usize>(),
            ),
            View::Detail(_) | View::Form(_) => (false, 0),
        };
        has_more && item_count > 0 && entry.selected_index == item_count
            || (has_more && item_count == 0 && entry.selected_index == 0)
    }

    pub fn filtered_list_items(&self) -> Vec<ListSection> {
        let Some(entry) = self.stack.last() else {
            return Vec::new();
        };
        let View::List(view) = &entry.view else {
            return Vec::new();
        };
        if !view.client_filtering || entry.query.trim().is_empty() {
            return view.sections.clone();
        }
        let mut matcher = TextMatcher::new();
        let mut sections = Vec::new();
        for section in &view.sections {
            let items: Vec<ListItem> = section
                .items
                .iter()
                .filter(|item| list_item_matches(item, &entry.query, &mut matcher))
                .cloned()
                .collect();
            if !items.is_empty() {
                sections.push(ListSection {
                    title: section.title.clone(),
                    subtitle: section.subtitle.clone(),
                    items,
                });
            }
        }
        sections
    }

    pub fn filtered_grid_items(&self) -> Vec<GridSection> {
        let Some(entry) = self.stack.last() else {
            return Vec::new();
        };
        let View::Grid(view) = &entry.view else {
            return Vec::new();
        };
        if !view.client_filtering || entry.query.trim().is_empty() {
            return view.sections.clone();
        }
        let mut matcher = TextMatcher::new();
        let mut sections = Vec::new();
        for section in &view.sections {
            let items: Vec<GridItem> = section
                .items
                .iter()
                .filter(|item| grid_item_matches(item, &entry.query, &mut matcher))
                .cloned()
                .collect();
            if !items.is_empty() {
                sections.push(GridSection {
                    title: section.title.clone(),
                    subtitle: section.subtitle.clone(),
                    items,
                });
            }
        }
        sections
    }

    pub fn move_grid_selection(&mut self, delta_row: isize, delta_col: isize) {
        let Some(entry) = self.stack.last() else {
            return;
        };
        let View::Grid(view) = &entry.view else {
            return;
        };
        let columns = effective_grid_columns(view.columns);
        let sections = self.filtered_grid_items();
        let mut visual_rows: Vec<(usize, usize)> = Vec::new();
        let mut offset = 0usize;
        for section in &sections {
            let mut rem = section.items.len();
            while rem > 0 {
                let take = rem.min(columns);
                visual_rows.push((offset, take));
                offset += take;
                rem -= take;
            }
        }
        if view.has_more {
            visual_rows.push((offset, 1));
            offset += 1;
        }
        if visual_rows.is_empty() || offset == 0 {
            return;
        }
        let current = entry.selected_index.min(offset - 1);
        let (mut r, mut c) = visual_rows
            .iter()
            .enumerate()
            .find_map(|(row_idx, &(start, len))| {
                (current >= start && current < start + len).then_some((row_idx, current - start))
            })
            .unwrap_or((0, 0));
        if delta_row != 0 {
            r = (r as isize + delta_row).clamp(0, visual_rows.len() as isize - 1) as usize;
            c = c.min(visual_rows[r].1 - 1);
        }
        if delta_col > 0 {
            for _ in 0..delta_col.unsigned_abs() {
                if c + 1 < visual_rows[r].1 {
                    c += 1;
                } else if r + 1 < visual_rows.len() {
                    r += 1;
                    c = 0;
                }
            }
        } else if delta_col < 0 {
            for _ in 0..delta_col.unsigned_abs() {
                if c > 0 {
                    c -= 1;
                } else if r > 0 {
                    r -= 1;
                    c = visual_rows[r].1 - 1;
                }
            }
        }
        let next = visual_rows[r].0 + c;
        if let Some(entry) = self.stack.last_mut() {
            entry.selected_index = next;
        }
    }

    pub fn move_vertical_selection(&mut self, delta: isize) {
        let count = self.current_item_count();
        if count == 0 {
            return;
        }
        if let Some(entry) = self.stack.last_mut() {
            let current = entry.selected_index.min(count - 1) as isize;
            let next = (current + delta).clamp(0, count as isize - 1) as usize;
            entry.selected_index = next;
        }
    }

    pub fn jump_section_selection(&mut self, delta: isize) {
        if delta == 0 {
            return;
        }
        let Some(entry) = self.stack.last() else {
            return;
        };
        let mut starts = Vec::new();
        let mut offset = 0usize;
        match &entry.view {
            View::List(_) => {
                for section in self.filtered_list_items() {
                    if !section.items.is_empty() {
                        starts.push(offset);
                        offset += section.items.len();
                    }
                }
            }
            View::Grid(_) => {
                for section in self.filtered_grid_items() {
                    if !section.items.is_empty() {
                        starts.push(offset);
                        offset += section.items.len();
                    }
                }
            }
            View::Detail(_) | View::Form(_) => return,
        }
        if starts.is_empty() {
            return;
        }
        let current = entry.selected_index;
        let cur_section = starts
            .iter()
            .rposition(|&start| start <= current)
            .unwrap_or(0);
        let target = if delta > 0 {
            if cur_section + 1 < starts.len() {
                starts[cur_section + 1]
            } else {
                return;
            }
        } else {
            starts[cur_section.saturating_sub(1)]
        };
        if let Some(entry) = self.stack.last_mut() {
            entry.selected_index = target;
        }
    }

    pub fn selected_list_item(&self) -> Option<ListItem> {
        let entry = self.stack.last()?;
        let View::List(view) = &entry.view else {
            return None;
        };
        let indices = entry.list_item_indices();
        let &(section_index, item_index) = indices.get(entry.selected_index)?;
        view.sections
            .get(section_index)
            .and_then(|section| section.items.get(item_index))
            .cloned()
    }

    pub fn selected_grid_item(&self) -> Option<GridItem> {
        let entry = self.stack.last()?;
        let View::Grid(_) = &entry.view else {
            return None;
        };
        let sections = self.filtered_grid_items();
        let mut index = entry.selected_index;
        for section in &sections {
            if index < section.items.len() {
                return Some(section.items[index].clone());
            }
            index -= section.items.len();
        }
        None
    }

    pub fn root_action_panel(&self) -> Option<ActionPanel> {
        let entry = self.stack.last()?;
        match &entry.view {
            View::List(view) => view.root_actions.clone(),
            View::Grid(view) => view.root_actions.clone(),
            View::Detail(view) => view.actions.clone(),
            View::Form(view) => view.actions.clone(),
        }
    }

    pub fn active_action_panel(&self) -> Option<ActionPanel> {
        if self.selected_is_load_more() {
            return None;
        }
        if let Some(item) = self.selected_list_item() {
            if let Some(actions) = item.actions {
                return Some(actions);
            }
        } else if let Some(item) = self.selected_grid_item()
            && let Some(actions) = item.actions
        {
            return Some(actions);
        }
        self.root_action_panel()
    }

    pub fn flattened_actions(&self) -> Vec<PluginActionRow> {
        let Some(panel) = self.active_action_panel() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for section in panel.sections {
            let title = section.title;
            for action in section.actions {
                rows.push(PluginActionRow {
                    section_title: title.clone(),
                    action,
                });
            }
        }
        rows
    }

    pub fn primary_action(&self) -> Option<Action> {
        if self.selected_is_load_more() {
            return None;
        }
        self.active_action_panel()?
            .sections
            .into_iter()
            .flat_map(|section| section.actions)
            .next()
    }

    pub fn secondary_action(&self) -> Option<Action> {
        let entry = self.stack.last()?;
        if let View::Form(form) = &entry.view {
            return Some(Action {
                id: "plugin-form-submit".to_owned(),
                title: form.submit_label.clone(),
                icon: None,
                shortcut: None,
                footer_hint: false,
                tone: Tone::Neutral,
                confirm: None,
                kind: ActionKind::SubmitForm,
            });
        }
        self.active_action_panel()?
            .sections
            .into_iter()
            .flat_map(|section| section.actions)
            .nth(1)
    }

    pub fn gate_action(&mut self, item_id: &str, action: &Action) -> bool {
        let Some(dialog) = action.confirm.clone() else {
            return false;
        };
        let view_id = self
            .stack
            .last()
            .map(|entry| view_id(&entry.view).to_owned())
            .unwrap_or_default();
        self.pending_confirm = Some(PendingPluginConfirm {
            view_id,
            item_id: item_id.to_owned(),
            action: action.clone(),
            dialog,
            focus_cancel: false,
        });
        true
    }

    pub fn set_form_value(&mut self, field_id: &str, value: Value) {
        let Some(entry) = self.stack.last_mut() else {
            return;
        };
        entry.form_values.insert(field_id.to_owned(), value.clone());
        if let View::Form(form) = &mut entry.view
            && let Some(field) = form.fields.iter_mut().find(|field| field.id == field_id)
        {
            apply_value_to_field(field, &value);
            field.error = None;
        }
    }

    pub fn toggle_form_checkbox(&mut self, field_id: &str) {
        let Some(entry) = self.stack.last() else {
            return;
        };
        let current = entry
            .form_values
            .get(field_id)
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.set_form_value(field_id, Value::Bool(!current));
    }

    pub fn cycle_form_dropdown(&mut self, field_id: &str, delta: isize) {
        let Some(entry) = self.stack.last() else {
            return;
        };
        let View::Form(form) = &entry.view else {
            return;
        };
        let Some(field) = form.fields.iter().find(|field| field.id == field_id) else {
            return;
        };
        let FormFieldKind::Dropdown { options, .. } = &field.kind else {
            return;
        };
        if options.is_empty() {
            return;
        }
        let current = entry
            .form_values
            .get(field_id)
            .and_then(Value::as_str)
            .unwrap_or_default();
        let position = options
            .iter()
            .position(|option| option.id == current)
            .unwrap_or(0) as isize;
        let next = (position + delta).rem_euclid(options.len() as isize) as usize;
        self.set_form_value(field_id, Value::String(options[next].id.clone()));
    }

    pub fn validate_form(&mut self) -> Result<BTreeMap<String, Value>, usize> {
        let Some(entry) = self.stack.last_mut() else {
            return Err(0);
        };
        let View::Form(form) = &mut entry.view else {
            return Ok(BTreeMap::new());
        };
        let values = entry.form_values.clone();
        let mut first_error = None;
        for (index, field) in form.fields.iter_mut().enumerate() {
            field.error = validation_error(field, &values);
            if field.error.is_some() && first_error.is_none() {
                first_error = Some(index);
            }
        }
        if let Some(index) = first_error {
            entry.form_focus_index = index;
            Err(index)
        } else {
            Ok(values)
        }
    }
}

fn apply_value_to_field(field: &mut FormField, value: &Value) {
    match &mut field.kind {
        FormFieldKind::Text { value: current, .. }
        | FormFieldKind::Password { value: current, .. }
        | FormFieldKind::TextArea { value: current, .. } => {
            *current = form_value_string(Some(value));
        }
        FormFieldKind::Checkbox { value: current, .. } => {
            *current = value.as_bool().unwrap_or(false);
        }
        FormFieldKind::Dropdown { value: current, .. } => {
            let text = form_value_string(Some(value));
            *current = (!text.is_empty()).then_some(text);
        }
    }
}

fn validation_error(field: &FormField, values: &BTreeMap<String, Value>) -> Option<String> {
    if !field.required {
        return None;
    }
    let value = values.get(&field.id);
    let missing = match &field.kind {
        FormFieldKind::Text { .. }
        | FormFieldKind::Password { .. }
        | FormFieldKind::TextArea { .. } => form_value_string(value).trim().is_empty(),
        FormFieldKind::Dropdown { .. } => form_value_string(value).trim().is_empty(),
        FormFieldKind::Checkbox { .. } => !value.and_then(Value::as_bool).unwrap_or(false),
    };
    if !missing {
        return None;
    }
    Some(match &field.kind {
        FormFieldKind::Text { .. }
        | FormFieldKind::Password { .. }
        | FormFieldKind::TextArea { .. } => "This field is required".to_owned(),
        FormFieldKind::Dropdown { .. } => "Please select an option".to_owned(),
        FormFieldKind::Checkbox { .. } => "Please check this box".to_owned(),
    })
}

#[cfg(test)]
mod tests {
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
        state.stack[0].scroll_offset = 42.0;
        state.stack[0].scroll_max = 100.0;
        state.stack[0].scroll_measured = true;
        state.stack[0].scroll_fades = ScrollFades {
            top: true,
            bottom: false,
        };
        state.apply_frame(frame_with_view(View::List(list_view(
            "root",
            "Root Reloaded",
            &[("a", "Alpha")],
        ))));
        let entry = state.top().unwrap();
        assert_eq!(entry.selected_index, 0);
        assert!(entry.showing_detail);
        assert_eq!(entry.scroll_offset, 42.0);
        assert_eq!(entry.scroll_max, 100.0);
        assert!(entry.scroll_measured);
        assert!(entry.scroll_fades.top);

        state.apply_frame(frame_with_view(View::List(list_view(
            "other",
            "Other",
            &[("x", "X"), ("y", "Y")],
        ))));
        let entry = state.top().unwrap();
        assert_eq!(entry.selected_index, 0);
        assert!(!entry.showing_detail);
        assert_eq!(entry.scroll_offset, 0.0);
        assert!(!entry.scroll_measured);
        assert!(!entry.scroll_fades.top);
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
            entry.scroll_offset = 42.0;
            entry.scroll_max = 100.0;
            entry.scroll_measured = true;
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
        assert_eq!(entry.scroll_offset, 42.0);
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
        assert_eq!(entry.scroll_offset, 42.0);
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
}
