use super::*;

pub(super) fn suggestions(input: &SearchInput<'_>, has_clips: bool) -> Vec<ResultRow> {
    const RECENT_LIMIT: usize = 4;
    const COMMAND_LIMIT: usize = 2;
    const DASHBOARD_SCOPES: [Scope; 6] = [
        Scope::Clipboard,
        Scope::Files,
        Scope::Windows,
        Scope::Emoji,
        Scope::System,
        Scope::Commands,
    ];
    let builtins = builtin_candidates(input.paused, has_clips);
    let clip_text = input
        .clipboard
        .iter()
        .find(|c| !c.is_image() && !c.is_files())
        .map(|c| c.text.as_str())
        .unwrap_or("");
    let mut rows: Vec<ResultRow> = Vec::new();
    let mut included: Vec<String> = Vec::new();

    // 1. Pinned items (apps, commands, quicklinks, snippets, windows, clipboard, plugins, views, builtins).
    for id in input.pinned {
        if included.iter().any(|x| x == id) || input.hidden.iter().any(|h| h == id) {
            continue;
        }
        if let Some(app) = input.catalog.apps.iter().find(|a| &a.id == id) {
            included.push(id.clone());
            rows.push(app_row(app, false).pinned(true).in_section(Section::Pinned));
        } else if let Some(command) = input.catalog.commands.iter().find(|c| &c.id == id) {
            included.push(id.clone());
            let row = match &command.quicklink {
                Some(link) => recent_quicklink_row(command, link, clip_text),
                None => command_row(command, false),
            }
            .with_alias(alias_for(input, id))
            .pinned(true)
            .in_section(Section::Pinned);
            rows.push(row);
        } else if let Some(snippet) = input.catalog.snippets.iter().find(|s| &s.id == id) {
            included.push(id.clone());
            rows.push(
                snippet_row(snippet, false)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(window) = input.windows.iter().find(|w| &w.id() == id) {
            included.push(id.clone());
            rows.push(window_row(window, true).in_section(Section::Pinned));
        } else if let Some(clip) = input.clipboard.iter().find(|c| &c.id == id) {
            included.push(id.clone());
            rows.push(
                clip_row(clip, input.now)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(rest) = id.strip_prefix("plugin:")
            && let Some((plugin_id, command_id)) = rest.split_once(':')
            && let Some(plugin) = input
                .plugins
                .iter()
                .find(|plugin| plugin.manifest.id == plugin_id)
            && let Some(command) = plugin
                .manifest
                .commands
                .iter()
                .find(|command| command.id == command_id && command.mode != CommandMode::Index)
        {
            let alias = crate::plugins::effective_plugin_keyword(
                plugin_id,
                command,
                input.view_keywords,
                input.plugin_keywords,
            )
            .or_else(|| alias_for(input, id));
            included.push(id.clone());
            rows.push(plugin_command_row(plugin, command, alias, Section::Pinned).pinned(true));
        } else if let Some(rest) = id.strip_prefix("plugin-index:")
            && let Some((plugin_id, entry_id)) = rest.split_once(':')
            && let Some(entry) = input
                .plugin_indices
                .get(plugin_id)
                .and_then(|entries| entries.iter().find(|entry| entry.id == entry_id))
        {
            included.push(id.clone());
            rows.push(
                ResultRow::new(
                    id.clone(),
                    RowKind::Plugin,
                    entry.title.clone(),
                    entry
                        .subtitle
                        .clone()
                        .unwrap_or_else(|| "Plugin result".into()),
                    Action::PluginIndexEntry {
                        plugin_id: plugin_id.to_owned(),
                        entry: entry.clone(),
                    },
                )
                .in_section(Section::Pinned)
                .pinned(true)
                .with_alias(alias_for(input, id)),
            );
        } else if let Some(scope_key) = id.strip_prefix("view:")
            && let Some(scope) = DASHBOARD_SCOPES
                .iter()
                .copied()
                .find(|scope| scope.key() == scope_key)
        {
            included.push(id.clone());
            rows.push(
                view_row(scope, input.view_keywords)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        } else if let Some(builtin) = builtins.iter().find(|b| &b.id == id) {
            let badge = alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
            included.push(id.clone());
            rows.push(
                builtin
                    .row
                    .clone()
                    .with_alias(badge)
                    .pinned(true)
                    .in_section(Section::Pinned),
            );
        }
    }

    // 2. Recent launches across all item kinds, ordered by most recently used.
    enum RecentTarget {
        App(usize),
        Command(usize),
        Snippet(usize),
        PluginCommand(usize, usize),
        PluginIndex(String, usize),
        View(Scope),
        Builtin(usize),
    }
    let mut recents: Vec<(String, u64, f64, RecentTarget)> = Vec::new();
    for (idx, app) in input.catalog.apps.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &app.id)
            || included.iter().any(|x| x == &app.id)
            || (app.tier != AppTier::App && !input.options.include_noise)
        {
            continue;
        }
        let last_used = input.usage.last_used(&app.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&app.id, input.now);
            recents.push((app.id.clone(), last_used, heat, RecentTarget::App(idx)));
        }
    }
    for (idx, command) in input.catalog.commands.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &command.id)
            || included.iter().any(|x| x == &command.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&command.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&command.id, input.now);
            recents.push((
                command.id.clone(),
                last_used,
                heat,
                RecentTarget::Command(idx),
            ));
        }
    }
    for (idx, snippet) in input.catalog.snippets.iter().enumerate() {
        if input.hidden.iter().any(|h| h == &snippet.id)
            || included.iter().any(|x| x == &snippet.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&snippet.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&snippet.id, input.now);
            recents.push((
                snippet.id.clone(),
                last_used,
                heat,
                RecentTarget::Snippet(idx),
            ));
        }
    }
    for (p_idx, plugin) in input.plugins.iter().enumerate() {
        for (c_idx, command) in plugin.manifest.commands.iter().enumerate() {
            if matches!(command.mode, CommandMode::Index) {
                continue;
            }
            let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
                continue;
            }
            let last_used = input.usage.last_used(&id);
            if last_used > 0 {
                let heat = input.usage.hotness(&id, input.now);
                recents.push((
                    id,
                    last_used,
                    heat,
                    RecentTarget::PluginCommand(p_idx, c_idx),
                ));
            }
        }
    }
    for (plugin_id, entries) in input.plugin_indices {
        for (e_idx, entry) in entries.iter().enumerate() {
            let id = format!("plugin-index:{plugin_id}:{}", entry.id);
            if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
                continue;
            }
            let last_used = input.usage.last_used(&id);
            if last_used > 0 {
                let heat = input.usage.hotness(&id, input.now);
                recents.push((
                    id,
                    last_used,
                    heat,
                    RecentTarget::PluginIndex(plugin_id.clone(), e_idx),
                ));
            }
        }
    }
    for scope in DASHBOARD_SCOPES {
        let id = format!("view:{}", scope.key());
        if input.hidden.iter().any(|h| h == &id) || included.iter().any(|x| x == &id) {
            continue;
        }
        let last_used = input.usage.last_used(&id);
        if last_used > 0 {
            let heat = input.usage.hotness(&id, input.now);
            recents.push((id, last_used, heat, RecentTarget::View(scope)));
        }
    }
    for (idx, builtin) in builtins.iter().enumerate() {
        if !is_recentable_builtin(&builtin.row.action)
            || input.hidden.iter().any(|h| h == &builtin.id)
            || included.iter().any(|x| x == &builtin.id)
        {
            continue;
        }
        let last_used = input.usage.last_used(&builtin.id);
        if last_used > 0 {
            let heat = input.usage.hotness(&builtin.id, input.now);
            recents.push((
                builtin.id.clone(),
                last_used,
                heat,
                RecentTarget::Builtin(idx),
            ));
        }
    }
    recents.sort_by(|a, b| {
        b.1.cmp(&a.1)
            .then_with(|| b.2.total_cmp(&a.2))
            .then_with(|| a.0.cmp(&b.0))
    });
    for (id, _, _, target) in recents.into_iter().take(RECENT_LIMIT) {
        let row = match target {
            RecentTarget::App(idx) => {
                app_row(&input.catalog.apps[idx], true).with_alias(alias_for(input, &id))
            }
            RecentTarget::Command(idx) => {
                let command = &input.catalog.commands[idx];
                match &command.quicklink {
                    Some(link) => recent_quicklink_row(command, link, clip_text),
                    None => command_row(command, true),
                }
                .with_alias(alias_for(input, &id))
            }
            RecentTarget::Snippet(idx) => {
                let snippet = &input.catalog.snippets[idx];
                snippet_row(snippet, false).with_alias(
                    alias_for(input, &id)
                        .or_else(|| snippet_keywords(snippet).first().map(|s| (*s).to_owned())),
                )
            }
            RecentTarget::PluginCommand(p_idx, c_idx) => {
                let plugin = &input.plugins[p_idx];
                let command = &plugin.manifest.commands[c_idx];
                let alias = crate::plugins::effective_plugin_keyword(
                    &plugin.manifest.id,
                    command,
                    input.view_keywords,
                    input.plugin_keywords,
                )
                .or_else(|| alias_for(input, &id));
                plugin_command_row(plugin, command, alias, Section::Recent)
            }
            RecentTarget::PluginIndex(plugin_id, e_idx) => {
                let entry = &input.plugin_indices[&plugin_id][e_idx];
                ResultRow::new(
                    id.clone(),
                    RowKind::Plugin,
                    entry.title.clone(),
                    entry
                        .subtitle
                        .clone()
                        .unwrap_or_else(|| "Plugin result".into()),
                    Action::PluginIndexEntry {
                        plugin_id,
                        entry: entry.clone(),
                    },
                )
                .with_alias(alias_for(input, &id))
            }
            RecentTarget::View(scope) => view_row(scope, input.view_keywords),
            RecentTarget::Builtin(idx) => {
                let builtin = &builtins[idx];
                let badge =
                    alias_for(input, &builtin.id).or_else(|| builtin.alias.map(str::to_owned));
                builtin.row.clone().with_alias(badge)
            }
        };
        included.push(id);
        rows.push(row.in_section(Section::Recent));
    }

    // 3. Tools & Views entry points (the Option 4 dashboard list).
    for scope in DASHBOARD_SCOPES {
        let view_id = format!("view:{}", scope.key());
        if input.hidden.iter().any(|h| h == &view_id)
            || included.iter().any(|item| item == &view_id)
        {
            continue;
        }
        rows.push(view_row(scope, input.view_keywords));
    }
    let mut plugin_tool_count = 0usize;
    for plugin in input.plugins {
        let view_commands: Vec<_> = plugin
            .manifest
            .commands
            .iter()
            .filter(|command| command.mode == CommandMode::View)
            .map(|command| {
                let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
                let keyword = crate::plugins::effective_plugin_keyword(
                    &plugin.manifest.id,
                    command,
                    input.view_keywords,
                    input.plugin_keywords,
                );
                let user_alias = alias_for(input, &id);
                let has_label = keyword.is_some() || user_alias.is_some();
                (command, keyword, user_alias, has_label)
            })
            .collect();
        let has_labeled = view_commands.iter().any(|(_, _, _, has_label)| *has_label);
        for (index, (command, keyword, user_alias, has_label)) in
            view_commands.into_iter().enumerate()
        {
            if has_labeled {
                if !has_label {
                    continue;
                }
            } else if index > 0 {
                continue;
            }
            let id = format!("plugin:{}:{}", plugin.manifest.id, command.id);
            if input.hidden.iter().any(|hidden| hidden == &id)
                || included.iter().any(|item| item == &id)
            {
                continue;
            }
            let alias = keyword.or(user_alias);
            rows.push(plugin_command_row(
                plugin,
                command,
                alias,
                Section::ToolsAndViews,
            ));
            plugin_tool_count += 1;
        }
    }
    for (tool_id, builtin_id, title, subtitle, action) in [
        (
            "tool:settings",
            "builtin:settings",
            "Settings",
            "Themes, hotkeys, aliases, and diagnostics",
            BuiltinAction::OpenSettings,
        ),
        (
            "tool:guide",
            "builtin:guide",
            "Guide",
            "Keyboard shortcuts, section aliases, and examples",
            BuiltinAction::OpenGuide,
        ),
    ] {
        if input.hidden.iter().any(|h| h == builtin_id || h == tool_id)
            || included
                .iter()
                .any(|item| item == builtin_id || item == tool_id)
        {
            continue;
        }
        rows.push(
            ResultRow::new(
                tool_id,
                RowKind::Action,
                title,
                subtitle,
                Action::Builtin(action),
            )
            .in_section(Section::ToolsAndViews),
        );
    }

    // 4. Custom commands and snippets (maintenance built-ins stay out of idle).
    let mut command_count = 0usize;
    for command in &input.catalog.commands {
        if command_count >= COMMAND_LIMIT {
            break;
        }
        if command.quicklink.is_some()
            || input.hidden.iter().any(|h| h == &command.id)
            || included.iter().any(|x| x == &command.id)
        {
            continue;
        }
        let row = command_row(command, false).in_section(Section::Commands);
        included.push(command.id.clone());
        rows.push(row);
        command_count += 1;
    }
    for snippet in &input.catalog.snippets {
        if command_count >= COMMAND_LIMIT {
            break;
        }
        if input.hidden.iter().any(|h| h == &snippet.id)
            || included.iter().any(|x| x == &snippet.id)
        {
            continue;
        }
        let row = snippet_row(snippet, false).in_section(Section::Commands);
        included.push(snippet.id.clone());
        rows.push(row);
        command_count += 1;
    }

    for row in &mut rows {
        if row.alias.is_none() {
            row.alias = alias_for(input, &row.id);
        }
    }
    let idle_limit = SUGGESTION_LIMIT.saturating_add(plugin_tool_count);
    rows.truncate(idle_limit);
    rows
}
