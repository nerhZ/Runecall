# Runekey

A keyboard-first, Raycast-style command overlay for Windows, built with [Rune](https://github.com/anomalyco/rune) — a native GPU-rendered Rust UI framework.

Press **Alt+Space** anywhere to summon a compact, frosted obsidian command deck: fuzzy-search apps, configured commands and quicklinks, snippets, open windows, clipboard history (text, URLs, colors, and images), and files; evaluate math and converters inline; then get out of the way.

<p align="center">
  <img src="docs/images/default.png" width="49%" alt="Runekey default view with Recent, Open Windows, and Commands sections" />
  <img src="docs/images/search.png" width="49%" alt="Fuzzy searching applications with highlighted matches and inline metadata" />
</p>
<p align="center">
  <img src="docs/images/clipboard.png" width="49%" alt="Clipboard split view with a full text preview" />
  <img src="docs/images/action-panel.png" width="49%" alt="Contextual Action Panel opened with Ctrl+K" />
</p>
<p align="center">
  <img src="docs/images/calc.png" width="49%" alt="Two-column converter result card for 10 km to mi" />
  <img src="docs/images/clipboard-color.png" width="49%" alt="Clipboard color preview with swatch and conversions" />
</p>
<p align="center">
  <img src="docs/images/clipboard-image.png" width="49%" alt="Clipboard image split preview" />
  <img src="docs/images/settings.png" width="49%" alt="Settings and Diagnostics sub-view" />
</p>
<p align="center">
  <img src="docs/images/clipboard-code.png" width="49%" alt="Clipboard code preview in monospace with thousands-separated character count" />
  <img src="docs/images/files.png" width="49%" alt="Opt-in file search results" />
</p>

## What it does

- **Global overlay** — `Alt+Space` toggles the hidden, borderless, always-on-top tool window on the display under the pointer. The window is fixed at **752×632 pt** (card 728×608 pt) and anchored near the top (~22% of the active monitor's work area, clamped to fit smaller screens). Its top never moves when query results change. It stays off the taskbar and Alt-Tab. Closing it with `Alt+F4` keeps the process resident in the tray for the next summon.
- **Frosted material** — Rune's `El::system_material(SystemMaterial::Popover)` supplies native Windows 11 Acrylic behind a translucent obsidian tint, with a tinted fallback when Acrylic is unavailable. Dialogs add in-window `backdrop_blur`.
- **Calm, compact rows** — 38 pt single-line rows: 24 px icon, title, optional inline muted metadata, and a small category label (`Application`, `Window`, `Command`, `Clipboard`, `File`, `Link`). Selection is a soft translucent fill plus a 2.5 pt left accent rail. Destructive items (`Quit Runekey`, `Kill Process…`, clear-history) use a restrained rose accent only while focused. No boxed row buttons; the primary verb lives in the footer.
- **Scope rail** — `All`, `Windows n`, and `Clipboard n` sit in a slim bar under the query. `Alt+1/2/3`, `Ctrl+Tab` / `Ctrl+Shift+Tab`, or clicks switch scopes. The left brand badge changes glyph and tint for the active scope (iris for `All`, mint/cyan for `Windows`, warm amber for `Clipboard`), and the search placeholder follows the scope (`Search apps, windows, clipboard, or calculate...`, `Search open windows...`, `Search clipboard history...`). No persistent "apps indexed" label appears in the header; indexing status shows only while a scan is actively running, and totals live in **Settings & Diagnostics**.
- **Sections and overflow** — Mixed `All` results are grouped under muted uppercase headers (`Top Result`, `Pinned`, `Recent`, `Open Windows`, `Commands`, `Runekey Commands`, `Applications`, `Clipboard`, `Files`, `Search & Run`). Headers are decorative and skipped by keyboard navigation. The list is virtualized with Rune `virtual_rows`; when results exceed the viewport, a slim right-edge scrollbar and a subtle bottom fade appear based on the measured scroll range, and disappear when everything fits.
- **Curated idle state** — Empty query on `All` shows every populated section in order: **Pinned → Recent / frequent launches → Open Windows → Clipboard → Commands (custom commands + snippets) → Applications**. Each section is capped independently (up to 3 windows, 3 clipboard entries, 3 recent entries, 3 commands) so no single source crowds out the others; Applications fills the remaining slots up to 16 total suggestions. Maintenance commands (`Quit Runekey`, `Open commands.toml`, `Open config folder`, `Reload commands & apps`, `Settings & Diagnostics`) never occupy idle slots but are instantly searchable by name and available from the tray.
- **Real app icons** — Native icon extraction via `IShellItemImageFactory::GetImage` (alpha-aware premultiplied ARGB at 64 px, falling back to `SHGetFileInfoW` + GDI with mask-aware alpha), cached as PNGs under `%LOCALAPPDATA%\runekey\icon-cache\`. `.lnk` shortcuts are resolved to their target executable before extraction, so icons never carry the Windows shortcut arrow overlay; circular icons keep transparent corners with no rounded-square clip or backdrop. Icons fill in progressively in small batches with an instant neutral monogram fallback on cold loads. Built-in commands use uniform monochrome vector glyphs.
- **Cleaner Start Menu index** — Indexes `%APPDATA%` and `%PROGRAMDATA%` Start Menu `.lnk`/`.url` shortcuts plus packaged/UWP apps from `shell:AppsFolder` (`Get-StartApps`). Classic shortcuts are deduplicated by canonical resolved target path (user Start Menu wins over all-users); `.url` entries dedupe by URL; packaged apps dedupe by AUMID and by name against classic shortcuts, so duplicate entries such as `Antigravity` appear once. Non-app shortcuts — `Administrative Tools` control-panel containers, `Application Verifier` entries, and shortcuts that resolve to folders — are omitted from the index. Noise shortcuts (`*Help*`, `*Uninstall*`, `*ReadMe*`, `*Manual*`, release notes, licenses, URL-only bookmarks) are filtered from default results but stay indexed; they appear when the query explicitly contains a noise term or `include_start_menu_noise = true`.
- **Hot-reloading commands** — `commands.toml` is watched with `notify` and debounced (~300 ms quiet) so edits reload automatically. A broken edit keeps the last-good catalog alive and surfaces the parse issue in the banner; a valid empty file clears commands. The manual **Reload commands & apps** command remains available for recovery.
- **Inline calculator & converters** — A prominent two-column expression → result card appears at the top of results supporting:
  - arithmetic: `+ - * / % ^`, parentheses, unary signs, constants `pi`/`e`/`tau`, and functions `sqrt`, `abs`, `round`, `floor`, `ceil`, `min`, `max`, `pow`, `ln`, `log`, `log2`, `exp`, `sin`, `cos`, `tan`;
  - unit conversions: `10 km to mi`, `72 f to c`, `1 gb to mib`, `2 h to min`, `100 km/h to mph`, `1 acre to m2`, `1 l to ml`, `180 deg to rad` (length, mass, temperature, data, duration, speed, area, volume, angle; `to` or `in`);
  - color conversions: `#7c88ff to rgb`, `rgb(124, 136, 255) to hex`, `#7c88ff to hsl`, `hsl(235, 100%, 74%) to rgb`;
  - timestamps: `1700000000 to utc`, `1700000000 to date`, `1700000000000 to utc` (milliseconds), `now`, `now to unix`, `2026-12-18 14:30 to unix`;
  - time zones: `14:30 utc to jst`, `9:30am est to utc`, `09:00 tokyo to utc`, `14:30 utc to Asia/Tokyo` (fixed abbreviations, common city aliases, IANA names via `chrono-tz`, DST-aware for today's date).
  A leading `=` enters calculator-only mode and reports errors such as division by zero or incomplete input. `Enter` copies the formatted result.
- **Apps, commands, quicklinks, snippets, and fallbacks** — `commands.toml` supports `url`, `app`, `script`, parameterized `quicklink` actions (`pattern = "gh {query}"`), and `[[snippets]]` with `{date}`, `{time}`, `{clipboard}`, and `{cursor}` placeholders (`{{`/`}}` escapes). When local matches are weak, a **web search** fallback (`duckduckgo.com`) is offered by default; a **run command** fallback is present only when `run_command_fallback = true` and only runs after explicitly selecting its row.
- **Window switcher** — Enumerates real Windows top-level windows in Z-order (filtering cloaked, tool, owned, shell, and self windows). Owning apps are labeled from their executable's version-resource `FileDescription` (falling back to a humanized process stem) and icons are keyed by the process executable. The inline subtitle is hidden when the title already names the app, leaving only `Minimized` when relevant. `Enter` hides the overlay, restores the window if minimized, and focuses it.
- **Clipboard history v2** — Captures text, URLs, hex/RGB colors, and images (`CF_DIBV5`/`CF_DIB` → content-addressed PNGs). The `Clipboard` scope is a split view: the left pane uses compact rows with a full truncated title (`Image 738×620` for images) and a short non-shrinking right-aligned age (`now`, `5m`, `1h`, `2d`), while the right preview shows the header (`TEXT · 1h ago · Zen Browser` when the source app is known), regular-weight text or monospace for code/Markdown, comma-grouped counts, and a scrollable body with inner padding and a bottom fade while more remains. Image rows use a rounded bordered 24×24 dark thumbnail with cover-fit pixels (`SurfaceFit::Fill`), and the selected image previews centered with dimensions and age. `Enter` pastes into the previous window; `Ctrl+Enter` copies only (shown in the footer). Images paste through `CF_DIBV5` plus a `PNG` clipboard format. Clipboard capture is skipped for pinned/known privacy formats, a configurable process denylist, and the app's own copies.
- **Action Panel (`Ctrl+K`)** — Context actions for the selected row, with their own keyboard navigation, executed in place:
  - Apps/commands/quicklinks: Open/Run, Run as Administrator, Open File Location, Copy URL/Path, Pin/Unpin, Hide from Results.
  - Windows: Switch, Kill Process… (confirmation dialog), Pin/Unpin, Hide from Results.
  - Clipboard: Paste, Copy, Paste as Plain Text, Copy Image (for images), Pin/Unpin, Hide from Results, Delete Clipboard Item.
  - Snippets: Paste, Copy Snippet, Pin/Unpin, Hide from Results.
  - Calculator/converter: Copy result.
  - Files: Open, Open File Location, Open Folder, Open in Terminal, Copy Path, Pin/Unpin, Hide from Results.
  - Destructive actions use the same restrained rose accent only while focused.
- **Focus restoration & verified paste** — The foreground `HWND` is captured immediately before showing the overlay. For paste/window actions the overlay hides, restores that `HWND`, waits for it to actually become foreground, and only then synthesizes `Ctrl+V` (plus optional caret-left presses for `{cursor}`). If focus cannot be verified or Windows blocks synthetic input (for example an elevated target), the item stays on the clipboard and a HUD reports "Copied — couldn't paste here" rather than typing into the wrong window.
- **HUD feedback** — A small non-activating Rune overlay (`App::overlay`) shows `Copied`, `Copied snippet`, `Copied result`, `Pasted`, `Copied image`, `Copied path`, and failure messages after the main overlay hides, auto-hiding after about 1.7 s.
- **Opt-in file search** — Add roots under `file_search_roots` in `config.toml`; a background worker indexes up to 20,000 files (depth 8, skipping hidden/system folders, symlinks, and reparse points). Prefix queries with `f ` or `file ` to search only that index. Status shows "Indexing files…" only while scanning; files are never searched without the prefix. Actions include Open, Open File Location, Open Folder, Open in Terminal, and Copy Path.
- **Tray controls** — Open, Record clipboard history (checkable), Clear clipboard history…, Edit `commands.toml`, Open config folder, Reload commands & apps, and Quit. Tray clipboard/clear actions work while the overlay is hidden.
- **Accessibility & motion** — The search field is a labelled combobox with `aria-activedescendant`; results are a listbox with options and selected state; section headers are headings; the Action Panel is a separate listbox; confirmations are real modal dialogs with focused Cancel; notices/HUDs use status roles. Panel entrance, selection fills, tabs, and modals use Rune springs driven on the render thread; Reduce Motion replaces travel with fades.

## Quick start

Requirements: Windows 10/11 x64, stable Rust with the MSVC toolchain (Visual Studio C++ build tools), and a GPU capable of Rune's DirectX 12 path for Acrylic. Windows 10 uses the solid tinted fallback. Building the optional file index also requires PowerShell for `Get-StartApps` packaged-app discovery.

```powershell
cargo run                # debug build; opens hidden and lives in the tray
cargo run --release      # optimized binary at target\release\runekey.exe
```

Look for the iris chevron in the notification area, or press **Alt+Space**. On first launch the app creates:

| Path | Purpose |
|---|---|
| `%APPDATA%\runekey\config.toml` | Hotkey, clipboard, fallback, and file-search settings |
| `%APPDATA%\runekey\commands.toml` | Custom apps, scripts, URLs, quicklinks, and snippets |
| `%LOCALAPPDATA%\runekey\clipboard.json` | Versioned clipboard history metadata/text (local only) |
| `%LOCALAPPDATA%\runekey\clipboard-images\` | Content-addressed PNGs for image history entries |
| `%LOCALAPPDATA%\runekey\state.json` | Pinned and hidden item IDs |
| `%LOCALAPPDATA%\runekey\usage.json` | Frecency counters |
| `%LOCALAPPDATA%\runekey\icon-cache\` | Extracted Windows icon PNGs |

Upgrading from the earlier **Rune Command** name: on first launch, existing `%APPDATA%\rune-command` and `%LOCALAPPDATA%\rune-command` folders are automatically moved to `runekey`, preserving config, commands, clipboard history, pinned state, usage, and icon cache. If a `runekey` folder already exists, it is left untouched.

To keep it always available, copy the release exe somewhere stable (for example `%LOCALAPPDATA%\Programs\Runekey\`) and add a shortcut to your user Startup folder. Rune's `rune bundle` can package a signed installer if you want one; it is not required.

### Keyboard reference

| Input | Action |
|---|---|
| Type | Fuzzy-search the current scope; selection resets to the top |
| `↑` / `↓`, `Ctrl+N` / `Ctrl+P` | Move selection across selectable rows (headers skipped, wraps); scrolls into view |
| `PageUp` / `PageDown` | Move by six rows |
| `Enter` | Primary action for the selected row (Open / Switch / Paste / Copy / Run) |
| `Ctrl+Enter` | Copy-only for clipboard entries, snippets, and calculator results (never paste) |
| `Tab` | Accept ghost completion for the selected app, command, quicklink keyword, or snippet keyword; no completion = no-op (never cycles scopes) |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Next / previous scope, keeping the query |
| `Alt+1` / `Alt+2` / `Alt+3` | Jump to All / Windows / Clipboard (`Ctrl+1/2/3` also works) |
| `Ctrl+K` | Open the Action Panel for the selected row; `↑/↓` select, `Enter` runs, `Esc` or `Ctrl+K` closes |
| `Ctrl+,` | Open Settings & Diagnostics |
| `Ctrl+Delete` | In Clipboard scope, remove the selected entry |
| `Esc` | Unwind exactly one layer: modal → Action Panel → sub-view → non-All scope → clear query → hide overlay |
| `Alt+F4` / pointer click | OS close keeps the process in the tray; hover moves selection; click activates |
| `Alt+Space` | Global toggle (configurable) |

## Configuration

### `config.toml`

```toml
hotkey = "alt+space"                 # restart after changing; e.g. "ctrl+alt+space", "ctrl+shift+k"
clipboard_history = true             # updated automatically by Pause/Resume
# clipboard_denylist = ["keepass", "1password", "bitwarden"]  # case-insensitive, .exe optional
include_start_menu_noise = false     # true always includes Help/Uninstall/ReadMe/Manual/URL-only shortcuts
# file_search_roots = ["C:/dev", "C:/Users/you/Documents"]    # opt-in; restart after changing
web_fallback = true                  # weak local matches offer a DuckDuckGo search row
run_command_fallback = false         # opt-in; adds a Run “…” row but only executes when selected
```

The hotkey uses Rune shortcut syntax. A chord needs a modifier (`alt`, `ctrl`, `shift`, `win`) or an `F1`-`F24`/Print Screen key. If registration fails (invalid chord or another app already owns it), the overlay shows a warning banner and the tray remains available as the entry point. Unknown keys in `config.toml` are rejected with an inline issue and defaults are used; saving settings from the app preserves every field.

### `commands.toml`

Uncomment examples in the generated file or add your own. Valid neighbours survive errors; every problem is reported per entry in a compact banner.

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
name = "Notepad"
keywords = ["notes"]
action = { type = "app", path = "C:/Windows/System32/notepad.exe", args = [] }

[[commands]]
name = "GitHub Search"
keywords = ["gh", "git"]
action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }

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
- **`app`** with no args opens through Windows shell association (exes, documents, folders). With args it is spawned directly and detached.
- **`script`** starts the program detached with `CREATE_NO_WINDOW` and null stdio. Batch files can be run as `program = "cmd", args = ["/C", "C:/scripts/build.bat"]`.
- **`quicklink`** needs `pattern = "<keyword>"` or `"<keyword> {query}"` and an `http(s)` `url` template containing `{query}` when arguments are allowed. Matching is prefix-based on the raw query, so spaces between keyword and arguments are preserved; arguments are percent-encoded.
- **`[[snippets]]`** need `name`, a non-empty `text`, and an optional `keyword`. Placeholders: `{date}` (`YYYY-MM-DD`), `{time}` (`HH:MM`), `{clipboard}` (newest text clip), `{cursor}` (caret position after paste; removed from the copied text). Escape literal braces as `{{` / `}}`; unknown placeholders are left verbatim.
- Each command has `name`, optional `subtitle`, optional `keywords`, and one `action`. Unknown fields, missing values, invalid URLs, non-existent app paths with separators, missing quicklink targets, and missing script working directories are reported per command.
- **Auto-reload:** a debounced watcher reloads edits automatically. Syntax errors keep the last-good catalog and show the parse issue; the manual **Reload commands & apps** command stays searchable and in the tray.

## Clipboard history & privacy

- **Types:** plain text, URLs (`http://`/`https://`), hex colors (`#rgb`, `#rrggbb`, `#rrggbbaa`) and `rgb()/rgba()` literals, plus images (`CF_DIBV5`/`CF_DIB`, stored as PNG).
- **Caps:** 200 non-pinned entries, 30-day expiry, 16,000 characters per text entry, 60 non-pinned images, 8,192 px maximum dimension, 16,000,000 pixels, and 12 MB per encoded PNG. Larger clips are skipped; trimming is oldest-first. **Pinned entries are exempt** from age, entry-count, image-count, and worker-write trimming.
- **Deduplication:** copying identical text moves the existing entry to the top; images are content-addressed (`img-<hash>.png`), so identical captures dedupe and share one file.
- **Exclusions honored:** `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`, plus the `clipboard_denylist` of owning process names. Copies made by Runekey itself (clipboard reselects, calculator results, snippets, pasted text, and re-copied images) are not re-recorded.
- **Schema:** `clipboard.json` is version 2; version-1 text-only files migrate transparently (entries are re-typed as text/URL/color). Corrupt JSON is reported and left untouched. Orphaned `img-*.png` files are removed after persistence.
- **Unencrypted local plaintext:** history and images are stored unencrypted under `%LOCALAPPDATA%\runekey\` for the current user. Do not use it on a shared Windows account if copied secrets matter; password-manager copies that set the exclusion formats are skipped, but ordinary fields may not set them.
- **Paste vs copy:** in Clipboard scope (or `All`), `Enter` copies the entry and pastes it into the previous window via verified focus restoration; `Ctrl+Enter` copies only. Images paste via `CF_DIBV5` + PNG clipboard formats. A failed paste leaves the item copied and reports through the HUD.
- **Delete / clear:** Action Panel → **Delete Clipboard Item**, or `Ctrl+Delete` in Clipboard scope, removes one entry; **Clear clipboard history…** asks for confirmation before wiping everything. The tray menu has the same clear/record controls.
- **Pause:** the tray check item or **Pause clipboard history** stops capture without deleting history. While paused the worker tracks the clipboard sequence without storing anything, so resuming does not backfill copies made during the pause.
- Capture polls `GetClipboardSequenceNumber()` every 400 ms and opens the clipboard only when the sequence changes. A busy clipboard is retried briefly, then skipped until the next change.

## File search

Add one or more folders to `config.toml`:

```toml
file_search_roots = ["C:/dev", "C:/Users/you/Documents"]
```

Restart Runekey after changing `config.toml` (**Reload commands & apps** rescans the already-loaded roots). The background worker walks the roots up to depth 8 and 20,000 files, skipping dotfiles, symlinks/reparse points, `$RECYCLE.BIN`, `System Volume Information`, `WindowsApps`, and `WinSxS`. Type `f ` or `file ` followed by a name or path fragment, e.g. `f report`, to search only the file index. Rows show the filename with its parent folder and offer Open / Open File Location / Open Folder / Open in Terminal / Copy Path / Pin / Hide. Missing or unreadable roots appear as non-fatal issues in Settings & Diagnostics/banner.

## Architecture

```
src/
  main.rs                        bootstrap: single instance, config/prefs, tray, HUD overlay, Rune App wiring
  app.rs                         AppState, host boundary calls, Esc keymap, async search requests, actions, modals
  view.rs                        pure Rune view: compact header, scope rail, virtualized sections, split preview,
                                 Action Panel, settings/hidden views, footer, modals
  hud.rs                         non-activating Rune overlay toast surface
  theme.rs                       linear-sRGB palette, layout tokens, typography, motion
  model.rs                       shared data types, clipboard kinds, settings, local prefs, sections/actions
  prefs.rs                       versioned pinned/hidden JSON persistence
  config.rs                      AppPaths, templates, settings load/save, commands.toml quicklinks/snippets
  catalog.rs                     Start Menu shortcut scanning + packaged/UWP app discovery + noise filter
  clipboard.rs                   typed clipboard store, dedupe, pinned/caps retention, atomic JSON persistence
  file_index.rs                  opt-in bounded background file index scanner + prefix helpers
  snippets.rs                    snippet placeholder expansion and cursor calculation
  watcher.rs                     debounced notify watcher for commands.toml
  usage.rs                       frecency ledger and capped boost
  tray.rs                        programmatic icon, dynamic menu, callbacks
  fixtures.rs                    deterministic scenes (26) for snapshots, scripted runs, and demo data
  search/
    mod.rs                       ranked sections, dynamic rows, quicklinks, fallback rows, grapheme spans
    worker.rs                    single-flight search thread with generation-based stale cancellation
    calc.rs                      arithmetic parser/evaluator
    convert.rs                   units, color spaces, timestamps, time zones
    url.rs                       typed URL detection and percent-encoding
  platform/
    mod.rs                       UiHost trait, IconRequest, clipboard commands
    fake.rs                      recorded in-memory host for tests/headless runs
    real.rs                      Rune window/placement, foreground capture, search/icon/file workers, HUD
    windows/
      shell.rs                   ShellExecuteW launch/runas/reveal/terminal/editor helpers
      windows.rs                 EnumWindows filtering, top anchor, FileDescription labels, focus, kill
      clipboard.rs               Win32 text/image capture/copy, DIB conversion, exclusions, worker
      icons.rs                   IShellItemImageFactory + GDI alpha icon extraction, PNG cache, encode/decode
      shortcut.rs                .lnk target resolution via IShellLinkW/IPersistFile + canonical keys
      version.rs                 executable FileDescription/ProductName + humanized fallbacks
      input.rs                   verified foreground restore + SendInput Ctrl+V / caret-left
  tests.rs                       Rune Runtime-driven interaction, geometry, a11y, spring, and modal tests
```

State transitions live in `AppState`; views are pure functions of that state. Every OS side effect goes through `UiHost`, so headless tests and fixture scenes exercise the exact same handlers with a recording fake host. Search runs on a dedicated worker in the native app (with an owned snapshot and stale-generation rejection) and synchronously in headless runs/fixtures for deterministic scripts. Win32 `unsafe` is confined to `src/platform/windows/{shell,windows,clipboard,icons,input,shortcut,version}.rs` with local `SAFETY` notes; the rest of the crate is under `#![deny(unsafe_code)]`.

### Rune specifics worth knowing

- **Pinned revision.** Rune is pre-release; `Cargo.toml` pins `anomalyco/rune` to commit `a3ee6e60f9da099e7ece4c3818b48068deb6b7d6` and `Cargo.lock` is committed. Bump deliberately.
- **Windows stack reserve.** Rune's debug DirectComposition window setup needs more than Windows' default 1 MiB main-thread stack (it overflowed while setting up a transparent GPU surface). `build.rs` passes `/STACK:8388608` to the MSVC linker. Do not remove it.
- **Overlay options.** The retained hidden window uses `visible(false)`, `borderless(true)`, `transparent(true)`, `always_on_top(true)`, `resizable(false)`, `min_size((0, 0))`, and `WindowsWindowOptions::tool_window(true)`. On summon the host computes a top margin (~22% of the pointer monitor's work area, clamped so the 632 pt window fits) and calls `AppHandle::place(DisplayTarget::UnderPointer, OverlayPlacement::Edge { Top, margin, Center, 0 })`. Layout never re-centers as results change.
- **No public ActionPanel widget.** At this Rune revision there is no ready-made command palette/Action Panel/detail-pane component. The app builds them from Rune `virtual_rows` + `virtual_row_heights`, style primitives, `El::modal`, and accessibility roles/labels, with Rune springs on transform/opacity properties instead of per-frame tree rebuilds.
- **Mixed-case fuzzy matching.** `nucleo-matcher 0.3`'s ASCII prefilter has an assertion edge case on mixed-case needles; pure-ASCII pairs are lowercased before matching (byte indices stay identical for highlighting), and grapheme spans are widened with `unicode-segmentation`.
- **Material vs backdrop blur.** The desktop frosting is `El::system_material`, not `El::backdrop_blur` (the latter only blurs content already drawn inside our window). Acrylic on Windows 11 requires a transparent DirectComposition swap chain, hardware GPU, and Windows transparency effects; battery saver, RDP, high contrast, unsupported GPUs, and Windows 10 automatically use the tinted fallback.
- **Headless tooling.** Rune CLI (`rune-cli` built from the pinned checkout) verifies pins and the project; debug builds accept Rune's agent flags:

```powershell
rune doctor
rune check
cargo run -- --list-scenes
cargo run -- --scene default --snap target\snapshot.png --size 752x632 --scale 2
cargo run -- --scene clipboard-preview --tree target\tree.json
cargo run -- --script scripts\demo.json --snap target\demo.png --size 752x632 --scale 2
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\snapshots.ps1
```

In headless runs the app starts hidden with demo data and a fake host, so scripts can press the virtual `alt+space` shortcut, type, use completion/Action Panel, switch scopes, unwind with `Esc`, and finish with a rendered snapshot. `scripts/snapshots.ps1` renders all 26 scenes in `fixtures::SCENES`.

A release build is available at `target\release\runekey.exe`. For isolated testing (without touching your normal `%APPDATA%`/`%LOCALAPPDATA%` data), set `RUNEKEY_CONFIG_DIR` and `RUNEKEY_DATA_DIR`; the app appends `\runekey` to each.

## Verification

`cargo test` runs **160 passing headless checks** (plus three ignored diagnostics for live windows, icon alpha probing, and the real Start Menu index):

- pure tests for arithmetic, units/colors/timestamps/time zones, fuzzy ranking/grapheme highlighting, quicklinks/snippet expansion, typed URLs, commands/config/hotkey parsing, legacy folder migration, Start Menu noise filtering, URL-target dedupe and `Get-StartApps` parsing, file scanning and prefix handling, clipboard retention/dedupe/pins/image caps/v1-to-v2 migration/orphan cleanup/source labels, short ages and count formatting, code/Markdown detection, DIB conversion and privacy/denylist predicates, icon PNG roundtrip and alpha extraction, `.lnk` resolution helpers, `FileDescription` parsing/fallbacks, window subtitle suppression, non-app Start Menu container filtering, idle section diversity, frecency, window eligibility, and a real detached script launch that writes a marker file;
- Rune `Runtime` tests driving the real view: typing/launch, arrow wrap/header skipping, `Ctrl+Tab`/`Alt+1-3`/click scopes, `Tab` completion, complete `Esc` unwind chain, Action Panel actions (Copy Path, Run as Administrator and UAC cancellation, Pin/Hide, Delete, Kill Process confirmation), clipboard paste/copy-only/image paste/failure HUD, color/image split preview, simplified clipboard row labels/ages and per-scope placeholders, web fallback, quicklink launch, snippet paste + cursor movement, converter cards, file search + actions + indexing states, commands hot-reload with last-good retention, settings/hidden manager, modal outside-click, OS-close reset, 10-row + header geometry/footer bounds, overflow scrollbar/fade, top-anchor stability, entrance spring intermediates, and the accessibility tree (listbox/options/selected, headings, Action listbox, dialog/buttons, search label);
- `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `rune check`, and `scripts/snapshots.ps1` all pass;
- visual PNG inspection of the 26-scene set confirmed: nine-plus compact rows with a right-edge scrollbar/fade and no footer clipping, clean section headers (including distinct `Runekey Commands`), shortcut-overlay-free icon extraction with transparent corners, cleaned window subtitles, plain and monospace clipboard previews with thousands-separated counts and fades instead of hard mid-line slices, boxed cover-fit image thumbnails, compact row ages, `Ctrl+Enter Copy` in the footer, dynamic scope placeholders, warm amber Clipboard branding, readable Action Panel with rose only on focused destructive actions, Settings/Hidden views, and no idle Quit row.

### Manual Windows checklist

These depend on a live desktop; automated tests cover the logic and UI while native smoke runs exercise startup, tooling, and the real window/worker wiring:

- [ ] `Alt+Space` opens/closes from the desktop, a normal app, and a full-screen game; the panel appears on the pointer monitor at the fixed top anchor across monitors/DPI scales.
- [ ] Windows 11 Acrylic appears with good contrast; disabling transparency shows the fallback fill.
- [ ] Launch a real Start Menu app, packaged app, configured URL/script, quicklink, and snippet paste; a typed URL opens in the default browser.
- [ ] Windows scope lists real windows, restores a minimized one, switches foreground apps, and Kill Process confirms and terminates a test process (protected/elevated failure is reported).
- [ ] Copy text, URL, hex color, and screenshot into other apps → entries appear with correct icons/previews; identical copies dedupe; pause/resume does not backfill; delete/clear persist across restart; paste vs `Ctrl+Enter` copy behaves, including the "Copied — couldn't paste here" fallback for an elevated target.
- [ ] Denylisted app copies and exclusion-format copies are skipped; pinned entries survive trimming/restart.
- [ ] Tray menu actions work, including Record clipboard history check state, Edit `commands.toml`, config folder, reload, clear, quit.
- [ ] Editing `commands.toml` in another editor hot-reloads; a syntax error keeps last-good commands and shows the issue; fixing it clears the issue.
- [ ] `f ` file search shows indexing status then results; Open Folder/Terminal work.

## Known limitations

- Windows-first: window switching, Start Menu/packaged-app discovery, tray menu details, icon extraction, clipboard capture, and input synthesis target Windows 10/11. The search/UI core is portable, but other OS providers are not implemented.
- Acrylic requires Windows 11 and a hardware DirectX 12/DirectComposition path. On Windows 10, RDP, battery saver, some VMs, or with transparency disabled, the glass is replaced by a tinted translucent fill. Headless snapshot renders always use the fallback.
- Elevated windows may not be focusable, pasteable, or killable from a non-elevated Runekey (Windows UIPI). Switching/launching reports an inline error; a failed paste leaves the item copied and reports through the HUD instead of sending input to the wrong window. Run both at the same integrity level if needed.
- Clipboard history (including images), prefs, usage, and config are unencrypted local files for the current user.
- Packaged-app discovery uses Windows PowerShell `Get-StartApps`; if PowerShell is unavailable the classic Start Menu index still works and a non-fatal scan issue is shown.
- File search is opt-in and snapshot-based: roots are scanned in the background on startup/reload, not incrementally watched, and only searchable with the `f ` / `file ` prefix. Hidden/reparse/system folders are skipped by design.
- Time-zone aliases like `est`/`pst` are fixed offsets; use IANA names (`America/New_York`) for DST-aware conversions on today's date. The converter does not convert historical dates with zone rules.
- Changing `hotkey` or `file_search_roots` in `config.toml` requires a restart.
- Clipboard image paste support depends on the target app accepting `CF_DIBV5`/PNG clipboard formats.
- Deferred by design: cloud sync, AI chat panels, marketplaces, and JS/WASM plugin runtimes.

## License

MIT. Rune is © Anomaly and MIT-licensed; see the Rune repository for its third-party notices.
