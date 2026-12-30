use super::AppState;
use super::AppearanceField;
use crate::model::Notice;
use rune::Key;
use rune::KeyEvent;
use rune::TextEdit;
use rune::Tx;

impl AppState {
    pub(super) fn activate_aero_backdrop(&mut self, tx: &mut Tx) {
        self.appearance.aero.reset();
        if crate::theme::animated_backdrop_enabled() && !self.settings.reduced_motion {
            tx.prewarm_shader(crate::aero::shader_spec());
            tx.request_poll();
        }
    }

    pub fn toggle_reduced_motion(&mut self, tx: &mut Tx) {
        self.settings.reduced_motion = !self.settings.reduced_motion;
        self.host.set_reduced_motion(self.settings.reduced_motion);
        self.sync_plugin_status_ticker();
        self.activate_aero_backdrop(tx);
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(err));
        }
    }

    /// Advances the Frutiger Aero elapsed animation time (`Live<f32>`) from the monotonic
    /// `AppSpec::poll` wall clock once the shader reports ready, starting smoothly from `0.0`
    /// matching the embedded first-frame PNG and resuming reliably after dismiss/reshow cycles.
    ///
    /// While the pipeline is still compiling (`ShaderStatus::Pending`) on a non-software renderer,
    /// schedules a short wake so polling starts ticking as soon as compilation settles. Skips
    /// waking on permanent `SoftwareCpu` fallback so software rendering stays idle.
    pub fn poll_aero_animation(&mut self, now: f64, tx: &mut Tx) {
        if !self.visible
            || !crate::theme::animated_backdrop_enabled()
            || self.settings.reduced_motion
            || self.appearance.aero.software_cpu.get()
        {
            return;
        }
        match self.appearance.aero.shader_status.get() {
            rune::ShaderStatus::Ready => {
                self.appearance.aero.advance(now);
            }
            rune::ShaderStatus::Pending => {
                tx.wake_after(std::time::Duration::from_millis(16));
            }
            rune::ShaderStatus::Failed => {}
        }
    }

    // ---- Appearance -------------------------------------------------------------------------

    pub(super) fn apply_appearance(&mut self) {
        crate::theme::set_appearance(
            &self.settings.theme,
            self.settings.panel_opacity,
            self.settings.font_scale,
            self.settings.acrylic_material,
        );
    }

    pub(super) fn persist_appearance_change(&mut self, tx: &mut Tx) {
        self.apply_appearance();
        if let Some(err) = self.persist_settings() {
            self.settings_ui.notice = Some(Notice::error(format!(
                "Could not save appearance settings: {err}"
            )));
        }
        self.invalidate_snapshot();
        self.recompute(false);
        if self.overlays.subview.is_none() && !self.in_settings_window(tx) {
            tx.focus("query", false);
        }
    }

    pub fn set_theme_preset(&mut self, theme: &str, tx: &mut Tx) {
        let key = crate::theme::ThemePreset::from_key(theme).key();
        if self.settings.theme == key {
            return;
        }
        self.settings.theme = key.to_owned();
        self.persist_appearance_change(tx);
        self.activate_aero_backdrop(tx);
    }

    pub(super) fn appearance_committed_value(&self, field: AppearanceField) -> u8 {
        match field {
            AppearanceField::PanelOpacity => self.settings.panel_opacity,
            AppearanceField::FontScale => self.settings.font_scale,
        }
    }

    pub(super) fn appearance_draft_mut(&mut self, field: AppearanceField) -> &mut TextEdit {
        match field {
            AppearanceField::PanelOpacity => &mut self.appearance.opacity_draft,
            AppearanceField::FontScale => &mut self.appearance.font_scale_draft,
        }
    }

    pub(super) fn appearance_draft(&self, field: AppearanceField) -> &TextEdit {
        match field {
            AppearanceField::PanelOpacity => &self.appearance.opacity_draft,
            AppearanceField::FontScale => &self.appearance.font_scale_draft,
        }
    }

    pub fn appearance_field_active(&self, field: AppearanceField) -> bool {
        self.appearance.edit_field == Some(field)
    }

    pub fn sync_appearance_drafts(&mut self) {
        let opacity = self.settings.panel_opacity.to_string();
        let scale = self.settings.font_scale.to_string();
        self.appearance.opacity_draft = TextEdit::new(opacity);
        self.appearance.font_scale_draft = TextEdit::new(scale);
        self.appearance.edit_field = None;
        self.appearance.replace_pending = false;
        self.appearance.select_all_pending = false;
    }

    /// Focus gained selects the whole value for type-to-replace; focus lost commits it.
    pub fn appearance_focus_changed(&mut self, field: AppearanceField, focused: bool, tx: &mut Tx) {
        if focused {
            let value = self.appearance_committed_value(field).to_string();
            let draft = self.appearance_draft_mut(field);
            draft.text = value;
            draft.anchor = 0;
            draft.focus = draft.text.len();
            self.appearance.edit_field = Some(field);
            self.appearance.replace_pending = true;
            self.appearance.select_all_pending = true;
        } else if self.appearance.edit_field == Some(field) {
            self.commit_appearance_field(field, tx);
        }
    }

    pub fn cancel_appearance_field(&mut self, field: AppearanceField) {
        let value = self.appearance_committed_value(field).to_string();
        let draft = self.appearance_draft_mut(field);
        draft.text = value;
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance.edit_field = None;
        self.appearance.replace_pending = false;
        self.appearance.select_all_pending = false;
    }

    pub fn commit_appearance_field(&mut self, field: AppearanceField, tx: &mut Tx) {
        let raw = self.appearance_draft(field).text.trim().to_owned();
        let current = self.appearance_committed_value(field);
        let (min, max) = field.bounds();
        let next = raw
            .parse::<u16>()
            .ok()
            .map(|value| value.clamp(u16::from(min), u16::from(max)) as u8)
            .unwrap_or(current);
        let normalized = next.to_string();
        let draft = self.appearance_draft_mut(field);
        draft.text = normalized;
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance.edit_field = None;
        // Keep the next typed digit replacing the whole locked value while focus remains.
        self.appearance.replace_pending = true;
        self.appearance.select_all_pending = false;
        if next == current {
            return;
        }
        match field {
            AppearanceField::PanelOpacity => self.settings.panel_opacity = next,
            AppearanceField::FontScale => self.settings.font_scale = next,
        }
        self.persist_appearance_change(tx);
    }

    /// Keep pasted or externally inserted text digits-only, at most three digits.
    pub fn appearance_draft_changed(&mut self, field: AppearanceField) {
        let sanitized: String = self
            .appearance_draft(field)
            .text
            .chars()
            .filter(char::is_ascii_digit)
            .take(3)
            .collect();
        let draft = self.appearance_draft_mut(field);
        if draft.text != sanitized {
            draft.text = sanitized;
        }
        let len = draft.text.len();
        draft.anchor = len;
        draft.focus = len;
        self.appearance.edit_field = Some(field);
        self.appearance.replace_pending = false;
        self.appearance.select_all_pending = false;
    }

    pub fn appearance_selection_changed(&mut self, field: AppearanceField) {
        if self.appearance.edit_field != Some(field) {
            return;
        }
        // A pointer press focuses the field and then places the click caret. Keep the whole-value
        // selection that focus gained so clicking a field still types to replace.
        if self.appearance.select_all_pending {
            let draft = self.appearance_draft_mut(field);
            draft.anchor = 0;
            draft.focus = draft.text.len();
            self.appearance.replace_pending = true;
            self.appearance.select_all_pending = false;
            return;
        }
        let draft = self.appearance_draft(field);
        let len = draft.text.len();
        let start = draft.anchor.min(draft.focus).min(len);
        let end = draft.anchor.max(draft.focus).min(len);
        // Keep quick-replace only while the whole value is selected; caret moves edit in place.
        self.appearance.replace_pending = len > 0 && start == 0 && end == len;
    }

    pub(super) fn appearance_type_digit(&mut self, field: AppearanceField, digit: char) {
        if self.appearance.edit_field != Some(field) {
            self.appearance.edit_field = Some(field);
            self.appearance.replace_pending = true;
        }
        let replace = self.appearance.replace_pending;
        let draft = self.appearance_draft_mut(field);
        let len = draft.text.len();
        let (start, end) = if replace {
            (0, len)
        } else {
            let mut start = draft.anchor.min(draft.focus).min(len);
            let mut end = draft.anchor.max(draft.focus).min(len);
            while !draft.text.is_char_boundary(start) {
                start -= 1;
            }
            while !draft.text.is_char_boundary(end) {
                end += 1;
            }
            (start, end)
        };
        if !replace && len - (end - start) >= 3 {
            return;
        }
        let mut next = String::with_capacity(len + 1);
        next.push_str(&draft.text[..start]);
        next.push(digit);
        next.push_str(&draft.text[end..]);
        draft.text = next;
        let caret = start + digit.len_utf8();
        draft.anchor = caret;
        draft.focus = caret;
        self.appearance.replace_pending = false;
        self.appearance.select_all_pending = false;
    }

    pub fn handle_appearance_number_key(
        &mut self,
        field: AppearanceField,
        ev: &KeyEvent,
        tx: &mut Tx,
    ) -> bool {
        let shortcut = ev.mods.ctrl || ev.mods.cmd;
        if ev.mods.alt {
            return false;
        }
        if shortcut {
            if let Some(ch) = match &ev.key {
                Key::Command(c) => Some(*c),
                Key::Text(t) if t.chars().count() == 1 => t.chars().next(),
                _ => None,
            } && ch.eq_ignore_ascii_case(&'a')
            {
                self.appearance.edit_field = Some(field);
                self.appearance.replace_pending = true;
            }
            self.appearance.select_all_pending = false;
            return false;
        }
        if ev.key == Key::Enter {
            self.commit_appearance_field(field, tx);
            return true;
        }
        if ev.key == Key::Escape {
            self.cancel_appearance_field(field);
            return true;
        }
        if ev.mods.shift
            && matches!(
                ev.key,
                Key::Left | Key::Right | Key::Home | Key::End | Key::Up | Key::Down
            )
        {
            self.appearance.replace_pending = false;
            self.appearance.select_all_pending = false;
            return false;
        }
        if matches!(
            ev.key,
            Key::Left | Key::Right | Key::Home | Key::End | Key::Up | Key::Down | Key::Tab
        ) {
            self.appearance.replace_pending = false;
            self.appearance.select_all_pending = false;
            return false;
        }
        if matches!(ev.key, Key::Backspace | Key::Delete) {
            if self.appearance.edit_field != Some(field) {
                self.appearance.edit_field = Some(field);
                self.appearance.replace_pending = true;
            }
            if self.appearance.replace_pending {
                let draft = self.appearance_draft_mut(field);
                draft.text.clear();
                draft.anchor = 0;
                draft.focus = 0;
                self.appearance.replace_pending = false;
                self.appearance.select_all_pending = false;
                return true;
            }
            return false;
        }
        let digit = match &ev.key {
            Key::Text(t) if !ev.mods.shift && t.chars().count() == 1 => {
                t.chars().next().filter(char::is_ascii_digit)
            }
            Key::Command(c) if !ev.mods.shift && c.is_ascii_digit() => Some(*c),
            _ => None,
        };
        if let Some(digit) = digit {
            self.appearance_type_digit(field, digit);
            return true;
        }
        matches!(ev.key, Key::Text(_) | Key::Command(_))
    }

    pub fn reset_appearance_sizes(&mut self, tx: &mut Tx) {
        let defaults = (
            crate::theme::DEFAULT_PANEL_OPACITY,
            crate::theme::DEFAULT_FONT_SCALE,
        );
        if (self.settings.panel_opacity, self.settings.font_scale) == defaults {
            self.sync_appearance_drafts();
            return;
        }
        self.settings.panel_opacity = defaults.0;
        self.settings.font_scale = defaults.1;
        self.persist_appearance_change(tx);
        self.sync_appearance_drafts();
    }

    pub fn toggle_acrylic_material(&mut self, tx: &mut Tx) {
        // Light themes always render a solid tint; keep the stored preference for dark themes.
        if crate::theme::ThemePreset::from_key(&self.settings.theme).is_light() {
            return;
        }
        self.settings.acrylic_material = !self.settings.acrylic_material;
        self.persist_appearance_change(tx);
    }
}
