# Runecall Plugin Architecture & Wire Protocol Spec (v1)

Status: **Draft (Step 0)**
Protocol version: `1`
Applies to: `runecall` host, `crates/runecall-plugin-proto`, `crates/runecall-plugin-sdk`, and all v1 plugins.

This specification is the contract between the Runecall launcher host and external compiled plugins. Keep all changes additive within `protocol = 1` so existing plugins continue to work across UI redesigns, theme changes, and Rune upgrades.

---

## 1. Goals & Core Principles

1. **Native speed and minimal idle footprint**
   - Plugins are standalone compiled Rust executables (or any binary speaking this protocol) communicating with Runecall via newline-delimited **JSON-RPC 2.0 over stdin/stdout**.
   - No bundled Node.js runtime, no embedded browser/WebView, and no dynamic `.dll`/`.so` ABI coupling to `rustc` or Rune internals.
   - Zero idle plugin processes while Runecall is hidden except plugins opted into `keep_loaded` (via manifest default or **Settings -> Plugins**): normal `view` plugins spawn on demand and exit cleanly after a 45s idle grace period. Plugins that also opt into `launch_on_startup` (which requires `keep_loaded`) preload once when Runecall starts so their first open is warm.

2. **Semantic UI coupling only (never pixels)**
   - Plugins describe *meaning* (`List`, `Grid`, `Detail`, `Form`, `ActionPanel`), never Rune widgets, hex layout colors, font sizes, padding, corner radii, or scrollbars.
   - Color accents use semantic tones (`neutral`, `muted`, `accent`, `success`, `warning`, `danger`).
   - Runecall owns layout, typography, active theme palettes (Warm Carbon, Paper, Blush, Frutiger Aero, Ocean, Violet, Rose, Forest, OLED), springs, `reduced_motion`, focus, and the `Esc` unwind chain. Future UI overhauls automatically apply to all existing plugins.

3. **Additive-only v1 wire evolution**
   - Manifests declare `protocol = 1`. Startup performs an `initialize` handshake carrying `protocol_version` and `capabilities`.
   - All wire structs use `#[serde(default)]` on optional/new fields and **never** use `#[serde(deny_unknown_fields)]`.
   - Old plugins omit newly added fields; old hosts ignore unknown fields; newer plugins inspect host `capabilities` and degrade cleanly.
   - If a breaking `protocol = 2` is ever introduced, Runecall can retain a thin `v1` translation layer inside the host so v1 plugins continue running.

4. **Host-provided network, OAuth, and storage RPCs**
   - Exposing `host.http_fetch`, `host.oauth_authorize`, `host.oauth_token`, `host.secrets_*`, and `host.cache_*` over JSON-RPC means Rust plugins do **not** need `reqwest`, `tokio`, or `rustls`.
   - Plugins compile in ~2 seconds into ~300 KB - 1 MB stripped binaries instead of 10 - 15 MB each.
   - Runecall centrally enforces declared manifest permissions (`network`, `open_uri`, `fs_read`, `clipboard`) at the host boundary.

5. **Runecall architecture & safety boundaries**
   - `#![deny(unsafe_code)]` outside `src/platform/windows/*` (including all new workspace crates).
   - Every OS, process, network, and filesystem side effect goes behind `UiHost` (`src/platform/mod.rs`) so `FakeHost` drives deterministic tests and Rune `--scene` snapshots.
   - Secrets and OAuth tokens are encrypted at rest via `src/secure_store.rs` (DPAPI on Windows, Secret Service / ChaCha20-Poly1305 on Linux).

---

## 2. Repository & Workspace Layout

The root `Cargo.toml` becomes a Cargo workspace keeping the host app at the repository root:

```text
rune-command/
├── Cargo.toml                         # root package ("runecall") + [workspace]
├── src/                               # Runecall host app (depends on runecall-plugin-proto)
├── crates/
│   ├── runecall-plugin-proto/         # Pure wire types: manifest, UI, JSON-RPC, framing
│   └── runecall-plugin-sdk/           # Author SDK: re-exports proto + Plugin trait, HostClient, builders, run_stdio/run_io
├── plugins/                           # Prototype/reference plugins (e.g. steam, spotify) for local E2E testing
└── docs/
    └── PLUGIN_SPEC.md                 # This specification
```

Crate dependency rules:
- `crates/runecall-plugin-proto`: `serde` (with `derive`) and `serde_json` **only**. `edition = "2024"`, `#![deny(unsafe_code)]`.
- `crates/runecall-plugin-sdk`: `runecall-plugin-proto`, `serde`, and `serde_json` **only**. `edition = "2024"`, `#![deny(unsafe_code)]`.
- Root `runecall`: depends on `runecall-plugin-proto` via path (`{ path = "crates/runecall-plugin-proto" }`).
- External plugins later depend on `runecall-plugin-sdk` via git tag (during prototyping) or crates.io (after v1 stabilizes).
- The community **Marketplace catalog** lives in a separate repository (`runecall-plugins`) so PR review, cross-compilation CI (`windows-x86_64`, `windows-aarch64`, `linux-x86_64`, `linux-aarch64`), and Minisign signing stay decoupled from Runecall core releases. Never accept pre-compiled binary PRs in the Marketplace.

---

## 3. Data & Storage Paths

Debug builds use `runecall-dev` via `config::app_dir_name()` so local development never clobbers an installed release build.

| Purpose | Windows | Linux |
|---|---|---|
| Installed plugins | `%LOCALAPPDATA%\runecall\plugins\<plugin-id>\` | `$XDG_DATA_HOME/runecall/plugins/<plugin-id>/` |
| Artwork / KV cache | `%LOCALAPPDATA%\runecall\plugin-cache\<plugin-id>\` | `$XDG_DATA_HOME/runecall/plugin-cache/<plugin-id>/` |
| Encrypted secrets & OAuth tokens | `%LOCALAPPDATA%\runecall\plugin-secrets\<plugin-id>.json` | `$XDG_DATA_HOME/runecall/plugin-secrets/<plugin-id>.json` |
| Root-search index cache | `%LOCALAPPDATA%\runecall\plugin-index\<plugin-id>.json` | `$XDG_DATA_HOME/runecall/plugin-index/<plugin-id>.json` |
| Marketplace registry cache | `%LOCALAPPDATA%\runecall\plugin-cache\marketplace-index.json` | `$XDG_DATA_HOME/runecall/plugin-cache/marketplace-index.json` |

Each installed plugin directory contains:
- `plugin.toml` (manifest)
- Platform executable declared by `executable`
- Optional local assets (such as `icon.png`)

**Dev sideloading:** `config.toml` supports an optional list of local plugin directories:

```toml
plugin_dev_paths = ["C:/dev/my-plugin"]
```

Loaded with `#[serde(default)]` so existing configs remain compatible.

**Memory bounds:** Remote artwork URLs are downloaded into `plugin-cache/<plugin-id>/` under a size cap, decoded through Runecall's streaming downscaler for visible rows/tiles only, and dropped from memory on hide (matching the existing clipboard image and app icon caches).

---

## 4. Manifest Schema (`plugin.toml`)

Every plugin ships a `plugin.toml` in its directory root. Unlike wire types, manifest parsing should be strict enough to catch typos during validation and Marketplace CI.

### Example

```toml
id = "spotify"
name = "Spotify"
version = "0.1.0"
protocol = 1
description = "Search tracks, browse albums, and control Spotify playback."
author = "Runecall"
homepage = "https://github.com/example/runecall-spotify"
icon = "assets/icon.png"
keep_loaded = true # Optional default (false): ask host to keep process warm while idle; users can override in Settings -> Plugins.
launch_on_startup = true # Optional default (false), requires keep_loaded: preload on Runecall start; users can override in Settings -> Plugins.

[executable]
windows = "bin/spotify.exe"
linux = "bin/spotify"

[[commands]]
id = "search"
title = "Spotify"
subtitle = "Search tracks, albums, artists, and playlists"
mode = "view"
keyword = "sp"
keywords = ["music", "audio", "songs", "albums"]
placeholder = "Search Spotify..."

[[commands]]
id = "play-pause"
title = "Spotify: Play / Pause"
subtitle = "Toggle current Spotify playback"
mode = "no-view"
keywords = ["music", "pause", "resume"]

[[commands]]
id = "sync-library"
title = "Sync Spotify Playlists"
mode = "index"

[[preferences]]
key = "client_id"
title = "Spotify Client ID"
description = "Optional custom Spotify app client ID"
kind = "text"
required = false
secret = false
default = ""

[[preferences]]
key = "default_market"
title = "Default Market"
kind = "dropdown"
default = "US"
options = [
  { value = "US", label = "United States" },
  { value = "GB", label = "United Kingdom" },
]

[permissions]
network = ["api.spotify.com", "accounts.spotify.com"]
oauth = ["spotify"]
fs_read = []
open_uri = ["spotify", "https"]
clipboard = true
registry_read = []
```

### Fields & Validation Rules

**Top-level (`PluginManifest`)**
- `id`: required string. Must be a valid lowercase ASCII slug (`2..=64` chars, `[a-z0-9-]` only, cannot start or end with `-`).
- `name`: required non-empty string.
- `version`: required non-empty semver-like string (at minimum `major.minor.patch` with ASCII digits and optional `-pre`/`+build` suffix).
- `protocol`: required `u32`. Must equal `PROTOCOL_VERSION` (`1`).
- `description`: required non-empty string.
- `author`: required non-empty string.
- `homepage`: optional string. If present, must be `http://` or `https://`.
- `icon`: optional relative path. Must not be absolute, contain `..` path traversal segments, end with a trailing `/` or `\`, or lack a normal filename segment (reject `"."`, `"./"`, `".\\"`).
- `executable`: `ExecutableSpec` accepting either:
  - A single relative path string (`executable = "my-plugin.exe"`), or
  - A platform table (`windows`, `linux`, optional strings).
  - At least one executable path must be specified; every path must be non-empty, relative, and free of `..` traversal.
- `commands`: non-empty `Vec<CommandSpec>`.
- `preferences`: optional `Vec<PreferenceSpec>` (default empty).
- `permissions`: optional `PermissionsSpec` (default all empty / `false`).
- `keep_loaded`: optional `bool` (default `false`). Hint asking the host to keep the plugin process warm across idle periods; users can always override it in **Settings -> Plugins**.
- `launch_on_startup`: optional `bool` (default `false`). Requires `keep_loaded = true`. Hint asking the host to start and preload the plugin when Runecall starts; users can always override it in **Settings -> Plugins**. The Settings toggle is unavailable until **Keep loaded in memory** is enabled, and disabling keep-loaded forces launch-on-startup off.

**Command (`CommandSpec`)**
- `id`: required valid slug, unique within the plugin.
- `title`: required non-empty string.
- `subtitle`: optional string.
- `mode`: `CommandMode` serialized as lowercase/kebab-case:
  - `"view"`: interactive command that opens a plugin view on the navigation stack.
  - `"no-view"`: headless action (usable in root search and assignable to a global hotkey in Settings -> Hotkeys).
  - `"index"`: background sync command that calls `host.index_replace` to populate 0 ms root-search entries (no plugin process runs on keystrokes in root search).
- `keyword`: optional short default alias (if present, lowercase ASCII slug `1..=16` chars).
- `keywords`: optional `Vec<String>`.
- `placeholder`: optional string (used by `view` commands).
- `icon`: optional relative path (no absolute paths or `..`).

**Preference (`PreferenceSpec`)**
- `key`: required slug (allows `[a-z0-9_-]`, `1..=64` chars, starts with alphanumeric), unique within the plugin.
- `title`: required non-empty string.
- `description`: optional string.
- `kind`: `PreferenceKind`: `"text"` | `"password"` | `"checkbox"` | `"dropdown"` | `"file"` | `"directory"`.
- `required`: `bool` (default `false`).
- `secret`: `bool` (default `false`). Automatically treated as secret when `kind == Password` (validation rejects `kind = "password"` with explicit `secret = false`? Better: validate and note effective secrecy, or reject inconsistent manifest if helpful - keep rule explicit: `effective_secret()` returns `self.secret || self.kind == PreferenceKind::Password`; validation checks `dropdown` has non-empty `options` with unique `value`s and no empty labels/values).
- `default`: optional `serde_json::Value`.
- `options`: `Vec<PreferenceOption>` (`{ value: String, label: String }`). Required non-empty for `kind = "dropdown"`; must be empty or omitted for other kinds (or non-empty only allowed for dropdown).

**Permissions (`PermissionsSpec`)**
- `network`: `Vec<String>` allowed hostnames (lowercase ASCII hostnames or `*.domain.com` wildcards; no schemes, paths, whitespace, or ports).
- `oauth`: `Vec<String>` declared OAuth provider identifiers (non-empty strings).
- `fs_read`: `Vec<String>` declared read-only path/variable roots (e.g. `"$STEAM_DIR"`, `"$HOME"`, `"$PREF_VAULT_PATH"`). In addition to single-path variables, hosts may resolve the multi-root `"$STEAM_LIBRARIES"` variable to every Steam library folder listed in `<STEAM_DIR>/steamapps/libraryfolders.vdf` (modern `"path"` entries and legacy numeric entries); unreadable or missing VDF files yield no extra roots. Hosts may similarly resolve the multi-root `"$OBSIDIAN_VAULTS"` variable to every vault registered in Obsidian's `obsidian.json` (`%APPDATA%\Obsidian\obsidian.json` on Windows, `~/.config/obsidian/obsidian.json` on Linux, `~/Library/Application Support/obsidian/obsidian.json` on macOS), keeping only absolute paths to directories that contain a `.obsidian` folder; unreadable, missing, or marker-less entries yield no roots. Roots may also reference directory-preference variables (`$PREF_<KEY>`, see below).
- `open_uri`: `Vec<String>` allowed URI schemes (lowercase ASCII scheme chars `[a-z0-9+.-]`, starting with `[a-z]`, no trailing `:` or `://`).
- `clipboard`: `bool` (default `false`).
- `registry_read`: `Vec<String>` Windows registry key prefixes (e.g. `"HKCU\\Software\\Valve\\Steam"`).

### Directory preference variables (`$PREF_<KEY>`)

A manifest can grant read access to a **user-selected directory** without hardcoding a
path or requesting a broad root such as `$HOME`:

```toml
[[preferences]]
key = "vault_path"
title = "Vault Folder"
kind = "directory"

[permissions]
fs_read = ["$PREF_VAULT_PATH"]
```

Semantics (enforced by the host at every permission check):

- **Eligibility.** Only preferences whose manifest `kind` is `"directory"` and that are
  not effectively secret (`secret = true`, or `kind = "password"`) can produce a
  variable. Text, password, checkbox, dropdown, and file preferences never become path
  roots, even when their value looks like a directory path.
- **Explicit user selection required (consent).** A variable is defined only when ALL
  of the following hold: (1) a **stored** value exists for the key (manifest `default`
  values are never used), and (2) a **user-selection grant** recorded by the host
  matches it exactly. Grants are written only when the user actually edits a directory
  field in a refreshed Settings session and saves, or explicitly presses **Confirm
  access** on a root whose status is `not confirmed`
  (`plugin-prefs/<id>.dir-grants.json`, binding the key, the kind `directory`, the
  exact value, and a schema hash - see below). Grant provenance requires a refreshed
  baseline for the field, so drafts created programmatically (for example by mutating
  an unrelated field) can never launder an author default into a grant. Consequently:
  an author `default` alone never becomes a root; merely opening Settings and saving
  without editing the field records no grant (the persisted draft-or-default value
  stays inert); records that predate grant tracking, values changed outside Settings,
  and preference-schema changes (for example `text` → `directory`) all fail closed
  until the user re-selects or explicitly confirms the folder. Clearing the field and
  saving revokes the grant.
- **Schema binding and revocation.** Every grant records a SHA-256 hash of the
  preference's security-relevant schema (key, kind, effective secret flag, default) at
  consent time. A grant only applies while the current manifest schema hashes to the
  same value; grants recorded before schema binding existed (empty hash) fail closed.
  Stale grants are **revoked persistently** when plugins are (re)discovered (at
  startup and after every install/update, against the on-disk manifest), so
  `directory` → `text` → `directory` round trips and secret-flag or default changes
  cannot reactivate a prior grant - fresh explicit selection is required even if no
  permission check ran while the intermediate schema was installed. A reload under an
  unchanged schema keeps the grant. Permission checks themselves never delete grants:
  they fail closed in memory against the caller's manifest slice, which may be a stale
  snapshot (for example an artwork request queued before an update), and deleting
  against a stale slice could destroy a fresh re-consent bound to a newer schema.
  The worker reload signature includes a deterministic hash of the preference list,
  so preference-only manifest edits (default, kind, secret flag) also send
  `PluginHostRequest::Reload`: a re-consent under the new schema is honored
  immediately instead of being denied by a worker still holding the old manifest.
- **Name normalization.** The variable name is `PREF_` plus the preference key with
  ASCII alphanumerics uppercased and every other character replaced by `_`
  (`vault_path` and `vault-path` both normalize to `PREF_VAULT_PATH`). The `PREF_`
  prefix keeps these names disjoint from the built-in variables (`$HOME`,
  `$USERPROFILE`, `$LOCALAPPDATA`, `$APPDATA`, `$STEAM_DIR`, `$PLUGIN_DIR`).
- **Value validation (fail closed).** The granted value must be a non-empty string
  containing an absolute path that canonicalizes to an existing directory. Empty,
  relative, nonexistent, non-directory, or non-string values define **no** variable;
  there is no fallback to `$HOME`, a filesystem root, or any other broad directory, and
  checks against an undefined variable are denied exactly like any unknown variable.
- **No implicit grant.** A defined variable grants nothing by itself: the manifest must
  still explicitly declare the corresponding `$PREF_<KEY>` root in `permissions.fs_read`.
  Reads are allowed only inside the declared, canonicalized root (component-wise
  containment after canonicalization, so `..` traversal and symlink escapes are denied).
- **Collisions.** If two eligible preference keys normalize to the same variable name,
  that name is skipped entirely rather than silently overwriting one root with another.
- **Freshness.** Variables are re-resolved from the store at each permission check
  (`host.fs_read_text`, `host.fs_list_dir`) and at artwork execution time, so preference
  edits affect subsequent checks immediately; saving preferences in Settings also
  restarts the plugin, bumps the artwork generation, and clears cached/pending/failed
  artwork so stale images and stale failures cannot survive a folder change. No secret
  material is read to build these variables.
- **Review and hold-back.** Marketplace install/update reviews and the auto-update
  hold-back compare the full permission surface, not just `PermissionsSpec` strings:
  new directory preferences, kind changes, secret-flag changes, and default changes on
  directory preferences produce review labels and block silent auto-updates (enforced
  again at archive extraction against the approved surface). Registry entries may
  declare `preferences` so reviews can display them; entries that omit preferences skip
  the schema comparison at review time, while the grant requirement above remains the
  enforcement backstop.
- **Transparency.** Settings -> Plugins shows each declared `$PREF_...` root with its
  live status: the confirmed canonical directory, `unset`, `not confirmed` (press
  **Confirm access** to grant the shown path, or edit the path and save), or
  `invalid: <reason>`. Confirm access is offered only for roots awaiting confirmation
  and only inside a refreshed Settings session; it grants exactly the path shown in
  the field and is the consent-safe way to complete re-selection after an approved
  schema change without a meaningless edit. Marketplace confirm cards list advertised
  directory preferences and annotate `$PREF_...` roots as directory preference
  variables that activate only after user selection.

---

## 5. Wire Protocol & Lifecycle (JSON-RPC 2.0 over stdio)

### Transport & Framing
- UTF-8 **newline-delimited JSON** (`\n` terminated, `\r\n` tolerated on decode by trimming trailing `\r`).
- Maximum single encoded message size: **`4 * 1024 * 1024` bytes (4 MiB)** (`MAX_MESSAGE_BYTES`).
- Reading lines from stdin/stdout **must** bound allocation to `MAX_MESSAGE_BYTES + 2` bytes before decoding (via shared `read_framed_line` in `runecall-plugin-proto::rpc`) so an unbounded stream without `\n` cannot OOM the host or plugin.
- Encoded lines must not contain embedded `\n` or `\r` characters.
- `stderr` is reserved exclusively for human/diagnostic logging and is never parsed as RPC.
- `stdout` must carry only framed JSON-RPC messages (plugins must never `println!` debug logs to stdout).

### Bidirectional JSON-RPC 2.0 Envelope
Both Host and Plugin may initiate Requests, respond with Responses, or emit Notifications.

```rust
pub enum RpcId {
    Int(i64),
    Str(String),
}
```
- Host-initiated request IDs use integers (`1, 2, 3, ...`).
- Plugin-initiated request IDs use prefixed strings (`"p-1", "p-2", ...`) so ID spaces never collide.
- Every message has `"jsonrpc": "2.0"`:
  - Request: `{ "jsonrpc": "2.0", "id": ..., "method": "...", "params": ... }`
  - Response: `{ "jsonrpc": "2.0", "id": ..., "result": ... }` OR `{ "jsonrpc": "2.0", "id": ..., "error": { "code": ..., "message": "...", "data": ... } }`
  - Notification: `{ "jsonrpc": "2.0", "method": "...", "params": ... }`

Standard JSON-RPC error codes:
- `-32700` Parse error
- `-32600` Invalid request
- `-32601` Method not found
- `-32602` Invalid params
- `-32603` Internal error

Runecall plugin error codes (application range):
- `-32001` Permission denied
- `-32002` Protocol version mismatch
- `-32003` Cancelled / shutting down
- `-32004` Host service error (HTTP/OAuth/IO failure)

### Lifecycle
1. **Spawn**: Host starts the plugin executable with no console window (`CREATE_NO_WINDOW` + Job Object kill-on-close on Windows), `cwd` set to the plugin directory, and piped stdin/stdout/stderr.
2. **Handshake (`initialize` request, Host -> Plugin)**:
   ```json
   {
     "protocol_version": 1,
     "host_version": "0.16.0",
     "platform": "windows",
     "capabilities": ["list", "grid", "detail", "form", "action_panel", "http_fetch", "oauth_pkce", "secrets", "cache", "index_sync", "hud", "clipboard", "open_uri", "fs_read", "client_filtering", "load_more", "confirm_action", "clipboard_read", "registry_read"],
     "preferences": { "default_market": "US" },
     "plugin_dir": "C:\\Users\\you\\AppData\\Local\\runecall\\plugins\\spotify",
     "cache_dir": "C:\\Users\\you\\AppData\\Local\\runecall\\plugin-cache\\spotify"
   }
   ```
   Plugin replies with `{ "protocol_version": 1, "capabilities": [...] }`.
   If `protocol_version` is incompatible, the host closes the process and surfaces a clear error.
   The host persists the declared capabilities for the session: a plugin declaring `grid` keeps
   `Right` and `Left` reserved for navigation plugin-wide (its action drawer stays on `Ctrl+K` even
   on list screens), while plugins without `grid` open the action drawer with `Right` at the end of
   the query on list views, mirroring built-in rows. `Ctrl+K` always opens the action drawer as the
   fallback.
   **Split detail pane navigation**: when a list view sets `showing_detail`, `Right` at the end of
   the query moves keyboard focus into the detail pane (its card borders pick up the selection
   color and the footer hints switch to `Up/Down Scroll` / `Left List`); `Up`/`Down`/`PageUp`/
   `PageDown`/`Home`/`End` scroll it, `Left` or `Escape` returns focus to the list, and `Right`
   again opens the action drawer for plugins without `grid` (list -> pane -> drawer). Grid views
   keep `Right` for column navigation and use `Ctrl+K` for the drawer. This takes priority over the
   drawer-on-`Right` behavior above whenever a pane is showing.
3. **Command invocation (Host -> Plugin requests)**:
   - `command.open`: `{ command_id, query, arguments }` -> `RenderFrame` (for `view` commands)
   - `command.no_view`: `{ command_id, arguments }` -> `CommandOutcome` (`{ toast, close_overlay }`)
   - `command.index_sync`: `{ command_id }` -> `IndexSyncResult` (`{ count }`, plugin typically calls `host.index_replace` during sync)
4. **Interactive events (Host -> Plugin requests while a `view` is active)**:
   - `event.search_changed`: `{ command_id, view_id, query, filter_id }` -> `RenderFrame`
   - `event.load_more`: `{ command_id, view_id, cursor }` -> `RenderFrame`
   - `event.selection_changed`: `{ command_id, view_id, item_id }` -> `Option<RenderFrame>` (or `RenderFrame` with `nav: "noop"` if unchanged)
   - `event.action_invoked`: `{ command_id, view_id, item_id, action_id, payload }` -> `RenderFrame`
   - `event.form_submitted`: `{ command_id, view_id, values }` -> `RenderFrame`
   - `event.nav_popped`: `{ command_id, popped_view_id, active_view_id }` -> `Option<RenderFrame>`
   - `event.reopened`: `{ command_id, active_view_id }` -> `Option<RenderFrame>` (sent when the host reattaches a retained view stack for a `keep_loaded` plugin on empty-query reopen; plugins that do not implement it return `METHOD_NOT_FOUND` and the host treats that as `null`/no-op. Returning `Replace` with a view resets the entire retained stack to that view, clearing prior navigation depth, query, selection, and scroll; `PopToRoot` truncates to the root or replaces it when a view is provided; `Retain`, `Noop`, or `null` keeps the retained stack as-is. If the plugin process exited while hidden, the host falls back to `command.open` and resets the stack when its root frame arrives.)
5. **Streaming / async UI updates (Plugin -> Host notification)**:
   - `ui.render`: `RenderFrame` (allows a plugin to emit an immediate `is_loading: true` frame, run `host.http_fetch`, and then return or emit the populated frame).
6. **Shutdown**:
   - After overlay hide + idle grace period (default 45s) or plugin disable/uninstall, Host sends `shutdown` request, waits briefly (default 500 ms), and terminates the process tree if still alive. Plugins declaring `keep_loaded = true` (or enabled via **Keep loaded in memory** in **Settings -> Plugins**) are exempt from the idle reaper only; they still spawn lazily on first use and terminate on app shutdown, restart, uninstall, disable, or crash. While kept loaded, their active view stack (navigation depth, selection, scroll offsets, and filter query) is retained across overlay hides (decoded artwork buffers are still released) and restored immediately on empty-query reopen, followed by `event.reopened`. User overrides always win over the manifest default.
- Plugins with effective `launch_on_startup = true` (manifest default or **Launch when Runecall starts** in **Settings -> Plugins**, only while effective `keep_loaded` is true) are preloaded once during interactive app startup, unless disabled. The host spawns the plugin session and calls `command.open` with an empty query and null arguments for the first `view` command in manifest order, discarding the returned frame and any frames emitted during the call; plugins without a `view` command only have their session started. No view is shown, no retained stack is created, preload failures are logged only, and opening the plugin later still performs a normal `command.open` that can reuse any in-memory warm state. Launch-on-startup changes take effect on the next Runecall start; manifest validation rejects `launch_on_startup = true` when `keep_loaded = false`.

---

## 6. UI Primitives (5 Semantic Views + Navigation)

All UI wire structs derive `Serialize`, `Deserialize`, `Clone`, `Debug`, `PartialEq` (where applicable), use `#[serde(default)]`, and **must not** use `deny_unknown_fields`.

### `RenderFrame` & `NavDirective`
```rust
pub struct RenderFrame {
    pub nav: NavDirective,          // default: Replace
    pub view: Option<View>,         // None valid for Pop, PopToRoot, CloseOverlay, Noop
    pub toast: Option<Toast>,
    pub search_text: Option<String>, // When Some, updates or clears the search input text
}
```
`NavDirective` (`#[serde(rename_all = "snake_case")]`):
- `noop` - do not alter the view stack (e.g. only show a toast)
- `replace` - replace the current top view on the stack
- `retain` - refresh the same top view without whole-view animation. While the incoming view has `is_loading: true`, keep the previous content, query, scroll, selection, and focus mounted. Send `retain` again with the final loaded view to swap the content in place. A different view ID behaves like `replace`, and an initial load with no previous content still shows the loading state. The SDK equivalent is `RenderFrame::retain(view)`, available by importing `runecall_plugin_sdk::builders::RenderFrameRetainExt` or `runecall_plugin_sdk::builders::*`.
- `push` - push a new view onto the navigation stack
- `pop` - pop the top view (if already at root, returns to launcher root search)
- `pop_to_root` - pop back to the command's root view
- `close_overlay` - hide the Runecall overlay

### `View` (`#[serde(tag = "kind", rename_all = "snake_case")]`)
1. **`list` (`ListView`)**
   - `id: String` (optional default `""`; identifies view for events/navigation)
   - `title: String`
   - `search_placeholder: Option<String>`
   - `is_loading: bool`
   - `client_filtering: bool` (default `false`; when `true`, Runecall filters items locally at 0 ms with `nucleo-matcher` instead of round-tripping `event.search_changed` on every keystroke)
   - `has_more: bool` (default `false`)
   - `next_cursor: Option<String>` (default `None`)
   - `filter_dropdown: Option<FilterDropdown>`
   - `showing_detail: bool`
   - `sections: Vec<ListSection>`
     - `ListSection`: `title: Option<String>`, `subtitle: Option<String>`, `items: Vec<ListItem>`
     - `ListItem`: `id: String`, `title: String`, `subtitle: Option<String>`, `icon: Option<IconRef>`, `accessories: Vec<Accessory>`, `detail: Option<DetailContent>`, `actions: Option<ActionPanel>`, `keywords: Vec<String>`
   - `empty_state: Option<EmptyState>`
   - `root_actions: Option<ActionPanel>`

2. **`grid` (`GridView`)**
   - `id: String`
   - `title: String`
   - `search_placeholder: Option<String>`
   - `is_loading: bool`
   - `client_filtering: bool` (default `false`; when `true`, Runecall filters items locally at 0 ms with `nucleo-matcher` instead of round-tripping `event.search_changed` on every keystroke)
   - `has_more: bool` (default `false`)
   - `next_cursor: Option<String>` (default `None`)
   - `columns: u8` (default `4`; host clamps to `2..=6`)
   - `aspect: GridAspect` (`square` [default], `portrait_2x3`, `landscape_16x9`)
   - `fit: ImageFit` (`cover` [default], `contain`)
   - `showing_detail: bool`
   - `filter_dropdown: Option<FilterDropdown>`
   - `sections: Vec<GridSection>`
     - `GridSection`: `title: Option<String>`, `subtitle: Option<String>`, `items: Vec<GridItem>`
     - `GridItem`: `id: String`, `title: String`, `subtitle: Option<String>`, `image: IconRef`, `badge: Option<Accessory>`, `detail: Option<DetailContent>`, `actions: Option<ActionPanel>`, `keywords: Vec<String>`
   - `empty_state: Option<EmptyState>`
   - `root_actions: Option<ActionPanel>`

3. **`detail` (`DetailView`)**
   - `id: String`
   - `title: String`
   - `is_loading: bool`
   - `content: DetailContent`
   - `actions: Option<ActionPanel>`

4. **`form` (`FormView`)**
   - `id: String`
   - `title: String`
   - `is_loading: bool`
   - `submit_label: String` (default `"Submit"`)
   - `fields: Vec<FormField>`
     - `FormField`: `id: String`, `label: String`, `description: Option<String>`, `required: bool`, `error: Option<String>`, `kind: FormFieldKind`
     - `FormFieldKind` (`#[serde(tag = "type", rename_all = "snake_case")]`):
       - `text { value: String, placeholder: Option<String> }`
       - `password { value: String, placeholder: Option<String> }`
       - `text_area { value: String, placeholder: Option<String> }`
       - `checkbox { value: bool, checkbox_label: Option<String> }`
       - `dropdown { value: Option<String>, options: Vec<FilterOption> }`
   - `actions: Option<ActionPanel>`

### Shared Supporting UI Types
- **`DetailContent`**: `markdown: Option<String>`, `image: Option<IconRef>`, `metadata: Vec<MetadataItem>`, `markdown_first: bool` (default false), `separate_boxes: bool` (default **true**). In the split-detail pane the host renders the image hero first, then the metadata card, then the markdown block; when `markdown_first` is true the markdown block renders above the metadata card instead (used by the Obsidian plugin to keep its note preview on top with the details below). Plugins that omit the field keep the historical order. With `separate_boxes` true (the default, and what plugins built against older SDKs get since they omit the field) the markdown renders inside its own card and the pane's outer container chrome is dropped, so the preview and the metadata read as two separate stacked boxes; set it false to keep the legacy single embedded container.
- **`MetadataItem`** (`#[serde(tag = "type", rename_all = "snake_case")]`):
  - `label { title: String, value: String, tone: Tone }`
  - `tag_list { title: String, tags: Vec<Accessory> }`
  - `link { title: String, text: String, url: String }`
  - `separator`
- **`FilterDropdown`**: `id: String`, `placeholder: Option<String>`, `value: Option<String>`, `options: Vec<FilterOption>` (`{ id: String, label: String }`)
- **`EmptyState`**: `title: String`, `description: Option<String>`, `icon: Option<IconRef>`
- **`ActionPanel`**: `sections: Vec<ActionSection>` (`{ title: Option<String>, actions: Vec<Action> }`)
- **`Action`**: `id: String`, `title: String`, `icon: Option<IconRef>`, `shortcut: Option<String>`, `footer_hint: bool` (default false), `tone: Tone`, `confirm: Option<ConfirmDialog>`, `kind: ActionKind`. The footer bar always shows the first two actions of the active panel as `Enter <title>` / `Ctrl+Enter <title>`; an action beyond that pair with `footer_hint: true` and a non-empty `shortcut` additionally renders as a `<shortcut> <title>` hint (up to 2, titles over 22 chars skipped), so plugins opt in explicitly instead of every shortcut action flooding the bar. The Obsidian plugin uses this for its Ctrl+P Pin Note toggle.
- **`ConfirmDialog`**: `title: String`, `message: Option<String>`, `confirm_label: String` (default `"Confirm"`), `cancel_label: String` (default `"Cancel"`), `destructive: bool` (default `false`)
- **`ActionKind`** (`#[serde(tag = "type", rename_all = "snake_case")]`):
  - `callback { payload: serde_json::Value }` (default null)
  - `open_uri { uri: String }`
  - `copy_text { text: String, conceal: bool }`
  - `paste_text { text: String }`
  - `pop`
  - `pop_to_root`
  - `toggle_detail`
  - `submit_form`
- **`Accessory`**: `text: Option<String>`, `tag: Option<String>`, `icon: Option<IconRef>`, `tone: Tone`, `tooltip: Option<String>`
- **`IconRef`**: `source: IconSource`, `tint: Option<Tone>`, `rounded: bool`
- **`IconSource`** (`#[serde(tag = "type", content = "value", rename_all = "snake_case")]`):
  - `named(String)` (host built-in vector icon name)
  - `file(String)` (local image path)
  - `url(String)` (`https://` URL fetched and cached by Runecall)
  - `emoji(String)`
- **`Tone`** (`#[serde(rename_all = "snake_case")]`): `neutral` (default), `muted`, `accent`, `success`, `warning`, `danger`
- **`Toast`**: `title: String`, `message: Option<String>`, `style: ToastStyle` (`info` [default], `success`, `error`, `loading`)

Note: Primary (`Enter`) action on a list/grid item is the first action in its `ActionPanel`; secondary (`Ctrl+Enter`) is the second action when present; `Ctrl+K` opens the full `ActionPanel`.

---

## 7. Host RPCs (Plugin -> Host)

Every `host.*` call is a JSON-RPC request initiated by the plugin. Runecall checks the plugin's manifest `[permissions]` before executing.

| Method | Permission | Params | Result | Notes |
|---|---|---|---|---|
| `host.http_fetch` | `permissions.network` | `{ method, url, headers, body, timeout_ms }` | `{ status, headers, body }` | HTTPS-only (except explicit loopback when needed), response capped at 4 MiB, host allowlist enforced. |
| `host.oauth_authorize` | `permissions.oauth` | `{ provider, auth_url, token_url, client_id, scopes, extra_params }` | `{ access_token, expires_at_unix, scope, token_type }` | Ephemeral `http://127.0.0.1:<port>/callback`, PKCE S256 using `platform::secure_random`, opens system browser, stores tokens encrypted via `secure_store`. |
| `host.oauth_token` | `permissions.oauth` | `{ provider, force_refresh }` | `Option<OAuthTokenResult>` | Returns cached token, auto-refreshing via refresh token if expired. |
| `host.secrets_get` | (always allowed, scoped) | `{ key }` | `{ value: Option<String> }` | Scoped strictly to calling plugin ID in `secure_store`. |
| `host.secrets_set` | (always allowed, scoped) | `{ key, value }` | `{ ok: bool }` | Atomic encrypted write. |
| `host.secrets_delete` | (always allowed, scoped) | `{ key }` | `{ ok: bool }` | Removes key if present. |
| `host.cache_get` | (always allowed, scoped) | `{ key }` | `{ value: Option<String> }` | Returns `None` if missing or expired. |
| `host.cache_set` | (always allowed, scoped) | `{ key, value, ttl_secs }` | `{ ok: bool }` | Non-secret persistent cache scoped to plugin ID. |
| `host.cache_delete` | (always allowed, scoped) | `{ key }` | `{ ok: bool }` | Removes key if present. |
| `host.open_uri` | `permissions.open_uri` | `{ uri }` | `{ ok: bool }` | Validates URI scheme against `permissions.open_uri`. |
| `host.clipboard_copy` | `permissions.clipboard` | `{ text, conceal }` | `{ ok: bool }` | Copies text via `UiHost::copy_text`. |
| `host.clipboard_paste` | `permissions.clipboard` | `{ text }` | `{ ok: bool }` | Pastes text via `UiHost::paste_text`. |
| `host.clipboard_read` | `permissions.clipboard` | `{}` | `{ value: Option<String> }` | Reads current clipboard text via `UiHost`. |
| `host.hud_show` | (always allowed) | `{ title, body }` | `{ ok: bool }` | Non-activating Runecall HUD toast. |
| `host.index_replace` | (always allowed, scoped) | `{ entries: Vec<IndexEntry> }` | `{ count: usize }` | Atomically replaces plugin's 0 ms root-search cache entries. |
| `host.fs_read_text` | `permissions.fs_read` | `{ path, max_bytes }` | `{ content: String }` | Bounded read-only UTF-8 text; path must resolve inside a declared `fs_read` root (no traversal escapes). |
| `host.fs_list_dir` | `permissions.fs_read` | `{ path }` | `{ entries: Vec<FsDirEntry> }` | Bounded directory listing; path must resolve inside a declared `fs_read` root. |
| `host.registry_read` | `permissions.registry_read` | `{ key, value_name }` | `{ value: Option<String> }` | Windows-only read of a string or DWORD registry value (as string) under a declared prefix (e.g. `key = "HKCU\\Software\\Valve\\Steam"`, `value_name = "SteamPath"`); returns `None` on non-Windows platforms. |

**`IndexEntry`**:
```rust
pub struct IndexEntry {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub keywords: Vec<String>,
    pub icon: Option<IconRef>,
    pub action: ActionKind,
}
```

---

## 8. Marketplace & Registry Schema (Phase 6B)

The community catalog repo (`runecall-plugins`) publishes `index.json`. Runecall fetches it from `Settings.plugin_registry_url`, which defaults to `https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json` and is stored in `config.toml` with a backwards-compatible serde default. For the official registry URL, Runecall also fetches `index.json.minisig` and verifies it against the embedded `minisign.pub` (custom/local registries remain unsigned without granting the `VERIFIED` badge). The last successfully fetched JSON is cached at `plugin-cache/marketplace-index.json` so an offline Marketplace still shows the cached catalog with an offline notice.

```json
{
  "schema_version": 1,
  "updated_at": "2026-01-01T00:00:00Z",
  "plugins": [
    {
      "id": "steam",
      "name": "Steam Library",
      "version": "0.1.0",
      "author": "Runecall",
      "verified": true,
      "description": "Browse and launch installed Steam games.",
      "homepage": "https://github.com/nerhZ/Runecall-Steam",
      "icon_url": "https://example.invalid/steam/icon.png",
      "default_keyword": "ste",
      "default_hotkey": "Alt+S",
      "permissions": {
        "network": [],
        "oauth": [],
        "fs_read": ["$STEAM_DIR"],
        "open_uri": ["steam"],
        "clipboard": false,
        "registry_read": []
      },
      "artifacts": {
        "windows-x86_64": {
          "url": "https://example.invalid/releases/steam-0.1.0-windows-x86_64.zip",
          "sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
          "size_bytes": 524288
        }
      }
    }
  ]
}
```

Registry structs use `#[serde(default)]`: `RegistryIndex` contains `schema_version`, optional `updated_at`, and `plugins`; `MarketplacePlugin` contains `id`, `name`, `version`, `author`, `verified`, `description`, optional `homepage`, `icon_url`, `default_keyword`, `default_hotkey`, `permissions` (`PermissionsSpec`), and `artifacts` keyed by target triple (`windows-x86_64`, `windows-aarch64`, `linux-x86_64`, `linux-aarch64`). `MarketplaceArtifact` contains `url`, `sha256`, and optional `size_bytes`. The installer selects the entry for `current_target_key()`.

Security invariants:
- Marketplace registry and archive URLs require HTTPS; `http://127.0.0.1` and `http://localhost` are allowed only for local testing. Registry responses are capped at 2 MiB with a 15s timeout; archives at 64 MiB with a 60s timeout.
- Registry `icon_url` artwork always requires HTTPS, including loopback, and rejects embedded userinfo. A mounted card derives a one-entry exact-host network allowlist from its validated icon URL; installed plugin permissions are not inherited. Downloads reuse the artwork worker's size, timeout, decode, and cache limits under `plugin-cache/marketplace-icons/artwork`. Cards render registry artwork first, installed artwork second, and a monogram last. Marketplace icons use an independent bounded cache/lifecycle, so launcher hides and plugin-preference changes do not invalidate them; failed loads are deduplicated and retried on deliberate Marketplace re-entry.
- Confirm the SHA-256 of the downloaded ZIP before parsing any ZIP bytes. Expected digests must be exactly 64 hexadecimal characters; mismatches abort installation.
- Display declared permissions, the artifact SHA-256 prefix, and an explicit **Confirm Install** / **Cancel** review before downloading.
- Stop the plugin worker before replacing an installed executable so Windows file locks are released.
- Parse ZIP central and local headers using pure safe Rust, supporting stored (method 0) and deflate (method 8) entries and verifying CRC-32 per entry. Reject absolute paths, Windows drive prefixes, `..` components, null bytes, symlinks, duplicate normalized paths, more than 200 entries, and more than 100 MiB total uncompressed size.
- Support flat archives (`plugin.toml` at the root) and single top-level wrapper folders. Extract into `.staging-<id>-*`, validate `plugin.toml` with the manifest schema, confirm `manifest.id == expected_plugin_id` and that the declared platform executable exists, then atomically swap into `plugins_dir/<id>` with `.backup-<id>` rollback on failure.
- Disable or hide Install for plugins loaded from Dev Folders; marketplace installs never overwrite dev builds. Show `Install`, `Update to vX.Y.Z`, `Installed`, `Dev build`, or platform-unavailable state per card.

### Installed plugin cards

`Settings -> Plugins -> Installed` uses collapsible cards stored in memory (`expanded_plugin_cards`), starting collapsed so the list stays compact. A collapsed card shows its header: icon, name, version, source badge, author plus a green `VERIFIED` pill for verified authors (`Runecall`, `Nerhz`, `Runecall / Nerhz`; display maps `Runecall` to `Runecall / Nerhz`), primary shortcut badges, description, and stacked right-side actions (Restart, Uninstall or `Managed via Dev Folders`, and the expand/collapse chevron). The keyword badge comes from the first View command with an effective keyword and the hotkey badge from the first command of any mode with an effective hotkey that passes the same Rune shortcut parsing and modifier validation used for registration, both in manifest order and including Settings overrides or explicit clears; invalid hotkey chords are skipped and the two badges may belong to different commands. Activating either badge inserts the plugin into `expanded_plugin_cards` and defers focus within the owning plugin card to that command's existing editor rather than toggling the card closed, preventing hyphen-ambiguous leaf keys from focusing another plugin's editor. Expanding reveals the enabled toggle, command keyword/alias and summon-hotkey rows, preferences, and permission pills, while the collapsed shortcut badges disappear.

---

## 9. Acceptance Benchmarks (Steam & Spotify)

| Integration | Exercised Primitives & RPCs |
|---|---|
| **Steam (Phase 4)** | Offline local VDF/ACF parsing, `Grid` (`portrait_2x3`, `cover`) using local `appcache/librarycache/` art, `showing_detail` pane (install size, last played, AppID), `index` command calling `host.index_replace` (0 ms root search for `elden ring`), `ActionPanel` (`steam://run/<AppID>`, store page, install folder, uninstall). |
| **Spotify (Phase 5)** | `host.oauth_authorize` / `host.oauth_token` loopback PKCE flow, `host.http_fetch` against `api.spotify.com`, remote HTTPS album art caching, `List` + `Grid` with `filter_dropdown` (All / Tracks / Albums / Playlists), `NavDirective::Push` from Album/Playlist to Tracks view, `Esc` popping cleanly, `no-view` hotkeyable Play/Pause/Next/Like commands. |

---

## 10. Phased Delivery Roadmap

1. **Phase 1 - Protocol & SDK Crates (`crates/runecall-plugin-proto`, `crates/runecall-plugin-sdk`)**
   - Cargo workspace wiring, pure wire types, manifest validation, JSON-RPC framing, `HostClient`, `Plugin` trait, UI builders, and unit tests.
1.1. **Phase 1.1 - Additive v1.1 Protocol & SDK Refinements**
   - `client_filtering`, `has_more`/`next_cursor` + `event.load_more`, `confirm` dialog on `Action`, `search_text` override on `RenderFrame`, `PreferenceKind::File`/`Directory`, `host.clipboard_read`, `host.registry_read`, tightened `is_safe_relative_path`, and bounded `read_framed_line`.
2. **Phase 2 - Host Process Manager & `UiHost` Bridge**
   - Subprocess lifecycle (Job Object on Windows, idle shutdown), JSON-RPC host transport, `plugin.toml` discovery, encrypted plugin secrets/OAuth store, permission checks, and `FakeHost` test driver.
3. **Phase 3 - Rune Plugin UI Renderer & Navigation Stack**
   - Native Rune rendering for `List`, `Grid`, `Detail`, `Form`, and `ActionPanel`, bounded artwork cache, `Esc` navigation stack unwind, and deterministic `--scene` snapshots.
4. **Phase 4 - Reference Plugin: Steam**
   - Offline local library plugin proving `Grid`, `Detail`, `index_replace`, and `steam://` URI actions.
5. **Phase 5 - Reference Plugin: Spotify**
   - OAuth PKCE plugin proving `host.http_fetch`, remote artwork caching, `Push`/`Pop` views, and `no-view` hotkeyable actions.
6. **Phase 6 - Marketplace & Settings -> Plugins UI**
   - Phase 6A delivered per-plugin Preferences/Aliases/Hotkeys, enable/disable, dev folders, and hotkeys in the standalone Settings window. Phase 6B adds the cached `index.json` Marketplace browser, permission-review confirmation, SHA-256 verified pure-Rust ZIP installs/updates with atomic rollback, and compact collapsible Installed cards with verified author badges.
