use super::AppState;
use rune::Pixels;
use std::collections::HashSet;
use std::path::PathBuf;

impl AppState {
    /// Look up a decoded plugin icon, preferring a per-command override over the manifest icon.
    #[cfg(test)]
    pub fn plugin_icon(&self, plugin_id: &str, command_id: Option<&str>) -> Option<&Pixels> {
        self.plugin_icon_for(plugin_id, command_id)
            .map(|(pixels, _)| pixels)
    }

    pub fn plugin_icon_for(
        &self,
        plugin_id: &str,
        command_id: Option<&str>,
    ) -> Option<(&Pixels, bool)> {
        if let Some(command_id) = command_id {
            let key = format!("plugin:{plugin_id}:{command_id}");
            if let Some(pixels) = self.plugins.icons.get(&key) {
                return Some((pixels, self.plugins.icons_monochrome.contains(&key)));
            }
        }
        let key = format!("plugin:{plugin_id}");
        self.plugins
            .icons
            .get(&key)
            .map(|pixels| (pixels, self.plugins.icons_monochrome.contains(&key)))
    }

    pub(super) fn reload_plugin_icons(&mut self) {
        let mut desired: Vec<(String, PathBuf, String)> = Vec::new();
        let mut active_keys: HashSet<String> = HashSet::new();
        for plugin in &self.plugins.installed {
            let plugin_id = &plugin.manifest.id;
            if let Some(rel) = &plugin.manifest.icon {
                let key = format!("plugin:{plugin_id}");
                active_keys.insert(key.clone());
                desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
            }
            for command in &plugin.manifest.commands {
                if let Some(rel) = &command.icon {
                    let key = format!("plugin:{plugin_id}:{}", command.id);
                    active_keys.insert(key.clone());
                    desired.push((key, plugin.plugin_dir.clone(), rel.clone()));
                }
            }
        }
        self.plugins
            .icons
            .retain(|key, _| active_keys.contains(key));
        self.plugins
            .icons_monochrome
            .retain(|key| active_keys.contains(key));
        self.plugins
            .icon_mtimes
            .retain(|key, _| active_keys.contains(key));

        for (key, plugin_dir, rel) in desired {
            let path = crate::plugins::join_relative_normalized(&plugin_dir, &rel);
            let mtime = std::fs::metadata(&path)
                .ok()
                .and_then(|m| m.modified().ok());
            if self.plugins.icon_mtimes.get(&key) == Some(&(path.clone(), mtime))
                && self.plugins.icons.contains_key(&key)
            {
                continue;
            }
            if let Some((width, height, rgba, is_monochrome)) =
                crate::plugins::artwork::load_plugin_icon_themed(&plugin_dir, &rel, 64)
            {
                self.plugins
                    .icons
                    .insert(key.clone(), Pixels::from_rgba(width, height, rgba));
                if is_monochrome {
                    self.plugins.icons_monochrome.insert(key.clone());
                } else {
                    self.plugins.icons_monochrome.remove(&key);
                }
                self.plugins.icon_mtimes.insert(key, (path, mtime));
            } else {
                self.plugins.icons.remove(&key);
                self.plugins.icons_monochrome.remove(&key);
                self.plugins.icon_mtimes.remove(&key);
            }
        }
    }
}
