use super::*;

pub(super) fn settings_general_tab(s: &AppState) -> El {
    let reload_button = settings_action_button(
        "settings-reload",
        "Reload apps & commands",
        false,
        |s: &mut AppState, tx: &mut Tx| s.reload_catalog(tx),
    );
    let update_label = if s.updates.installing {
        "Installing..."
    } else if s.updates.checking {
        "Checking..."
    } else {
        "Check for updates"
    };
    let update_button = settings_action_button(
        "settings-check-updates",
        update_label,
        false,
        |s: &mut AppState, tx: &mut Tx| s.check_for_updates(tx),
    );

    let mut actions = row()
        .w_full()
        .gap(10.0)
        .px(16.0)
        .py(12.0)
        .flex_wrap()
        .child(reload_button)
        .child(update_button)
        .child(settings_action_button(
            "settings-export",
            "Export…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Export, tx)
            },
        ))
        .child(settings_action_button(
            "settings-import",
            "Import…",
            false,
            |s: &mut AppState, tx: &mut Tx| {
                s.open_backup_modal(crate::model::BackupMode::Import, tx)
            },
        ));
    if !s.clipboard.store.is_empty() {
        actions = actions.child(settings_action_button(
            "settings-clear-clipboard",
            "Clear clipboard…",
            false,
            |s: &mut AppState, tx: &mut Tx| s.open_clear_modal(tx),
        ));
    }

    col()
        .key("settings-general")
        .w_full()
        .gap(0.0)
        .growth(GrowthSpec::default())
        .virtualize(140.0)
        .child(section_label("Startup & clipboard").key("general-label-startup"))
        .child(settings_card(
            "general-startup-card",
            vec![
                settings_toggle_row(
                    "toggle-startup",
                    if cfg!(target_os = "linux") {
                        "Start on sign-in"
                    } else {
                        "Start with Windows"
                    },
                    "Launch Runecall automatically in the tray when you sign in.",
                    s.startup_enabled,
                    |s, _tx| s.toggle_startup(),
                ),
                settings_toggle_row(
                    "toggle-clipboard",
                    "Record clipboard history",
                    "Capture copied text, links, colours, and images locally.",
                    !s.clipboard.paused,
                    |s, tx| s.toggle_clipboard(tx),
                ),
            ],
        ))
        .child(section_label("Search & capture").key("general-label-search"))
        .child(settings_card(
            "general-search-card",
            vec![
                settings_toggle_row(
                    "toggle-ocr-images",
                    "Text from copied images",
                    "Read text in copied screenshots and images locally so you can search it and copy it from the image preview.",
                    s.settings.ocr_images,
                    |s, _tx| s.toggle_ocr_images(),
                ),
                settings_toggle_row(
                    "toggle-noise",
                    if cfg!(target_os = "linux") {
                        "Include launcher tools & noise"
                    } else {
                        "Include Start Menu tools & noise"
                    },
                    "Show VS prompts, admin tools, docs, and URL shortcuts by default.",
                    s.settings.include_start_menu_noise,
                    |s, _tx| s.toggle_include_noise(),
                ),
                settings_toggle_row(
                    "toggle-web-fallback",
                    "Web search in results",
                    "Show a web search row using your browser's default engine (also via \"web \").",
                    s.settings.web_fallback,
                    |s, _tx| s.toggle_web_fallback(),
                ),
                settings_toggle_row(
                    "toggle-run-fallback",
                    "Run command fallback",
                    "Offer a Run “…” row (executes only when explicitly selected).",
                    s.settings.run_command_fallback,
                    |s, _tx| s.toggle_run_command_fallback(),
                ),
            ],
        ))
        .child(section_label("Window & updates").key("general-label-window"))
        .child(settings_card(
            "general-window-card",
            vec![
                settings_toggle_row(
                    "toggle-close-on-focus-loss",
                    "Close on focus loss",
                    "Hide Runecall automatically when another window takes focus.",
                    s.settings.close_on_focus_loss,
                    |s, _tx| s.toggle_close_on_focus_loss(),
                ),
                settings_toggle_row(
                    "toggle-reduced-motion",
                    "Reduced motion",
                    "Remove typing, list, and panel animations.",
                    s.settings.reduced_motion,
                    |s, tx| s.toggle_reduced_motion(tx),
                ),
                settings_toggle_row(
                    "toggle-auto-update",
                    "Auto-update on startup",
                    "Check GitHub Releases on boot and install newer versions automatically.",
                    s.settings.auto_update,
                    |s, _tx| s.toggle_auto_update(),
                ),
            ],
        ))
        .child(section_label("Maintenance").key("general-label-maintenance"))
        .child(settings_card(
            "general-actions-card",
            vec![
                actions,
                text(
                    s.updates.status
                        .clone()
                        .unwrap_or_else(|| format!("Runecall v{}", crate::model::APP_VERSION)),
                )
                .font(theme::style(12.0, 480.0))
                .color(theme::muted())
                .px(16.0)
                .py(12.0),
            ],
        ))
}
