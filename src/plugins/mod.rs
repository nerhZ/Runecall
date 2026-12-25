pub mod artwork;
pub mod discovery;
pub mod host;
pub mod http;
pub mod oauth;
pub mod permissions;
pub mod store;
pub mod ui_state;

use std::path::PathBuf;

use runecall_plugin_proto::manifest::PluginManifest;
use runecall_plugin_proto::rpc::{
    ActionInvokedParams, CommandIndexSyncParams, CommandNoViewParams, CommandOpenParams,
    CommandOutcome, FormSubmittedParams, IndexEntry, LoadMoreParams, NavPoppedParams,
    SearchChangedParams, SelectionChangedParams,
};
use runecall_plugin_proto::ui::RenderFrame;

#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredPlugin {
    pub manifest: PluginManifest,
    pub plugin_dir: PathBuf,
    pub executable_path: PathBuf,
    pub is_dev: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginIssue {
    pub path: PathBuf,
    pub plugin_id: Option<String>,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginPaths {
    pub plugins_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub secrets_dir: PathBuf,
    pub index_dir: PathBuf,
    pub prefs_dir: PathBuf,
}

impl PluginPaths {
    #[allow(dead_code)]
    pub fn from_app_paths(paths: &crate::config::AppPaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone(),
            cache_dir: paths.plugin_cache_dir.clone(),
            secrets_dir: paths.plugin_secrets_dir.clone(),
            index_dir: paths.plugin_index_dir.clone(),
            prefs_dir: paths.plugin_prefs_dir.clone(),
        }
    }

    pub fn from_state_paths(paths: &crate::app::StatePaths) -> Self {
        Self {
            plugins_dir: paths.plugins_dir.clone().unwrap_or_default(),
            cache_dir: paths.plugin_cache_dir.clone().unwrap_or_default(),
            secrets_dir: paths.plugin_secrets_dir.clone().unwrap_or_default(),
            index_dir: paths.plugin_index_dir.clone().unwrap_or_default(),
            prefs_dir: paths.plugin_prefs_dir.clone().unwrap_or_default(),
        }
    }
}

#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostRequest {
    Reload,
    CommandOpen {
        plugin_id: String,
        generation: u64,
        params: CommandOpenParams,
    },
    CommandNoView {
        plugin_id: String,
        params: CommandNoViewParams,
    },
    CommandIndexSync {
        plugin_id: String,
        params: CommandIndexSyncParams,
    },
    EventSearchChanged {
        plugin_id: String,
        generation: u64,
        params: SearchChangedParams,
    },
    EventLoadMore {
        plugin_id: String,
        generation: u64,
        params: LoadMoreParams,
    },
    EventSelectionChanged {
        plugin_id: String,
        generation: u64,
        params: SelectionChangedParams,
    },
    EventActionInvoked {
        plugin_id: String,
        generation: u64,
        params: ActionInvokedParams,
    },
    EventFormSubmitted {
        plugin_id: String,
        generation: u64,
        params: FormSubmittedParams,
    },
    EventNavPopped {
        plugin_id: String,
        generation: u64,
        params: NavPoppedParams,
    },
    ReapIdle,
    ShutdownAll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PluginHostEvent {
    Frame {
        plugin_id: String,
        command_id: String,
        generation: u64,
        frame: Box<RenderFrame>,
    },
    NoViewOutcome {
        plugin_id: String,
        command_id: String,
        outcome: CommandOutcome,
    },
    IndexReplaced {
        plugin_id: String,
        entries: Vec<IndexEntry>,
    },
    Error {
        plugin_id: String,
        generation: u64,
        message: String,
    },
}
