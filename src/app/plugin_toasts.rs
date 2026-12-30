use super::AppState;
use crate::model::Notice;
use rune::Tx;
use runecall_plugin_proto::ui::Toast;
use runecall_plugin_proto::ui::ToastStyle;

impl AppState {
    pub(super) fn schedule_active_plugin_toast_dismiss(&mut self) {
        self.plugins.toast_seq = self.plugins.toast_seq.wrapping_add(1);
        let seq = self.plugins.toast_seq;
        let delay = self
            .plugins
            .view
            .as_ref()
            .and_then(|view| view.toast.as_ref())
            .and_then(|toast| match toast.style {
                runecall_plugin_proto::ui::ToastStyle::Success
                | runecall_plugin_proto::ui::ToastStyle::Info => {
                    Some(std::time::Duration::from_secs(3))
                }
                runecall_plugin_proto::ui::ToastStyle::Error => {
                    Some(std::time::Duration::from_secs(5))
                }
                runecall_plugin_proto::ui::ToastStyle::Loading => None,
            });
        if let Some(delay) = delay {
            self.host.schedule_plugin_toast_clear(seq, delay);
        }
    }

    pub fn clear_plugin_toast_if_seq(&mut self, seq: u64, tx: &mut Tx) {
        if self.plugins.toast_seq != seq {
            return;
        }
        if let Some(view) = self.plugins.view.as_mut()
            && view.toast.is_some()
        {
            view.toast = None;
            self.animate_if_enabled(tx);
        }
    }

    pub(super) fn plugin_toast_error(&mut self, message: impl Into<String>, tx: &mut Tx) {
        let toast = Toast {
            title: message.into(),
            message: None,
            style: ToastStyle::Error,
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.overlays.notice = Some(Notice::error(toast.title));
        }
        self.animate_if_enabled(tx);
    }

    pub(super) fn plugin_toast_success(
        &mut self,
        title: impl Into<String>,
        message: Option<String>,
        tx: &mut Tx,
    ) {
        let toast = Toast {
            title: title.into(),
            message,
            style: ToastStyle::Success,
        };
        if let Some(view) = self.plugins.view.as_mut() {
            view.toast = Some(toast);
            self.schedule_active_plugin_toast_dismiss();
        } else {
            self.overlays.notice = Some(Notice::success(toast.title));
        }
        self.animate_if_enabled(tx);
    }
}
