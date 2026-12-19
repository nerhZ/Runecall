# Runecall Documentation

Technical reference, configuration schemas, architecture, and developer guide for **Runecall**.
Looking for the quick overview? Head back to [README.md](README.md).

---

## Table of Contents

- [Data & Config Paths](#data--config-paths)
- [Configuration (`config.toml`)](#configuration-configtoml)
- [Custom Commands, Quicklinks & Snippets (`commands.toml`)](#custom-commands-quicklinks--snippets-commandstoml)
- [Unified Evaluation Engine](#unified-evaluation-engine)
- [Clipboard History & Privacy](#clipboard-history--privacy)
- [Start Menu Filtering & File Search](#start-menu-filtering--file-search)
- [Architecture](#architecture)
- [Rune Specifics & Tooling](#rune-specifics--tooling)
- [Verification & Testing](#verification--testing)
- [Manual Windows Checklist](#manual-windows-checklist)
- [Known Limitations](#known-limitations)

---

## Data & Config Paths

On first launch, Runecall creates its configuration and local data directories automatically:

| Path | Purpose |
|---|---|
| `%APPDATA%\runecall\config.toml` | Hotkeys, toggles, clipboard denylist, file-search and OCR toggles, extra roots, and `[evaluation]` settings (plaintext TOML) |
| `%APPDATA%\runecall\commands.toml` | Custom apps, scripts, URLs, quicklinks, and snippets (plaintext TOML) |
| `%LOCALAPPDATA%\runecall\clipboard.json` | Versioned (v3) DPAPI-encrypted clipboard history metadata (text, OCR text, file lists, image references) |
| `%LOCALAPPDATA%\runecall\clipboard-images\` | DPAPI-encrypted content-addressed PNGs (`img-<hash>.png`) for captured images |
| `%LOCALAPPDATA%\runecall\eval_history.json` | DPAPI-encrypted 90-day evaluation engine history |
| `%LOCALAPPDATA%\runecall\file-index.json` | DPAPI-encrypted cached background file index (root list + indexed paths) |
| `%LOCALAPPDATA%\runecall\currency.json` | Cached public fiat + crypto exchange rates (24h TTL) |
| `%LOCALAPPDATA%\runecall\state.json` | DPAPI-encrypted pinned IDs, hidden IDs, and custom user aliases |
| `%LOCALAPPDATA%\runecall\usage.json` | DPAPI-encrypted frecency counters |
| `%LOCALAPPDATA%\runecall\icon-cache\` | Extracted Windows icon PNGs |

**Encryption at rest:** Local data files are wrapped with a versioned magic prefix and Windows DPAPI ciphertext bound to the current Windows user plus an application-specific entropy value. Existing plaintext files remain readable for migration and are re-encrypted on the next save; the clipboard worker also migrates `clipboard.json` and referenced clipboard images at startup. `config.toml` and `commands.toml` remain plaintext TOML because they are user-owned and editable.

**Legacy migration:** On first launch, if `%APPDATA%\runecall` or `%LOCALAPPDATA%\runecall` does not exist yet, Runecall automatically renames the first matching legacy folder from `["runekeeper", "runekey", "rune-command"]`, preserving existing config, commands, clipboard history, pins, usage, and icon cache.

For isolated development or testing without touching your real data, set `RUNECALL_CONFIG_DIR` and `RUNECALL_DATA_DIR`; Runecall appends `\runecall` to each.

---

## Configuration (`config.toml`)

All settings can be edited directly in **Settings (`Alt+S` or `Ctrl+,`)** without touching text files. Below is the underlying `config.toml` schema for reference or backup:

```toml
hotkey = "alt+space"
clipboard_hotkey = ""
clipboard_history = true
clipboard_denylist = ["keepass", "1password", "bitwarden"]
include_start_menu_noise = false
file_search = true
file_search_roots = ["C:/dev", "D:/Projects"]
ocr_images = true
web_fallback = true
run_command_fallback = false
reduced_motion = false
auto_update = true

[evaluation]
syntax_highlighting = true
enable_color_conversion = true
enable_weather = true
enable_travel_time = true
rem_base_px = 16
locale = ""                # empty = auto-detect Windows user locale
default_currency = ""      # empty = auto-detect from Windows locale (e.g. GBP, USD)
default_time_zone = ""     # empty = system local time zone (or IANA e.g. Europe/London)
default_location = ""      # empty = auto-locate via GeoJS for bare `weather`
ctrl_enter_action = "paste" # "paste" | "put_in_search_bar"
```

- Hotkeys use Rune shortcut syntax and require a modifier (`alt`, `ctrl`, `shift`, `win`) or an `F1`–`F24`/Print Screen key. Both hotkeys rebind live from Settings without restarting.
- Unknown keys in `config.toml` are rejected with a non-fatal banner issue and defaults are used.
- `file_search` is on by default (`true`): Desktop, Documents, and Downloads are indexed automatically from Windows known folders, plus any extra `file_search_roots`. Toggle it in **Settings -> General** or manage extra folders in **Settings -> Library**. Old configs without the key default to `true`.
- `ocr_images` is on by default (`true`): clipboard images are OCR'd locally with the built-in `Windows.Media.Ocr` engine so their text appears in search and preview. Toggle it in **Settings -> General**; old configs without the key default to `true`.
- `run_command_fallback` stays `false` by default so typing never executes shell commands implicitly.

## Releases & Auto-Updates

- Pushing a `v*` tag (for example `v0.3.0`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds `x86_64-pc-windows-msvc` (`x64`) and `aarch64-pc-windows-msvc` (`arm64`) release executables, packages per-user NSIS installers via [`installer/installer.nsi`](installer/installer.nsi) (`$LOCALAPPDATA\Runecall`, no UAC prompt, Start Menu shortcut, Add/Remove Programs, clean uninstall), computes SHA-256 digests, generates `latest.json` and `SHA256SUMS.txt`, and publishes a GitHub Release.
- Tags containing `-` (for example `v0.3.0-beta.1`) are published as pre-releases so `/releases/latest/download/latest.json` continues serving the latest stable version.
- When `auto_update = true` (default), Runecall checks GitHub Releases 15 seconds after startup (retrying once after 30 seconds). You can also trigger checks manually via **Settings -> General -> Check for updates**.
- Local Cargo builds (`debug` builds or executables running under `\target\debug\` / `\target\release\`) automatically skip self-updating so dev binaries are never overwritten.
- Updates download the NSIS installer to `%TEMP%\Runecall-<version>-setup.exe` strictly over HTTPS from Runecall's GitHub Releases host, verify SHA-256 against `latest.json`, launch it silently with `/S`, and exit cleanly while the installer stops any lingering instance, replaces `runecall.exe`, and relaunches it. Leftover temp installers are cleaned up on startup.
- Note: SHA-256 protects against corrupted or truncated downloads, but is not a substitute for detached asymmetric signing (such as minisign with an offline keypair).

---

## Custom Commands, Quicklinks & Snippets (`commands.toml`)

Manage these through **Settings → Library**, or edit `commands.toml` directly (watched via `notify` with ~300 ms debounce; a broken edit retains the last-good catalog and surfaces the error in a banner):

```toml
[[commands]]
name = "Open GitHub"
subtitle = "Repositories and pull requests"
keywords = ["git", "web"]
action = { type = "url", url = "https://github.com" }

[[commands]]
name = "Deploy blog"
subtitle = "Publish and purge cache"
keywords = ["ship", "release"]
action = { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "C:/scripts/deploy.ps1"], cwd = "C:/dev/blog" }

[[commands]]
name = "Deploy service"
subtitle = "Deploy a service and show output"
keywords = ["deploy"]
action = { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "deploy.ps1", "{env}", "{query}"], cwd = "C:/dev/blog", pattern = "deploy {env} {query}", output = "panel" }

[[commands]]
name = "Notepad"
keywords = ["notes"]
action = { type = "app", path = "C:/Windows/System32/notepad.exe", args = [] }

[[commands]]
name = "GitHub Search"
keywords = ["gh", "git"]
action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }

[[commands]]
name = "GitHub Repo Search"
keywords = ["ghrepo"]
action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }

[[snippets]]
name = "Today's date"
keyword = ";date"
text = "{date}"

[[snippets]]
name = "Email sign-off"
keyword = ";sig"
text = "Best,\nAlex{cursor}"
```

- **`url`** accepts `http://` and `https://` only.
- **`app`** opens executables, documents, or folders through Windows shell associations (or spawned detached when `args` are non-empty).
- **`script`** runs `program` with `args` passed directly (no shell-string interpolation) and optional `cwd`; child processes use `CREATE_NO_WINDOW` and null stdin. `output` controls presentation:
  - `silent` (default) spawns detached with null stdio (the v0.3 behaviour).
  - `toast` captures stdout/stderr off-thread and shows a completion/error HUD summary with exit status and a short output preview after the overlay hides.
  - `panel` opens a scrollable in-app output view with running/success/failure/cancelled status, Copy Output, Copy Command, Cancel while running, and Rerun after completion. Closing the view or hiding the overlay while running cancels the script.
  - Captured runs keep up to 32 KiB per stream (stdout/stderr, UTF-8 lossy) and flag truncation. Worker/process startup failures stay in the overlay as error notices. Optional `pattern` gives script commands the same named-placeholder argument flow as quicklinks (`pattern = "deploy {env} {query}"` with args referencing `{env}` / `{query}`); every pattern placeholder must appear in args and every arg placeholder must appear in the pattern. Script output views count as a `SubView` (`ScriptOutput`), so `Esc` returns to the query.
- **`quicklink`** accepts `http(s)` templates or local paths (rejecting other URL schemes such as `file://`). Patterns are `<keyword>` optionally followed by named placeholders such as `ghrepo {owner} {repo} {query}`. Each placeholder except the last consumes one whitespace-delimited token; the final placeholder consumes the remaining text (preserving the legacy `{query}` behaviour, including spaces). URL template placeholders must match the pattern; each value is URL-encoded for web URLs and kept raw for local paths. `{clipboard}` is also allowed in the template and expands to the latest text clip (URL-encoded for web URLs).
- While a parameterized quicklink or script command is selected, an inline argument bar appears below the header. `Tab` / `Shift+Tab` selects the next/previous argument range in the query field (creating the separating space for a missing argument when needed), and clicking a pill selects that argument. Pressing `Enter` with missing arguments focuses the first missing value instead of launching an incomplete URL or template; selecting such a command by title jumps to `<keyword> ` to start filling arguments. `Esc` still clears/closes in the usual unwind order.
- **`[[snippets]]`** support `{date}` (`YYYY-MM-DD`), `{time}` (`HH:MM`), `{clipboard}`, and `{cursor}` (places the caret after pasting). Escape literal braces with `{{` / `}}`.

---

## Unified Evaluation Engine

Root-search queries pass through a single synchronous entry point (`crate::eval::evaluate`) in priority order, returning `None` cleanly whenever normal app/command/file search should take over:

1. **Colors & WCAG Contrast** (`src/eval/color.rs`) - Parses and converts `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, legacy & modern CSS4 `rgb()`/`rgba()`, `hsl()`/`hsla()`, `hwb()`, `lab()`, `lch()`, `oklab()`, and `oklch()` in pure Rust. `contrast <fg> on <bg>` computes WCAG 2.1 luminance ratio (with alpha compositing) and returns `AAA`, `AA`, `AA Large`, or `Fail`.
2. **Dates, Times & Time Zones** (`src/eval/datetime.rs`) - Handles `now`/`today`/`tomorrow`/`yesterday`/`time`, accent-folded cities & IATA airport codes (`time in São Paulo`, `time in JFK`, `5pm ldn in sf`), time diffs (`time diff Paris`), DST-aware offsets (`time in 4 hours in San Francisco`, `time in brisbane + 4 hours`), countdowns & arithmetic (`days until 31 Mar`, `August 5 + 5`, `3:45pm + 5`, `monday in 3 weeks`), ISO 8601 timestamps, Unix epoch conversions, timespans (`145 mins to timespan`), and work schedules (`55h in workdays`, `workhours in 2026`).
3. **Currency & Crypto** (`src/eval/currency.rs`) - Fiat (`open.er-api.com`) + crypto (`CoinGecko`, keyless) cached in `currency.json` with offline baseline fallbacks. Supports shorthand (`USD1K`, `10K`), minor units (`cents`, `pence`, `sats`), compound rates (`8 dollars/hour in gbp`), and implicit conversion to the Windows locale currency (`40 usd`).
4. **Units, CSS & Print Sizing** (`src/eval/units.rs`) - Physical units, affine temperature, print/PPI sizing (`2 inches in px at 72 ppi`), and bidirectional CSS `rem`/`em` ↔ `px` (using `rem_base_px`, default `16`).
5. **Math & Expressions** (`src/eval/math.rs`) - Standard & typographic arithmetic, natural-language roots/powers (`square root of 625`, `2 power 10`, `5 squared`), percentages & discounts (`52% of 900`, `20% off 80`, `percentage difference between 40 and 50`), rounding (`3.14159 to nearest hundredth`), standard/reciprocal/inverse/hyperbolic trig (`sin`, `cos`, `tan`, `cot`, `csc`, `sec`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`), and number bases (`0x`/`0b`/`0o`, `255 to base 7`). Explicit mode starts with `=`.
6. **Keyless Live Resolvers** (`src/eval/live/`) - Run on a dedicated worker thread (`runecall-live-eval`) with **250 ms debounce**, `AtomicU64` generation cancellation, Windows `curl.exe` (`CREATE_NO_WINDOW`, `--max-time 5`), and a 10-minute in-memory TTL cache (6h for IP geolocation):
   - **Weather** (`weather.rs`) - Open-Meteo geocoding + forecast; bare `weather` and shortened `wea`..`weather` / `fore`..`forecast` auto-locate via GeoJS (or `default_location`). `"for"` is excluded so words like `Fortnite` never trigger network requests.
   - **Travel Time** (`travel.rs`) - Nominatim geocoding + OSRM driving ETA/distance + Google Maps `OpenExternal` action.
7. **Pre-emptive Predictions** (`src/eval/predict.rs`) - Surfaces default live cards on unambiguous short prefixes (`wea`, `tod`, `tom`, `yes`) and places related follow-up options directly below the active card (e.g. `weather in <city>`, `time in <city / airport>`, `tomorrow`, `days until <date>`, `contrast`, `oklch`).
8. **Locale & History** (`locale.rs`, `history.rs`) - Windows locale lookup via `GetUserDefaultLocaleName` / `GetLocaleInfoEx` (`LOCALE_SDECIMAL`, `LOCALE_STHOUSAND`, `LOCALE_SINTLSYMBOL`, `LOCALE_SISO3166CTRYNAME`). Evaluation history persists for **90 days** in `eval_history.json`.
9. **Syntax Highlighting** (`token.rs`) - Emits UTF-8-boundary-safe `EvalToken` byte ranges rendered via Rune's `Span` styling on both the result card and a `rich_shared` mirror behind the transparent-text header input (active only on eval/math expressions, toggleable in **Settings → Eval**).

---

## Clipboard History & Privacy

- **Types:** plain text, URLs (`http://`/`https://`), CSS colors (shared parser with `eval::color`), images (`CF_DIBV5`/`CF_DIB` → content-addressed PNGs), and copied files/folders (`CF_HDROP` → up to 64 paths per capture, stored as normalized path lists and copy/pasted back as real `CF_HDROP`).
- **Caps:** 200 non-pinned entries, 30-day expiry, 16,000 characters per text entry, 60 non-pinned images, 8,192 px max dimension, 16 MP max area, 12 MB max PNG. **Pinned entries are exempt** from trimming.
- **Deduplication:** identical text or image content moves to the top; file lists dedupe by normalized path list; images hash to `img-<hash>.png`.
- **Image OCR:** after an image is stored, a background worker runs the built-in Windows OCR engine (`Windows.Media.Ocr`, offline, current Windows user language packs) on the encrypted PNG. Extracted text (up to 16,000 characters) is stored as `ocr_text` in `clipboard.json` (v3), included in Clipboard/All fuzzy search, and shown in the image preview. Toggle **OCR clipboard images** in **Settings -> General**; disabling clears stored OCR text and stops new extraction. OCR failures leave the image unprocessed for a later retry. Requires an installed Windows OCR language pack.
- **Exclusions honored:** `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`, `clipboard_denylist`, and Runecall's own copies (including self-copies of copied files via `CF_HDROP`).
- **Storage note:** `clipboard.json` (v3) and every file under `clipboard-images\` are encrypted at rest with Windows DPAPI for the current user; legacy plaintext files are migrated when the clipboard worker starts. `Ctrl+T` cycles All/Text/URL/Color/Image/Files filters; file clips expose **Copy Files** and paste back through Explorer-compatible `CF_HDROP`, while `Ctrl+Enter` copies without pasting.
- **Polling:** checks `GetClipboardSequenceNumber()` every 400 ms and opens the clipboard only when the sequence changes.
- **Paste verification:** captures the previous `HWND` before showing, restores and verifies it after hiding, and only then sends `Ctrl+V` (plus optional caret-left presses for `{cursor}`). Elevated/blocked targets keep the item copied and show a HUD notice instead of pasting blindly.
- **Settings shortcut:** `Alt+S` (or `Ctrl+,`) toggles Settings from the query field or the open Action Panel.
- **Action Panel (`→` / `Ctrl+K`):** Always visible beside results (and beside the clipboard list + preview) with contextual actions for the selected row. Press `→` at the end of the query or `Ctrl+K` to focus it; in the clipboard split view both the preview and action rail remain visible. When focused, the filter field matches action labels and keywords; `↑↓`/`Ctrl+N`/`Ctrl+P` navigate and `Enter` runs the selected action. `←` with an empty filter, `Esc`, or `Ctrl+K` returns focus to the query while the panel remains visible. Direct shortcuts are shown as keycaps when available (and work while the panel is focused): `Ctrl+Enter` copy-only, `Ctrl+Shift+C` copy path/URL/title, `Ctrl+Shift+E` reveal in Explorer, `Ctrl+Shift+T` open in terminal, `Ctrl+Shift+Enter` run as administrator, `Ctrl+Shift+P` pin, `Ctrl+Shift+H` hide, `Ctrl+Shift+V` paste as plain text, and `Ctrl+Del` delete the clipboard item. `Right` enters the panel only when the query caret is at the end with no selection; otherwise it moves the caret normally.
- **Text transforms (`src/transforms.rs`):** The Action Panel on text clips offers Uppercase, Lowercase, Title Case, camelCase, PascalCase, snake_case, kebab-case, Trim, Pretty/Minify JSON, URL Encode/Decode, Base64 Encode/Decode, Sort Lines A-Z, Dedupe Lines, JWT Header + Payload decode, SHA-256, and MD5, plus **Save as Snippet**. Contextual transforms only appear when relevant to the text.

---

## Start Menu Filtering & File Search

### 3-Tier Start Menu Classification (`src/catalog.rs`)
Shortcuts from `%APPDATA%` and `%PROGRAMDATA%` Start Menu plus packaged apps from `shell:AppsFolder` (`Get-StartApps`) are classified as:
- **`App`** - Genuine user-facing apps shown in idle suggestions and normal queries.
- **`Tool`** - Dev/admin/shell-wrapper/variant shortcuts (e.g., VS Command Prompts, ODBC, PowerShell ISE, Private Browsing). Hidden by default and revealed only on specific queries (`Private Browsing` requires `private`).
- **`Noise`** - Docs, uninstallers, `.url` bookmarks, Startup items, and broken absolute targets. Hidden unless explicitly searched or `include_start_menu_noise = true`.

Classic shortcuts dedupe by canonical resolved target path; `.url` entries dedupe by URL; packaged apps dedupe by AUMID and name.

### Background File Search (`src/file_index.rs`)
- **On by default:** indexes Desktop, Documents, and Downloads (Windows known folders) plus any extra folders added in **Settings -> Library** (`file_search_roots`). Turn indexing off from **Settings -> General -> File search** (or `file_search = false` in `config.toml`); when off, the Files scope is hidden but explicit path browsing still works.
- **Bounds & filtering:** the background worker indexes up to 20,000 files (depth 8, breadth-first so shallow files across all roots are represented before one deep folder can consume the cap) and skips dotfiles, hidden/system entries, symlinks/reparse points, `$RECYCLE.BIN`, `System Volume Information`, `WindowsApps`, and `WinSxS`. The limits are shown in **Settings -> General/Library/Diagnostics** instead of raising a warning banner when reached.
- **Relevance ranking:** broad/empty queries list useful files first — images, documents/text, source/config files, then media/archives — ahead of generated or low-value blobs (`.bin`, `.dat`, hashes, digit/hex names, extensionless junk). Generated names and low-value extensions are down-ranked but remain indexed and searchable (pinned rows still sort first); an exact filename match still wins for targeted queries.
- **Disk cache:** the index is persisted with its root list and a version to `%LOCALAPPDATA%\runecall\file-index.json`, then loaded synchronously at startup so `f ` works immediately; the background scan refreshes and rewrites the cache afterward. A cache with a different root set, version, or corrupt JSON is ignored.
- **Live updates:** a debounced `notify` watcher (~400 ms) recursively watches the indexed roots. Create/remove/rename events are applied incrementally to the in-memory index and cache instead of rescanning unrelated folders; scan completions are generation-tagged so stale scans are ignored. Folder creates rescan only that subtree, and deleted/renamed prefixes are removed directly.
- **Searching:** use `f ` or `file ` with a query. Typing bare `f` or `file` keeps normal app search and shows a subtle **Press Space to search files** hint in the scope bar. Explicit paths (`C:\`, `C:/...`, `~/Downloads`, UNC) browse directories directly without the background index.

### Direct Path Browsing & File Actions (`src/path_browse.rs`)
- Type an explicit path in **All** or **Files** scope - `C:\`, `C:/dev`, `~\`, `~/Documents`, `~`, or a UNC path such as `\\server\share` - to list that directory on demand, without using the background index or configuring extra folders. Forward and backslash drive paths are equivalent; explicit paths to a single file show that file directly.
- Listings sort folders first, then files, case-insensitively by name. Dotfiles, hidden/system entries, symlinks, and reparse points are skipped; listings are bounded to 500 visible entries (up to 5,000 read).
- Navigation: `Enter` on a folder drills into it (updating the query to that folder path with a trailing separator), `Tab` on a highlighted folder does the same, and `Alt+Up` (or the Action Panel **Parent Folder** action) goes up one level. `Alt+Left` / `Alt+Right` (or **Back** / **Forward**) walk the path history stack, and `Ctrl+Space` toggles the current file/folder row in a multi-selection for batch actions. Drilling in, navigating up, and history navigation preserve the separator style of the current query, so a forward-slash path such as `C:/dev/` stays forward-slash as you travel. `Enter` on a file opens it normally. Other rows keep normal scope/argument behavior for Tab. Windows shell, clipboard (`CF_HDROP`), and thumbnail APIs normalize forward-slash paths to native separators automatically.
- File/folder Action Panel additions:
  - **Copy File / Copy Folder** — writes the real path(s) to the Windows clipboard as `CF_HDROP` via `UiHost::copy_files` so Explorer/apps paste the actual file/folder, then hides and shows a HUD. It also fills an internal file clipboard for pasting into another folder inside Runecall.
  - **Cut File / Cut Folder** and **Paste Files Here** — Cut marks the selected path(s) for moving; while a path query is open, **Paste Files Here** (or `Ctrl+Shift+V`) copies or moves them into the current directory. Copies keep the original name when free and automatically add `- Copy`, `- Copy (2)`, etc. on collisions; cut paste rejects collisions and moving a folder into itself. **Paste Files Here** appears on rows in non-empty folders; `Ctrl+Shift+V` also works in empty folders.
  - **New Folder. / New File.** — inline modal (`Ctrl+Shift+N` for folder, `Ctrl+Alt+N` for file) validates the name with the same Windows rules as rename, rejects existing names, creates the entry via `UiHost::create_folder` / `UiHost::create_file`, and refreshes the listing and file index.
  - **Multi-select & batch actions** — `Ctrl+Space` toggles rows in the multi-selection set (marked with a check badge and count in the footer). `Copy File`, `Cut File`, `Move To.`, and `Move to Recycle Bin` operate on every checked row; Rename stays single-item-only. Batch recycle uses one confirmation.
  - **Rename File… / Rename Folder…** — inline modal with validation (empty, `.`/`..`, control characters, `< > : " / \ | ? *`, trailing dot, >255 UTF-16 units, reserved device names `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`; trims outer whitespace; refuses existing names except case-only renames). Errors appear inline; success refreshes the path listing and configured index roots.
  - **Move File… / Move Folder…** — modal asks for an absolute destination folder (or `~\...`). Rejects missing/non-folder destinations, moving a folder into itself or a descendant, already-in-that-folder, and collisions; preserves the item's name and never overwrites. Same-volume moves use `std::fs::rename`; other failures fall back to `SHFileOperationW(FO_MOVE)` for cross-volume moves. Success refreshes the path listing, previews, and file index.
  - **Move to Recycle Bin** — confirmation modal (single or batch), then silent `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` so items are recoverable in the Recycle Bin; success refreshes results.
  - Existing `Open File Location`, `Open Folder` / `Open in Explorer`, `Open in Terminal`, `Copy Path`, pin, and hide actions remain.
- **File previews (`src/file_preview.rs`):** selecting a file or folder row splits the list with a bounded preview pane between the results and the Action Panel (and always shows metadata). The background preview worker is generation-tagged and latest-wins:
  - Text: first 64 KiB / 24,000 characters; NUL/control sniffing falls back to metadata-only for binary files; monospace when code-like; truncated indicator.
  - Images: decoded PNG pixels or shell thumbnail extraction for other image formats up to 480×360; metadata fallback when unavailable.
  - Folders: bounded visible entry count (up to 500, dotfiles skipped).
  - Unavailable/missing paths show a readable error instead of failing the UI; preview requests go through `UiHost::load_file_preview` and `FakeHost` records them for deterministic tests.
- `UiHost` exposes `copy_files`, `rename_path`, `create_folder`, `create_file`, `copy_path`, `move_path`, and `recycle_path`; `FakeHost` records them for deterministic tests. Explicit `f ` / `file ` queries still search only the background index (default folders plus extra roots).
- The empty state explains invalid/empty explicit path queries (`No visible path entries`), including the new-folder/new-file shortcuts and paste hint when a file clipboard is active.

---

## Architecture

```text
src/
  main.rs                        bootstrap: single instance, config/prefs, tray, HUD overlay, Rune App wiring
  app.rs                         AppState, host calls, Esc unwind chain, async search/live-eval, actions, modals, script runs
  view.rs                        pure Rune view: Carbon Quiet header + highlight overlay, scope rail, virtualized rows,
                                 eval card, split clipboard/file previews, Action Panel, 6-tab Settings, Eval History,
                                 Script Output detail view, modals
  hud.rs                         non-activating Rune overlay toast surface
  theme.rs                       Carbon Quiet linear-sRGB palette, layout tokens, typography, motion
  model.rs                       shared types, clipboard kinds, AppTier, SystemAction, Settings, LocalPrefs, actions
  prefs.rs                       versioned DPAPI-encrypted state.json persistence (pins, hidden IDs, custom aliases)
  quicklink.rs                   quicklink pattern parsing, argument extraction, single-pass template expansion
  config.rs                      AppPaths, legacy migration, config.toml & atomic commands.toml load/save
  secure_store.rs                DPAPI-encrypted local file envelope with plaintext migration support
  catalog.rs                     Start Menu shortcut scanning, packaged-app discovery, 3-tier classifier
  clipboard.rs                   typed clipboard store (text/images/files/OCR), dedupe, retention caps, atomic encrypted JSON persistence
  file_index.rs                  bounded background file index scanner, encrypted disk cache, incremental updates + prefix helpers
  file_preview.rs                bounded text/image/folder preview builder for the selected file row
  path_browse.rs                 explicit path parsing, on-demand directory listing, file-name validation
  snippets.rs                    snippet placeholder expansion and cursor offset calculation
  transforms.rs                  clipboard text transforms (case, JSON, URL, Base64, hashes, JWT, lines)
  emoji.rs                       offline emoji & symbol dataset + keyword search
  watcher.rs                     debounced notify watchers for commands.toml and indexed file roots
  usage.rs                       frecency ledger and capped boost
  tray.rs                        programmatic tray icon, minimal menu (Open / Settings / Quit)
  fixtures.rs                    deterministic scenes (26) for snapshots, scripted runs, and demo data
  eval/
    mod.rs                       EngineConfig, EngineContext, EvaluationResult, VisualMetadata, evaluate()
    token.rs                     UTF-8-safe tokenizer for live syntax highlighting
    locale.rs                    Windows locale formatting & regional currency/unit defaults
    history.rs                   90-day DPAPI-encrypted eval_history.json persistence
    math.rs                      arithmetic, NL powers/roots, %, rounding, trig, number bases
    units.rs                     physical units, temperature, print/PPI, CSS rem/em <-> px
    currency.rs                  fiat + crypto cache & sync, shorthand, minor units, compound rates
    datetime.rs                  keywords, airports/accent folding, diffs, DST offsets, countdowns, work schedules
    color.rs                     CSS Color 4 parser/converter + WCAG 2.1 contrast checker
    predict.rs                   pre-emptive command predictions & related follow-up options
    live/
      mod.rs                     debounced (250 ms), generation-cancelled worker + TTL cache
      http.rs                    Windows curl.exe JSON GET helper
      weather.rs                 Open-Meteo + GeoJS auto-location
      travel.rs                  Nominatim + OSRM routing + Maps URL
  search/
    mod.rs                       ranked sections, aliases, emoji/calc/file routing, dynamic eval rows, highlights
    worker.rs                    single-flight search thread with generation-based cancellation
    url.rs                       typed URL detection and percent-encoding
  platform/
    mod.rs                       UiHost trait, IconRequest, clipboard commands, script run request/result types
    fake.rs                      recorded in-memory host for tests and headless runs
    real.rs                      Rune window/placement, live hotkeys, background workers (icons/preview/OCR/files/clipboard), captured script runner, HUD
    windows/
      shell.rs                   ShellExecuteW launch/runas/reveal/terminal/editor helpers, rename/move/recycle, captured script spawn
      windows.rs                 EnumWindows filtering, top anchor, window snapping, focus, kill
      system.rs                  power/Recycle Bin/dark mode/mute/DNS/IP/startup registry/user locale
      clipboard.rs               Win32 text/image/CF_HDROP capture/copy, DIB conversion, exclusions, encrypted image store, worker
      dpapi.rs                   CryptProtectData/CryptUnprotectData wrapper for local encryption at rest
      ocr.rs                     Windows.Media.Ocr offline clipboard-image text extraction
      icons.rs                   IShellItemImageFactory + GDI alpha icon extraction, preview thumbnails, PNG cache
      shortcut.rs                .lnk target resolution via IShellLinkW/IPersistFile
      version.rs                 executable FileDescription/ProductName + fallbacks
      input.rs                   verified foreground restore + SendInput Ctrl+V / caret-left
  tests.rs                       Rune Runtime interaction, geometry, a11y, spring, hotkey, and modal tests
```

Win32 `unsafe` is confined to `src/platform/windows/*` with local `SAFETY` comments; the rest of the crate compiles under `#![deny(unsafe_code)]`.

---

## Rune Specifics & Tooling

- **Pinned revision:** `Cargo.toml` pins `anomalyco/rune` to commit `a3ee6e60f9da099e7ece4c3818b48068deb6b7d6` with `Cargo.lock` committed.
- **Windows stack reserve:** `build.rs` passes `/STACK:8388608` to MSVC because Rune's debug DirectComposition window setup exceeds the default 1 MiB main-thread stack. Do not remove it.
- **Overlay options:** Fixed **960×608 pt**, `visible(false)`, `borderless(true)`, `transparent(true)`, `always_on_top(true)`, `resizable(false)`, `tool_window(true)`, anchored ~22% down the pointer monitor's work area.
- **Material:** Uses `El::system_material(SystemMaterial::Popover)` for Windows 11 Acrylic behind the Carbon Quiet tint (`#0B0C0B` at 92%), with a solid tinted fallback when Acrylic is unavailable.
- **Mixed-case fuzzy matching:** Pure-ASCII pairs are lowercased before passing to `nucleo-matcher 0.3` to avoid its mixed-case prefilter assertion edge case; highlight spans widen to grapheme clusters via `unicode-segmentation`.
- **Headless snapshots & CLI:**

```powershell
rune doctor
rune check
cargo run -- --list-scenes
cargo run -- --scene default --snap target\snapshot.png --size 960x608 --scale 2
cargo run -- --scene clipboard-preview --tree target\tree.json
cargo run -- --script scripts\demo.json --snap target\demo.png --size 960x608 --scale 2
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\snapshots.ps1
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\snapshots.ps1 -Readme -Build
```

`scripts\snapshots.ps1` renders all 26 scenes to `target\snapshots` by default. Add `-Readme` to refresh the six README screenshots under `docs\images`, and `-Build` to run `cargo build` first.

---

## Verification & Testing

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet
cargo build --release
```

`cargo test` runs **253 passing tests** (plus 3 ignored diagnostics for live windows, icon alpha probing, and the real Start Menu index), covering:
- Evaluation modules: math (NL powers/roots, percentages, rounding, trig, bases), units/CSS/PPI, currency/crypto/shorthand/minor/compound/implicit local FX, dates/time zones/airports/DST/countdowns/work schedules, CSS Color 4 & WCAG contrast, tokenizer, locale formatting, 90-day history, keyless weather & travel parsers, and predictions + related options.
- Core logic: fuzzy ranking, grapheme highlighting, aliases, 3-tier Start Menu filtering, clipboard caps/dedupe/pins/schema migration/DIB conversion/`CF_HDROP` parsing and file-list dedupe, DPAPI encrypted-store roundtrips/tamper rejection, text transforms, emoji search, snippet expansion, quicklinks, file-index encrypted cache/incremental path updates/relevance ranking, file preview builders, OCR image pipeline, config roundtrips, and legacy migration.
- Rune `Runtime` UI tests: typing/launch, header skipping, scopes, `Esc` unwind, Action Panel, live hotkey recording, clipboard split preview, files clipboard paste/copy/filter/panel, OCR request/search/preview/toggle, file preview requests, move-file/folder validation, Settings/Hidden views, file search defaults/toggle/hints/cache/relevance ordering, path browsing with forward slashes, path history back/forward, new folder/file modals and validation, copy/cut/paste collision naming, multi-select batch copy/move/recycle, modal keyboard controls (Enter confirm, Escape cancel, Tab/arrow button navigation, Space activation in text and confirm dialogs), geometry, overflow scrollbars, springs, and accessibility roles.

---

## Manual Windows Checklist

- [ ] `Alt+Space` toggles on the pointer monitor at the fixed top anchor across monitors/DPI scales; live hotkey rebinding in Settings works without restart.
- [ ] Windows 11 Acrylic renders with clean contrast; disabling transparency falls back cleanly.
- [ ] Start Menu apps, packaged apps, scripts (silent/toast/panel output modes, patterns), quicklinks (`{query}`, named placeholders, `{clipboard}`, local paths), and snippets launch/paste properly.
- [ ] Windows scope lists real windows, restores minimized windows, snaps windows (Left/Right/Top/Bottom/Maximize/Center/Next/Prev Display), and confirms Kill Process.
- [ ] Clipboard history captures text, URLs, CSS colors, images, and copied files/folders (`CF_HDROP`); files appear under the Files filter, `Enter` pastes real files into Explorer, `Ctrl+Enter` copies only, and Copy File does not duplicate history; transforms and Save as Snippet work; denylisted/excluded apps are skipped.
- [ ] Copied screenshots with text get local OCR text in their preview and become searchable; toggling OCR off clears extracted text; images and JSON files under `%LOCALAPPDATA%\runecall\` are DPAPI-encrypted at rest and still load across restarts (legacy plaintext migrates).
- [ ] `wea` / `weather`, `weather in <city>`, and `drive from <a> to <b>` load keyless live cards; `wea` shows `weather in <city>` right underneath.
- [ ] Tray menu (`Open Runecall`, `Settings`, `Quit Runecall`) and **Start with Windows** toggle work.
- [ ] `f ` file search indexes Desktop, Documents, Downloads, and extra folders; cached results appear immediately on restart; live create/rename/delete updates the index; opening files/folders/terminal works; toggling **File search** off hides the Files scope and stops watching.
- [ ] Direct path browsing (`C:\`, `C:/...`, `~\`) lists folders, Enter/Tab drills in, Alt+Up goes up, Alt+Left/Right walks path history; Ctrl+Space multi-selects rows; New Folder/File (Ctrl+Shift+N / Ctrl+Alt+N) validates and creates entries; Copy/Cut/Paste between folders (Ctrl+Shift+V or Paste Files Here) copies/moves files and folders with collision handling; selected files/folders preview text, images, and folder counts; Copy File pastes a real file in Explorer; Rename Folder/File validates/renames; Move File/Folder and Recycle Bin support single and batch actions, validate destinations, and never overwrite.
- [ ] Every modal is keyboard-first: Enter confirms/saves (or activates the focused button), Escape cancels, Tab/Shift+Tab and arrow keys move between dialog buttons, and Space activates the focused button.
---

## Known Limitations

- **Windows-first:** OS integration targets Windows 10/11 (Acrylic requires Windows 11 + hardware DX12/DirectComposition).
- **UIPI / Elevated windows:** A non-elevated Runecall cannot focus, paste into, or kill elevated processes; failed pastes keep the item copied and show a HUD notice.
- **Local encryption:** Clipboard history/images, eval history, file index cache, prefs, and usage are DPAPI-encrypted for the current Windows user; `config.toml`, `commands.toml`, currency cache, and icon cache remain plaintext. DPAPI-protected files do not roam between Windows accounts/machines and cannot be recovered if the user's Windows credentials are reset or lost.
- **OCR:** Runs locally with installed Windows OCR language packs; unavailable or unsupported languages leave images without OCR text. Accuracy/latency vary with resolution, contrast, and fonts, and OCR currently applies to clipboard images only.
- **Packaged-app discovery:** Relies on PowerShell `Get-StartApps`; if unavailable, classic `.lnk`/`.url` indexing still works.
- **File search:** Indexes bounded default/custom folders (max 20,000 files, depth 8; skips hidden/system entries, links/reparse points, and well-known system folders) and is restricted to `f ` / `file ` plus direct path browsing. It is not a whole-drive or Everything-style index; add folders in Settings or browse other locations by explicit path.
- **File previews:** Bounded text/image-thumbnail/folder-metadata previews only; Office documents, PDFs, and video are shown as metadata-only/binary fallbacks. Image thumbnails rely on the shell thumbnail handler (PNG decodes directly).
- **File moves:** Moves preserve the original name, refuse overwrites, and rely on the shell fallback for cross-volume moves; locked/open files can fail, and there is no undo beyond the Recycle Bin. The internal file-manager clipboard is session-only; copy/paste recursively copies folders but skips symlinks/reparse points, and copies auto-rename on collisions (`- Copy`, `- Copy (2)`) while cut/paste refuses collisions.
- **Live data:** Intentionally limited to keyless public endpoints (Open-Meteo, GeoJS, Nominatim, OSRM, open.er-api.com, CoinGecko). Live stocks and API-key flight tracking are not included.
- **Deferred by design:** Cloud sync, AI chat panels, marketplaces, and JS/WASM plugin runtimes.

---

## License

MIT. Rune is © Anomaly and MIT-licensed; see the Rune repository for third-party notices.
