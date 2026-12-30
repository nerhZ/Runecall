use super::*;

mod installed;
mod marketplace;
mod shared;

use installed::*;
use marketplace::*;
use shared::*;

pub(super) fn settings_plugin_subtabs(s: &AppState) -> El {
    use crate::model::PluginSettingsSubTab;
    let mut strip = row()
        .key("settings-plugin-subtabs")
        .role("tablist")
        .label("Plugin sections")
        .gap(6.0)
        .center_y()
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Horizontal)
        .focus_group_wrap(false);
    for tab in [
        PluginSettingsSubTab::Installed,
        PluginSettingsSubTab::Marketplace,
    ] {
        let selected = s.plugins.settings.subtab == tab;
        strip = strip.child(
            row()
                .key(format!("settings-plugin-subtab-{}", tab.key()))
                .role("tab")
                .label(tab.label())
                .focusable(true)
                .a11y_selected(selected)
                .h(32.0)
                .px(14.0)
                .radius(9.0)
                .center()
                .fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.035)
                })
                .border(
                    1.0,
                    if selected {
                        theme::tab_active_border()
                    } else {
                        theme::border_soft()
                    },
                )
                .hover_fill(if selected {
                    theme::tab_active_fill()
                } else {
                    theme::veil(0.08)
                })
                .focus_border(theme::alpha(theme::accent(), 0.72))
                .preserve_focus_on_press(true)
                .on_press(move |s: &mut AppState, tx: &mut Tx| {
                    s.set_plugin_settings_subtab(tab, tx);
                })
                .child(
                    text(tab.label())
                        .font(theme::style(12.5, 620.0))
                        .color(if selected {
                            theme::ink()
                        } else {
                            theme::muted()
                        }),
                ),
        );
    }
    strip
}

pub(super) fn settings_plugins_tab(s: &AppState) -> El {
    match s.plugins.settings.subtab {
        crate::model::PluginSettingsSubTab::Installed => settings_plugins_installed_tab(s),
        crate::model::PluginSettingsSubTab::Marketplace => settings_plugins_marketplace_tab(s),
    }
}
