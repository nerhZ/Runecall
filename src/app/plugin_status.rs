use super::AppState;
use crate::model::SubView;
use crate::plugins::PluginHostRequest;
use rune::Tx;
use runecall_plugin_proto::rpc::ActionInvokedParams;

impl AppState {
    pub(super) fn sync_plugin_status_ticker(&self) {
        let active = self.visible
            && self.overlays.subview == Some(SubView::Plugin)
            && self
                .plugins
                .view
                .as_ref()
                .is_some_and(|view| view.status_bar_needs_ticker(self.settings.reduced_motion));
        self.host.set_plugin_status_ticker(active);
    }

    pub fn tick_plugin_status_viz(&mut self, tx: &mut Tx) {
        if !self.visible || self.overlays.subview != Some(SubView::Plugin) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        let reduced_motion = self.settings.reduced_motion;
        let Some(view) = self.plugins.view.as_mut() else {
            self.host.set_plugin_status_ticker(false);
            return;
        };
        if !view.status_bar_needs_ticker(reduced_motion) {
            self.host.set_plugin_status_ticker(false);
            return;
        }
        if !reduced_motion {
            self.plugins.viz_phase = self.plugins.viz_phase.wrapping_add(1);
        }
        let mut end_event = None;
        if let Some(bar) = &view.status_bar
            && let Some(rate) = bar.progress_per_sec
            && rate > 0.0
        {
            if bar.progress.is_some() {
                view.status_bar_progress_offset =
                    (view.status_bar_progress_offset + rate * 0.033).min(1.0);
            }
            if bar.elapsed_secs.is_some() {
                view.status_bar_elapsed_offset_secs += 0.033;
            }
            if view.status_bar_elapsed_past_end() {
                view.status_bar_end_notified = true;
                end_event = Some((
                    view.plugin_id.clone(),
                    view.session_id,
                    view.generation,
                    view.command_id.clone(),
                    view.active_view_id().unwrap_or_default().to_owned(),
                    view.selected_item_id(),
                ));
            }
        }
        if let Some((plugin_id, session_id, generation, command_id, view_id, item_id)) = end_event {
            self.host
                .plugin_request(PluginHostRequest::EventActionInvoked {
                    plugin_id,
                    session_id,
                    generation,
                    params: ActionInvokedParams {
                        command_id,
                        view_id,
                        item_id,
                        action_id: "__status_bar_elapsed_end".to_owned(),
                        payload: serde_json::Value::Null,
                    },
                });
        }
        self.animate_if_enabled(tx);
    }
}
