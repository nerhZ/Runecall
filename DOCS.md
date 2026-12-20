# Runecall Documentation

Technical reference, configuration schemas, architecture, and developer guide for **Runecall**.
Looking for the quick overview? Head back to [README.md](README.md).

---

## Table of Contents

- [Data & Config Paths](#data--config-paths)
- [Configuration (`config.toml`)](#configuration-configtoml)
- [Custom Commands, Quicklinks & Snippets (`commands.toml`)](#custom-commands-quicklinks--snippets-commandstoml)
- [Unified Evaluation Engine](#unified-evaluation-engine)
- [Daily Utilities & Notes](#daily-utilities--notes)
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

| Path (Windows) | Path (Linux) | Purpose |
|---|---|---|
| `%APPDATA%\runecall\config.toml` | `$XDG_CONFIG_HOME/runecall/config.toml` | Hotkeys, toggles, clipboard denylist, file-search and image-text toggles, extra roots, and `[evaluation]` settings (plaintext TOML) |
| `%APPDATA%\runecall\commands.toml` | `$XDG_CONFIG_HOME/runecall/commands.toml` | Custom apps, scripts, URLs, quicklinks, and snippets (plaintext TOML) |
| `%LOCALAPPDATA%\runecall\clipboard.json` | `$XDG_DATA_HOME/runecall/clipboard.json` | Versioned (v3) encrypted clipboard history metadata (text, OCR text and pipeline version, file lists, image references) |
| `%LOCALAPPDATA%\runecall\clipboard-images\` | `$XDG_DATA_HOME/runecall/clipboard-images/` | Encrypted content-addressed PNGs (`img-<hash>.png`) for captured images |
| `%LOCALAPPDATA%\runecall\eval_history.json` | `$XDG_DATA_HOME/runecall/eval_history.json` | Encrypted 90-day evaluation engine history |
| `%LOCALAPPDATA%\runecall\file-index.json` | `$XDG_DATA_HOME/runecall/file-index.json` | Encrypted cached background file index (root list + indexed paths) |
| `%LOCALAPPDATA%\runecall\notes.json` | `$XDG_DATA_HOME/runecall/notes.json` | Versioned (v1) encrypted named scratchpad notes (active selection, titles, bodies, timestamps) |
| `%LOCALAPPDATA%\runecall\timers.json` | `$XDG_DATA_HOME/runecall/timers.json` | Versioned (v1) encrypted active countdown timers, Pomodoro state, and stopwatch |
| `%LOCALAPPDATA%\runecall\pending-update.txt` | `$XDG_DATA_HOME/runecall/pending-update.txt` | Encrypted pending update version marker consumed on the next launch for the Updated HUD toast |
| `%LOCALAPPDATA%\runecall\currency.json` | `$XDG_DATA_HOME/runecall/currency.json` | Cached public fiat + crypto exchange rates (24h TTL) |
| `%LOCALAPPDATA%\runecall\state.json` | `$XDG_DATA_HOME/runecall/state.json` | Encrypted pinned IDs, hidden IDs, custom user aliases, and the last dismissed patch-notes version |
| `%LOCALAPPDATA%\runecall\usage.json` | `$XDG_DATA_HOME/runecall/usage.json` | Encrypted frecency counters |
| `%LOCALAPPDATA%\runecall\icon-cache\` | `$XDG_DATA_HOME/runecall/icon-cache/` | Extracted icon PNGs |

**Encryption at rest:** On Windows, local data files are wrapped with a versioned magic prefix and DPAPI ciphertext bound to the current Windows user plus an application-specific entropy value. On Linux, Runecall encrypts with a per-user 32-byte key stored in the Freedesktop Secret Service via `secret-tool` (falling back to a `0600` keyfile at `$XDG_STATE_HOME/runecall/.master-key`, or `runecall-dev` in debug builds, inside a `0700` directory) using `ChaCha20-Poly1305` AEAD (header `LC1`, 12-byte random nonce, header as AAD). Existing plaintext files remain readable; on startup Runecall proactively migrates `clipboard.json`, referenced clipboard images, `state.json`, `usage.json`, `eval_history.json`, `file-index.json`, `notes.json`, and `timers.json` to ciphertext, and each loader still tolerates legacy plaintext until migration succeeds. `config.toml` and `commands.toml` remain plaintext TOML because they are user-owned and editable.

**Legacy migration:** On first launch, if `%APPDATA%\runecall` or `%LOCALAPPDATA%\runecall` does not exist yet, Runecall automatically renames the first matching legacy folder from `["runekeeper", "runekey", "rune-command"]`, preserving existing config, commands, clipboard history, pins, usage, and icon cache.

For isolated development or testing without touching your real data, set `RUNECALL_CONFIG_DIR` and `RUNECALL_DATA_DIR`; Runecall appends `runecall` (or `runecall-dev` in debug builds) to each. Debug builds (`cargo run`) default to `runecall-dev` directories, a separate master key, and a separate Linux IPC socket (`runecall-debug.sock`) so they can run alongside an installed release build without sharing state.

**Linux desktop launcher:** `packaging/linux/runecall.desktop` and `packaging/linux/runecall.svg` provide a Freedesktop application entry. Copy the desktop file to `~/.local/share/applications/` and the icon to `~/.local/share/icons/hicolor/scalable/apps/` so Runecall appears in app launchers. The desktop entry runs `runecall open`, so keep the binary on `PATH` or update `Exec=`.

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
close_on_focus_loss = false # defaults to false on Linux, true on Windows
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

- Hotkeys use Rune shortcut syntax and require a modifier (`alt`, `ctrl`, `shift`, `super`/`win`) or an `F1`-`F24`/Print Screen key. Both hotkeys rebind live from Settings without restarting.
- `auto_update` applies to Windows and Linux release builds. Linux auto-update requires a user-owned install such as the release `install.sh` layout; unsupported installs under system paths, AppImages or installs with `=` in the path are skipped before downloading (automatic checks stay silent, manual checks show the reason).
- Unknown keys in `config.toml` are rejected with a non-fatal banner issue and defaults are used.
- `file_search` is on by default (`true`): Desktop, Documents, and Downloads are indexed automatically from Windows known folders, plus any extra `file_search_roots`. Toggle it in **Settings -> General** or manage extra folders in **Settings -> Library**. Old configs without the key default to `true`.
- `ocr_images` is on by default (`true`): clipboard images are read locally with the built-in `Windows.Media.Ocr` engine so their text appears in search and the image preview. Toggle **Text from copied images** in **Settings -> General**; the config key keeps its original name for compatibility, and old configs without the key default to `true`.
- `enable_public_ip` is on by default (`true`): `my ip` / `public ip` use the keyless live evaluator and can be disabled in **Settings -> Eval** (or `enable_public_ip = false`) to prevent the lookup.
- `run_command_fallback` stays `false` by default so typing never executes shell commands implicitly.

## Releases & Auto-Updates

- Pushing a `v*` tag (for example `v0.3.0`) triggers [`.github/workflows/release.yml`](.github/workflows/release.yml), which builds Windows (`x86_64-pc-windows-msvc`, `aarch64-pc-windows-msvc`) and Linux (`x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`) release executables, packages Windows per-user NSIS installers via [`installer/installer.nsi`](installer/installer.nsi) and Linux `.tar.gz` archives containing the prebuilt binary, `install.sh`, desktop entry, icon and licence, computes SHA-256 digests, generates `latest.json` with `windows-*` and `linux-*` platform entries plus `SHA256SUMS.txt`, and publishes a GitHub Release. Before compiling, `build.rs` stamps the first `## Unreleased` heading in the embedded changelog copy with `CARGO_PKG_VERSION`, so tagged builds, local builds, and tests show patch notes matching `APP_VERSION` without editing `CHANGELOG.md`.
- To prepare a release, run `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\bump-version.ps1 0.5.0` (substituting the new version). The script updates `Cargo.toml`, replaces the first `## Unreleased` heading in `CHANGELOG.md` with that version, and runs `cargo check` so `Cargo.lock` updates automatically.
- Tags containing `-` (for example `v0.3.0-beta.1`) are published as pre-releases so `/releases/latest/download/latest.json` continues serving the latest stable version.
- When `auto_update = true` (default for Windows and Linux installs), Runecall checks GitHub Releases 15 seconds after startup (retrying once after 30 seconds). You can also trigger checks manually via **Settings -> General -> Check for updates**.
- Once a check actually begins (after the 15 second auto-check delay, or immediately for manual checks), the HUD shows **Checking for updates...** with **GitHub Releases**. Manual checks also show result HUDs for **Up to date**, **Could not check for updates**, **Update check skipped**, or **Already checking for updates** alongside the Settings status; automatic checks stay silent for up-to-date/failure outcomes after the checking toast and clear the checking state.
- HUD toasts stay visible for **2.5 seconds** by default (`hud::DEFAULT_TOAST_DURATION`); updater toasts (checking, installing, up-to-date/skipped/error outcomes, and **Updated to version**) stay visible for **3.5 seconds** (`hud::UPDATE_TOAST_DURATION`). Both constants live in `src/hud.rs`; `UiHost::show_hud_for` accepts a per-toast duration and `FakeHost` records durations for tests.
- When a newer release is ready, the updater writes the target version to `pending-update.txt` (encrypted), shows **Installing v<version>...** with **Restarting automatically**, waits about 3.7 seconds (`UPDATE_TOAST_DURATION` plus 200 ms) so the HUD remains visible, then applies the platform update. On Windows it launches the silent installer; if it spawns successfully and the old Runecall process is still alive about 2 seconds later, Runecall flushes dirty notes/timers and calls `host.quit()` so the installer can replace it. On Linux it stages the new binary, flushes dirty notes/timers, and calls `host.quit()`; a detached update helper waits for the old process to exit, swaps the staged binary into place, removes the staging directory, and starts the new executable with the same arguments. On the next launch, if `pending-update.txt` matches `APP_VERSION`, Runecall removes it and shows **Updated to version <version>** with **Runecall restarted**; stale or mismatched markers are removed silently. If applying the update fails, the marker is cleared and an error HUD/status is shown. While an update is installing, the Settings button reads **Installing...** and ignores additional clicks.
- Local Cargo builds (`debug` builds or executables running under `\target\debug\` / `\target\release\`) automatically skip self-updating so dev binaries are never overwritten.
- Updates download strictly over HTTPS from Runecall's GitHub Releases host and verify SHA-256 against `latest.json`. Windows downloads the NSIS installer to `%TEMP%\Runecall-<version>-setup.exe`, launches it silently with `/S`, and lets it replace `runecall.exe` and relaunch; leftover temp installers are cleaned on startup. Linux downloads the platform `.tar.gz` to `$XDG_STATE_HOME/runecall/updates` (or `~/.local/state/runecall/updates`), verifies the archive digest, extracts only `runecall`, `runecall.desktop` and `runecall.svg` into a private staging directory, and refuses to self-update when the executable is outside `$HOME` or running as an AppImage. Leftover update archives and staging directories are cleaned on startup.
- Note: SHA-256 protects against corrupted or truncated downloads, but is not a substitute for detached asymmetric signing (such as minisign with an offline keypair).

---

## Custom Commands, Quicklinks & Snippets (`commands.toml`)

Manage these through **Settings → Library**, or edit `commands.toml` directly (watched via `notify` with ~300 ms debounce; a broken edit retains the last-good catalogue and surfaces the error in a banner):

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
  - Captured runs keep up to 32 KiB per stream (stdout/stderr, UTF-8 lossy) and flag truncation. Captured scripts run inside a Windows Job Object with kill-on-close; cancellation and completion terminate descendants that inherited stdout/stderr pipes. Elevated shell script arguments reject cmd metacharacters including quotes, `!`, `(`, and `)`. Worker/process startup failures stay in the overlay as error notices. Optional `pattern` gives script commands the same named-placeholder argument flow as quicklinks (`pattern = "deploy {env} {query}"` with args referencing `{env}` / `{query}`); every pattern placeholder must appear in args and every arg placeholder must appear in the pattern. Script output views count as a `SubView` (`ScriptOutput`), so `Esc` returns to the query.
- **`quicklink`** accepts `http(s)` templates or absolute local paths (ASCII drive letter plus separator, or a UNC server/share; device namespaces and other schemes such as `file://` are rejected). Patterns are `<keyword>` optionally followed by named placeholders such as `ghrepo {owner} {repo} {query}`. Each placeholder except the last consumes one whitespace-delimited token; the final placeholder consumes the remaining text (preserving the legacy `{query}` behaviour, including spaces). URL template placeholders must match the pattern; each value is URL-encoded for web URLs and kept as a single safe filename component for local paths (separators, `..`, colons, reserved device names, invalid characters, and trailing dots/spaces are rejected). `{clipboard}` is also allowed in the template and expands to the latest text clip (URL-encoded for web URLs, component-validated for local paths). The Settings Library form validates quicklinks through the same parser before saving.
- While a parameterised quicklink or script command is selected, an inline argument bar appears below the header. `Tab` / `Shift+Tab` selects the next/previous argument range in the query field (creating the separating space for a missing argument when needed), and clicking a pill selects that argument. Pressing `Enter` with missing arguments focuses the first missing value instead of launching an incomplete URL or template; selecting such a command by title jumps to `<keyword> ` to start filling arguments. `Esc` still clears/closes in the usual unwind order.
- **`[[snippets]]`** support `{date}` (`YYYY-MM-DD`), `{time}` (`HH:MM`), `{clipboard}`, and `{cursor}` (places the caret after pasting). Escape literal braces with `{{` / `}}`.

---

## Unified Evaluation Engine

Root-search queries pass through a single synchronous entry point (`crate::eval::evaluate`) in priority order, returning `None` cleanly whenever normal app/command/file search should take over:

1. **Colours & WCAG Contrast** (`src/eval/color.rs`) - Parses and converts `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, legacy & modern CSS4 `rgb()`/`rgba()`, `hsl()`/`hsla()`, `hwb()`, `lab()`, `lch()`, `oklab()`, `oklch()`, all 148 CSS Color 4 named colour keywords (including `rebeccapurple`), and `transparent` in pure Rust. Named keywords are case-insensitive and ignore spaces and hyphens, so `yellowgreen`, `yellow green`, and `yellow-green` all resolve to `#9ACD32`. Standalone colours render a swatch with the hex result and `hsl()` expression, and named keywords work in conversions and `contrast` checks. `contrast <fg> on <bg>` computes WCAG 2.1 luminance ratio (with alpha compositing) and returns `AAA`, `AA`, `AA Large`, or `Fail`.
2. **Dates, Times & Time Zones** (`src/eval/datetime.rs`) - Handles `now`/`today`/`tomorrow`/`yesterday`/`time`, accent-folded cities & IATA airport codes (`time in São Paulo`, `time in JFK`, `5pm ldn in sf`), time diffs (`time diff Paris`), DST-aware offsets (`time in 4 hours in San Francisco`, `time in brisbane + 4 hours`), countdowns & arithmetic (`days until 31 Mar`, `August 5 + 5`, `3:45pm + 5`, `monday in 3 weeks`), ISO 8601 timestamps, Unix epoch conversions, timespans (`145 mins to timespan`), and work schedules (`55h in workdays`, `workhours in 2026`).
3. **Currency & Crypto** (`src/eval/currency.rs`) - Fiat (`open.er-api.com`) + crypto (`CoinGecko`, keyless) cached in `currency.json` with offline baseline fallbacks. Supports shorthand (`USD1K`, `10K`), minor units (`cents`, `pence`, `sats`), compound rates (`8 dollars/hour in gbp`), and implicit conversion to the Windows locale currency (`40 usd`).
4. **Developer Generators** (`src/eval/generators.rs`) - Typing `gen` (or `generator` / `generators`, optionally with a filter such as `gen cron`) shows the full generator catalogue; accepting a row fills a starter query into the search bar. Commands: `uuid` / `uuid v4` / `uuid v7`, `password [length]` with `--no-symbols`, `--no-digits`, `--no-uppercase`, `--no-lowercase`, and `--no-ambiguous` flags (the class selectors `letters`, `lowercase`, and `uppercase` restrict the password to that set), `lorem [paragraphs]`, `hash sha256 <text>` / `hash md5 <text>` (plus `sha256 <text>` / `md5 <text>`), `cron "<expr>"` / presets like `@hourly` (top of each hour), and IPv4 CIDR/subnet maths (`192.168.1.10/24`, optional `cidr`/`subnet`/`ipv4` prefix; URLs are never treated as CIDR input). Random results expose **Regenerate** in the Action Panel. Passwords and UUIDs use OS randomness (`BCryptGenRandom`); UUID v7 uses millisecond timestamps with a monotonic counter. Generated passwords and generator error cards are never written to evaluation history, and CIDR results copy the full network/broadcast/netmask/wildcard/host-range breakdown.
5. **Units, CSS & Print Sizing** (`src/eval/units.rs`) - Physical units, affine temperature, print/PPI sizing (`2 inches in px at 72 ppi`), and bidirectional CSS `rem`/`em` ↔ `px` (using `rem_base_px`, default `16`).
6. **Maths & Expressions** (`src/eval/math.rs`) - Standard & typographic arithmetic, natural-language roots/powers (`square root of 625`, `2 power 10`, `5 squared`), percentages & discounts (`52% of 900`, `20% off 80`, `percentage difference between 40 and 50`), rounding (`3.14159 to nearest hundredth`), standard/reciprocal/inverse/hyperbolic trig (`sin`, `cos`, `tan`, `cot`, `csc`, `sec`, `asin`, `acos`, `atan`, `sinh`, `cosh`, `tanh`), and number bases (`0x`/`0b`/`0o`, `255 to base 7`). Explicit mode starts with `=`.
7. **Keyless Live Resolvers** (`src/eval/live/`) - Run on a dedicated worker thread (`runecall-live-eval`) with **250 ms debounce**, `AtomicU64` generation cancellation, Windows `curl.exe` (`CREATE_NO_WINDOW`, `--max-time 5`), and a 10-minute in-memory TTL cache (6h for IP geolocation):
   - **Weather** (`weather.rs`) - Open-Meteo geocoding + forecast; bare `weather` and shortened `wea`..`weather` / `fore`..`forecast` auto-locate via GeoJS (or `default_location`). `"for"` is excluded so words like `Fortnite` never trigger network requests.
   - **Travel Time** (`travel.rs`) - Nominatim geocoding + OSRM driving ETA/distance + Google Maps `OpenExternal` action.
   - **Public IP** (`public_ip.rs`) - `public ip`, `my ip`, `what is my ip`, `my public ip`, or `public ip address` queries ipify (keyless), validates the response as an IP address, caches it for 60 seconds, and exposes a **Refresh Public IP** Action Panel entry. Disable network lookups with `enable_public_ip = false`.
8. **Pre-emptive Predictions** (`src/eval/predict.rs`) - Surfaces default live cards on unambiguous short prefixes (`wea`, `tod`, `tom`, `yes`) and places related follow-up options directly below the active card (e.g. `weather in <city>`, `time in <city / airport>`, `tomorrow`, `days until <date>`, `contrast`, `oklch`).
9. **Locale & History** (`locale.rs`, `history.rs`) - Windows locale lookup via `GetUserDefaultLocaleName` / `GetLocaleInfoEx` (`LOCALE_SDECIMAL`, `LOCALE_STHOUSAND`, `LOCALE_SINTLSYMBOL`, `LOCALE_SISO3166CTRYNAME`). Evaluation history persists for **90 days** in `eval_history.json`; loading placeholders, generator errors, and generated passwords are excluded so secrets are never persisted to history.
10. **Syntax Highlighting** (`token.rs`) - Emits UTF-8-boundary-safe `EvalToken` byte ranges rendered via Rune's `Span` styling on both the result card and a `rich_shared` mirror behind the transparent-text header input (active only on eval/maths expressions, toggleable in **Settings → Eval**).

---

## Daily Utilities & Notes

### Timers, Stopwatch & Pomodoro (`src/timers.rs`)
- **Commands:** `timer 15m tea`, `timer 90s`, `timer 1h30m` (optional label), `stopwatch`, `pomodoro` (default 25/5), and `pomodoro 50/10`. Typing bare `timer` lists active timers, and active timers/stopwatch also appear at the top of idle All results.
- **Live rows:** active rows show the remaining/elapsed time and status (running/paused; Pomodoro shows Focus or Break). `Enter` pauses or resumes the selected row; the Action Panel offers **Reset Timer**, **Cancel Timer** (countdown/Pomodoro only), and **Copy Label**.
- **Background worker:** `runecall-timers` wakes once per second and calls `AppState::on_background_tick`, so timers complete while the overlay is hidden. Completions call `UiHost::notify` (real host: Windows notification beep + non-activating HUD toast; fake host: recorded), and Pomodoro automatically switches between focus and break phases.
- **Persistence:** active timers, Pomodoro phase, and stopwatch state are stored in DPAPI-encrypted `timers.json` (v1, up to 16 active timers). Running timers catch up across restarts based on the saved timestamp; corrupt or newer-version files are reported at startup and left untouched. State is saved on start/pause/resume/reset/cancel, on completion, every 5 running seconds, and when the overlay hides/closes.
- **Limits:** timer durations are 1 second to 24 hours; Pomodoro focus/break segments are 1 to 180 minutes.

### Display Brightness (`src/brightness.rs`, `src/platform/windows/brightness.rs`)
- **Commands:** `brightness` (or `brightness status`) shows the current level and refreshes on Enter; `brightness 42` / `brightness 42%` sets it; `brightness up` / `brightness down` adjust by 10%, and an optional step (for example `brightness down 25`) changes the step. Invalid values show a hint row. Partial queries such as `bright` surface the **Brightness** command above clipboard results; Enter opens the status view.
- **Rows & controls:** a dedicated **Display** row shows `Brightness 60%`, target previews, or validation hints. Enter applies set/adjust rows and keeps the overlay open with a confirmation notice. The Action Panel offers **Brightness Up 10%**, **Brightness Down 10%**, **Brightness 100%**, and **Brightness 50%**; the status row's primary action refreshes the reading.
- **Target display & API:** targets the display under the pointer (the same monitor where Rune anchors the overlay) with `GetCursorPos` + `MonitorFromPoint`. `GetNumberOfPhysicalMonitorsFromHMONITOR` / `GetPhysicalMonitorsFromHMONITOR` resolve physical handles (always released with `DestroyPhysicalMonitors`); `GetMonitorBrightness` / `SetMonitorBrightness` from `dxva2.dll` read and write the native value, which is mapped between its reported min/max range and 0 to 100 percent. Values are clamped to 0 to 100.
- **Unsupported displays:** external and virtual displays usually do not expose software brightness control. The row shows **Brightness unavailable** with a clear unsupported message, hides brightness controls, and Enter opens Windows Display Settings; Runecall never silently falls back to a different monitor. Other adapter failures show an error notice and the same fallback.
- **Host boundary:** `UiHost::read_brightness` and `UiHost::set_brightness` keep all Win32 calls in the Windows adapter; `FakeHost` defaults to 60% on a 0 to 100 range, records `set_brightness` calls, increments read counts, and can simulate unsupported displays.

### Audio Devices & Volume (`src/audio.rs`, `src/platform/windows/audio.rs`, `src/platform/windows/policy_config.rs`)
- **Commands:** `output devices` (also `outputs`, `playback devices`) lists active playback endpoints; `input devices` (also `inputs`, `microphones`, `recording devices`) lists active capture endpoints. `volume` shows the default output level and mute state (Enter refreshes); `volume 35` / `volume 35%` sets it; `volume up` / `volume down` adjust by 10% with an optional step; `volume mute` / `volume unmute` set the mute state. Invalid inputs show a hint row. Partial queries such as `outp`, `inpu`, and `volu` surface **Output Devices**, **Input Devices**, and **Volume** above clipboard results.
- **Rows & controls:** audio rows use the **Audio** category. Device rows show the friendly endpoint name, mark the current default, and use **Set as Default** on Enter or the Action Panel Primary action. Volume rows keep the overlay open, update in place, and show a confirmation notice. The Action Panel offers **Volume Up 10%**, **Volume Down 10%**, **Mute/Unmute** (label follows the cached state), **Volume 100%**, **Volume 50%**, **Output Devices**, and **Input Devices**; the device entries fill the matching list query.
- **Windows API:** `IMMDeviceEnumerator::EnumAudioEndpoints(DEVICE_STATE_ACTIVE)` finds active render/capture endpoints, `IPropertyStore` + `PKEY_Device_FriendlyName` resolves friendly names, and `IAudioEndpointVolume` reads/writes `GetMasterVolumeLevelScalar` / `SetMasterVolumeLevelScalar` and `GetMute` / `SetMute` on the default output. Endpoint IDs and property strings are converted while releasing COM task allocations; PROPVARIANTs are cleared after use.
- **Default device switching:** the undocumented `IPolicyConfig` COM interface is isolated in `policy_config.rs` with a raw vtable and explicit `SAFETY` comments. `SetDefaultEndpoint` is called for console, multimedia, and communications roles so all Windows apps follow the switch; every role is attempted even if one returns an error, and the wrapper reports a clear failure if creation or any role update fails.
- **Unavailable state:** when Core Audio or policy configuration fails, audio queries show **Volume unavailable** / **Audio devices unavailable** with the failure reason, hide audio controls, and Enter opens Windows Sound Settings.
- **Host boundary:** `UiHost::read_audio`, `set_default_audio_device`, `set_audio_volume`, and `set_audio_mute` keep COM calls in the Windows adapter. `FakeHost` provides two outputs, two inputs, 60% volume, records every switch/volume/mute call, counts reads, and can simulate an unavailable audio stack.

### Now Playing & Media Controls (`src/media.rs`, `src/platform/windows/media.rs`)
- **Commands:** `now playing` also accepts `nowplaying`, `now-playing`, `media`, `current track`, `what's playing`, and `whats playing`. Explicit transport commands are `media play`, `media pause`, `media toggle`, `media next`, `media previous`, `media prev`, and `media skip`; bare ambiguous words such as `play`, `toggle`, `next`, `previous`, `prev`, and `skip` never hijack normal app or built-in search. Unambiguous phrases `play/pause`, `play pause`, `toggle play`, `next track`, `skip next`, `skip forward`, `previous track`, `skip previous`, and `previous song` also work without a prefix. Bare `pause` remains the clipboard-history toggle. Partial queries such as `now p`, `nex`, `previ`, and `play/p` still surface the related media built-ins above clipboard results.
- **Rows & controls:** the media row uses the **Media** category and shows the track title with a subtitle combining playback state, artist, album, and friendly app label (for example `Playing - M83 - Hurry Up, We're Dreaming - Spotify`). Enter on Now Playing toggles play/pause; the Action Panel provides **Play/Pause** (primary, or the current-state label when shown on other media rows), **Next Track**, **Previous Track**, and **Copy Track Info**. Command rows (`media play`, `media pause`, `media next`, `media previous`, `play/pause`) show the current track and playback state in their subtitle. Actions keep the overlay open and show a confirmation notice; errors appear as an error notice.
- **Windows SMTC:** uses `Windows.Media.Control` (`GlobalSystemMediaTransportControlsSessionManager::RequestAsync`, `GetCurrentSession`, `SourceAppUserModelId`, `TryGetMediaPropertiesAsync` for title/artist/album, `GetPlaybackInfo` for playback status, and `TryPlayAsync` / `TryPauseAsync` / `TryTogglePlayPauseAsync` / `TrySkipNextAsync` / `TrySkipPreviousAsync`). The app label takes the segment after `!` in an AUMID and strips a trailing `.exe`.
- **Background worker:** `runecall-media` runs on a multithreaded COM apartment. It polls every second while the overlay is visible and every five seconds while hidden, refreshes immediately when the overlay opens or Refresh runs, executes transport commands off the UI thread, skips unchanged snapshots, and delivers updates through `AppHandle::update` (`AppState::finish_media_snapshot` / `finish_media_command`). The UI thread never waits on WinRT async operations.
- **Empty and unavailable states:** with no active session the row shows **Nothing playing** with a refresh hint; if SMTC is unavailable it shows **Media controls unavailable** with the error reason and Enter retries. Media controls are hidden when there is no ready session.
- **Host boundary:** `UiHost::read_media` triggers an off-thread refresh and returns the worker's latest cached `MediaState` (never blocking); `UiHost::media_command` returns `Pending` on the real host (worker callback delivers the result) or an immediate `MediaState` from `FakeHost`, which provides a deterministic `Midnight City` session, records every transport command, counts reads, and can simulate no session or SMTC failure.

### Text from Screen (`src/screen_ocr.rs`, `src/platform/windows/region_select.rs`, `src/platform/windows/ocr.rs`)
- **Keywords:** plain-language phrases such as `text from screen`, `text in screenshot`, `copy text in screen`, `grab text from screenshot`, `extract text in screen`, `read text on screen`, `screenshot text`, and `screenshot to text` (case- and whitespace-insensitive) show the **Text from Screen** command row with a `TXT` alias and the primary verb **Select**. `from`, `in`, and `on` are interchangeable in these phrases, optional articles such as `the` and `a` are ignored, and legacy queries `ocr`, `screen ocr`, and `capture screen text` still work. Fuzzy-search keywords come from `screen_ocr::KEYWORDS` in `src/screen_ocr.rs`, and a unit test keeps every shared keyword accepted by the exact-query grammar in `is_query`; generic words such as `text`, `extract text`, and `image to text` remain fuzzy suggestions so they do not pre-empt unrelated results. Partial queries such as `screen o`, `screenshot`, `text in scr`, and `copy text in scr` surface **Text from Screen** above clipboard results. Enter on the row starts region selection.
- **Selection flow:** starting a capture increments a generation, hides the overlay, and requests `UiHost::run_screen_ocr(generation)`. The `runecall-screen-ocr` worker waits 150 ms for the Rune window to finish hiding, captures the entire virtual desktop with GDI (`BitBlt` with `SRCCOPY | CAPTUREBLT`, capped at 16,384 px per side and 40,000,000 pixels), and shows a borderless topmost tool window covering the frozen desktop with a crosshair cursor. The area outside the drag rectangle is dimmed, the selection has an orange border and live `width x height` badge, and releasing the left mouse button captures it. Drags in any direction and across monitors are normalized, tiny selections under 4 px are ignored so the user can try again, and Escape, right-click, or closing cancels. Selected pixels are cropped from the BGRA capture buffer into opaque RGBA and passed straight to the local `Windows.Media.Ocr` pipeline. The scene is painted into an off-screen backing bitmap before being blitted to the window to avoid flicker while dragging.
- **Result view:** a generation-tagged completion reopens the overlay into `SubView::ScreenOcr`. Cancellation returns to the previous query with focus in the search field. The view is titled **Text from Screen** and shows a status badge (character count, **No text found**, or **Couldn't read text**), a helper line noting that text from the selected region is read locally on your PC, a scrollable monospace text panel with fade edges, **Copy Text**, and **Retry**. Enter copies the extracted text, closes Runecall, and shows the **Copied screen text** HUD toast; Ctrl+Enter or the **Copy Text** button copies without closing the view and shows an inline **Copied screen text** notice. Esc or Back returns to the query. Empty results show guidance to reselect, and recognition/capture failures show the error reason with Retry. Stale generations from an earlier Retry are discarded.
- **Settings & host boundary:** explicit Text from Screen works even if **Text from copied images** is disabled in Settings. `FakeHost` records generation-tagged `run_screen_ocr` requests and can simulate immediate worker failure; completion is driven through `AppState::finish_screen_ocr` in tests (`Ok(Some(text))`, `Ok(None)` for cancellation, or `Err`). Selection geometry and BGRA-to-RGBA cropping helpers live in `screen_ocr.rs` for deterministic tests.

### All Colours Palette (`src/color_palette.rs`, `src/eval/color.rs`)
- **Keywords:** `show colours` / `show colors`, `all colours` / `all colors`, `colours` / `colors`, `colour list` / `color list`, `colour palette` / `color palette`, `css colours` / `css colors`, `colour names` / `color names`, `list colours` / `list colors`, and `colour chart` / `color chart` (case- and whitespace-insensitive; US and UK spellings trigger the same result) show the **All Colours** command row with a `COL` alias and the primary verb **Browse**. Partial queries such as `palette` surface the same built-in through fuzzy matching. Hidden/pinned/custom-alias handling matches the other early built-in rows.
- **Palette view:** Enter or clicking the row opens `SubView::ColorPalette`, a scrollable 3-column grid of all 148 CSS Color 4 named colours with a swatch, canonical lowercase keyword, and uppercase hex code (`#RRGGBB`). The first swatch is selected initially and selection is highlighted in the grid; `←` / `→` move one cell, `↑` / `↓` move one row, `PageUp` / `PageDown` move six rows, and `Home` / `End` jump to the first or last colour. The scroll viewport follows the selected swatch. The query is kept intact underneath; `Esc` or **Back** returns to the previous results. `transparent` remains available in search but is not shown as a swatch.
- **Selection:** pressing `Enter` or `Space` on the selected colour, or clicking a swatch, copies its hex code to the clipboard, closes the overlay, and shows the **Copied colour** HUD toast. Scroll position and selection reset whenever the palette opens or closes.

### Colour Finder / Eyedropper (`src/color_picker.rs`, `src/platform/windows/colors.rs`)
- **Keywords:** `eyedropper`, `pick color` / `pick colour`, `pick a color` / `pick a colour`, `color picker` / `colour picker`, and `color pick` / `colour pick` (case- and whitespace-insensitive; US and UK spellings trigger the same search) show the **Pick Colour** command row with a `PICK` alias and the primary verb **Pick**. Partial queries such as `eyed` surface the **Pick Colour** built-in above clipboard results.
- **Capture flow:** starting a pick increments a generation, hides the overlay, and requests `UiHost::pick_screen_color(generation)`. The `runecall-color-picker` worker waits 150 ms for the Rune window to hide, captures the entire virtual desktop (up to 16,384 px per side and 40,000,000 pixels) as top-down BGRX pixels via GDI `BitBlt`, then creates a borderless topmost tool window covering the virtual screen. The captured frame is painted as a frozen screenshot with a crosshair cursor; left-click samples the pixel under the pointer, while Escape, right-click, or closing cancels.
- **Result flow:** a picked pixel returns lowercase `#rrggbb`; Runecall reopens, forces the All scope, sets the query to the hex colour so the existing colour evaluation card opens with conversions and contrast suggestions, and shows a **Picked #rrggbb** notice. Cancellation reopens the overlay with the original query and no notice; capture/window failures reopen with an error notice. Stale completions from earlier picks are ignored.
- **Host boundary:** `FakeHost` records generation-tagged `pick_screen_color` requests and can simulate an immediate worker failure; tests drive picked, cancelled, error, and stale-generation outcomes through `AppState::finish_color_pick`.

### Named Notes Scratchpad (`src/notes.rs`)
- **Open:** the **Notes** scope sits after **Files** in the scope rail (`Alt+8`), listing **Open Notes** followed by note rows you can search by title or body; select a note and press Enter to edit it. You can also type `note`, `notes`, or `scratchpad` (also available as **Open Notes** in the System scope). The Notes sub-view opens the active or most recent note and focuses the body; an empty store shows a clear **New Note** action.
- **Layout:** split pane with a filter field and note list (title, snippet, updated age) on the left, and an editable title, metadata line, and multiline body on the right. Drafts autosave with a short debounce and show a **Saved locally** / **Saving...** badge.
- **Keyboard:** `Ctrl+N` creates a note and focuses the title; `Tab` / `Shift+Tab` cycles filter, title, and body; `Up` / `Down` in the filter selects notes; `Alt+Up` / `Alt+Down` switches notes while editing; `Ctrl+Del` opens the keyboard-first delete confirmation; `Ctrl+Enter` copies the current title and body; `Esc` leaves Notes and immediately flushes pending saves.
- **Persistence & bounds:** DPAPI-encrypted `notes.json` (v1) stores active selection and notes with `created_at` / `updated_at`. Limits are 100 notes, 160 title characters, 5,000 body characters, and 500,000 total characters. Saves are flushed immediately on `Esc`, view close, window hide/close, and delete. Corrupt or newer-version files are reported at startup and left untouched.

### Patch Notes (`CHANGELOG.md`, `src/patch_notes.rs`)
- **Source:** `CHANGELOG.md` at the repository root is copied to `OUT_DIR/patch_notes.md` by `build.rs` and embedded at compile time. `build.rs` replaces the first `## Unreleased` heading with the current package version, so new entries live under `## Unreleased` until a version bump. Versions come from `## <version>` headings newest first, with `###` subheadings, bullets, and paragraphs. Keep entries concise and user-facing: only commands, workflows, or changes that affect how people use Runecall.
- **Update popup:** `LocalPrefs.patch_notes_seen_version` in DPAPI-encrypted `state.json` tracks the dismissed version. Existing installs whose seen version differs from `APP_VERSION` auto-open `Modal::PatchNotes` on the next summon (`prepare_for_open`). Fresh installs detect the lack of an existing config/legacy install, initialize and persist the current version silently, and do not show the popup.
- **Dismissal & keyboard:** `Enter`, `Esc`, or clicking outside the dialogue marks the current version seen and persists `state.json`. Hiding the overlay, closing the window, or quitting while the modal is open leaves the version pending, so the notes appear again on the next summon. `Up` / `Down` glide the notes in 72 pt steps with live-only scroll updates (instant jumps when reduced motion is enabled), and the modal's footer bar matches the main window footer with **Enter / Esc Close** and **↑↓ Scroll** hints.
- **Viewer:** a **Patch notes** button in the Settings header opens the same modal with a scrollable list of the current and past entries. If the running version has no matching section, the startup popup is skipped.

### Missing Linux Dependencies (`src/platform/linux/deps.rs`)
- **Detection:** explicit Linux feature actions report missing helper tools through `Modal::MissingDependencies`. **Text from Screen** and **Pick Colour** check their capture/OCR helpers before hiding the overlay on supported capture sessions (Hyprland/Sway Wayland or X11); GNOME/KDE Wayland reports that capture and colour picking need Hyprland or Sway instead of offering helpers that cannot enable them. Clipboard copy actions (history items, files, images, script output and Text from Screen text), audio, brightness, media transport, system actions and elevated launch also convert missing-helper platform errors into the same dialog. Auto-paste keeps its clipboard HUD hint because the copy itself succeeded. Background workers (clipboard-image OCR, media polling, app and icon scanning) never open the dialog.
- **Host boundary:** preflight tool checks, package-manager detection and error-message classification live behind `UiHost` (`missing_screen_ocr_tools`, `missing_color_picker_tools`, `dependency_install_command`, `missing_tools_for_error`), returning empty results from `FakeHost` and delegating to `deps` in `RealHost`. Headless tests stay deterministic regardless of the host machine's installed tools or session type.
- **Install command:** `deps::tools_for_error` classifies the platform error into tool names, and `deps::install_command` maps them to packages for the detected package manager (`pacman`, `apt-get` or `dnf`) with duplicates removed and English Tesseract data included. Unsupported package managers still show the tool list, with only a **Close** action.
- **Keyboard & copy:** the dialog lists the missing tools, shows the command in a monospace box, focuses **Copy command** by default, copies on `Enter` or `Ctrl+C`, moves between **Copy command** and **Close** with `Tab` or Left/Right, and closes on `Esc`. Copy failures appear inline without closing the dialog, and the footer bar uses the same layout and keycap style as the Patch notes modal. The fixture scene `dependencies` renders the dialog for snapshots.
- **Windows:** the real Windows host inherits the empty default preflight/error hooks, so Windows behaviour is unchanged.

### Discoverable Commands
- Partial command queries surface matching built-in commands in All and System scopes: `my` shows **My IP**, `tim` shows **Timer**, `stopw` shows **Stopwatch**, `pomo` shows **Pomodoro**, `bright` shows **Brightness**, `outp` shows **Output Devices**, `inpu` shows **Input Devices**, `volu` shows **Volume**, `now p` shows **Now Playing**, `nex` shows **Next Track**, `previ` shows **Previous Track**, `play/p` shows **Play/Pause**, `screen o`, `screenshot`, or `text in scr` shows **Text from Screen**, `eyed` shows **Pick Colour**, `palette` / `all colours` shows **All Colours**, `hib` shows **Hibernate**, `sign` shows **Sign Out**, `caffeine` or `keep aw` shows **Keep Awake**, and `gen` opens the full generator catalogue.
- **My IP** fills `my ip` and starts the keyless live lookup; **Timer** fills `timer ` for a duration; **Stopwatch** starts immediately; **Pomodoro** starts the default 25/5 cycle; system actions run directly (destructive actions still confirm first).
- Command matches are ordered above clipboard results in query searches, including pinned clipboard entries; clipboard stays the final section.

### System Extras
- **Keep Awake (Caffeine):** search `keep awake` or `caffeine` and toggle it from Runecall. A dedicated worker thread holds `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED)` so the PC does not sleep and the display stays on, releasing it when toggled off or when Runecall exits.
- **Hibernate / Sign Out:** available in the System scope with confirmation dialogues (`SetSuspendState(true, false, false)` and `ExitWindowsEx(EWX_LOGOFF, 0)`). Restart and Shut Down keep their existing confirmations.
- **Public IP:** `my ip` / `public ip` uses the keyless live-eval pipeline, caches the lookup for 60 seconds, and exposes **Refresh Public IP** in the Action Panel; `Enter` copies the address. Set `enable_public_ip = false` to disable the lookup.

---

## Clipboard History & Privacy

- **Types:** plain text, URLs (`http://`/`https://`), CSS colours including named keywords (shared parser with `eval::color`), images (`CF_DIBV5`/`CF_DIB` → content-addressed PNGs), and copied files/folders (`CF_HDROP` → up to 64 paths per capture, stored as normalised path lists and copy/pasted back as real `CF_HDROP`).
- **Caps:** 200 non-pinned entries, 30-day expiry, 16,000 characters per text entry, 60 non-pinned images, 8,192 px max dimension, 16 MP max area, 12 MB max PNG. **Pinned entries are exempt** from trimming.
- **Bounded image previews:** clipboard images are never decoded at full resolution for the UI. Image rows in the current result list load 64 px thumbnails on demand, and only the selected image in Clipboard scope gets a 768 px preview; both use streaming PNG downscaling, reuse a single worker, skip superseded preview decodes, and are cleared on hide. Thumbnails stay available in the list as rows scroll; the preview is dropped as soon as selection moves to another entry or leaves Clipboard scope.
- **Deduplication:** identical text or image content moves to the top; file lists dedupe by normalised path list; images hash to `img-<hash>.png`.
- **Text from copied images:** after an image is stored, a background worker runs the built-in Windows OCR engine (`Windows.Media.Ocr`, offline, current Windows user language packs) on the encrypted PNG. PNG rows stream directly into the luminance buffer for non-interlaced images, avoiding a full RGBA frame (interlaced inputs fall back to the bounded full-frame decoder). Before recognition, images are converted to luminance, contrast-normalised, inverted when the background is dark, and padded. Images up to 1,400 px long are tried at 1.5x, 2x, and 1x; images up to 1,000 px long also get a 1.5x binarised pass; variants are generated and recognised one at a time to bound peak memory, and the richest result wins, because Windows OCR can drop narrow tokens when glyphs are too small or too large. Output is assembled line by line so line breaks survive. Extracted text (up to 16,000 characters) is stored as `ocr_text` with an `ocr_version` pipeline tag in `clipboard.json` (v3), included in Clipboard/All fuzzy search, and shown in the image preview under **TEXT FROM IMAGE**; the preview shows **Reading text...** while pending and **No text found in image** when nothing is detected. Images whose stored OCR text predates the current pipeline version are re-processed once in the background after upgrading, keeping the previous text until the new result arrives. Clipboard images with non-empty extracted text expose **Copy Text from Image** in the Action Panel (also `Ctrl+Shift+Enter`; the Action Panel filter accepts phrases such as `text from image`, `text in image`, and `screenshot text`), which copies the exact stored text without copying the image or pasting and shows **Copied image text**. Toggle **Text from copied images** in **Settings -> General**; the config key remains `ocr_images`, and disabling clears stored OCR text and stops new extraction. OCR failures leave the image unprocessed for a later retry. Requires an installed Windows OCR language pack.
- **Exclusions honoured:** `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`, `clipboard_denylist`, and Runecall's own copies (including self-copies of copied files via `CF_HDROP`).
- **Storage note:** `clipboard.json` (v3) and every file under `clipboard-images\` are encrypted at rest with Windows DPAPI for the current user; legacy plaintext files are migrated when the clipboard worker starts. `Ctrl+T` cycles All/Text/URL/Colour/Image/Files filters; file clips expose **Copy Files** and paste back through Explorer-compatible `CF_HDROP`, while `Ctrl+Enter` copies without pasting.
- **Polling:** checks `GetClipboardSequenceNumber()` every 400 ms and opens the clipboard only when the sequence changes.
- **Paste verification:** captures the previous `HWND` before showing, restores and verifies it after hiding, and only then sends `Ctrl+V` (plus optional caret-left presses for `{cursor}`). Elevated/blocked targets keep the item copied and show a HUD notice instead of pasting blindly.
- **Settings shortcut:** `Alt+S` (or `Ctrl+,`) toggles Settings from the query field or the open Action Panel. Typing `settings`, or any query where an app whose name contains the word Settings would be the top application match and the Settings command also matches (including fuzzy abbreviations), puts Runecall Settings at the top of All results, above that app.
- **Keyboard navigation in Settings and sub-views:** Settings and every menu are keyboard-first. Opening Settings focuses the first interactive control in the active tab; arrow keys move between controls, `Tab`/`Shift+Tab` cycle them, `Enter`/`Space` toggle or activate the focused control exactly like a click, and `Esc` goes back. The tab bar is a focus group: `←`/`→` switch tabs, `Ctrl+Tab`/`Ctrl+Shift+Tab` cycle tabs from anywhere in Settings, and `↓` enters the active tab content. Hotkey recording captures the next chord on the query field, restores focus to the record button, and cancels with `Esc`; `Enter` in an Eval field saves settings (`Esc` closes Settings), and `Enter` in a Library form field submits the form and returns focus to the add button (`Esc` cancels the form). Hidden & Pinned, Evaluation History, Script Output, and Text from Screen expose their rows and buttons as focusable controls with `Enter` activation; Screen OCR keeps its query-focused `Enter` copy-and-close and `Ctrl+Enter` copy-and-keep-open shortcuts, and its hints switch to button activation guidance when focus leaves the query. Typing, `Backspace`, or `Delete` while focus is on a non-text sub-view control closes the sub-view and resumes search. Modals return focus to the control that opened them when they close, and sub-views return focus to the query. Focus styling uses the Carbon Quiet orange ring and tint, and `Tab` visits controls even when the system keyboard-navigation preference is off.
- **Action Panel (`→` / `Ctrl+K`):** Always visible beside results (and beside the clipboard list + preview) with contextual actions for the selected row. Press `→` at the end of the query or `Ctrl+K` to focus it; in the clipboard split view both the preview and action rail remain visible. When focused, the filter field matches action labels and keywords; `↑↓`/`Ctrl+N`/`Ctrl+P` navigate and `Enter` runs the selected action. `←` with an empty filter, `Esc`, or `Ctrl+K` returns focus to the query while the panel remains visible. Direct shortcuts are shown as keycaps when available (and work while the panel is focused): `Ctrl+Enter` copy-only, `Ctrl+Shift+C` copy path/URL/title, `Ctrl+Shift+E` reveal in Explorer, `Ctrl+Shift+T` open in terminal, `Ctrl+Shift+Enter` run as administrator (or **Copy Text from Image** on clipboard images with extracted text), `Ctrl+Shift+P` pin, `Ctrl+Shift+H` hide, `Ctrl+Shift+V` paste as plain text, and `Ctrl+Del` delete the clipboard item. `Right` enters the panel only when the query caret is at the end with no selection; otherwise it moves the caret normally. Application rows also expose **Uninstall…** behind a confirmation modal: classic Win32/MSI apps resolve a unique uninstaller from the HKCU/HKLM Uninstall registry keys (both 32- and 64-bit views) and launch its interactive `UninstallString`, while packaged apps remove the exact package family on a background worker with `Remove-AppxPackage` and prune every cached sibling row sharing that package family. Missing or ambiguous classic uninstallers report an error instead of opening the general Installed apps page or guessing from a shared install directory; a shared suite root such as Microsoft Office is not treated as a match, so component apps without their own uninstall registration (for example Access) report that no standalone uninstaller was found instead of launching the whole-suite uninstaller. Standalone apps with variant or concatenated Start Menu names (such as FurMark2 x64 or Git Bash) still match when the uninstaller executable lives inside the installed app directory and the names partially overlap. Noise-tier documentation/help shortcuts never expose Uninstall in the Action Panel, and uninstall resolution rejects documentation extensions and helper executables even if invoked directly. A classic uninstaller watcher prunes the cached app row as soon as the shortcut or target disappears, and launching a missing app shortcut (including an existing `.lnk` whose resolved target is gone, while preserving unresolved environment-variable paths) also removes the stale entry instead of leaving a dead row. Failure paths reactivate the overlay so errors stay visible, and background uninstall completion never steals focus from an open panel, modal, or editor.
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
- **Relevance ranking:** broad/empty queries list useful files first - images, documents/text, source/config files, then media/archives - ahead of generated or low-value blobs (`.bin`, `.dat`, hashes, digit/hex names, extensionless junk). Generated names and low-value extensions are down-ranked but remain indexed and searchable (pinned rows still sort first); an exact filename match still wins for targeted queries.
- **Disk cache:** the index is persisted with its root list and a version to `%LOCALAPPDATA%\runecall\file-index.json`, then loaded synchronously at startup so `f ` works immediately; the background scan refreshes and rewrites the cache afterward. A cache with a different root set, version, or corrupt JSON is ignored.
- **Live updates:** a debounced `notify` watcher (~400 ms) recursively watches the indexed roots. Create/remove/rename events are applied incrementally to the in-memory index and cache instead of rescanning unrelated folders; scan completions are generation-tagged so stale scans are ignored. Folder creates rescan only that subtree, and deleted/renamed prefixes are removed directly.
- **Searching:** use `f ` or `file ` with a query. Typing bare `f` or `file` keeps normal app search and shows a subtle **Press Space to search files** hint in the scope bar. Explicit paths (`C:\`, `C:/...`, `~/Downloads`, UNC) browse directories directly without the background index.

### Direct Path Browsing & File Actions (`src/path_browse.rs`)
- Type an explicit path in **All** or **Files** scope - `C:\`, `C:/dev`, `~\`, `~/Documents`, `~`, or a UNC path such as `\\server\share` - to list that directory on demand, without using the background index or configuring extra folders. Forward and backslash drive paths are equivalent; explicit paths to a single file show that file directly.
- Listings sort folders first, then files, case-insensitively by name. Dotfiles, hidden/system entries, symlinks, and reparse points are skipped; listings are bounded to 500 visible entries (up to 5,000 read).
- Navigation: `Enter` on a folder drills into it (updating the query to that folder path with a trailing separator), `Tab` on a highlighted folder does the same, and `Alt+Up` (or the Action Panel **Parent Folder** action) goes up one level. `Alt+Left` / `Alt+Right` (or **Back** / **Forward**) walk the path history stack, and `Ctrl+Space` toggles the current file/folder row in a multi-selection for batch actions. Drilling in, navigating up, and history navigation preserve the separator style of the current query, so a forward-slash path such as `C:/dev/` stays forward-slash as you travel. `Enter` on a file opens it normally. Other rows keep normal scope/argument behaviour for Tab. Windows shell, clipboard (`CF_HDROP`), and thumbnail APIs normalise forward-slash paths to native separators automatically.
- File/folder Action Panel additions:
  - **Copy File / Copy Folder** - writes the real path(s) to the Windows clipboard as `CF_HDROP` via `UiHost::copy_files` so Explorer/apps paste the actual file/folder, then hides and shows a HUD. It also fills an internal file clipboard for pasting into another folder inside Runecall.
  - **Cut File / Cut Folder** and **Paste Files Here** - Cut marks the selected path(s) for moving; while a path query is open, **Paste Files Here** (or `Ctrl+Shift+V`) copies or moves them into the current directory. Copies keep the original name when free and automatically add `- Copy`, `- Copy (2)`, etc. on collisions; cut paste rejects collisions and moving a folder into itself. **Paste Files Here** appears on rows in non-empty folders; `Ctrl+Shift+V` also works in empty folders.
  - **New Folder… / New File…** - inline modal (`Ctrl+Shift+N` for folder, `Ctrl+Alt+N` for file) validates the name with the same Windows rules as rename, rejects existing names, creates the entry via `UiHost::create_folder` / `UiHost::create_file`, and refreshes the listing and file index.
  - **Multi-select & batch actions** - `Ctrl+Space` toggles rows in the multi-selection set (marked with a check badge and count in the footer). `Copy File`, `Cut File`, `Move To…`, and `Move to Recycle Bin` operate on every checked row; Rename stays single-item-only. Batch recycle uses one confirmation.
  - **Rename File… / Rename Folder…** - inline modal with validation (empty, `.`/`..`, control characters, `< > : " / \ | ? *`, trailing dot, >255 UTF-16 units, reserved device names `CON`/`PRN`/`AUX`/`NUL`/`COM1-9`/`LPT1-9`; trims outer whitespace; refuses existing names except case-only renames). Errors appear inline; success refreshes the path listing and configured index roots.
  - **Move File… / Move Folder…** - modal asks for an absolute destination folder (or `~\...`). Rejects missing/non-folder destinations, moving a folder into itself or a descendant, already-in-that-folder, and collisions; preserves the item's name and never overwrites. Same-volume moves use `std::fs::rename`; other failures fall back to `SHFileOperationW(FO_MOVE)` for cross-volume moves. Success refreshes the path listing, previews, and file index.
  - **Move to Recycle Bin** - confirmation modal (single or batch), then silent `SHFileOperationW(FO_DELETE, FOF_ALLOWUNDO)` so items are recoverable in the Recycle Bin; success refreshes results.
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
  main.rs                        bootstrap: single instance, config/prefs, tray, CPU HUD overlay, windowless Rune App wiring
  app.rs                         AppState, host calls, Esc unwind chain, async search/live-eval, actions, modals, script runs,
                                 timer ticks/notifications, notes drafts and debounced saves
  view.rs                        pure Rune view: Carbon Quiet header + highlight overlay, scope rail, virtualised rows,
                                 eval card, split clipboard/file previews, Action Panel, 6-tab Settings, Eval History,
                                 Script Output detail view, split-pane Notes editor, modals
  hud.rs                         non-activating Rune overlay toast surface
  theme.rs                       Carbon Quiet linear-sRGB palette, layout tokens, typography, motion
  model.rs                       shared types, clipboard kinds, AppTier, SystemAction, Settings, LocalPrefs, actions
  prefs.rs                       versioned DPAPI-encrypted state.json persistence (pins, hidden IDs, custom aliases)
  notes.rs                       named scratchpad notes, filtering, bounded limits, DPAPI notes.json persistence
  timers.rs                      countdown timers, stopwatch, Pomodoro phases, background timer pulse, DPAPI timers.json
  brightness.rs                  display brightness query parsing, range conversion, cached state, and actions
  audio.rs                       audio device/volume query parsing, endpoint formatting, cached state, actions
  media.rs                       SMTC media query parsing, track formatting, cached state, command acknowledgements
  screen_ocr.rs                  Text from Screen keywords (from/in/on variants), result outcome state, selection geometry, and crop helpers
  color_palette.rs               all-colours palette command keywords (US/UK)
  color_picker.rs                eyedropper / colour picker command keywords
  patch_notes.rs                 embedded CHANGELOG.md parser and version lookup for patch notes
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
  updater.rs                     GitHub Releases update check/events, SHA-256 verification, pending-update marker, and silent installer handoff
  tray.rs                        programmatic tray icon, minimal menu (Open / Settings / Quit)
  fixtures.rs                    deterministic scenes (45) for snapshots, scripted runs, and demo data
  eval/
    mod.rs                       EngineConfig, EngineContext, EvaluationResult, VisualMetadata, evaluate()
    generators.rs                UUID, password, lorem, hash, cron, and IPv4 CIDR generators
    token.rs                     UTF-8-safe tokeniser for live syntax highlighting
    locale.rs                    Windows locale formatting & regional currency/unit defaults
    history.rs                   90-day DPAPI-encrypted eval_history.json persistence
    math.rs                      arithmetic, NL powers/roots, %, rounding, trig, number bases
    units.rs                     physical units, temperature, print/PPI, CSS rem/em <-> px
    currency.rs                  fiat + crypto cache & sync, shorthand, minor units, compound rates
    datetime.rs                  keywords, airports/accent folding, diffs, DST offsets, countdowns, work schedules
    color.rs                     CSS Colour 4 parser/converter (named keywords + functions) + WCAG 2.1 contrast checker
    predict.rs                   pre-emptive command predictions & related follow-up options
    live/
      mod.rs                     debounced (250 ms), generation-cancelled worker + TTL cache
      http.rs                    Windows curl.exe JSON GET helper
      weather.rs                 Open-Meteo + GeoJS auto-location
      travel.rs                  Nominatim + OSRM routing + Maps URL
      public_ip.rs               keyless ipify public IP lookup
  search/
    mod.rs                       ranked sections, aliases, emoji/calc/file routing, dynamic eval rows, highlights
    worker.rs                    single-flight search thread with generation-based cancellation
    url.rs                       typed URL detection and percent-encoding
  platform/
    mod.rs                       UiHost trait, IconRequest, bounded ClipImageRequest, clipboard commands, script run request/result types
    fake.rs                      recorded in-memory host for tests and headless runs
    real.rs                      Rune window/placement, live hotkeys, background workers (icons/bounded clipboard images/preview/OCR/files/clipboard), captured script runner, HUD, hidden memory trim
    windows/
      reparse.rs                 read-only reparse-tag query used to allow OneDrive cloud entries while skipping links
      uninstall.rs               registry uninstaller matching/launch and Remove-AppxPackage helper for app uninstall
      shell.rs                   ShellExecuteW launch/runas/reveal/terminal/editor helpers, rename/move/recycle, captured script spawn
      windows.rs                 EnumWindows filtering, top anchor, window snapping, focus, kill
      system.rs                  power/hibernate/sign out/Keep Awake/Recycle Bin/dark mode/mute/DNS/IP/startup/locale/beep
      brightness.rs              dxva2 monitor brightness read/write, physical monitor cleanup, pointer monitor targeting
      audio.rs                   Core Audio active endpoint enumeration, friendly names, master volume/mute, snapshots
      policy_config.rs           isolated undocumented IPolicyConfig COM wrapper for default endpoint switching
      media.rs                   Windows.Media.Control SMTC polling/command worker and session metadata reader
      memory.rs                  heap compaction and working-set trim after the UI hides
      capture.rs                 GDI capture helpers for region OCR (BGRX) and desktop colour picking (BGRX)
      region_select.rs           fullscreen frozen-desktop snipping overlay, dimmed drag selection, crop handoff
      overlay.rs                 shared foreground activation for fullscreen native overlay windows
      colors.rs                  fullscreen frozen-desktop eyedropper window, click sampling, Escape/right-click cancel
      ocr.rs                     Windows.Media.Ocr offline clipboard-image and selected-region text extraction
      random.rs                  BCryptGenRandom wrapper for OS-backed generator randomness
      clipboard.rs               Win32 text/image/CF_HDROP capture/copy, DIB conversion, exclusions, encrypted image store, worker
      dpapi.rs                   CryptProtectData/CryptUnprotectData wrapper for local encryption at rest
      icons.rs                   IShellItemImageFactory + GDI alpha icon extraction, streaming scaled PNG and luminance decoding, preview thumbnails, PNG cache
      shortcut.rs                .lnk target resolution via IShellLinkW/IPersistFile
      version.rs                 executable FileDescription/ProductName + fallbacks
      input.rs                   verified foreground restore + SendInput Ctrl+V / caret-left
  tests.rs                       Rune Runtime interaction, geometry, a11y, spring, hotkey, and modal tests
```

Win32 `unsafe` is confined to `src/platform/windows/*` with local `SAFETY` comments; the rest of the crate compiles under `#![deny(unsafe_code)]`.

### Memory & lifecycle

- **Windowless startup and release:** the real app starts windowless, so no Rune window, renderer, or GPU device exists while idle. The first summon creates the window; hiding destroys it, releases the GPU and renderer, clears decoded icon and clipboard image caches, drops the search snapshot, and increments the clipboard asset generation, skipping queued clipboard decodes and discarding any in-flight completion. Global hotkeys are registered from the App `poll` hook because `on_ready` only runs once a window exists.
- **Bounded visual assets:** clipboard image rows in the current results decode on demand to 64 px thumbnails, and only the selected image in Clipboard scope gets a 768 px preview; both use streaming PNG downscaling, superseded preview decodes are skipped, and caches are dropped on hide. Decoded app icon pixels are requested only for rows in the current results list, capped at 192 entries, and cleared on hide. Non-interlaced PNG file previews stream to their target bounds instead of materialising a full-resolution frame; interlaced PNGs fall back to full decode. Clipboard OCR likewise streams non-interlaced PNG rows directly to luminance instead of a full RGBA frame.
- **Search data sharing:** the file index lives behind an `Arc<Vec<FileEntry>>` shared with `SearchSnapshot`, so query updates do not clone 20,000 entries. The snapshot itself is released on hide.
- **Idle trimming:** the HUD uses Rune's CPU overlay renderer with immediate release, and a short hidden cleanup compacts the process heap and trims the working set after the UI/GPU release or after a HUD toast hides. Resident private memory while hidden stays a few megabytes; committed virtual memory can retain Rune and graphics driver high-water allocations until exit.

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

`scripts\snapshots.ps1` renders all 45 scenes to `target\snapshots` by default. Add `-Readme` to refresh the six README screenshots under `docs\images`, and `-Build` to run `cargo build` first.

---

## Verification & Testing

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --quiet
cargo build --release
```

`cargo test` runs **404 passing tests** (plus 3 ignored diagnostics for live windows, icon alpha probing, and the real Start Menu index), covering:
- Evaluation modules: maths (NL powers/roots, percentages, rounding, trig, bases), units/CSS/PPI, currency/crypto/shorthand/minor/compound/implicit local FX, dates/time zones/airports/DST/countdowns/work schedules, CSS Colour 4 named/functional colours & WCAG contrast, generator formats (UUID v4/v7, password policy, lorem, hash vectors, cron schedules, IPv4 CIDR), tokeniser, locale formatting, 90-day history, keyless weather/travel/public-IP parsers, and predictions + related options.
- Core logic: fuzzy ranking, settings-query priority over apps whose name contains the word Settings, grapheme highlighting, aliases, 3-tier Start Menu filtering, clipboard caps/dedupe/pins/schema migration/DIB conversion/`CF_HDROP` parsing and file-list dedupe, DPAPI encrypted-store roundtrips/tamper rejection, text transforms, emoji search, snippet expansion, quicklinks, file-index encrypted cache/incremental path updates/relevance ranking, file preview builders, OCR image pipeline (luminance normalisation, inversion, multi-scale upscaling limits, binarised fallback, newline-preserving output, small multi-line fixture with times and coordinates), streaming bounded PNG scaling and alpha averaging, streaming PNG-to-luminance equivalence across colour types and alpha compositing, Text from Screen selection geometry and BGRA-to-RGBA cropping, OCR version migration, brightness query parsing/range conversion/clamping, audio device/volume query parsing and clamping, media query parsing and track formatting, Text from Screen keyword matching (from/in/on variants, optional articles, legacy `ocr`) and outcome state, colour picker and colour palette keyword matching, timer parsing/ticking/pause-reset/Pomodoro/stopwatch persistence and corruption handling, notes create/rename/filter/delete/limits/corrupt-newer handling and saved-note All-search section/alias isolation, classic uninstaller registry matching/command splitting and packaged app ID validation, update HUD progression/manual terminal toasts/auto-check silence/install marker writing and launch-failure cleanup/pending-update marker matching and stale removal/HUD duration constants and per-toast durations/patch-notes changelog parsing and version lookup/fresh-install detection and seen-version persistence, config roundtrips, and legacy migration.
- Rune `Runtime` UI tests: typing/launch, header skipping, scopes, `Esc` unwind, Action Panel, live hotkey recording, clipboard split preview, bounded on-demand clipboard thumbnails/previews and hide-time cache clearing, lazy bounded icon caching, hidden-state image decode suppression, files clipboard paste/copy/filter/panel, image-text request/search/preview/toggle/re-extraction of older pipeline versions/Copy Text from Image action, natural-language Action Panel filters, and Ctrl+Shift+Enter shortcut, file preview requests, move-file/folder validation, Settings/Hidden views, file search defaults/toggle/hints/cache/relevance ordering, path browsing with forward slashes, path history back/forward, new folder/file modals and validation, copy/cut/paste collision naming, multi-select batch copy/move/recycle, modal keyboard controls (Enter confirm, Escape cancel, Tab/arrow button navigation, Space activation in text and confirm dialogues), generator catalogue (`gen`) and Regenerate/copy and CIDR/hash cards, discoverable command partial matches (`my` -> My IP, `tim` -> Timer, `stopw` -> Stopwatch, `pomo` -> Pomodoro, system commands) ordered above clipboard, Alt+Up/Alt+Down section jumping and wrapping while preserving Alt+Up path-parent behaviour, brightness status/set/adjust/panel controls, partial-query discovery above clipboard, and unsupported-display fallback, audio device switching/volume/mute/panel controls, audio partial-query discovery, and unavailable-audio fallback, SMTC Now Playing rows, transport commands and panel actions, live snapshot/command callbacks, media partial-query discovery, and no-session/unavailable states, Text from Screen keywords (from/in/on/articles)/partial discovery/broad-query non-hijacking/capture lifecycle/cancel-to-query/copy/empty/error/retry and stale-generation handling, colour picker keywords/partial discovery/picked hex colour card/cancel/error/stale-generation handling, colour palette command keywords/early builtin hidden-pin-alias handling/grid rendering/keyboard grid navigation/scroll-to-selection/Esc back/Enter/Space/click-to-copy hex, patch notes update popup/hide-without-dismiss/Enter/Esc persistence/Settings button reopen/rapid gliding Up and Down scroll accumulation/reduced-motion instant scroll/Scroll footer bar rendering, US/UK spelling search parity, live timer rows/panel controls/notifications, named notes keyboard editing/filtering/debounced saving/flush-on-Esc-hide/delete/copy plus the Notes scope after Files, system confirmations for Hibernate/Sign Out and Keep Awake toggling, geometry, overflow scrollbars, springs, and accessibility roles.

---

## Manual Windows Checklist

- [ ] `Alt+Space` toggles on the pointer monitor at the fixed top anchor across monitors/DPI scales; live hotkey rebinding in Settings works without restart.
- [ ] Windows 11 Acrylic renders with clean contrast; disabling transparency falls back cleanly.
- [ ] Start Menu apps, packaged apps, scripts (silent/toast/panel output modes, patterns), quicklinks (`{query}`, named placeholders, `{clipboard}`, local paths), and snippets launch/paste properly.
- [ ] Application rows offer **Uninstall…** with a confirmation modal; classic apps with a unique uninstaller open it, ambiguous/missing registrations show an error, and packaged apps are removed directly with completion or failure HUD feedback.
- [ ] Windows scope lists real windows, restores minimised windows, snaps windows (Left/Right/Top/Bottom/Maximise/Centre/Next/Prev Display), and confirms Kill Process.
- [ ] Clipboard history captures text, URLs, CSS colours, images, and copied files/folders (`CF_HDROP`); files appear under the Files filter, `Enter` pastes real files into Explorer, `Ctrl+Enter` copies only, and Copy File does not duplicate history; transforms and Save as Snippet work; denylisted/excluded apps are skipped.
- [ ] Copied screenshots with text show **TEXT FROM IMAGE** in their preview with line breaks preserved, become searchable, re-process once when upgrading from an older OCR pipeline version, and expose **Copy Text from Image** (`Ctrl+Shift+Enter`) on image entries with extracted text; toggling **Text from copied images** off clears extracted text; images and JSON files under `%LOCALAPPDATA%\runecall\` are DPAPI-encrypted at rest and still load across restarts (legacy plaintext migrates).
- [ ] `wea` / `weather`, `weather in <city>`, and `drive from <a> to <b>` load keyless live cards; `wea` shows `weather in <city>` right underneath.
- [ ] Tray menu (`Open Runecall`, `Settings`, `Quit Runecall`) and **Start with Windows** toggle work.
- [ ] `f ` file search indexes Desktop, Documents, Downloads, and extra folders; cached results appear immediately on restart; live create/rename/delete updates the index; opening files/folders/terminal works; toggling **File search** off hides the Files scope and stops watching.
- [ ] Direct path browsing (`C:\`, `C:/...`, `~\`) lists folders, Enter/Tab drills in, Alt+Up goes up, Alt+Left/Right walks path history; device paths and `~/` home escapes are rejected; UNC paths show an explicit Open network location row without blocking typing; Ctrl+Space multi-selects rows; New Folder/File (Ctrl+Shift+N / Ctrl+Alt+N) validates and creates entries; Copy/Cut/Paste between folders (Ctrl+Shift+V or Paste Files Here) copies/moves files and folders with collision handling and rejects copying/moving a folder into itself; selected files/folders preview text, images, and folder counts; Copy File pastes a real file in Explorer; Rename Folder/File validates/renames; Move File/Folder and Recycle Bin support single and batch actions, validate destinations, and never overwrite.
- [ ] Every modal is keyboard-first: Enter confirms/saves (or activates the focused button), Escape cancels, Tab/Shift+Tab and arrow keys move between dialogue buttons, and Space activates the focused button.
- [ ] Settings and every menu are keyboard navigable: arrows/Tab move a visible orange focus highlight, Enter/Space toggle or activate like a click, Ctrl+Tab switches Settings tabs, hotkey recording cancels with Esc and restores focus, text fields edit and submit with Enter, and closing a modal or sub-view returns focus to its opener or the query.
- [ ] `timer 15m tea`, `stopwatch`, and `pomodoro 25/5` start background timers; active rows show live values and Pause/Resume, Reset, Cancel, and Copy Label work; hiding the overlay still fires completion notifications; timers and stopwatch resume after restart from DPAPI-encrypted `timers.json`.
- [ ] The Notes scope appears after Files and Alt+8 jumps to it; it lists Open Notes plus searchable note rows, and Enter on a note opens the editor focused on its body. `notes` also opens the named scratchpad; Ctrl+N creates, Tab cycles panes, typing autosaves, Esc/hide flush immediately, Alt+Up/Down switches, filter + arrows select, Ctrl+Del confirms delete, Ctrl+Enter copies, and `notes.json` reloads encrypted across restarts (corrupt/newer files stay untouched).
- [ ] Partial command queries surface the closest command above clipboard results (including pinned clips): `my` shows My IP and Enter starts the live lookup; `tim` shows Timer, `stopw` shows Stopwatch, `pomo` shows Pomodoro, `hib` shows Hibernate, `sign` shows Sign Out, and `caffeine` shows Keep Awake.
- [ ] `Alt+Down` / `Alt+Up` jump to the first row of the next / previous result section and wrap at the ends (for example Runecall Commands -> Search & Run -> Clipboard); the footer shows `Alt+↑↓ Section` whenever multiple sections are present; while browsing a path, `Alt+Up` still goes to the parent folder, and inside Notes it still switches notes.
- [ ] `gen` lists UUID v4, UUID v7, Password, Lorem ipsum, SHA-256, MD5, Cron preview, and IPv4 CIDR; accepting a row fills the starter query (for example `gen pass` + Enter fills `password `); `uuid`, `uuid v7`, `password 24`, `lorem 3`, `hash sha256 ...`, `hash md5 ...`, `cron "*/15 * * * *"`, `192.168.1.10/24`, and `my ip` render useful cards; Regenerate changes random results; CIDR copies the full subnet breakdown.
- [ ] Keep Awake prevents sleep while toggled on and releases on exit; Hibernate and Sign Out prompt before acting; `my ip` returns a public address on a real network.
- [ ] `brightness` and `bright` show the current display's level; `brightness 50`, `brightness up` / `brightness down`, and Action Panel controls update the display under the pointer and keep the overlay open. An external or virtual display showing the unsupported message offers Enter -> Display Settings without changing another display.
- [ ] `output devices` / `input devices`, partial discovery (`outp`, `inpu`, `volu`), and Action Panel **Output Devices** / **Input Devices** list real active endpoints with friendly names; Enter or **Set as Default** changes the Windows default for that flow (including the Windows Sound Settings default). `volume`, `volume 30`, `volume up` / `volume down`, `volume mute` / `volume unmute`, and Action Panel controls update Windows output volume and mute immediately; unavailable audio shows Sound Settings on Enter.
- [ ] With Spotify, a browser, or Windows Media Player playing, `now playing` shows the live title, artist, album, app, and playback state; Enter toggles play/pause; Action Panel **Play/Pause**, **Next Track**, **Previous Track**, and **Copy Track Info** work; `media play`, `media pause`, `media next`, and `media previous` control playback; partial queries (`now p`, `nex`, `previ`, `play/p`) surface the media commands above clipboard; stopping playback shows **Nothing playing** and Enter refreshes.
- [ ] `text from screen`, `text in screenshot`, `copy text in screen`, `screenshot text`, `screenshot to text`, and legacy `ocr` / `screen ocr` / `capture screen text` (and partial `screen o`, `screenshot`, `text in scr`) hide Runecall and show the frozen desktop with a dimmed overlay and crosshair; dragging in any direction shows the orange selection border and live size badge, and releasing captures only that region into the **Text from Screen** view; tiny drags are ignored, Esc/right-click cancel back to the original query, and **Retry** reopens the selector; Enter copies and closes Runecall with a HUD toast; Ctrl+Enter and **Copy Text** copy while keeping the view open with an inline notice; blank selections show **No text found**; recognition language packs missing or capture failures show **Couldn't read text** with Retry; selection works across monitors and DPI-scaled displays.
- [ ] **Check for updates** in Settings and the delayed launch auto-check show **Checking for updates...**; manual outcomes show result HUDs; a newer release shows **Installing v<version>...** before relaunch, and the next launch shows **Updated to version <version>** while clearing `pending-update.txt`; a mismatched marker is removed silently.
- [ ] After updating to a new version, the first summon shows the scrollable **Patch notes** modal; `Up` / `Down` glide the notes in 72 pt steps (instant under reduced motion), hiding without dismissing brings it back next summon, dismissing with `Enter`/`Esc`/outside click persists `state.json` and stops it returning, and **Settings -> Patch notes** reopens the notes list with past entries.
- [ ] `eyedropper` / `pick colour` / `pick a colour` / `colour picker` (and US spellings, plus partial `eyed`) hide Runecall and show the frozen full desktop with a crosshair; left-click opens Runecall with the matching `#rrggbb` colour card and **Picked #rrggbb** notice; Escape and right-click cancel back to the original query; picking works on single and multi-monitor/DPI-scaled setups, and worker failures show an error notice.
- [ ] `show colours` / `all colours` (and US spellings, plus `colours` / `palette`) show **All Colours**; Enter opens a scrollable grid of all 148 CSS named colours with swatches and hex codes; arrow keys, PageUp/PageDown, and Home/End move the highlighted selection and scroll it into view; Enter, Space, or clicking a colour copies its hex and closes with a **Copied colour** HUD toast; Esc or Back returns to the command row with the query intact.
---

## Known Limitations

- **Windows-first:** OS integration targets Windows 10/11 (Acrylic requires Windows 11 + hardware DX12/DirectComposition).
- **Linux support tiers:** Hyprland, Sway, and X11 (`wmctrl`/`xdotool`) have full desktop parity (including window listing, snapping, focus restore, and clipboard source-app filtering). Snapped windows are placed as floating windows, and Maximise uses fullscreen on Hyprland/Sway. Generic Wayland desktops such as GNOME and KDE Plasma have partial support: core search, evaluation, clipboard history, clipboard-image OCR, audio, media, and system actions work, while **Text from Screen**, colour picking, window switching/snapping, foreground focus restore, and clipboard source-app filtering are unavailable without a compositor-specific protocol. On GNOME/KDE Wayland, global shortcuts register through the xdg-desktop-portal GlobalShortcuts interface; if the portal declines, bind `runecall toggle` and `runecall clipboard` in desktop settings. CLI IPC requires `XDG_RUNTIME_DIR` and uses `$XDG_RUNTIME_DIR/runecall.sock` (`runecall-debug.sock` for debug builds). Auto-update is available for user-owned Linux tarball installs under the home directory; package-manager installs should update through their manager. Uninstalling system packages prints a package-manager hint (only Flatpak apps are uninstalled directly).
- **UIPI / Elevated windows:** A non-elevated Runecall cannot focus, paste into, or kill elevated processes; failed pastes keep the item copied and show a HUD notice.
- **Local encryption:** On Windows, clipboard history/images, eval history, file index cache, notes, timers, prefs, and usage are DPAPI-encrypted for the current Windows user; DPAPI-protected files do not roam between Windows accounts/machines and cannot be recovered if the user's Windows credentials are reset or lost. On Linux, the same local data uses ChaCha20-Poly1305 with a per-user key in the Freedesktop Secret Service, falling back to a `0600` keyfile under `$XDG_STATE_HOME/runecall/` when no Secret Service is available. `config.toml`, `commands.toml`, currency cache, and icon cache remain plaintext. Corrupt or newer-version notes/timer files are reported at startup and left untouched until resolved.
- **Text recognition (OCR):** On Linux, OCR uses `tesseract` with installed language data; **Text from Screen** additionally needs `grim` + `slurp` on Hyprland/Sway or `maim` on X11 (see the Linux dependency list in README). Missing helpers open the install dialog with a copyable package command instead of failing silently. On Windows, OCR runs locally with installed Windows OCR language packs; unavailable or unsupported languages leave clipboard images without extracted text and show a clear error in **Text from Screen**. Accuracy/latency vary with resolution, contrast, and fonts; preprocessing (contrast stretch, dark-background inversion, multi-scale 1x/1.5x/2x upscaling, padding, and a binarised fallback for images up to 1,000 px long) recovers many small-text cases, but Windows OCR can still normalise special symbols such as degree marks or quotes. **Text from Screen** freezes the whole virtual desktop with GDI BitBlt before selection, so hardware-protected/DRM video or some accelerated surfaces may appear black; desktop captures are rejected above 16,384 px per side or 40,000,000 total virtual-desktop pixels, selections smaller than 4 px are ignored, and the overlay has no live preview, magnifier, or post-drag resize handles.
- **Packaged-app discovery:** Relies on PowerShell `Get-StartApps`; if unavailable, classic `.lnk`/`.url` indexing still works.
- **File search:** Indexes bounded default/custom folders (max 20,000 files, depth 8; skips hidden/system entries, symlinks/junctions, and well-known system folders, while listing OneDrive Files-On-Demand cloud placeholders by metadata without hydrating them) and is restricted to `f ` / `file ` plus direct path browsing. UNC path queries render an explicit shell-open row instead of probing SMB synchronously while typing. It is not a whole-drive or Everything-style index; add folders in Settings or browse other locations by explicit path.
- **File previews:** Bounded text/image-thumbnail/folder-metadata previews only; Office documents, PDFs, and video are shown as metadata-only/binary fallbacks. Symlinks and cloud-only placeholders are not opened/hydrated for preview. Image thumbnails rely on the shell thumbnail handler (PNG decodes directly) and are downscaled to the preview bounds.
- **File moves:** Moves preserve the original name, refuse overwrites, and rely on the shell fallback for cross-volume moves; locked/open files can fail, and there is no undo beyond the Recycle Bin. The internal file-manager clipboard is session-only; copy/paste recursively copies folders but skips symlinks/reparse points, and copies auto-rename on collisions (`- Copy`, `- Copy (2)`) while cut/paste refuses collisions.
- **Live data:** Intentionally limited to keyless public endpoints (Open-Meteo, GeoJS, Nominatim, OSRM, ipify, open.er-api.com, CoinGecko). Live stocks and API-key flight tracking are not included.
- **Timer notifications:** Completion alerts use the non-activating Runecall HUD toast plus the Windows notification beep; they are not stored in the Windows Action Center, and the timer worker runs while the Runecall process is alive.
- **Brightness:** Uses the high-level monitor configuration API, which typically works on internal laptop panels. External and virtual displays usually need monitor buttons, DDC/CI (not implemented), or Windows Display Settings and show a clear unsupported message; Runecall does not silently redirect the command to another monitor.
- **Audio:** Default-device switching relies on the undocumented `IPolicyConfig` COM interface, so a future Windows build could change or remove it; Runecall reports a clear error instead of crashing. Switching sets the console, multimedia, and communications roles together. Volume and mute control the default output's master endpoint only (no per-app mixer, per-channel balance, or microphone gain), and device lists refresh when entering an audio query or pressing Refresh rather than through hot-plug notifications.
- **Media controls:** Now Playing depends on apps exposing Windows SMTC metadata and transport controls, so some players report partial metadata or reject Play/Pause, Next, or Previous (shown as an error notice). Playback metadata updates through the background worker's polling (one second visible, five seconds hidden, immediate on overlay open/commands); there is no seeking, timeline display, artwork thumbnail, shuffle/repeat, or volume-per-session control. Copy Track Info copies `Title - Artist`.
- **Colour finder:** Captures the entire virtual desktop with GDI BitBlt (up to 16,384 px per side and 40,000,000 pixels); hardware-protected/DRM video or some accelerated surfaces may appear black. The frozen screenshot does not show a live animated preview or magnifier, and the picked pixel is reported as raw sRGB `#rrggbb` without applying display ICC/colour-management transforms. Escape and right-click cancel; picking requires a left-click.
- **Deferred by design:** Cloud sync, AI chat panels, marketplaces, and JS/WASM plugin runtimes.

---

## Licence

MIT. Rune is © Anomaly and available under the MIT licence; see the Rune repository for third-party notices.
