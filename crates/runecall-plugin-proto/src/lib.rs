#![deny(unsafe_code)]

pub mod manifest;
pub mod rpc;
pub mod ui;

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;

pub mod capabilities {
    pub const LIST: &str = "list";
    pub const GRID: &str = "grid";
    pub const DETAIL: &str = "detail";
    pub const FORM: &str = "form";
    pub const ACTION_PANEL: &str = "action_panel";
    pub const HTTP_FETCH: &str = "http_fetch";
    pub const OAUTH_PKCE: &str = "oauth_pkce";
    pub const SECRETS: &str = "secrets";
    pub const CACHE: &str = "cache";
    pub const INDEX_SYNC: &str = "index_sync";
    pub const HUD: &str = "hud";
    pub const CLIPBOARD: &str = "clipboard";
    pub const OPEN_URI: &str = "open_uri";
    pub const FS_READ: &str = "fs_read";
    pub const CLIENT_FILTERING: &str = "client_filtering";
    pub const LOAD_MORE: &str = "load_more";
    pub const CONFIRM_ACTION: &str = "confirm_action";
    pub const CLIPBOARD_READ: &str = "clipboard_read";
    pub const REGISTRY_READ: &str = "registry_read";
}
