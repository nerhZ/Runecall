use super::*;

/// Classification tier for Start Menu shortcuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppTier {
    /// Genuine user-facing application shown in idle suggestions and normal searches.
    #[default]
    App,
    /// Admin/dev/system tool or variant shortcut (e.g. VS Command Prompt, ODBC, Private Browsing).
    /// Hidden by default and revealed when specifically searched.
    Tool,
    /// Maintenance, doc, uninstaller, URL bookmark, or broken shortcut.
    /// Hidden unless the query asks for a noise term or `include_start_menu_noise = true`.
    Noise,
}

/// Start Menu application discovered from a `.lnk` / `.url` shortcut or packaged app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    pub keywords: Vec<String>,
    /// Filtering tier separating genuine apps from niche tools and Start Menu noise.
    pub tier: AppTier,
    /// `Some(app_id)` for packaged / UWP apps launched through `AppsFolder`.
    pub packaged_id: Option<String>,
    /// Optional key used to look up an extracted icon (normally the shortcut or executable path).
    pub icon_key: Option<String>,
}

impl AppEntry {
    pub fn shortcut(id: String, name: String, path: PathBuf, keywords: Vec<String>) -> Self {
        let icon_key = Some(path.to_string_lossy().into_owned());
        Self {
            id,
            name,
            path,
            keywords,
            tier: AppTier::App,
            packaged_id: None,
            icon_key,
        }
    }

    pub fn launch_target(&self) -> LaunchTarget {
        if let Some(app_id) = &self.packaged_id {
            LaunchTarget::PackagedApp {
                app_id: app_id.clone(),
                name: self.name.clone(),
                icon_key: self.icon_key.clone(),
            }
        } else {
            LaunchTarget::Shortcut(self.path.clone())
        }
    }
}

/// A quicklink expands a URL template with parameterised query text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Quicklink {
    /// Command pattern such as `gh {query}` or `gh`.
    pub pattern: String,
    /// URL template with `{query}` placeholder (URL-encoded on expansion).
    pub url_template: String,
}

/// A reusable snippet pasted into the previous window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnippetEntry {
    pub id: String,
    pub name: String,
    pub keyword: Option<String>,
    /// Optional invocation pattern such as `;sig {name} {role}` for Tab-navigable arguments.
    pub pattern: Option<String>,
    pub text: String,
    pub hotkey: String,
}

/// User-configured app, script, URL, or quicklink.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEntry {
    pub id: String,
    pub name: String,
    pub subtitle: String,
    pub keywords: Vec<String>,
    pub target: LaunchTarget,
    pub quicklink: Option<Quicklink>,
    pub hotkey: String,
}

/// Everything searchable that is not derived from runtime state.
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub apps: Vec<AppEntry>,
    pub commands: Vec<CommandEntry>,
    pub snippets: Vec<SnippetEntry>,
    /// Non-fatal `commands.toml` / configuration problems shown in a banner.
    pub issues: Vec<String>,
    /// Non-fatal Start Menu scan problems; replaced on each rescan.
    pub scan_issues: Vec<String>,
    pub apps_loaded: bool,
}

impl Catalog {
    pub fn all_issues(&self) -> impl Iterator<Item = &String> {
        self.issues.iter().chain(self.scan_issues.iter())
    }
}

/// One open top-level window from the window provider.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowEntry {
    pub hwnd: isize,
    pub title: String,
    /// Human-friendly owning application/process label.
    pub app: String,
    pub pid: u32,
    pub minimized: bool,
    /// Cache key for the owning executable's icon (`exe:<canonical path key>` when known).
    pub icon_key: Option<String>,
}

impl WindowEntry {
    pub fn id(&self) -> String {
        format!("win:{:x}", self.hwnd as usize)
    }
}

/// One indexed local file for background async file search (`f ` keyword).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub path: PathBuf,
    pub name: String,
    /// Lowercased full path used as secondary search text.
    pub search: String,
    /// Byte offset of the lowercased basename inside `search`.
    pub name_offset: u32,
    /// Precomputed relevance tier so search does not re-parse every extension.
    pub rank: u8,
    /// Last-modified timestamp as Unix epoch seconds (`0` when unknown).
    pub modified: u64,
}

impl FileEntry {
    pub fn from_path(path: PathBuf) -> Self {
        Self::from_path_with_meta(path, None, 0)
    }

    /// Build or rebuild an entry with an optional precomputed rank and Unix mtime.
    pub fn from_path_with_meta(path: PathBuf, rank: Option<u8>, modified: u64) -> Self {
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_owned();
        let search = normalized_lower_path_text(&path);
        let name_offset = match (search.rfind('/'), search.rfind('\\')) {
            (Some(slash), Some(backslash)) => slash.max(backslash) + 1,
            (Some(index), None) | (None, Some(index)) => index + 1,
            (None, None) => 0,
        };
        let rank =
            rank.unwrap_or_else(|| crate::file_index::file_search_rank_for_path(&search, &name));
        Self {
            path,
            name,
            search,
            name_offset: name_offset as u32,
            rank,
            modified,
        }
    }

    /// Lowercased basename slice, already precomputed inside `search`.
    pub fn lower_name(&self) -> &str {
        &self.search[self.name_offset as usize..]
    }

    pub fn id(&self) -> String {
        format!("file:{}", normalized_file_path_text(&self.path))
    }

    /// Whether `id` is this entry's `file:` identifier, without allocating a fresh id string.
    pub fn id_matches(&self, id: &str) -> bool {
        let Some(rest) = id.strip_prefix("file:") else {
            return false;
        };
        let path = self.path.to_string_lossy();
        if cfg!(windows) {
            let mut id_chars = rest.chars();
            for ch in path.chars() {
                let mapped = if ch == '/' { '\\' } else { ch };
                if id_chars.next() != Some(mapped) {
                    return false;
                }
            }
            id_chars.next().is_none()
        } else {
            path == rest
        }
    }
}

/// Canonical separator text for file identity and path matching so `C:/a` and `C:\a` share
/// pin/hidden state and selection across path browsing and the file index.
pub(super) fn normalized_file_path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.replace('/', "\\")
    } else {
        text.into_owned()
    }
}

/// Lowercased normalized path text without a second intermediate allocation on the ASCII fast
/// path, used for every indexed file's secondary search text.
pub(crate) fn normalized_lower_path_text(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut out = String::with_capacity(text.len());
    if text.is_ascii() {
        for byte in text.bytes() {
            let byte = if cfg!(windows) && byte == b'/' {
                b'\\'
            } else {
                byte.to_ascii_lowercase()
            };
            out.push(char::from(byte));
        }
    } else {
        for ch in text.chars() {
            let ch = if cfg!(windows) && ch == '/' { '\\' } else { ch };
            if ch.is_ascii() {
                out.push(ch.to_ascii_lowercase());
            } else {
                for lower in ch.to_lowercase() {
                    out.push(lower);
                }
            }
        }
    }
    out
}
