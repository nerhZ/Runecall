# Rune Command

A keyboard-first, Raycast-style command overlay for Windows, built with [Rune](https://github.com/anomalyco/rune) — a native GPU-rendered Rust UI framework.

Press **Alt+Space** anywhere to summon a frameless, frosted obsidian deck: fuzzy-search apps, configured scripts/URLs, open windows, and clipboard history; evaluate math inline; then get out of the way.

<p align="center">
  <img src="docs/images/default.png" width="49%" alt="Rune Command default view over a frosted panel" />
  <img src="docs/images/clipboard.png" width="49%" alt="Clipboard history with multi-line preview" />
</p>
<p align="center">
  <img src="docs/images/search.png" width="49%" alt="Fuzzy searching commands, windows, and apps" />
  <img src="docs/images/calc.png" width="49%" alt="Inline calculator result" />
</p>

## What it does

- **Global overlay** — `Alt+Space` toggles the hidden, borderless, always-on-top tool window on the display under the pointer. Layout: 728×512 pt window / 700×484 pt card, 94 pt from the work-area top. It stays off the taskbar and Alt-Tab. Losing focus or pressing `Esc` hides it; closing it with `Alt+F4` keeps the process warm in the tray for the next summon.
- **Frosted material** — Rune's `El::system_material(SystemMaterial::Popover)` supplies native Windows 11 Acrylic behind a translucent obsidian tint. It falls back to a deep translucent glass fill automatically when Acrylic is unavailable. The confirm dialog adds in-window `backdrop_blur`.
- **All / Windows / Clipboard scopes** — `Tab` / `Shift+Tab` cycles scopes, `Ctrl+1/2/3` jumps directly. `All` mixes apps, commands, typed URLs, windows, clipboard entries, and the calculator.
- **Fuzzy search** — `nucleo-matcher` scores names/titles, keywords, and secondary text; matched characters are highlighted in the row. Recent/frequent launches get a small, capped frecency boost that can reorder matches but never invent one.
- **Inline calculator** — `+ - * / % ^`, parentheses, unary signs, constants `pi` / `e` / `tau`, and functions (`sqrt`, `abs`, `round`, `floor`, `ceil`, `min`, `max`, `pow`, `ln`, `log`, `log2`, `exp`, `sin`, `cos`, `tan`). Expressions with an operator or function show a live result at the top; a leading `=` enters calculator-only mode and reports errors such as division by zero or incomplete input. `Enter` copies the formatted result.
- **Apps & custom launchers** — indexes `.lnk` and `.url` shortcuts in the per-user and all-users Start Menu folders off-thread. `commands.toml` adds apps, URLs, and scripts. Typing a URL (`https://…` or a bare domain such as `github.com/rust-lang`) offers an “open in browser” row.
- **Window switcher** — enumerates real Windows top-level windows in Z-order, filtering cloaked, tool, owned, shell, and self windows. Selecting one restores it if minimized and brings it to the foreground while the overlay still owns activation.
- **Clipboard history** — captures copied text in a background worker, deduplicating repeated text (moves it to the top), with previews for multi-line content. Pause/resume, delete one entry (`Ctrl+Delete` in Clipboard scope), or clear everything with confirmation.
- **Tray controls** — Open, Record clipboard history (checkable), Clear clipboard history…, Edit `commands.toml`, Open config folder, Reload commands & apps, and Quit.
- **Accessibility & motion** — the search field is a labelled combobox with `aria-activedescendant`; results are a listbox with options and selected state; the confirmation is a real modal with focused Cancel. Panel entrance, selection fills, tabs, and modal use Rune springs, and Rune's Reduce Motion handling replaces travel with fades.

## Quick start

Requirements: Windows 10/11 x64, stable Rust with the MSVC toolchain (Visual Studio C++ build tools), and a GPU capable of Rune's DirectX 12 path for Acrylic. Windows 10 uses the solid tinted fallback.

```powershell
cargo run                # debug build; opens hidden and lives in the tray
cargo run --release      # optimized binary at target\release\rune-command.exe
```

Look for the iris chevron in the notification area, or press **Alt+Space**. On first launch the app creates:

| Path | Purpose |
|---|---|
| `%APPDATA%\rune-command\config.toml` | Hotkey and clipboard-history toggle |
| `%APPDATA%\rune-command\commands.toml` | Custom apps, scripts, and URLs (commented examples included) |
| `%LOCALAPPDATA%\rune-command\clipboard.json` | Clipboard history (plain text, local only) |
| `%LOCALAPPDATA%\rune-command\usage.json` | Frecency counters |

To keep it always available, copy the release exe somewhere stable (for example `%LOCALAPPDATA%\Programs\Rune Command\`) and add a shortcut to your user Startup folder. Rune's `rune bundle` can package a signed installer if you want one; it is not required.

### Keyboard reference

| Input | Action |
|---|---|
| Type | Fuzzy-search the current scope; selection resets to the top |
| `↑` / `↓` | Move selection (wraps); scrolls the selected row into view |
| `PageUp` / `PageDown` | Move by six rows |
| `Enter` | Launch / switch / copy / run the selected row |
| `Tab` / `Shift+Tab` | Next / previous scope, keeping the query |
| `Ctrl+1` / `Ctrl+2` / `Ctrl+3` | All / Windows / Clipboard |
| `Ctrl+Delete` | In Clipboard scope, remove the selected history entry |
| `Esc` | Close the modal, or hide the deck |
| Pointer hover / click | Hover moves the selection; click activates |
| `Alt+Space` | Global toggle (configurable) |

## Configuration

### `config.toml`

```toml
hotkey = "alt+space"          # restart after changing; e.g. "ctrl+alt+space", "ctrl+shift+k"
clipboard_history = true      # updated automatically by Pause/Resume
```

The hotkey uses Rune shortcut syntax. A chord needs a modifier (`alt`, `ctrl`, `shift`, `win`) or an `F1`–`F24`/Print Screen key. If registration fails (invalid chord or another app already owns it), the overlay shows a warning banner and the tray remains available as the entry point.

### `commands.toml`

Uncomment the examples in the generated file or add your own:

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
```

- **`url`** accepts `http://` and `https://` only.
- **`app`** with no args opens through Windows shell association (exes, documents, folders). With args it is spawned directly.
- **`script`** starts the program detached with `CREATE_NO_WINDOW` and null stdio. Batch files can be run as `program = "cmd", args = ["/C", "C:/scripts/build.bat"]`.
- Each command has `name`, optional `subtitle`, optional `keywords`, and one `action`. Unknown fields, missing values, invalid URLs, non-existent app paths with separators, and missing script working directories are reported per command; valid neighbours still load.
- Edits are picked up on the next summon (mtime check) or immediately via **Reload commands & apps**. A syntax error leaves the rest of the app (built-ins, apps, existing window/clipboard features) working and shows an inline issue banner.

## Clipboard history & privacy

- Text only (`CF_UNICODETEXT`). Images, files, and other formats are ignored.
- **Caps:** 200 entries, 30-day expiry, 16,000 characters per entry. Larger clips are skipped; entries are trimmed oldest-first.
- **Deduplication:** copying identical text moves the existing entry to the top rather than creating a duplicate.
- **Exclusions honored:** `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, and `CanIncludeInClipboardHistory = 0`. Copies made by Rune Command itself (clipboard reselects and calculator results) are not re-recorded.
- **Local plaintext:** history is stored unencrypted in `%LOCALAPPDATA%\rune-command\clipboard.json` for the current user. Do not use it on a shared Windows account if copied secrets would matter; password-manager copies that set the exclusion formats are skipped, but ordinary password fields may not set them.
- **Pause:** the tray check item or the **Pause clipboard history** command stops capture without deleting history. While paused the worker tracks the clipboard sequence without storing anything, so resuming does not backfill copies made during the pause.
- **Delete:** `Ctrl+Delete` removes the selected entry; **Clear clipboard history…** asks for confirmation before wiping all entries.
- Capture polls `GetClipboardSequenceNumber()` every 400 ms and opens the clipboard only when the sequence changes. A busy clipboard is retried briefly, then skipped until the next change.

## Architecture

```
src/
  main.rs                        bootstrap: single instance, config, tray, Rune App wiring
  app.rs                         AppState, host boundary calls, actions, modal/clipboard controls
  view.rs                        pure Rune view: header, tabs, rows, preview, footer, modal
  theme.rs                       linear-sRGB palette, spacing, type helpers, motion tokens
  model.rs                       shared data types, retention formatting, settings
  search/{mod,calc,url}.rs       ranking, match spans, calculator, typed URL detection
  config.rs                      AppPaths, templates, settings load/save, commands.toml
  catalog.rs                     Start Menu shortcut scanning (recursive, deduped, sorted)
  clipboard.rs                   clipboard store, dedupe, caps, atomic JSON persistence
  usage.rs                       frecency ledger and capped boost
  tray.rs                        programmatic icon, dynamic menu, callbacks
  fixtures.rs                    deterministic scenes for snapshots, scripts, and demo data
  platform/
    mod.rs                       UiHost trait + clipboard command enum
    fake.rs                      recorded in-memory host for tests/headless runs
    real.rs                      Rune window handle + host implementation
    windows/
      shell.rs                   ShellExecuteW launcher, detached scripts, editor/folder opening
      windows.rs                 EnumWindows filtering, process labels, foreground activation
      clipboard.rs               Win32 text capture/copy, exclusions, background worker
  tests.rs                       Rune Runtime-driven interaction, a11y, spring, and modal tests
```

State transitions live in `AppState`; views are pure functions of that state. Every OS side effect goes through `UiHost`, so headless tests and fixture scenes exercise the exact same handlers with a recording fake host. Win32 `unsafe` is confined to `src/platform/windows/{shell,windows,clipboard}.rs` with local `SAFETY` notes; the rest of the crate is under `#![deny(unsafe_code)]`.

### Rune specifics worth knowing

- **Pinned revision.** Rune is pre-release; `Cargo.toml` pins `anomalyco/rune` to a specific `dev` commit and `Cargo.lock` is committed. Bump deliberately.
- **Windows stack reserve.** Rune's debug DirectComposition window setup needs more than Windows' default 1 MiB main-thread stack (it overflowed while setting up a transparent GPU surface). `build.rs` passes `/STACK:8388608` to the MSVC linker. Release builds are unaffected by the large debug frame but keep the reserve for consistency.
- **Overlay options.** The retained hidden window uses `visible(false)`, `borderless(true)`, `transparent(true)`, `always_on_top(true)`, `resizable(false)`, `min_size((0, 0))`, and `WindowsWindowOptions::tool_window(true)`. `AppHandle::place(DisplayTarget::UnderPointer, OverlayPlacement::Edge { Top, 80, Center })` centers it on the monitor under the pointer.
- **Material vs backdrop blur.** The desktop frosting is `El::system_material`, not `El::backdrop_blur` (the latter only blurs content already drawn inside our window). Acrylic on Windows 11 requires a transparent DirectComposition swap chain, hardware GPU, and Windows transparency effects; battery saver, RDP, high contrast, unsupported GPUs, and Windows 10 automatically use the tinted fallback.
- **Headless tooling.** Debug builds accept Rune's agent flags:

```powershell
cargo run -- --list-scenes
cargo run -- --scene default --snap target\snapshot.png --size 728x512 --scale 2
cargo run -- --scene clipboard-preview --tree target\tree.json
cargo run -- --script scripts\demo.json --snap target\demo.png --size 728x512
powershell -File scripts\snapshots.ps1
```

In headless runs the app starts hidden with demo data and a fake host, so scripts can press the virtual `alt+space` shortcut, type, switch scopes, and finish with a rendered snapshot.

## Verification

`cargo test` runs 84 headless checks:

- pure tests for the calculator, fuzzy ranking/highlighting, typed URLs, commands/config parsing and hotkey validation, Start Menu scanning, clipboard retention/dedupe, frecency, window eligibility, and a real detached script launch that writes a marker file;
- Rune `Runtime` tests driving the real view: typing, arrow navigation, scope tabs, clicking/preserving focus, launching, failed-launch re-open, clipboard copy/delete/pause and settings persistence, clear-confirmation modal (Escape, outside-click scrim, buttons, focus restoration), focus-loss hiding, OS-close state reset, entrance-spring intermediate positions, and the accessibility tree (listbox/options/selected/dialog/buttons).

### Manual Windows checklist

These depend on a live desktop and are verified by hand (the repository's automated tests cover the logic and UI while running the native window only during manual checks):

- [ ] `Alt+Space` opens/closes from the desktop, a normal app, and a full-screen game; the panel appears under the pointer on multi-monitor setups.
- [ ] Windows 11 Acrylic appears with good contrast in light and dark system themes; disabling transparency shows the fallback fill.
- [ ] Launch a Start Menu app, a configured URL, and a configured script (success and missing-file error); a typed URL opens in the default browser.
- [ ] Windows scope lists real windows, restores a minimized one, and switches foreground apps (including UWP-hosted windows).
- [ ] Copy text in other apps → appears in Clipboard; copying the same text dedupes; pause/resume does not backfill; `Ctrl+Delete` and Clear history persist across restart.
- [ ] Reselecting a clipboard entry copies its full text and bumps it to the top without creating a duplicate.
- [ ] Tray menu actions work, including Record clipboard history check state, Edit `commands.toml`, config folder, reload, and quit.
- [ ] Corrupt `commands.toml` / `config.toml` shows an inline banner and leaves the rest usable; conflicting hotkey shows the warning and tray still opens the overlay.

## Known limitations

- Windows-first: window switching, Start Menu roots, tray menu details, and clipboard capture target Windows 10/11. The search/UI core is portable, but other OS providers are not implemented.
- UWP/Store apps are only present if they expose a Start Menu `.lnk`/`.url` shortcut; the UWP AppsFolder enumeration is not indexed.
- Acrylic requires Windows 11 and a hardware DirectX 12/DirectComposition path. On Windows 10, RDP, battery saver, some VMs, or with transparency disabled, the glass is replaced by a tinted translucent fill. Headless snapshot renders always use the fallback.
- Elevated windows may not be focusable from a non-elevated Rune Command; the overlay reports that as an inline error. Run Rune Command at the same integrity level if you need to switch to admin windows.
- Selecting a clipboard entry copies it; automatic paste into the previous app is intentionally not implemented.
- Changing `hotkey` in `config.toml` requires a restart. Clipboard history is plaintext on the local user profile as described above.

## License

MIT. Rune is © Anomaly and MIT-licensed; see the Rune repository for its third-party notices.
