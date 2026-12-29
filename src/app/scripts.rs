use super::*;

impl AppState {
    pub(super) fn start_script_command(&mut self, name: String, target: LaunchTarget, tx: &mut Tx) {
        let LaunchTarget::Script {
            program,
            args,
            cwd,
            output,
            ..
        } = target
        else {
            return;
        };
        self.overlays.script_run_seq = self.overlays.script_run_seq.wrapping_add(1);
        let run_id = self.overlays.script_run_seq;
        let request = ScriptRunRequest {
            run_id,
            program: program.clone(),
            args: args.clone(),
            cwd: cwd.clone(),
        };
        match output {
            ScriptOutputMode::Toast => match self.host.run_script(request) {
                Ok(()) => {
                    self.overlays.script_toasts.insert(run_id, name);
                    self.hide(tx);
                }
                Err(err) => {
                    self.overlays.notice =
                        Some(Notice::error(format!("Could not start script: {err}")));
                }
            },
            ScriptOutputMode::Panel => {
                self.abort_script_view();
                match self.host.run_script(request) {
                    Ok(()) => {
                        self.overlays.script_view = Some(ScriptViewState {
                            run_id,
                            name,
                            program,
                            args,
                            cwd,
                            status: ScriptRunStatus::Running,
                            cancelling: false,
                            stdout: String::new(),
                            stderr: String::new(),
                            output_truncated: false,
                        });
                        self.scroll.script.reset();
                        self.open_subview(SubView::ScriptOutput, tx);
                    }
                    Err(err) => {
                        if self.overlays.subview == Some(SubView::ScriptOutput) {
                            self.overlays.subview = None;
                            self.rebuild_entries();
                            tx.focus("query", false);
                        }
                        self.overlays.notice =
                            Some(Notice::error(format!("Could not start script: {err}")));
                    }
                }
            }
            ScriptOutputMode::Silent => {
                let restore_previous = self.visible;
                self.hide(tx);
                let target = LaunchTarget::Script {
                    program,
                    args,
                    cwd,
                    output,
                    pattern: None,
                };
                if let Err(err) = self.host.launch(&target, restore_previous) {
                    self.reopen_with_error(format!("Could not launch: {err}"), tx);
                }
            }
        }
    }

    pub fn finish_script_run(&mut self, run_id: u64, result: ScriptRunResult, tx: &mut Tx) {
        if let Some(name) = self.overlays.script_toasts.remove(&run_id) {
            let (title, body) = script_toast_summary(&name, &result);
            self.host.show_hud(&title, &body);
            return;
        }
        let Some(view) = self.overlays.script_view.as_mut() else {
            return;
        };
        if view.run_id != run_id {
            return;
        }
        let refocus_rerun = self.overlays.subview == Some(SubView::ScriptOutput)
            && tx.focus_within("script-cancel");
        view.cancelling = false;
        view.stdout = result.stdout;
        view.stderr = result.stderr;
        view.output_truncated = result.truncated;
        view.status = if result.cancelled {
            ScriptRunStatus::Cancelled
        } else if let Some(error) = result.error {
            ScriptRunStatus::Failed(error)
        } else {
            ScriptRunStatus::Finished {
                success: result.exit_code == Some(0),
                exit_code: result.exit_code,
            }
        };
        self.animate_if_enabled(tx);
        self.invalidate_snapshot();
        if refocus_rerun {
            tx.focus_when_shown("script-rerun", true);
        }
    }

    pub fn cancel_script_view(&mut self) {
        let cancel_id = if let Some(view) = &mut self.overlays.script_view
            && view.status.is_running()
            && !view.cancelling
        {
            view.cancelling = true;
            Some(view.run_id)
        } else {
            None
        };
        if let Some(run_id) = cancel_id {
            self.host.cancel_script(run_id);
        }
    }

    pub fn rerun_script_view(&mut self, tx: &mut Tx) {
        let Some(view) = self.overlays.script_view.as_ref() else {
            return;
        };
        if view.status.is_running() {
            return;
        }
        let name = view.name.clone();
        let target = LaunchTarget::Script {
            program: view.program.clone(),
            args: view.args.clone(),
            cwd: view.cwd.clone(),
            output: ScriptOutputMode::Panel,
            pattern: None,
        };
        self.start_script_command(name, target, tx);
    }

    pub fn copy_script_output(&mut self, tx: &mut Tx) {
        let Some(view) = self.overlays.script_view.as_ref() else {
            return;
        };
        let text = combined_script_output(&view.stdout, &view.stderr);
        if text.is_empty() {
            self.overlays.notice = Some(Notice::info("Script produced no output"));
            return;
        }
        match self.host.copy_text(&text) {
            Ok(()) => self.overlays.notice = Some(Notice::success("Copied script output")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub fn copy_script_command(&mut self, tx: &mut Tx) {
        let Some(view) = self.overlays.script_view.as_ref() else {
            return;
        };
        let command = crate::model::format_command_line(&view.program, &view.args);
        match self.host.copy_text(&command) {
            Ok(()) => self.overlays.notice = Some(Notice::success("Copied script command")),
            Err(err) => {
                if !self.open_dependency_for_error("Copy to clipboard", &err, tx) {
                    self.overlays.notice = Some(Notice::error(format!("Could not copy: {err}")));
                }
            }
        }
    }

    pub(super) fn abort_script_view(&mut self) {
        let run_id = self
            .overlays
            .script_view
            .take()
            .and_then(|view| view.status.is_running().then_some(view.run_id));
        if let Some(run_id) = run_id {
            self.host.cancel_script(run_id);
        }
        self.scroll.script.reset();
    }

    /// Copy the selected palette colour hex and close with the shared HUD toast.
    pub fn copy_palette_color(&mut self, index: usize, tx: &mut Tx) {
        let colors = crate::eval::color::named_colors();
        let Some(&(_, rgba)) = colors.get(index) else {
            return;
        };
        self.overlays.palette_selected = index;
        let hex = crate::color_palette::hex_for(rgba);
        self.copy_with_hud(&hex, "Copied colour", tx);
    }

    /// Keyboard navigation inside `SubView::ColorPalette`: arrows, PageUp/PageDown, Home/End,
    /// and Space to copy the selected swatch. Enter is handled by the query submit path.
    pub(super) fn handle_color_palette_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.subview != Some(SubView::ColorPalette)
            || ev.mods.ctrl
            || ev.mods.cmd
            || ev.mods.alt
        {
            return false;
        }
        let colors = crate::eval::color::named_colors();
        if colors.is_empty() {
            return false;
        }
        let len = colors.len();
        let current = self.overlays.palette_selected.min(len - 1);
        let columns = crate::color_palette::COLUMNS;
        let page = columns * crate::color_palette::PAGE_ROWS;
        let next = match &ev.key {
            Key::Left => current.saturating_sub(1),
            Key::Right => (current + 1).min(len - 1),
            Key::Up => current.saturating_sub(columns),
            Key::Down => (current + columns).min(len - 1),
            Key::PageUp => current.saturating_sub(page),
            Key::PageDown => (current + page).min(len - 1),
            Key::Home => 0,
            Key::End => len - 1,
            Key::Text(text) if text == " " => {
                self.copy_palette_color(current, tx);
                return true;
            }
            _ => return false,
        };
        if self.overlays.palette_selected != next {
            self.overlays.palette_selected = next;
            let (name, _) = colors[next];
            tx.scroll_into_view(format!("color-palette-{name}"));
        }
        true
    }
}
