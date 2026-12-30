//! Native Rune rendering for plugin list, grid, detail, and form views, plus the
//! plugin action drawer, confirm dialog overlay, and toast banner.

use std::borrow::Cow;

use rune::{
    Color, El, FocusGroupAxis, GrowthSpec, Key, KeyEvent, ScrollPos, ScrollSpec, Spring,
    SurfaceFit, Tx, col, el, row, text, text_input,
};
use runecall_plugin_proto::ui::{
    Accessory, Action, ActionKind, ConfirmDialog, DetailContent, EmptyState, FilterDropdown,
    FormField, FormFieldKind, GridAspect, GridItem, GridView, IconRef, IconSource, ImageFit,
    ListItem, ListView, MetadataItem, StatusActivity, StatusBar, Toast, ToastStyle, Tone, View,
};

use crate::app::AppState;
use crate::plugins::artwork::{artwork_cache_key, artwork_cache_key_for_bucket};
use crate::plugins::ui_state::{PluginListSlot, PluginNavEntry, PluginViewState};
use crate::theme;

mod detail;
mod drawer;
mod form;
mod grid;
mod header;
mod list;
mod shared;

use detail::*;
use drawer::*;
pub(crate) use drawer::{plugin_confirm_overlay, plugin_context_menu_overlay};
use form::*;
use grid::*;
use header::*;
use list::*;
pub(crate) use shared::plugin_form_control_key;
use shared::*;

pub fn plugin_view(s: &AppState, gpu_spinner: bool) -> El {
    let Some(plugin) = &s.plugins.view else {
        return col().key("plugin-view").w_full().h_full().center().child(
            text("No plugin view is active")
                .font(theme::style(12.0, 520.0))
                .color(theme::muted()),
        );
    };
    let entry = plugin.top();
    let mut view = col()
        .key("plugin-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(14.0)
        .gap(9.0)
        .child(plugin_header(s, plugin, entry, gpu_spinner));
    if let Some(toast) = &plugin.toast {
        view = view.child(plugin_toast_banner(toast));
    }
    if let Some(entry) = entry
        && let Some(filter) = entry_filter(entry)
    {
        view = view.child(filter_strip(s, plugin, entry, filter));
    }
    if let Some(error) = &plugin.error {
        view = view.child(error_banner(error));
    }
    let body_key = format!(
        "plugin-body-{}-{}",
        plugin.stack.len(),
        entry.map(|entry| entry.view_id()).unwrap_or("loading")
    );
    view.child(
        col()
            .key(body_key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .transition(crate::view::tab_enter_anim(0.0, 6.0))
            .child(plugin_body(s, plugin, entry, gpu_spinner)),
    )
}

fn plugin_body(
    s: &AppState,
    plugin: &PluginViewState,
    entry: Option<&PluginNavEntry>,
    gpu_spinner: bool,
) -> El {
    let Some(entry) = entry else {
        let message = if plugin.loading {
            format!("Loading {}...", plugin.plugin_name)
        } else if plugin.error.is_some() {
            "The plugin could not render this view".to_owned()
        } else {
            "This plugin returned an empty view".to_owned()
        };
        let mut empty = col()
            .key("plugin-empty-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .center()
            .gap(10.0);
        if plugin.loading {
            empty = empty.child(crate::ui_icons::spinner(
                s.plugins.viz_phase,
                s.settings.reduced_motion,
                gpu_spinner,
                24.0,
                selected_accent_text(),
            ));
        }
        return empty
            .child(
                text(message)
                    .font(theme::style(13.0, 600.0))
                    .color(theme::ink()),
            )
            .child(
                text("Press Esc to return to search.")
                    .font(theme::style(10.5, 460.0))
                    .color(theme::muted()),
            );
    };
    let main = match &entry.view {
        View::List(view) => list_view_body(s, plugin, entry, view, gpu_spinner),
        View::Grid(view) => grid_view_body(s, plugin, entry, view, gpu_spinner),
        View::Detail(view) => detail_view_body(s, plugin, entry, view),
        View::Form(view) => form_view_body(s, plugin, entry, view),
    };
    let mut body = row()
        .key("plugin-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(10.0)
        .child(main);
    if plugin.action_panel_open {
        body = body.child(action_drawer(s, plugin, entry));
    }
    body
}

fn empty_state_el(
    s: &AppState,
    plugin_id: &str,
    empty: Option<&EmptyState>,
    default_title: &str,
) -> El {
    let title = empty
        .map(|empty| empty.title.clone())
        .filter(|title| !title.trim().is_empty())
        .unwrap_or_else(|| default_title.to_owned());
    let description = empty
        .and_then(|empty| empty.description.clone())
        .unwrap_or_else(|| "Try a different search or clear the query.".to_owned());
    col()
        .key("plugin-empty-state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .gap(8.0)
        .child(
            plugin_icon_el(
                s,
                plugin_id,
                empty.and_then(|empty| empty.icon.as_ref()),
                42.0,
                12.0,
                &title,
            )
            .opacity(0.95),
        )
        .child(
            text(title)
                .font(theme::style(14.0, 640.0))
                .color(theme::ink()),
        )
        .child(
            text(description)
                .font(theme::style(11.0, 460.0))
                .color(theme::muted())
                .max_w(360.0)
                .align(rune::Align::Center)
                .wrap(),
        )
}

fn main_scroll(entry: &PluginNavEntry, content: El) -> El {
    let scroll = col()
        .key("plugin-scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .scroll_margin(SCROLL_END_PAD)
        .on_scroll_offset_state(|s: &mut AppState, pos: ScrollPos, tx: &mut Tx| {
            if !s.update_plugin_scroll(pos.offset[1], pos.max[1]) {
                tx.live_only();
            }
        })
        .child(content);
    crate::view::scroll_fade_wrap(
        "plugin-scroll-wrap",
        scroll,
        entry.scroll.fades(),
        0.05,
        0.07,
    )
}

#[cfg(test)]
mod tests;
