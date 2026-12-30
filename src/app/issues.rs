use super::AppState;

impl AppState {
    /// Append an issue to the persistent startup warning banner.
    pub fn add_startup_warning(&mut self, message: String) {
        self.startup_warning = Some(match self.startup_warning.take() {
            Some(existing) => format!("{existing} - {message}"),
            None => message,
        });
    }

    /// Whether any persistent warning banner would be shown, without cloning issue strings.
    pub fn has_persistent_issues(&self) -> bool {
        self.startup_warning.is_some()
            || !self.config_issues.is_empty()
            || !self.hotkeys.issues.is_empty()
            || !self.files.index.issues.is_empty()
            || self.catalog.data.all_issues().next().is_some()
    }

    /// Issues shown in the persistent warning banner(s).
    pub fn persistent_issues(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(warning) = &self.startup_warning {
            out.push(warning.clone());
        }
        out.extend(self.config_issues.iter().cloned());
        out.extend(self.hotkeys.issues.iter().cloned());
        out.extend(self.files.index.issues.iter().cloned());
        out.extend(self.catalog.data.all_issues().cloned());
        out
    }
}
