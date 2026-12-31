use std::borrow::Cow;
use std::collections::BTreeMap;

use nucleo_matcher::{Config, Matcher as NucleoMatcher, Utf32Str};
use rune::TextEdit;
#[cfg(test)]
use runecall_plugin_proto::ui::ListSection;
use runecall_plugin_proto::ui::{
    Action, ActionKind, ActionPanel, ConfirmDialog, FilterDropdown, FormField, FormFieldKind,
    GridItem, ListItem, NavDirective, RenderFrame, StatusActivity, StatusBar, StatusBarUpdate,
    Tone, View,
};
use serde_json::Value;

use crate::app::{ContextMenuState, ScrollFades, ScrollMetrics};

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
    cached_grid_query: Option<String>,
    cached_grid_items: Vec<(usize, usize)>,
    cached_grid_sections: Vec<(usize, usize, usize)>,
    pub form_values: BTreeMap<String, Value>,
    pub form_focus_index: usize,
    pub scroll: ScrollMetrics,
    pub split_detail_scroll: ScrollMetrics,
    pub split_detail_focused: bool,
    pub detail_meta_focused: bool,
    pub detail_meta_scroll: ScrollMetrics,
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
    pub context_menu: Option<ContextMenuState>,
    pub context_menu_scroll_fades: ScrollFades,
    /// Focus key to restore when the floating context menu closes.
    pub context_menu_return_focus: Option<String>,
    pub pending_confirm: Option<PendingPluginConfirm>,
    pub loading: bool,
    /// True when loading comes from a retained frame rather than the mounted view.
    pub retained_loading: bool,
    /// Generation of an in-flight `event.reopened` (or dead-session `command.open` fallback).
    /// When a `Replace` or `PopToRoot` (with a view) frame arrives for this generation, the
    /// retained stack is cleared before applying it so navigation never keeps stale entries.
    pub pending_reopen_generation: Option<u64>,
    /// Timestamp when this view was stashed in `retained_views`, used to advance an active
    /// status bar's `progress_per_sec` offset across the hidden interval on reopen.
    pub retained_at: Option<std::time::Instant>,
    pub pending_status_action_id: Option<String>,
    pub error: Option<String>,
    pub initial_query: Option<String>,
    pub session_id: u64,
    pub generation: u64,
    pub status_bar: Option<StatusBar>,
    pub status_bar_progress_offset: f32,
    pub status_bar_elapsed_offset_secs: f32,
    pub status_bar_end_notified: bool,
    /// Text-field edit models bound to the active form view.
    pub form_edits: BTreeMap<String, TextEdit>,
    /// Set when a plugin action ran its own focus handling (for example form validation
    /// errors); the drawer activation restore checks it so it never overrides that focus.
    pub action_took_focus: bool,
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
        match &self.view {
            View::List(_) => {
                let (slots, items) = build_list_cache(&self.view, &self.query);
                self.cached_list_slots = slots;
                self.cached_list_items = items;
                self.cached_list_query = Some(self.query.clone());
                self.cached_grid_items.clear();
                self.cached_grid_sections.clear();
                self.cached_grid_query = None;
            }
            View::Grid(_) => {
                let (items, sections) = build_grid_cache(&self.view, &self.query);
                self.cached_grid_items = items;
                self.cached_grid_sections = sections;
                self.cached_grid_query = Some(self.query.clone());
                self.cached_list_slots.clear();
                self.cached_list_items.clear();
                self.cached_list_query = None;
            }
            View::Detail(_) | View::Form(_) => {
                self.cached_list_slots.clear();
                self.cached_list_items.clear();
                self.cached_list_query = Some(self.query.clone());
                self.cached_grid_items.clear();
                self.cached_grid_sections.clear();
                self.cached_grid_query = Some(self.query.clone());
            }
        }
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

    pub fn grid_item_indices(&self) -> Cow<'_, [(usize, usize)]> {
        if self.cached_grid_query.as_deref() == Some(self.query.as_str()) {
            Cow::Borrowed(&self.cached_grid_items)
        } else {
            Cow::Owned(build_grid_cache(&self.view, &self.query).0)
        }
    }

    /// `(section_index, start_in_grid_items, count)` for non-empty sections in display order.
    pub fn grid_section_ranges(&self) -> Cow<'_, [(usize, usize, usize)]> {
        if self.cached_grid_query.as_deref() == Some(self.query.as_str()) {
            Cow::Borrowed(&self.cached_grid_sections)
        } else {
            Cow::Owned(build_grid_cache(&self.view, &self.query).1)
        }
    }
}

type GridCache = (Vec<(usize, usize)>, Vec<(usize, usize, usize)>);

fn build_grid_cache(view: &View, query: &str) -> GridCache {
    let View::Grid(grid) = view else {
        return (Vec::new(), Vec::new());
    };
    let filtering = grid.client_filtering && !query.trim().is_empty();
    let mut matcher = filtering.then(TextMatcher::new);
    let mut items = Vec::new();
    let mut sections = Vec::new();
    for (section_index, section) in grid.sections.iter().enumerate() {
        let start = items.len();
        for (item_index, item) in section.items.iter().enumerate() {
            let matched = match matcher.as_mut() {
                Some(m) => grid_item_matches(item, query, m),
                None => true,
            };
            if matched {
                items.push((section_index, item_index));
            }
        }
        let count = items.len() - start;
        if !filtering || count > 0 {
            sections.push((section_index, start, count));
        }
    }
    (items, sections)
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

pub(crate) fn view_is_loading(view: &View) -> bool {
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
        cached_grid_query: None,
        cached_grid_items: Vec::new(),
        cached_grid_sections: Vec::new(),
        form_values,
        form_focus_index: 0,
        scroll: ScrollMetrics::default(),
        split_detail_scroll: ScrollMetrics::default(),
        split_detail_focused: false,
        detail_meta_focused: false,
        detail_meta_scroll: ScrollMetrics::default(),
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
            context_menu: None,
            context_menu_scroll_fades: ScrollFades::default(),
            context_menu_return_focus: None,
            pending_confirm: None,
            loading: true,
            retained_loading: false,
            pending_reopen_generation: None,
            retained_at: None,
            pending_status_action_id: None,
            error: None,
            initial_query: None,
            session_id: 0,
            generation: 0,
            status_bar: None,
            status_bar_progress_offset: 0.0,
            status_bar_elapsed_offset_secs: 0.0,
            status_bar_end_notified: false,
            form_edits: BTreeMap::new(),
            action_took_focus: false,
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
        if let Some(item) = self.selected_list_item_ref() {
            return item.id.clone();
        }
        if let Some(item) = self.selected_grid_item_ref() {
            return item.id.clone();
        }
        String::new()
    }

    pub fn apply_frame(&mut self, frame: RenderFrame) -> PluginFrameEffect {
        let retain = matches!(frame.nav, NavDirective::Retain);
        let was_retained_loading = self.retained_loading;
        self.retained_loading = false;
        let preserved_context_menu =
            if matches!(frame.nav, NavDirective::Replace | NavDirective::Retain)
                && let Some(menu) = self.context_menu
            {
                let prev_view_id = self.top().map(|entry| entry.view_id().to_owned());
                let prev_is_detail = self
                    .top()
                    .is_some_and(|entry| matches!(entry.view, View::Detail(_)));
                let prev_item_id = self.selected_item_id();
                let prev_action_id = self
                    .flattened_actions()
                    .get(menu.selected)
                    .map(|row| row.action.id.clone());
                Some((
                    menu,
                    self.context_menu_scroll_fades,
                    self.context_menu_return_focus.clone(),
                    prev_view_id,
                    prev_is_detail,
                    prev_item_id,
                    prev_action_id,
                ))
            } else {
                None
            };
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
                    let scroll = entry.scroll;
                    let split_detail_scroll = entry.split_detail_scroll;
                    let split_detail_focused = entry.split_detail_focused;
                    let detail_meta_focused = entry.detail_meta_focused;
                    let detail_meta_scroll = entry.detail_meta_scroll;
                    let old_form_values = entry.form_values.clone();
                    let is_same_form =
                        matches!((&entry.view, &view), (View::Form(_), View::Form(_)));
                    let new_query = search_text.clone().unwrap_or_else(|| entry.query.clone());
                    entry.view = view;
                    if same_id {
                        entry.selected_index = selected;
                        entry.showing_detail = showing_detail;
                        entry.filter_id = filter_id;
                        entry.scroll = scroll;
                        entry.split_detail_scroll = split_detail_scroll;
                        entry.split_detail_focused = split_detail_focused;
                        entry.detail_meta_focused = detail_meta_focused;
                        entry.detail_meta_scroll = detail_meta_scroll;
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
                        entry.split_detail_focused = false;
                        entry.detail_meta_focused = false;
                        entry.scroll.reset();
                        entry.split_detail_scroll.reset();
                        entry.detail_meta_scroll.reset();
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
            && entry.query != *text
        {
            entry.query = text.clone();
            entry.refresh_list_cache();
        }
        self.clamp_selection();
        if let Some((
            mut menu,
            fades,
            return_focus,
            prev_view_id,
            prev_is_detail,
            prev_item_id,
            prev_action_id,
        )) = preserved_context_menu
        {
            let same_view = self
                .top()
                .is_some_and(|entry| Some(entry.view_id()) == prev_view_id.as_deref());
            let new_is_detail = self
                .top()
                .is_some_and(|entry| matches!(entry.view, View::Detail(_)));
            let same_item = (prev_is_detail && new_is_detail)
                || (!prev_item_id.is_empty() && prev_item_id == self.selected_item_id());
            if same_view && same_item && !effect.exit_plugin_view && !effect.close_overlay {
                let actions = self.flattened_actions();
                if !actions.is_empty() {
                    menu.selected = prev_action_id
                        .as_deref()
                        .and_then(|id| actions.iter().position(|row| row.action.id == id))
                        .unwrap_or_else(|| menu.selected.min(actions.len() - 1));
                    self.context_menu = Some(menu);
                    self.context_menu_scroll_fades = fades;
                    self.context_menu_return_focus = return_focus;
                }
            }
        }
        effect
    }

    fn reset_transient_overlays(&mut self) {
        self.action_panel_open = false;
        self.action_panel_index = 0;
        self.action_panel_scroll_fades = ScrollFades::default();
        self.action_panel_return_focus = None;
        self.context_menu = None;
        self.context_menu_scroll_fades = ScrollFades::default();
        self.context_menu_return_focus = None;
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
                let count = entry.grid_item_indices().len();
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
            View::Grid(view) => (view.has_more, entry.grid_item_indices().len()),
            View::Detail(_) | View::Form(_) => (false, 0),
        };
        has_more && item_count > 0 && entry.selected_index == item_count
            || (has_more && item_count == 0 && entry.selected_index == 0)
    }

    #[cfg(test)]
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

    pub fn move_grid_selection(&mut self, delta_row: isize, delta_col: isize) {
        let Some(entry) = self.stack.last() else {
            return;
        };
        let View::Grid(view) = &entry.view else {
            return;
        };
        let columns = effective_grid_columns(view.columns);
        let ranges = entry.grid_section_ranges();
        let mut visual_rows: Vec<(usize, usize)> = Vec::new();
        let mut offset = 0usize;
        for &(_, _, count) in ranges.iter() {
            let mut rem = count;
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
                let mut prev_section: Option<usize> = None;
                for &(section_index, _) in entry.list_item_indices().iter() {
                    if prev_section != Some(section_index) {
                        starts.push(offset);
                        prev_section = Some(section_index);
                    }
                    offset += 1;
                }
            }
            View::Grid(_) => {
                for &(_, start, count) in entry.grid_section_ranges().iter() {
                    if count > 0 {
                        starts.push(start);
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

    pub fn selected_list_item_ref(&self) -> Option<&ListItem> {
        let entry = self.stack.last()?;
        let View::List(view) = &entry.view else {
            return None;
        };
        let indices = entry.list_item_indices();
        let &(section_index, item_index) = indices.get(entry.selected_index)?;
        view.sections
            .get(section_index)
            .and_then(|section| section.items.get(item_index))
    }

    #[cfg(test)]
    pub fn selected_list_item(&self) -> Option<ListItem> {
        self.selected_list_item_ref().cloned()
    }

    pub fn selected_grid_item_ref(&self) -> Option<&GridItem> {
        let entry = self.stack.last()?;
        let View::Grid(view) = &entry.view else {
            return None;
        };
        let indices = entry.grid_item_indices();
        let &(section_index, item_index) = indices.get(entry.selected_index)?;
        view.sections
            .get(section_index)
            .and_then(|section| section.items.get(item_index))
    }

    pub fn root_action_panel_ref(&self) -> Option<&ActionPanel> {
        let entry = self.stack.last()?;
        match &entry.view {
            View::List(view) => view.root_actions.as_ref(),
            View::Grid(view) => view.root_actions.as_ref(),
            View::Detail(view) => view.actions.as_ref(),
            View::Form(view) => view.actions.as_ref(),
        }
    }

    pub fn active_action_panel_ref(&self) -> Option<&ActionPanel> {
        if self.selected_is_load_more() {
            return None;
        }
        if let Some(item) = self.selected_list_item_ref() {
            if let Some(actions) = item.actions.as_ref() {
                return Some(actions);
            }
        } else if let Some(item) = self.selected_grid_item_ref()
            && let Some(actions) = item.actions.as_ref()
        {
            return Some(actions);
        }
        self.root_action_panel_ref()
    }

    pub fn flattened_actions(&self) -> Vec<PluginActionRow> {
        let Some(panel) = self.active_action_panel_ref() else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for section in &panel.sections {
            for action in &section.actions {
                rows.push(PluginActionRow {
                    section_title: section.title.clone(),
                    action: action.clone(),
                });
            }
        }
        rows
    }

    pub fn primary_action(&self) -> Option<Action> {
        if self.selected_is_load_more() {
            return None;
        }
        self.active_action_panel_ref()?
            .sections
            .iter()
            .flat_map(|section| section.actions.iter())
            .next()
            .cloned()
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
        self.active_action_panel_ref()?
            .sections
            .iter()
            .flat_map(|section| section.actions.iter())
            .nth(1)
            .cloned()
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
mod tests;
