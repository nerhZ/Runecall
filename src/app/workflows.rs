use super::AppState;
use super::local_date_time;
use super::snippet_invocation_pattern;
use crate::model::BuiltinAction;
use crate::model::LaunchTarget;
use crate::model::Modal;
use crate::model::Notice;
use crate::model::ScriptOutputMode;
use crate::model::SettingsTab;
use crate::model::SubView;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    /// Named argument values for a parameterised snippet from the current query.
    /// Returns `None` when the snippet has a pattern but the query does not yet supply every
    /// argument, so callers route into the argument flow instead of pasting placeholders.
    pub(super) fn snippet_args_complete(&self, snippet_id: &str) -> Option<Vec<(String, String)>> {
        let Some(snippet) = self
            .catalog
            .data
            .snippets
            .iter()
            .find(|snippet| snippet.id == snippet_id)
        else {
            return Some(Vec::new());
        };
        let Some(pattern_str) = snippet_invocation_pattern(snippet) else {
            return Some(Vec::new());
        };
        let pattern = crate::quicklink::parse_pattern(pattern_str).ok()?;
        if !pattern.has_arguments() {
            return Some(Vec::new());
        }
        let input = crate::quicklink::parse_input_with(&pattern, &self.search.query.text)?;
        if !input.is_complete() {
            return None;
        }
        Some(pattern.placeholders.into_iter().zip(input.values).collect())
    }

    pub(super) fn expand_snippet(&self, text: &str, args: &[(String, String)]) -> (String, usize) {
        let (date, time) = local_date_time();
        let clipboard_text = self
            .clipboard
            .store
            .read()
            .entries
            .iter()
            .find(|c| !c.is_image() && !c.is_files())
            .map(|c| c.text.clone())
            .unwrap_or_default();
        let ctx = crate::snippets::SnippetContext {
            date,
            time,
            clipboard: clipboard_text,
            args: args.to_vec(),
        };
        crate::snippets::expand_snippet(text, &ctx)
    }

    // ---- Workflows -------------------------------------------------------------------------

    /// Run a fixed-vocabulary workflow in order, hiding the overlay first. The first launch
    /// restores the previous foreground window; later launches keep the new focus. A `wait` step
    /// sleeps briefly (capped at 5 seconds by config validation) to let apps settle.
    pub(super) fn run_workflow(
        &mut self,
        name: String,
        workflow: crate::model::Workflow,
        tx: &mut Tx,
    ) {
        use crate::model::{WorkflowOnError, WorkflowStep};
        let restore_previous = self.visible;
        self.hide(tx);
        let mut first_launch = true;
        let mut failures: Vec<String> = Vec::new();
        for (index, step) in workflow.steps.iter().enumerate() {
            let step_number = index + 1;
            let result: Result<(), String> = match step {
                WorkflowStep::Wait { ms } => {
                    if *ms > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(*ms));
                    }
                    Ok(())
                }
                WorkflowStep::App { path, args } => {
                    let target = LaunchTarget::App {
                        path: path.clone(),
                        args: args.clone(),
                    };
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Url(url) => {
                    let target = LaunchTarget::Url(url.clone());
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Script { program, args, cwd } => {
                    let target = LaunchTarget::Script {
                        program: program.clone(),
                        args: args.clone(),
                        cwd: cwd.clone(),
                        output: ScriptOutputMode::Silent,
                        pattern: None,
                    };
                    let restore = restore_previous && first_launch;
                    first_launch = false;
                    self.host.launch(&target, restore)
                }
                WorkflowStep::Snap(action) => self.host.run_system_action(*action).map(|_| ()),
                WorkflowStep::Timer {
                    duration_secs,
                    label,
                } => {
                    self.refresh_clock();
                    let now = self.now;
                    if self
                        .timers
                        .data
                        .start_countdown(label.clone(), *duration_secs, now)
                        .is_some()
                    {
                        self.sync_timer_worker();
                        self.persist_timers();
                        Ok(())
                    } else {
                        Err(format!(
                            "Timers are limited to {} active timers",
                            crate::timers::MAX_TIMERS
                        ))
                    }
                }
            };
            if let Err(err) = result {
                let message = format!("step {step_number} ({}): {err}", step.summary());
                if workflow.on_error == WorkflowOnError::Stop {
                    self.reopen_with_error(format!("Workflow “{name}” stopped at {message}"), tx);
                    return;
                }
                failures.push(message);
            }
        }
        if !failures.is_empty() {
            let summary = if failures.len() == 1 {
                failures[0].clone()
            } else {
                format!("{} (and {} more)", failures[0], failures.len() - 1)
            };
            self.reopen_with_error(
                format!("Workflow “{name}” finished with errors: {summary}"),
                tx,
            );
        }
    }

    pub(super) fn run_builtin(&mut self, action: BuiltinAction, tx: &mut Tx) {
        match action {
            BuiltinAction::ToggleClipboard => self.toggle_clipboard(tx),
            BuiltinAction::ClearClipboard => self.open_clear_modal(tx),
            BuiltinAction::PasteStackNext => self.paste_next_stack(tx),
            BuiltinAction::OpenCommands => {
                let Some(path) = self.paths.commands.clone() else {
                    self.overlays.notice =
                        Some(Notice::error("commands.toml location is unavailable"));
                    return;
                };
                match self.host.open_in_editor(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.overlays.notice = Some(Notice::error(format!(
                            "Could not open commands.toml: {err}"
                        )))
                    }
                }
            }
            BuiltinAction::OpenConfigFolder => {
                let Some(path) = self.paths.config_dir.clone() else {
                    self.overlays.notice =
                        Some(Notice::error("Config folder location is unavailable"));
                    return;
                };
                match self.host.open_folder(&path) {
                    Ok(()) => self.hide(tx),
                    Err(err) => {
                        self.overlays.notice = Some(Notice::error(format!(
                            "Could not open config folder: {err}"
                        )))
                    }
                }
            }
            BuiltinAction::OpenSettings => {
                self.open_settings_window(Some(SettingsTab::General), tx)
            }
            BuiltinAction::OpenAppearance => self.open_appearance(tx),
            BuiltinAction::OpenHotkeys => self.open_hotkeys(tx),
            BuiltinAction::OpenPlugins => self.open_plugins(tx),
            BuiltinAction::OpenGuide => self.open_guide(tx),
            BuiltinAction::OpenPatchNotes => self.open_patch_notes(tx),
            BuiltinAction::CheckForUpdates => self.check_for_updates(tx),
            BuiltinAction::PublicIp => self.apply_query_prefix("my ip", tx),
            BuiltinAction::Timer => self.apply_query_prefix("timer ", tx),
            BuiltinAction::Stopwatch => {
                self.run_timer_action(crate::timers::TimerAction::StartStopwatch, tx)
            }
            BuiltinAction::Pomodoro => self.run_timer_action(
                crate::timers::TimerAction::StartPomodoro {
                    focus_secs: 25 * 60,
                    break_secs: 5 * 60,
                },
                tx,
            ),
            BuiltinAction::Brightness => self.apply_query_prefix("brightness", tx),
            BuiltinAction::AudioOutputs => self.apply_query_prefix("output devices", tx),
            BuiltinAction::AudioInputs => self.apply_query_prefix("input devices", tx),
            BuiltinAction::Volume => self.apply_query_prefix("volume", tx),
            BuiltinAction::NowPlaying => self.apply_query_prefix("now playing", tx),
            BuiltinAction::MediaPlayPause => {
                self.run_media_action(crate::media::MediaAction::TogglePlayPause, tx)
            }
            BuiltinAction::MediaNext => self.run_media_action(crate::media::MediaAction::Next, tx),
            BuiltinAction::MediaPrevious => {
                self.run_media_action(crate::media::MediaAction::Previous, tx)
            }
            BuiltinAction::ScreenOcr => self.start_screen_ocr(tx),
            BuiltinAction::ColorPicker => self.start_color_pick(tx),
            BuiltinAction::ColorPalette => self.open_subview(SubView::ColorPalette, tx),
            BuiltinAction::ReloadCatalog => self.reload_catalog(tx),
            BuiltinAction::SwitchScope(scope) => {
                self.search.query = TextEdit::new("");
                self.eval.live_intent_active = false;
                self.search.query.focused = true;
                self.set_scope(scope, tx);
            }
            BuiltinAction::System(sys) => {
                if sys.destructive() {
                    self.overlays.modal = Modal::ConfirmSystem(sys);
                    self.overlays.panel_open = false;
                    self.overlays.context_menu = None;
                    self.overlays.notice = None;
                    tx.focus_when_shown("modal-system-confirm", true);
                } else {
                    self.execute_system_action(sys, tx);
                }
            }
            BuiltinAction::Quit => {
                if self.timers.data.active_count() > 0 {
                    self.persist_timers();
                }
                self.quit_application();
            }
        }
    }
}
