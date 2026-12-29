use rune::Runtime;

use crate::app::AppState;
use crate::model::{CommandEntry, LaunchTarget, Quicklink, ScriptOutputMode};

pub(super) fn add_repo_search_quicklink(rt: &mut Runtime<AppState>) {
    rt.update(|s, _| {
        s.catalog.data.commands.push(CommandEntry {
            id: "cmd:repo-search".into(),
            name: "Repo Search".into(),
            subtitle: "Search inside a GitHub repository".into(),
            keywords: vec!["ghrepo".into()],
            target: LaunchTarget::Url("https://github.com/".into()),
            quicklink: Some(Quicklink {
                pattern: "ghrepo {owner} {repo} {query}".into(),
                url_template: "https://github.com/{owner}/{repo}/search?q={query}".into(),
            }),
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
}

pub(super) fn push_script_command(
    rt: &mut Runtime<AppState>,
    name: &str,
    pattern: Option<&str>,
    args: &[&str],
    output: ScriptOutputMode,
) {
    let name = name.to_owned();
    let pattern = pattern.map(str::to_owned);
    let args: Vec<String> = args.iter().map(|arg| (*arg).to_owned()).collect();
    rt.update(move |s, _| {
        s.catalog.data.commands.push(CommandEntry {
            id: format!("cmd:{}", name.to_lowercase().replace(' ', "-")),
            name,
            subtitle: "Run test script".into(),
            keywords: vec![],
            target: LaunchTarget::Script {
                program: "pwsh".into(),
                args,
                cwd: None,
                output,
                pattern,
            },
            quicklink: None,
            hotkey: String::new(),
        });
        s.invalidate_snapshot();
    });
    rt.frame(1.0 / 60.0);
}
