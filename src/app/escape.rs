use super::AppState;
use super::EscLayer;
use crate::model::ClipFilter;
use crate::model::Scope;
use crate::model::SubView;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    /// One layer of the Escape unwind chain, in priority order.
    pub fn esc_layer(&self) -> EscLayer {
        if self.overlays.modal.is_open() {
            EscLayer::Modal
        } else if self.overlays.panel_open {
            EscLayer::ActionPanel
        } else if self.overlays.context_menu.is_some() {
            EscLayer::ContextMenu
        } else if self.overlays.subview == Some(SubView::Plugin)
            && let Some(view) = &self.plugins.view
        {
            if view.pending_confirm.is_some() {
                EscLayer::PluginConfirm
            } else if view.action_panel_open {
                EscLayer::PluginActionPanel
            } else if view.context_menu.is_some() {
                EscLayer::PluginContextMenu
            } else if view.top().is_some_and(|entry| entry.split_detail_focused) {
                EscLayer::PluginSplitDetail
            } else if view
                .top()
                .is_some_and(|entry| !entry.query.trim().is_empty())
                || !self.search.query.text.trim().is_empty()
            {
                EscLayer::PluginQuery
            } else if view.stack.len() > 1 {
                EscLayer::PluginPop
            } else {
                EscLayer::PluginExit
            }
        } else if self.search.emoji_menu.is_some() {
            EscLayer::EmojiMenu
        } else if self.overlays.subview.is_some() {
            EscLayer::SubView
        } else if self.search.scope == Scope::Clipboard
            && self.search.clip_filter != ClipFilter::All
        {
            EscLayer::ClipFilter
        } else if self.search.scope != Scope::All {
            EscLayer::Scope
        } else if !self.search.query.text.is_empty() {
            EscLayer::Query
        } else if self.visible {
            EscLayer::Hide
        } else {
            EscLayer::None
        }
    }

    /// Unwind exactly one layer. Returns the layer that was dismissed.
    pub fn handle_escape(&mut self, tx: &mut Tx) -> EscLayer {
        let layer = self.esc_layer();
        match layer {
            EscLayer::Modal => self.cancel_modal(tx),
            EscLayer::ActionPanel => self.close_panel(tx),
            EscLayer::ContextMenu => self.close_context_menu(tx),
            EscLayer::PluginConfirm => self.cancel_plugin_confirm(tx),
            EscLayer::PluginActionPanel => self.close_plugin_action_panel(tx),
            EscLayer::PluginContextMenu => self.close_plugin_context_menu(tx),
            EscLayer::PluginSplitDetail => self.set_plugin_split_detail_focus(false, tx),
            EscLayer::PluginQuery => self.clear_plugin_query(tx),
            EscLayer::PluginPop => self.pop_plugin_level(tx),
            EscLayer::PluginExit => self.exit_plugin_view(tx),
            EscLayer::EmojiMenu => self.close_emoji_dropdown(tx),
            EscLayer::SubView => self.close_subview(tx),
            EscLayer::ClipFilter => self.set_clip_filter(ClipFilter::All, tx),
            EscLayer::Scope => self.back_to_all(tx),
            EscLayer::Query => self.clear_query(tx),
            EscLayer::Hide => self.hide(tx),
            EscLayer::None => {}
        }
        layer
    }

    pub fn clear_query(&mut self, tx: &mut Tx) {
        self.search.query = TextEdit::new("");
        self.search.query.focused = true;
        self.overlays.notice = None;
        self.overlays.panel_open = false;
        self.overlays.panel_selected = 0;
        self.overlays.panel_filter = TextEdit::new("");
        self.overlays.context_menu = None;
        self.overlays.context_menu_target_id = None;
        self.scroll.panel.reset();
        self.scroll.context_menu.reset();
        self.cancel_inflight_live_eval();
        self.files.browser.multi_selected.clear();
        self.files.browser.back.clear();
        self.files.browser.forward.clear();
        self.scroll.list.reset();
        self.scroll.preview.reset();
        self.recompute(true);
        tx.scroll_to_instant("results-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    // ---- Action Panel ------------------------------------------------------------------------
}
