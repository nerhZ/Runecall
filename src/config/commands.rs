use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;
use url::Url;

use super::atomic::write_atomic_bytes;
use super::paths::write_new_file;
use super::templates::DEFAULT_COMMANDS_TEMPLATE;
use crate::app::{AppState, StatePaths};
use crate::catalog::slugify;
use crate::model::{CommandEntry, LaunchTarget};

/// Save custom commands, quicklinks, and snippets to `commands.toml` atomically.
pub fn save_commands_file(
    path: &Path,
    commands: &[CommandEntry],
    snippets: &[crate::model::SnippetEntry],
) -> Result<(), String> {
    let ts = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let list =
        |items: &[String]| -> String { items.iter().map(|s| ts(s)).collect::<Vec<_>>().join(", ") };
    let mut out = String::from("# Runecall custom commands, quicklinks, and snippets.\n");
    for cmd in commands {
        out.push_str("\n[[commands]]\n");
        out.push_str(&format!("name = {}\n", ts(&cmd.name)));
        if !cmd.subtitle.is_empty() {
            out.push_str(&format!("subtitle = {}\n", ts(&cmd.subtitle)));
        }
        if !cmd.keywords.is_empty() {
            out.push_str(&format!("keywords = [{}]\n", list(&cmd.keywords)));
        }
        if !cmd.hotkey.is_empty() {
            out.push_str(&format!("hotkey = {}\n", ts(&cmd.hotkey)));
        }
        if let Some(ql) = &cmd.quicklink {
            out.push_str(&format!(
                "action = {{ type = \"quicklink\", pattern = {}, url = {} }}\n",
                ts(&ql.pattern),
                ts(&ql.url_template)
            ));
        } else {
            match &cmd.target {
                LaunchTarget::Url(url) => {
                    out.push_str(&format!(
                        "action = {{ type = \"url\", url = {} }}\n",
                        ts(url)
                    ));
                }
                LaunchTarget::App { path, args } => {
                    out.push_str(&format!(
                        "action = {{ type = \"app\", path = {}, args = [{}] }}\n",
                        ts(&path.to_string_lossy()),
                        list(args)
                    ));
                }
                LaunchTarget::Script {
                    program,
                    args,
                    cwd,
                    output,
                    pattern,
                } => {
                    let mut fields = vec![
                        "type = \"script\"".to_owned(),
                        format!("program = {}", ts(program)),
                        format!("args = [{}]", list(args)),
                    ];
                    if let Some(cwd) = cwd {
                        fields.push(format!("cwd = {}", ts(&cwd.to_string_lossy())));
                    }
                    if let Some(pattern) = pattern {
                        fields.push(format!("pattern = {}", ts(pattern)));
                    }
                    if *output != crate::model::ScriptOutputMode::Silent {
                        fields.push(format!("output = {}", ts(output.config_name())));
                    }
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
                LaunchTarget::Workflow(workflow) => {
                    let mut fields = vec!["type = \"workflow\"".to_owned()];
                    if workflow.on_error != crate::model::WorkflowOnError::Stop {
                        fields.push(format!(
                            "on_error = {}",
                            ts(workflow.on_error.config_name())
                        ));
                    }
                    let steps = workflow
                        .steps
                        .iter()
                        .map(workflow_step_toml)
                        .collect::<Result<Vec<_>, _>>()?
                        .join(", ");
                    fields.push(format!("steps = [{steps}]"));
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
                LaunchTarget::Shortcut(path) => {
                    out.push_str(&format!(
                        "action = {{ type = \"shortcut\", path = {} }}\n",
                        ts(&path.to_string_lossy())
                    ));
                }
                LaunchTarget::PackagedApp {
                    app_id,
                    name,
                    icon_key,
                } => {
                    let mut fields = vec![
                        "type = \"packaged_app\"".to_owned(),
                        format!("app_id = {}", ts(app_id)),
                        format!("name = {}", ts(name)),
                    ];
                    if let Some(icon_key) = icon_key {
                        fields.push(format!("icon_key = {}", ts(icon_key)));
                    }
                    out.push_str(&format!("action = {{ {} }}\n", fields.join(", ")));
                }
            }
        }
    }
    for sn in snippets {
        out.push_str("\n[[snippets]]\n");
        out.push_str(&format!("name = {}\n", ts(&sn.name)));
        if let Some(pattern) = &sn.pattern {
            out.push_str(&format!("pattern = {}\n", ts(pattern)));
        } else if let Some(kw) = &sn.keyword {
            out.push_str(&format!("keyword = {}\n", ts(kw)));
        }
        if !sn.hotkey.is_empty() {
            out.push_str(&format!("hotkey = {}\n", ts(&sn.hotkey)));
        }
        out.push_str(&format!("text = {}\n", ts(&sn.text)));
    }
    write_atomic_bytes(path, out.as_bytes())
}

#[derive(Clone, Debug, Default)]
pub struct LoadedCommands {
    pub commands: Vec<CommandEntry>,
    pub snippets: Vec<crate::model::SnippetEntry>,
    pub issues: Vec<String>,
    pub mtime: Option<SystemTime>,
    pub parse_failed: bool,
}

/// Reload `commands.toml` only when its modification time changed since the last load.
/// Keeps the last-good catalogue on a TOML syntax error and refreshes icons when entries change.
pub fn reload_commands_if_changed(state: &mut AppState) {
    let Some(path) = state.paths.commands.clone() else {
        return;
    };
    let mtime = fs::metadata(&path)
        .ok()
        .and_then(|meta| meta.modified().ok());
    if mtime.is_some() && state.catalog.commands_mtime == mtime {
        return;
    }
    let loaded = load_commands_from_paths(&state.paths);
    let keep_last_good = loaded.parse_failed
        && (!state.catalog.data.commands.is_empty() || !state.catalog.data.snippets.is_empty());
    let mut changed = false;
    if !keep_last_good {
        changed = state.catalog.data.commands != loaded.commands
            || state.catalog.data.snippets != loaded.snippets;
        state.catalog.data.commands = loaded.commands;
        state.catalog.data.snippets = loaded.snippets;
    }
    state.catalog.data.issues = loaded.issues;
    state.catalog.commands_mtime = loaded.mtime;
    if state.hotkeys.ready {
        state.sync_entry_hotkeys();
    }
    state.invalidate_snapshot();
    if changed {
        state.sync_visible_icons();
    }
}

/// Parse `commands.toml`. A missing file is recreated from the commented template.
pub fn load_commands_from_paths(paths: &StatePaths) -> LoadedCommands {
    let Some(path) = paths.commands.clone() else {
        return LoadedCommands::default();
    };
    if !path.exists() {
        if let Some(parent) = path.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            return LoadedCommands {
                issues: vec![format!("Could not create {}: {err}", parent.display())],
                ..Default::default()
            };
        }
        if let Err(err) = write_new_file(&path, DEFAULT_COMMANDS_TEMPLATE) {
            return LoadedCommands {
                issues: vec![format!("Could not create {}: {err}", path.display())],
                ..Default::default()
            };
        }
    }
    let mtime = fs::metadata(&path)
        .ok()
        .and_then(|meta| meta.modified().ok());
    let raw = match fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => {
            return LoadedCommands {
                issues: vec![format!("Could not read commands.toml: {err}")],
                mtime,
                ..Default::default()
            };
        }
    };
    let mut loaded = parse_commands(&raw);
    loaded.mtime = mtime;
    loaded
}

/// Parse the contents of a `commands.toml` file, collecting per-command errors without dropping
/// valid neighbours. Supports `[[commands]]` and `[[snippets]]`.
pub fn parse_commands(raw: &str) -> LoadedCommands {
    let mut loaded = LoadedCommands::default();
    let root: toml::Table = match toml::from_str(raw) {
        Ok(table) => table,
        Err(err) => {
            loaded.parse_failed = true;
            loaded
                .issues
                .push(format!("commands.toml: {}", one_line(&err.to_string())));
            return loaded;
        }
    };
    for key in root.keys() {
        if key != "commands" && key != "snippets" {
            loaded.issues.push(format!(
                "commands.toml: unknown top-level key `{key}` (expected `commands` or `snippets`)"
            ));
        }
    }
    let mut ids: HashSet<String> = HashSet::new();
    let mut snippet_ids: HashSet<String> = HashSet::new();

    if let Some(value) = root.get("commands") {
        if let Some(items) = value.as_array() {
            for (index, item) in items.iter().enumerate() {
                let position = index + 1;
                let name_hint = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("unnamed");
                let raw_command: RawCommand = match item.clone().try_into() {
                    Ok(command) => command,
                    Err(err) => {
                        loaded.issues.push(format!(
                            "commands.toml: command #{position} (\"{name_hint}\"): {}",
                            one_line(&err.to_string())
                        ));
                        continue;
                    }
                };
                match validate_command(raw_command) {
                    Ok(mut candidate) => {
                        candidate.id = unique_command_id(&candidate.id, &mut ids);
                        loaded.commands.push(candidate);
                    }
                    Err(message) => loaded.issues.push(format!(
                        "commands.toml: command #{position} (\"{name_hint}\"): {message}"
                    )),
                }
            }
        } else {
            loaded.parse_failed = true;
            loaded.issues.push(
                "commands.toml: `commands` must be an array of [[commands]] tables".to_owned(),
            );
        }
    }

    if let Some(value) = root.get("snippets") {
        if let Some(items) = value.as_array() {
            for (index, item) in items.iter().enumerate() {
                let position = index + 1;
                let name_hint = item
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|name| !name.is_empty())
                    .unwrap_or("unnamed");
                let raw_snippet: RawSnippet = match item.clone().try_into() {
                    Ok(snippet) => snippet,
                    Err(err) => {
                        loaded.issues.push(format!(
                            "commands.toml: snippet #{position} (\"{name_hint}\"): {}",
                            one_line(&err.to_string())
                        ));
                        continue;
                    }
                };
                match validate_snippet(raw_snippet) {
                    Ok(mut snippet) => {
                        snippet.id = unique_id(&snippet.id, &mut snippet_ids);
                        loaded.snippets.push(snippet);
                    }
                    Err(message) => loaded.issues.push(format!(
                        "commands.toml: snippet #{position} (\"{name_hint}\"): {message}"
                    )),
                }
            }
        } else {
            loaded.parse_failed = true;
            loaded.issues.push(
                "commands.toml: `snippets` must be an array of [[snippets]] tables".to_owned(),
            );
        }
    }

    loaded
}

pub(super) fn unique_id(base: &str, ids: &mut HashSet<String>) -> String {
    if ids.insert(base.to_owned()) {
        return base.to_owned();
    }
    let mut suffix = 2usize;
    loop {
        let candidate = format!("{base}-{suffix}");
        if ids.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

pub(super) fn unique_command_id(base: &str, ids: &mut HashSet<String>) -> String {
    unique_id(base, ids)
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawSnippet {
    name: String,
    #[serde(default)]
    keyword: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    hotkey: Option<String>,
    text: String,
}

/// Whether a chord can be registered as a global shortcut.
///
/// Keep this in sync with entry-hotkey registration: parsing alone accepts incomplete chords,
/// and a modifier is required so ordinary typing never becomes a global accelerator.
pub fn valid_hotkey_chord(chord: &str) -> bool {
    chord
        .parse::<rune::Shortcut>()
        .ok()
        .is_some_and(|shortcut| shortcut.require_modifier().is_ok())
}

pub(super) fn validate_entry_hotkey(raw: Option<String>) -> Result<String, String> {
    let trimmed = raw.unwrap_or_default().trim().to_owned();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let shortcut = trimmed
        .parse::<rune::Shortcut>()
        .map_err(|err| format!("invalid hotkey `{trimmed}`: {err}"))?;
    shortcut
        .require_modifier()
        .map_err(|err| format!("invalid hotkey `{trimmed}`: {err}"))?;
    Ok(trimmed)
}

pub(super) fn validate_snippet(raw: RawSnippet) -> Result<crate::model::SnippetEntry, String> {
    build_snippet_entry(
        &raw.name,
        raw.keyword.as_deref(),
        raw.pattern.as_deref(),
        &raw.text,
        raw.hotkey.as_deref().unwrap_or(""),
    )
}

pub(super) const RESERVED_SNIPPET_PLACEHOLDERS: &[&str] = &[
    "date",
    "time",
    "clipboard",
    "cursor",
    "uuid",
    "random",
    "datetime",
];

/// Validate and build a snippet entry shared by `commands.toml` loading and the Library form.
pub fn build_snippet_entry(
    name: &str,
    keyword: Option<&str>,
    pattern: Option<&str>,
    text: &str,
    hotkey: &str,
) -> Result<crate::model::SnippetEntry, String> {
    let name = name.trim().to_owned();
    if name.is_empty() {
        return Err("name cannot be empty".to_owned());
    }
    if text.trim().is_empty() {
        return Err("text cannot be empty".to_owned());
    }
    if text.chars().count() > 64_000 {
        return Err("text is too long (64,000 characters max)".to_owned());
    }
    let mut keyword = keyword
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty());
    let pattern = pattern
        .map(|p| p.trim().to_owned())
        .filter(|p| !p.is_empty());
    let mut normalized_pattern = None;
    if let Some(raw_pattern) = pattern {
        let parsed = crate::quicklink::parse_pattern(&raw_pattern)
            .map_err(|err| err.replace("quicklink pattern", "snippet pattern"))?;
        if !parsed.has_arguments() {
            return Err(
                "snippet.pattern must include at least one placeholder like `{query}`".to_owned(),
            );
        }
        for placeholder in &parsed.placeholders {
            if RESERVED_SNIPPET_PLACEHOLDERS
                .iter()
                .any(|reserved| reserved.eq_ignore_ascii_case(placeholder))
            {
                return Err(format!(
                    "snippet.pattern cannot use reserved placeholder `{{{placeholder}}}`"
                ));
            }
        }
        if let Some(existing) = &keyword
            && !existing.eq_ignore_ascii_case(&parsed.keyword)
        {
            return Err(format!(
                "snippet keyword `{existing}` must match the first word of pattern (`{}`)",
                parsed.keyword
            ));
        }
        let used = crate::snippets::placeholder_names(text);
        for placeholder in &parsed.placeholders {
            if !used.iter().any(|name| name == placeholder) {
                return Err(format!(
                    "snippet text must use {{{placeholder}}} when it is in the pattern"
                ));
            }
        }
        normalized_pattern = Some(format!(
            "{} {}",
            parsed.keyword,
            parsed
                .placeholders
                .iter()
                .map(|name| format!("{{{name}}}"))
                .collect::<Vec<_>>()
                .join(" ")
        ));
        keyword = Some(parsed.keyword);
    }
    let hotkey = validate_entry_hotkey((!hotkey.trim().is_empty()).then(|| hotkey.to_owned()))?;
    Ok(crate::model::SnippetEntry {
        id: format!("snippet:{}", slugify(&name)),
        name,
        keyword,
        pattern: normalized_pattern,
        text: text.to_owned(),
        hotkey,
    })
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawCommand {
    name: String,
    #[serde(default)]
    subtitle: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    #[serde(default)]
    hotkey: Option<String>,
    action: RawAction,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawAction {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    steps: Option<Vec<RawWorkflowStep>>,
    #[serde(default)]
    on_error: Option<String>,
    #[serde(default)]
    app_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    icon_key: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawWorkflowStep {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    output: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    duration: Option<String>,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    ms: Option<u64>,
}

pub(super) fn is_local_quicklink_template(template: &str) -> bool {
    let bytes = template.as_bytes();
    let drive_absolute = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    drive_absolute
        || crate::path_browse::has_device_namespace_prefix(template)
        || crate::path_browse::has_unc_prefix(template)
}

pub(super) fn validate_local_quicklink_template(template: &str) -> Result<(), String> {
    let bytes = template.as_bytes();
    let drive_absolute = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    if drive_absolute {
        let rest = &template[3..];
        for part in rest.split(['\\', '/']) {
            if part == ".."
                || part.contains([':', '*', '?', '"', '<', '>', '|'])
                || part.chars().any(char::is_control)
            {
                return Err("local quicklink paths cannot contain `..`, drive/ADS colons, wildcards, or control characters".to_owned());
            }
        }
        return Ok(());
    }
    if crate::path_browse::has_device_namespace_prefix(template) {
        return Err("local quicklink paths cannot use device namespaces".to_owned());
    }
    if !crate::path_browse::has_unc_prefix(template) {
        return Err(
            "quicklink target must be an http(s):// URL or an absolute local file/folder path"
                .to_owned(),
        );
    }
    let parts: Vec<&str> = template[2..]
        .split(['\\', '/'])
        .filter(|part| !part.is_empty())
        .collect();
    if parts.len() < 2 {
        return Err("local UNC quicklinks need a server and share name".to_owned());
    }
    for part in parts {
        if part == ".."
            || part == "."
            || part.contains([':', '*', '?', '"', '<', '>', '|'])
            || part.chars().any(char::is_control)
        {
            return Err(
                "local quicklink paths cannot contain `.`/`..`, colons, wildcards, or control characters"
                    .to_owned(),
            );
        }
    }
    Ok(())
}

/// Validate a substituted local quicklink argument as a single safe path component.
pub fn validate_local_quicklink_component(value: &str) -> Result<(), String> {
    if value.is_empty() {
        return Err("local quicklink arguments cannot be empty".to_owned());
    }
    let clean = crate::path_browse::validate_entry_name(value)
        .map_err(|err| format!("invalid local quicklink argument: {err}"))?;
    if clean != value {
        return Err(
            "local quicklink arguments cannot have leading or trailing whitespace".to_owned(),
        );
    }
    Ok(())
}

/// Parse and validate a quicklink pattern/template pair for config loading, Settings Library, and
/// quicklink row construction.
pub fn build_quicklink(
    raw_pattern: &str,
    raw_template: &str,
) -> Result<crate::model::Quicklink, String> {
    let raw_pattern = raw_pattern.trim();
    if raw_pattern.is_empty() {
        return Err("pattern is required (for example \"gh {query}\")".to_owned());
    }
    let parsed_pattern = crate::quicklink::parse_pattern(raw_pattern)?;
    let template = raw_template.trim();
    if template.is_empty() {
        return Err("url is required".to_owned());
    }
    let template_placeholders = crate::quicklink::template_placeholders(template)
        .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
    for name in &template_placeholders {
        if name != "clipboard" && !parsed_pattern.placeholders.contains(name) {
            return Err(format!(
                "quicklink url placeholder {{{name}}} must appear in the pattern"
            ));
        }
    }
    for name in &parsed_pattern.placeholders {
        if !template_placeholders.contains(name) {
            return Err(format!(
                "quicklink url must contain {{{name}}} when the pattern takes arguments"
            ));
        }
    }
    let has_scheme = template.contains("://");
    if has_scheme {
        let probe = crate::quicklink::expand_template(template, |_| Some("probe".to_owned()))
            .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
        let parsed = Url::parse(&probe)
            .map_err(|err| format!("invalid quicklink url `{template}`: {err}"))?;
        if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
            return Err("quicklink url must be an http:// or https:// URL with a host".to_owned());
        }
    } else if is_local_quicklink_template(template) {
        validate_local_quicklink_template(template)?;
    } else {
        return Err(
            "quicklink target must be an http(s):// URL or a local file/folder path".to_owned(),
        );
    }
    let normalized_pattern = if parsed_pattern.placeholders.is_empty() {
        parsed_pattern.keyword.clone()
    } else {
        format!(
            "{} {}",
            parsed_pattern.keyword,
            parsed_pattern
                .placeholders
                .iter()
                .map(|name| format!("{{{name}}}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    };
    Ok(crate::model::Quicklink {
        pattern: normalized_pattern,
        url_template: template.to_owned(),
    })
}

pub(super) fn validate_workflow(
    steps: Option<Vec<RawWorkflowStep>>,
    on_error: Option<&str>,
) -> Result<crate::model::Workflow, String> {
    use crate::model::{Workflow, WorkflowOnError};
    let on_error = match on_error {
        None => WorkflowOnError::Stop,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                return Err(
                    "workflow.on_error must be \"stop\" or \"continue\" (got empty value)"
                        .to_owned(),
                );
            }
            WorkflowOnError::parse(trimmed).ok_or_else(|| {
                format!("workflow.on_error must be \"stop\" or \"continue\" (got `{trimmed}`)")
            })?
        }
    };
    let raw_steps = steps.unwrap_or_default();
    if raw_steps.is_empty() {
        return Err("workflow.steps must include at least one step".to_owned());
    }
    if raw_steps.len() > 32 {
        return Err("workflow.steps is limited to 32 steps".to_owned());
    }
    let mut parsed = Vec::with_capacity(raw_steps.len());
    for (index, step) in raw_steps.into_iter().enumerate() {
        let position = index + 1;
        parsed.push(
            validate_workflow_step(step)
                .map_err(|err| format!("workflow step #{position}: {err}"))?,
        );
    }
    let total_wait: u64 = parsed
        .iter()
        .map(|step| match step {
            crate::model::WorkflowStep::Wait { ms } => *ms,
            _ => 0,
        })
        .sum();
    if total_wait > 5_000 {
        return Err("workflow total wait is limited to 5000 ms".to_owned());
    }
    Ok(Workflow {
        steps: parsed,
        on_error,
    })
}

pub(super) fn validate_workflow_step(
    step: RawWorkflowStep,
) -> Result<crate::model::WorkflowStep, String> {
    use crate::model::{ScriptOutputMode, SystemAction, WorkflowStep};
    let RawWorkflowStep {
        kind,
        path,
        args,
        url,
        program,
        cwd,
        output,
        action,
        duration,
        label,
        ms,
    } = step;
    let kind = kind.trim().to_ascii_lowercase();
    let allowed: &[&str] = match kind.as_str() {
        "app" => &["path", "args"],
        "url" => &["url"],
        "script" => &["program", "args", "cwd", "output"],
        "snap" => &["action"],
        "timer" => &["duration", "label"],
        "wait" => &["ms"],
        other => {
            return Err(format!(
                "unknown step type `{other}` (expected `app`, `url`, `script`, `snap`, `timer`, or `wait`)"
            ));
        }
    };
    let mut present = Vec::new();
    if path.is_some() {
        present.push("path");
    }
    if !args.is_empty() {
        present.push("args");
    }
    if url.is_some() {
        present.push("url");
    }
    if program.is_some() {
        present.push("program");
    }
    if cwd.is_some() {
        present.push("cwd");
    }
    if output.is_some() {
        present.push("output");
    }
    if action.is_some() {
        present.push("action");
    }
    if duration.is_some() {
        present.push("duration");
    }
    if label.is_some() {
        present.push("label");
    }
    if ms.is_some() {
        present.push("ms");
    }
    let extra: Vec<&str> = present
        .into_iter()
        .filter(|field| !allowed.contains(field))
        .collect();
    if !extra.is_empty() {
        return Err(format!(
            "`{kind}` steps do not accept {}",
            extra
                .iter()
                .map(|f| format!("`{f}`"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    match kind.as_str() {
        "app" => {
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            let path = PathBuf::from(&raw_path);
            if raw_path.contains(['/', '\\']) && !path.exists() {
                return Err(format!("app path does not exist: {raw_path}"));
            }
            Ok(WorkflowStep::App { path, args })
        }
        "url" => {
            let raw_url = url.unwrap_or_default().trim().to_owned();
            if raw_url.is_empty() {
                return Err("url is required".to_owned());
            }
            let parsed =
                Url::parse(&raw_url).map_err(|err| format!("invalid url `{raw_url}`: {err}"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(format!(
                    "url must start with http:// or https:// (got `{}`)",
                    parsed.scheme()
                ));
            }
            if parsed.host_str().is_none() {
                return Err(format!("url `{raw_url}` has no host"));
            }
            Ok(WorkflowStep::Url(parsed.to_string()))
        }
        "script" => {
            let program = program.unwrap_or_default().trim().to_owned();
            if program.is_empty() {
                return Err("program is required".to_owned());
            }
            let cwd_raw = cwd.unwrap_or_default().trim().to_owned();
            let cwd = if cwd_raw.is_empty() {
                None
            } else {
                let dir = PathBuf::from(&cwd_raw);
                if !dir.is_dir() {
                    return Err(format!("script.cwd is not a directory: {cwd_raw}"));
                }
                Some(dir)
            };
            let output_raw = output.unwrap_or_default();
            let mode = ScriptOutputMode::parse(&output_raw).ok_or_else(|| {
                format!(
                    "script.output must be \"silent\", \"toast\", or \"panel\" (got `{}`)",
                    output_raw.trim()
                )
            })?;
            if mode != ScriptOutputMode::Silent {
                return Err("workflow script steps run silently (output = \"silent\")".to_owned());
            }
            Ok(WorkflowStep::Script { program, args, cwd })
        }
        "snap" => {
            let raw_action = action.unwrap_or_default().trim().to_owned();
            if raw_action.is_empty() {
                return Err("action is required (for example \"left\" or \"top right\")".to_owned());
            }
            let parsed = SystemAction::from_workflow_name(&raw_action).ok_or_else(|| {
                format!(
                    "unknown snap action `{raw_action}` (try left, right, top, bottom, top left, left third, center, maximize, always on top)"
                )
            })?;
            Ok(WorkflowStep::Snap(parsed))
        }
        "timer" => {
            let duration = duration.unwrap_or_default().trim().to_owned();
            if duration.is_empty() {
                return Err("duration is required (for example \"15m\")".to_owned());
            }
            let duration_secs = crate::timers::parse_duration(&duration).ok_or_else(|| {
                format!("invalid timer duration `{duration}` (use 15m, 1h30m, or 90s; max 24h)")
            })?;
            let label = label.unwrap_or_default().trim().to_owned();
            if label.chars().count() > 80 {
                return Err("timer label is limited to 80 characters".to_owned());
            }
            Ok(WorkflowStep::Timer {
                duration_secs,
                label,
            })
        }
        "wait" => {
            let ms = ms.ok_or_else(|| "ms is required (0 to 5000)".to_owned())?;
            if ms > 5_000 {
                return Err("wait is limited to 5000 ms".to_owned());
            }
            Ok(WorkflowStep::Wait { ms })
        }
        _ => unreachable!("workflow step kind validated above"),
    }
}

pub(super) fn workflow_step_toml(step: &crate::model::WorkflowStep) -> Result<String, String> {
    use crate::model::WorkflowStep;
    let q = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let list =
        |items: &[String]| -> String { items.iter().map(|s| q(s)).collect::<Vec<_>>().join(", ") };
    let out = match step {
        WorkflowStep::App { path, args } => format!(
            "{{ type = \"app\", path = {}, args = [{}] }}",
            q(&path.to_string_lossy()),
            list(args)
        ),
        WorkflowStep::Url(url) => format!("{{ type = \"url\", url = {} }}", q(url)),
        WorkflowStep::Script { program, args, cwd } => {
            let mut fields = vec![
                "type = \"script\"".to_owned(),
                format!("program = {}", q(program)),
                format!("args = [{}]", list(args)),
            ];
            if let Some(cwd) = cwd {
                fields.push(format!("cwd = {}", q(&cwd.to_string_lossy())));
            }
            format!("{{ {} }}", fields.join(", "))
        }
        WorkflowStep::Snap(action) => {
            let name = action.workflow_name().ok_or_else(|| {
                format!(
                    "workflow step `{}` cannot be saved as a workflow snap action",
                    action.title()
                )
            })?;
            format!("{{ type = \"snap\", action = {} }}", q(name))
        }
        WorkflowStep::Timer {
            duration_secs,
            label,
        } => {
            let mut fields = vec![
                "type = \"timer\"".to_owned(),
                format!("duration = {}", q(&workflow_duration(*duration_secs))),
            ];
            if !label.is_empty() {
                fields.push(format!("label = {}", q(label)));
            }
            format!("{{ {} }}", fields.join(", "))
        }
        WorkflowStep::Wait { ms } => format!("{{ type = \"wait\", ms = {ms} }}"),
    };
    Ok(out)
}

pub(super) fn workflow_duration(secs: u64) -> String {
    if secs > 0 && secs.is_multiple_of(3600) {
        format!("{}h", secs / 3600)
    } else if secs > 0 && secs.is_multiple_of(60) {
        format!("{}m", secs / 60)
    } else {
        format!("{secs}s")
    }
}

pub(super) fn validate_command(raw: RawCommand) -> Result<CommandEntry, String> {
    let RawCommand {
        name: raw_name,
        subtitle,
        keywords,
        hotkey,
        action,
    } = raw;
    let hotkey = validate_entry_hotkey(hotkey)?;
    let RawAction {
        kind,
        url,
        path,
        program,
        args,
        cwd,
        pattern,
        output,
        steps,
        on_error,
        app_id,
        name: action_name,
        icon_key,
    } = action;
    let name = raw_name.trim().to_owned();
    if name.is_empty() {
        return Err("name cannot be empty".to_owned());
    }
    let subtitle = subtitle.unwrap_or_default().trim().to_owned();
    let mut keywords: Vec<String> = keywords
        .into_iter()
        .map(|k| k.trim().to_owned())
        .filter(|k| !k.is_empty())
        .collect();
    let kind = kind.trim().to_ascii_lowercase();
    let reject_extra = |extra: Vec<&'static str>, kind: &str| -> Result<(), String> {
        if extra.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "`{kind}` actions do not accept {}",
                extra
                    .iter()
                    .map(|f| format!("`{f}`"))
                    .collect::<Vec<_>>()
                    .join(", ")
            ))
        }
    };
    let mut quicklink = None;
    let target = match kind.as_str() {
        "quicklink" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["url", "pattern"],
                ),
                "quicklink",
            )?;
            let raw_pattern = pattern.unwrap_or_default();
            let raw_template = url.unwrap_or_default();
            let parsed_quicklink = build_quicklink(&raw_pattern, &raw_template)?;
            let template = parsed_quicklink.url_template.clone();
            let target = if template.contains("://") {
                LaunchTarget::Url(template)
            } else {
                LaunchTarget::App {
                    path: PathBuf::from(&template),
                    args: Vec::new(),
                }
            };
            quicklink = Some(parsed_quicklink);
            target
        }
        "url" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["url"],
                ),
                "url",
            )?;
            let raw_url = url.unwrap_or_default().trim().to_owned();
            if raw_url.is_empty() {
                return Err("url is required".to_owned());
            }
            let parsed =
                Url::parse(&raw_url).map_err(|err| format!("invalid url `{raw_url}`: {err}"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(format!(
                    "url must start with http:// or https:// (got `{}`)",
                    parsed.scheme()
                ));
            }
            if parsed.host_str().is_none() {
                return Err(format!("url `{raw_url}` has no host"));
            }
            LaunchTarget::Url(parsed.to_string())
        }
        "shortcut" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["path"],
                ),
                "shortcut",
            )?;
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            LaunchTarget::Shortcut(PathBuf::from(raw_path))
        }
        "packaged_app" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["app_id", "name", "icon_key"],
                ),
                "packaged_app",
            )?;
            let app_id = app_id.unwrap_or_default().trim().to_owned();
            if app_id.is_empty() {
                return Err("app_id is required".to_owned());
            }
            let name = action_name
                .map(|name| name.trim().to_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| app_id.clone());
            let icon_key = icon_key
                .map(|key| key.trim().to_owned())
                .filter(|key| !key.is_empty());
            LaunchTarget::PackagedApp {
                app_id,
                name,
                icon_key,
            }
        }
        "app" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["path", "args"],
                ),
                "app",
            )?;
            let raw_path = path.unwrap_or_default().trim().to_owned();
            if raw_path.is_empty() {
                return Err("path is required".to_owned());
            }
            if let Some(app_id) = raw_path.strip_prefix("shell:AppsFolder\\") {
                if app_id.is_empty() {
                    return Err("app path is missing an AppsFolder app id".to_owned());
                }
                if !args.is_empty() {
                    return Err(
                        "AppsFolder app actions do not accept args; use type = \"packaged_app\""
                            .to_owned(),
                    );
                }
                LaunchTarget::PackagedApp {
                    app_id: app_id.to_owned(),
                    name: raw_path.clone(),
                    icon_key: None,
                }
            } else {
                let path = PathBuf::from(&raw_path);
                let has_separator = raw_path.contains(['/', '\\']);
                if has_separator && !path.exists() {
                    return Err(format!("app path does not exist: {raw_path}"));
                }
                LaunchTarget::App { path, args }
            }
        }
        "script" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["program", "args", "cwd", "pattern", "output"],
                ),
                "script",
            )?;
            let program = program.unwrap_or_default().trim().to_owned();
            if program.is_empty() {
                return Err("program is required".to_owned());
            }
            let cwd_raw = cwd.unwrap_or_default().trim().to_owned();
            let cwd = if cwd_raw.is_empty() {
                None
            } else {
                let dir = PathBuf::from(&cwd_raw);
                if !dir.is_dir() {
                    return Err(format!("script.cwd is not a directory: {cwd_raw}"));
                }
                Some(dir)
            };
            let output_raw = output.unwrap_or_default();
            let output = crate::model::ScriptOutputMode::parse(&output_raw).ok_or_else(|| {
                format!(
                    "script.output must be \"silent\", \"toast\", or \"panel\" (got `{}`)",
                    output_raw.trim()
                )
            })?;
            let pattern = if let Some(raw) = pattern
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
            {
                let parsed = crate::quicklink::parse_pattern(&raw)
                    .map_err(|err| err.replace("quicklink pattern", "script pattern"))?;
                if !parsed.has_arguments() {
                    return Err(
                        "script.pattern must include at least one placeholder like `{query}`"
                            .to_owned(),
                    );
                }
                let mut used = HashSet::new();
                for arg in &args {
                    let placeholders =
                        crate::quicklink::template_placeholders(arg).map_err(|err| {
                            format!("invalid script argument template `{arg}`: {err}")
                        })?;
                    for name in placeholders {
                        if !parsed.placeholders.contains(&name) {
                            return Err(format!(
                                "script args placeholder {{{name}}} must appear in the pattern"
                            ));
                        }
                        used.insert(name);
                    }
                }
                for name in &parsed.placeholders {
                    if !used.contains(name) {
                        return Err(format!(
                            "script args must use {{{name}}} when it is in the pattern"
                        ));
                    }
                }
                Some(format!(
                    "{} {}",
                    parsed.keyword,
                    parsed
                        .placeholders
                        .iter()
                        .map(|name| format!("{{{name}}}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                ))
            } else {
                None
            };
            LaunchTarget::Script {
                program,
                args,
                cwd,
                output,
                pattern,
            }
        }
        "workflow" => {
            reject_extra(
                extra_action_fields(
                    ActionFieldValues {
                        url: url.as_deref(),
                        path: path.as_deref(),
                        program: program.as_deref(),
                        args: &args,
                        cwd: cwd.as_deref(),
                        pattern: pattern.as_deref(),
                        output: output.as_deref(),
                        has_steps: steps.is_some(),
                        on_error: on_error.as_deref(),
                        app_id: app_id.as_deref(),
                        name: action_name.as_deref(),
                        icon_key: icon_key.as_deref(),
                    },
                    &["steps", "on_error"],
                ),
                "workflow",
            )?;
            let workflow = validate_workflow(steps, on_error.as_deref())?;
            LaunchTarget::Workflow(workflow)
        }
        other => {
            return Err(format!(
                "unknown action.type `{other}` (expected `app`, `shortcut`, `packaged_app`, `url`, `script`, `quicklink`, or `workflow`)"
            ));
        }
    };

    keywords.sort();
    keywords.dedup();
    Ok(CommandEntry {
        id: format!("cmd:{}", slugify(&name)),
        name,
        subtitle,
        keywords,
        target,
        quicklink,
        hotkey,
    })
}

pub(super) struct ActionFieldValues<'a> {
    url: Option<&'a str>,
    path: Option<&'a str>,
    program: Option<&'a str>,
    args: &'a [String],
    cwd: Option<&'a str>,
    pattern: Option<&'a str>,
    output: Option<&'a str>,
    has_steps: bool,
    on_error: Option<&'a str>,
    app_id: Option<&'a str>,
    name: Option<&'a str>,
    icon_key: Option<&'a str>,
}

pub(super) fn extra_action_fields(
    fields: ActionFieldValues<'_>,
    allowed: &[&str],
) -> Vec<&'static str> {
    let mut extra = Vec::new();
    if fields.url.is_some() && !allowed.contains(&"url") {
        extra.push("url");
    }
    if fields.path.is_some() && !allowed.contains(&"path") {
        extra.push("path");
    }
    if fields.program.is_some() && !allowed.contains(&"program") {
        extra.push("program");
    }
    if !fields.args.is_empty() && !allowed.contains(&"args") {
        extra.push("args");
    }
    if fields.cwd.is_some() && !allowed.contains(&"cwd") {
        extra.push("cwd");
    }
    if fields.pattern.is_some() && !allowed.contains(&"pattern") {
        extra.push("pattern");
    }
    if fields.output.is_some() && !allowed.contains(&"output") {
        extra.push("output");
    }
    if fields.has_steps && !allowed.contains(&"steps") {
        extra.push("steps");
    }
    if fields.on_error.is_some() && !allowed.contains(&"on_error") {
        extra.push("on_error");
    }
    if fields.app_id.is_some() && !allowed.contains(&"app_id") {
        extra.push("app_id");
    }
    if fields.name.is_some() && !allowed.contains(&"name") {
        extra.push("name");
    }
    if fields.icon_key.is_some() && !allowed.contains(&"icon_key") {
        extra.push("icon_key");
    }
    extra
}

pub(super) fn file_label(path: &Path, fallback: &str) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(fallback)
        .to_owned()
}

pub(super) fn one_line(text: &str) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 240 {
        let mut short: String = collapsed.chars().take(239).collect();
        short.push('…');
        short
    } else {
        collapsed
    }
}

/// Friendly label for a Rune accelerator string, e.g. `alt+space` -> `Alt+Space`.
pub fn hotkey_label(hotkey: &str) -> String {
    hotkey
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => "Ctrl".to_owned(),
            "alt" | "option" => "Alt".to_owned(),
            "shift" => "Shift".to_owned(),
            "cmd" | "command" | "super" | "win" | "windows" | "logo" | "meta" => {
                if cfg!(target_os = "linux") {
                    "Super".to_owned()
                } else {
                    "Win".to_owned()
                }
            }
            _ => {
                let lower = part.to_ascii_lowercase();
                let mut chars = lower.chars();
                match chars.next() {
                    Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}
