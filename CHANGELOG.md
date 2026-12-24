# Runecall Changelog

## Unreleased

- Navigation: the launcher now opens on a clean dashboard with **Recent**, **Tools & Views**, and **Commands** instead of a permanent tab strip. Type `app `, `cb `, `win `, `note `, `em `, `sys `, or `cmd ` to open Applications, Clipboard History, Switch Windows, Notes, Emoji & Symbols, System & Controls, or Commands & Snippets with the rest of the text as a filter; bare keywords put an Open view row first. `app ` lists every application, `sys ` lists every built-in system command, `snip ` narrows root searches, and Esc or the header breadcrumb returns to the dashboard. Alt+1-7 and Tab scope cycling were removed from the launcher (Tab still moves between quicklink/script arguments and Settings controls).
- Emoji fonts: bundled Google Noto Color Emoji 18.0 (`Noto-COLRv1.ttf`, SIL OFL 1.1) with a 9-glyph COLRv1 Emoji 18 fallback subset, registered process-wide and selected as the preferred emoji family so glyph artwork and Unicode 18 coverage are identical on Windows and Linux. Emoji 18 additions (Cracking Face, thumb signs, Monarch Butterfly, Pickle, Lighthouse, Meteor, Eraser, Net with Handle) render alongside flags, keycaps, skin tones, and ZWJ sequences without depending on installed OS emoji fonts.
- Dashboard: **Tools & Views** now also lists **Settings** (using the same cog as the header button) and **Guide**; all view icons share a unified 16 pt outline SVG style on one grid for consistent centring and weight, the **Emoji & Symbols** row uses a matching outline smiley, and **Notes** uses the standard quiet palette instead of a separate cyan accent.
- Emoji picker: `em `, `emoji `, or `emojis ` (or the dashboard Emoji & Symbols row) opens a full-width virtualized grid backed by the complete Unicode Emoji 18.0 catalogue (plus legacy symbol extras), with CLDR keyword search, flag country-code and initialism matching (`uk`, `us`, `uae`, `fr`, `de`, `gb`, `u.k.`), and a pinned section. The emoji Action Panel sidebar is removed; `Ctrl+Shift+P` toggles Pin/Unpin and `Ctrl+Shift+V` pastes the selected emoji, with both shown in the footer alongside Enter Copy, `Ctrl+T` Category, and `Ctrl+Y` Tone. Toolbar dropdowns overlay the grid to pick the category (`Ctrl+T`) and skin tone (`Ctrl+Y`) with keyboard navigation, apply on Enter, cancel on Esc, and remember both choices across close and restart.
- Settings Guide: keyboard shortcuts now use aligned full-width rows with a fixed key column, mixed shortcuts are split for clarity, and calculator/converter examples plus quick commands sit in a consistent two-column grid with separate headings. The Guide links directly to Hotkeys to edit aliases and shortcuts.
- Settings Hotkeys: command, quicklink, snippet, and assigned application rows keep Record/Clear hotkey controls only, while an **App aliases** card opens **Applications** to edit app aliases; the **Aliases** section gains Edit Alias alongside Remove and the shared alias modal returns focus to the edited row. **Section aliases** lets you rename the primary `cb`, `win`, `note`, `em`, `sys`, `cmd`, and `app` view aliases with validation, conflict detection, persistence, and immediate routing/Guide updates. The bundled executable icon resource is now registered with Rune so every window shows the proper title bar and taskbar icon.
- Standalone Settings window: opens centered on the active Runecall monitor, remembers its size, uses a rounded custom frame with only a close button, refreshed outline sidebar icons, a clean **What's new** button, consistently aligned card dividers and rows, and includes General, Appearance, Hotkeys, Evaluation, Applications, Files, Commands & Snippets, Guide, Aliases, and Diagnostics sections with wheel-scrollable virtualized panes and keyboard navigation.
- File search: every enabled fixed local drive is indexed by default with no file-count or depth cap, per-drive On/Off toggles, Specific folders, **Refresh file index**, live progress indicators, a compact binary path-sorted cache loaded off the startup path without rescanning matching indexes, and incremental watcher updates. File queries use fast token matching with fuzzy fallback, bounded top results, stale-generation cancellation, and visible loading/indexing/searching indicators. The Files view was removed; file search triggers only from `f `, waits for a follow-up query, and bare `f` shows a hint.
- Privileged file indexing: administrator- or root-only folders are skipped quietly by default; **Add privileged routes** requests elevation through UAC on Windows or `pkexec` on Linux, scans only the requested routes, and merges and caches the results while preserving them across rescans and watcher updates.
- Settings polish: Applications now lists installed apps with cached icons, alias editing, per-app global hotkeys, and show-in-search toggles; evaluation and appearance options, backup export/import, aliases, pinned/hidden management, Guides, Diagnostics, and filesystem actions are all managed from Settings.
- Reliability and performance: hybrid window placement and HiDPI handling, separate notice scoping per window, safer privileged IPC and Windows workspace ACLs, stable scroll/focus behavior, cached Applications filtering and settings lists, and faster file-index scans, startup, and watcher processing.

## 0.10.5

- Appearance: polished **Frutiger Aero** with higher-contrast text and accents, a longer arched bridge and updated backdrop, soft text halos for legibility across light, dark, and animated themes, framed glass Settings content, and refreshed Notes pane borders and editor fills.
- Keyboard navigation: holding arrow keys in Settings, Evaluation History, Text from Screen, Script Output, and Hidden & Pinned now stays inside the active content instead of jumping into the tab strip, **Patch notes**, **Back**, or header actions. `Left`/`Right` still switch a focused Settings tab, while `Up` no longer cycles tabs.
- Scrolling: bottom edge fades now turn off once the final controls are in view, keeping focused bottom actions and labels clear of the fade mask.

## 0.10.4

- Themes: added **Frutiger Aero** (`theme = "aero"`, aliases `frutiger aero` / `frutiger` / `aqua` / `water`), a light glossy aqua theme featuring a bright sky, clouds, a futuristic glass skyline with an arched bridge and mossy waterfall cliff, shimmering turquoise water with animated caustics and falling foam streaks, mirror-reflective drifting bubbles, a sculpted border tree with mossy base rocks, and a sunlit meadow with boulders and daisies. It starts quickly using a pre-baked panorama under a lightweight live animation pass, shows a static first frame while loading or under reduced motion, and always resumes cleanly from the opening frame. The Appearance tab now offers nine theme cards.
- Scrolling: added end padding and focused-row scroll margins to Settings, the Action Panel, colour palette, evaluation history, Text from Screen and script output views, Notes, Hidden & Pinned, and the Patch notes list so bottom fade masks no longer swallow the final visible controls.

## 0.10.3

- Themes: added **Blush** (`theme = "blush"`, aliases `petal` / `light pink`), a second light theme with pale reference pink surfaces, side panels matched to the selected-row pink, dark plum ink, deep berry accents, and solid-tint light rendering without Acrylic. The Appearance tab now offers eight theme cards. Blush was requested by my beautiful wife.
- System commands: `empty recycle bin` / `empty bin` and `windows update` / `system updates` are now consistently searchable on Linux as well as Windows, using platform-neutral built-in keywords.

## 0.10.2

- Concise commands: keyword-led commands now accept the shortest filler-free form across the app, including `time japan`, `current time japan`, `local time japan`, `time diff japan`, `time brisbane + 4 hours`, `workhours 2026`, `workdays 2026`, `sunrise tokyo`, `sunset tokyo`, `golden hour tokyo`, `aqi london`, `air quality london`, `uv lisbon`, `uv index lisbon`, `holidays japan`, `public holidays japan`, `bank holidays japan`, `next bank holiday japan`, `drive bristol to bath`, `route bristol to bath`, `distance bristol to bath`, and `travel time bristol to bath`, while keeping every legacy `in` / `for` / `at` / `from` form. Shared grammar handles optional connectors, hints advertise the concise forms, live lookups keep treating keyword plus text as a valid location lookup, and window snaps now accept `snap left`/`right`/`top`/`bottom` directly. Argument-taking command hints are now staged across all command families: while an argument is still incomplete or ambiguous they stay visible as the second result directly below the strongest local match and then promote to Top Result once recognized (for example `time m` / `time mi` -> `time min`), without flashing hints for ordinary prose. Mid-conversion `ALMOST` hints use the same second-result placement when a local result is present.

## 0.10.1

- Appearance: panel opacity and font scale now use flanking `‹` / `›` arrow buttons for any 1% value (opacity 60 to 100%, font scale 80 to 120%) while keeping the theme preset cards, plus a **Defaults** button that restores 92% opacity and 100% font scale.
- Appearance: added the **Forest** theme (key `forest`, aliases `green` / `emerald`), a dark deep green palette with emerald highlights.

## 0.10.0

- Clock-time reminders: `remind 17:00 standup` (also `reminder` / `reminders`), `remind tomorrow 08:00 gym`, `remind daily 09:00 standup`, `remind weekdays 09:00 standup`, and `remind weekly mon 09:00 standup`; bare `remind` lists active reminders and Enter cancels one. Reminders persist in `timers.json`, fire notifications while hidden, remove one-shots, and reschedule repeats.
- Backup & restore: Settings -> General **Export…** and **Import…** save or restore a versioned JSON bundle of settings, `commands.toml` entries, and aliases, with full validation and confirmation before import.
- Clipboard images: **Save Image…** opens a path dialog (defaulting to `~/Pictures/runecall-<timestamp>.png`) and saves the decrypted PNG without overwriting existing files.
- Notes: **Save as Note** on any clipboard text clip creates a note titled from its first non-empty line and saves it immediately.
- File actions: **Duplicate** in place, **Copy File Contents** (bounded UTF-8 text), and **Compress to ZIP** (streaming deflate archives with entry/size limits).
- Paste stack: add/remove text clips in the Action Panel, then paste them sequentially from the Clipboard scope **Paste Stack** row or the **Paste Next from Stack** command; persisted in encrypted `state.json`.
- Randomness generators: `passphrase [words]`, `dice [NdM]`, `coin flip`, `random <min>-<max>`, and `pick <option> ...` with Regenerate support.
- URL inspector: `inspect <url>` / `url <url>` shows scheme, host, path, decoded query parameters, and fragment; URL rows gain **Inspect URL** in the Action Panel.
- Date extras: `age <date>`, `days since <date>`, and `workdays between <start> and <end>`.
- Snippets: optional `pattern = ";sig {name} {role}"` gives snippets the same Tab-navigable argument bar as quicklinks and scripts, and snippet text now supports `{uuid}`, `{random:N}`, and `{datetime:...}` placeholders.
- Workflows: `type = "workflow"` commands run ordered app, URL, script, snap, timer, and short wait steps with fail-fast or continue error handling.
- System status: `memory` / `ram` / `free memory` shows available and total RAM with used percentage on Windows and Linux.
- Clipboard transforms: **Sort Lines Naturally** sorts case-insensitively with digit-aware ordering (`file2` before `file10`).
- Window management: **Window: Left Third**, **Window: Centre Third**, and **Window: Right Third** snap the active window to thirds on Windows, Hyprland, Sway, and X11.
- Appearance: **Settings -> Appearance** now offers six full themes - Warm Carbon, Paper (light), Ocean, Violet, Rose, and OLED (pure black with monochrome white and carbon green prompts) - each changing surfaces, borders, text, status colours, and highlights, plus a Windows Acrylic material toggle for dark themes, panel opacity steps (70, 80, 88, 92, 96%), and font scale steps (90, 100, 110, 120%), applied live and saved to `config.toml`. Typing `appearance` or `theme` opens the Appearance tab directly, and legacy `accent` config/backup values migrate to `theme`.
- First-run onboarding: fresh installs show a welcome modal on first summon with a live main-hotkey test; dismissing it persists `onboarding_complete` in `state.json`, while existing installs are migrated silently.
- Signed updates: release artifacts and `latest.json` are signed with Minisign in the release workflow, and the updater verifies `latest.json.minisig` before parsing the manifest and each artifact's `.minisig` before trusting its SHA-256 digest.
- Time lookups: removed the verbose `what is the time in ...`, `what time is it in ...`, and `what is the local time in ...` phrases; concise `time in`, `time at`, `current time in`, and `local time in` forms remain.

## 0.9.0

- GNOME/KDE Plasma Wayland capture: **Text from Screen** now opens the desktop's native `xdg-desktop-portal` interactive screenshot dialog and runs local OCR on the capture (including large multi-monitor images, limited to 64 MiB PNG files, 16,384 px per side, and 40,000,000 pixels), and **Pick Colour** uses the portal's interactive colour picker. Superseded or hidden captures close their desktop dialog, the just-created portal screenshot is removed after reading (usually from Pictures, including GNOME's home/Screenshots fallback), and KDE's dialog offers full screen, current screen, or active window. No extra capture helpers are needed on GNOME/KDE beyond `tesseract` for OCR; window switching/snapping, foreground focus restore, and clipboard source-app filtering remain unavailable on those desktops. Prebuilt Linux installs now include the libdbus runtime library.
- Background efficiency: the timer worker sleeps while hidden and idle, media polling pauses while hidden, Windows clipboard polling backs off while hidden, file-index watcher updates reuse an in-memory index with debounced encrypted cache writes flushed on hide and (with a short bounded wait) on quit, and startup encryption migration checks only file headers so already-encrypted data and images are not read twice before loading.
- Typing and file search: search snapshots are reused across keystrokes instead of rebuilt, fuzzy matching reuses scratch buffers, typo tolerance uses stack buffers and is skipped when a strong local match exists, file search avoids per-file ID and lowercase allocations with bounded top-k selection, Hidden & Pinned no longer scans the full file index, and file scans use directory-entry metadata directly.
- UI responsiveness: scroll handlers stay live-only while fade visibility is unchanged (the main list scrollbar thumb follows a `Live` offset), the footer selection counter keeps a stable key, scope tabs reuse cached built-in command rows and clipboard counts, startup and path-browsing state are cached, clipboard rows reuse decoded clip data for icons, cached icons decode once, and positive Windows executable descriptions plus Linux helper lookups are cached.

## 0.8.0

- Near-command hints: incomplete eval commands such as `time in`, `weather in`, `dns`, and `base64 decode`, partial arguments while typing (`time in mi`), mid-conversion queries with dynamic sides (`45 yen in`, `10 km to`, `#ff6363 to`, `3pm to`, `255 to`, `3.14159 to nearest`, `2 power`, `52% of`, `1994 to ro`, and natural-language time phrases), plus close spellings such as `tiem in` and `weathr`, now show a selected `ALMOST` Top Result hint while keeping the web search fallback below; Enter fills the command template or preserves the typed prefix and trailing whitespace, and typo hints only use safe vowel/whitespace/repeated-letter omissions or adjacent swaps when no strong local match exists.
- Keyboard-first header actions: `Ctrl+Tab` / `Ctrl+Shift+Tab` and plain `Tab` / `Shift+Tab` now reach the Settings **Patch notes** and **Back** buttons as well as every tab; `patch notes`, `what's new`, `changelog`, and `release notes` also open Patch notes directly from search.
- Clearer reverse shortcuts: footer hints advertise both directions wherever `Tab` or `Ctrl+Tab` is shown (`Tab / Shift+Tab`, `Ctrl+Tab / Ctrl+Shift+Tab`), and `Shift+Tab` now goes to the parent folder while browsing a path.
- Time conversion to regions and natural-language lookups: `time in minnesota`, `what is the time in london`, `what time is it in tokyo`, and `current time in california` now resolve US states, Canadian provinces, UK nations, major countries, and extra cities; `3pm to minnesota` / `3pm london to minnesota` convert clocks with local or explicit source zones and DST-aware output.
- Custom global hotkeys: assign shortcuts to any command, quicklink, or snippet with `hotkey = "..."` in `commands.toml` or the new **Settings -> Hotkeys** tab, alongside Toggle Runecall and Clipboard History. Invalid or duplicate chords are rejected with clear messages, and `hotkeys` / `key bindings` opens the tab directly; hidden hotkey launches and pastes target the active window, and editing an existing library entry preserves its assigned hotkey.
- System status cards: `battery`, `disk` / `free space` (a list of every local drive with free, total, and used percentage), `uptime`, and `local ip` show instant System cards.
- Window corners and Always on Top: `snap top left` / `top right` / `bottom left` / `bottom right` tile the active window to quarter-screen corners, and `always on top` toggles topmost on Windows and X11 (Hyprland/Sway report it as unsupported).
- Developer one-liners: `base64`, `base64 decode` / `unbase64`, `urlencode` / `urldecode`, `jwt`, `json` / `json minify`, `unicode` (code points and common names), and Roman numeral conversions now evaluate directly in the search bar.
- Clipboard transforms: the Action Panel adds HTML entity encode/decode, slugify, reverse lines, number lines, remove blank lines, extract URLs, and extract emails when relevant.
- Guide discovery: `help`, `?`, `guide`, `docs`, `documentation`, `manual`, `tutorial`, `shortcuts`, `keyboard shortcuts`, and `how to` put **Open Guide** first; the Settings tabs now include a dedicated **Hotkeys** tab.
- Sunrise, sunset and golden hour: type `sunrise`, `sunset in Tokyo`, or `golden hour in Lisbon` for keyless daylight times and morning/evening golden hour windows from Open-Meteo.
- Air quality and UV: type `aqi`, `air quality in London`, or `uv in Lisbon` for the current US AQI with category, PM2.5 and EU AQI, or UV index with severity category.
- Public holidays: type `next bank holiday` for your locale country's next public holiday or `holidays in Japan` for any of 204 supported countries, with relative countdowns via Nager.Date.
- DNS lookup: type `dns github.com` or `mx example.com` (plus `aaaa`, `cname`, `ns`, `txt`, `srv`, `caa`, `soa`) for keyless DNS records via Google Public DNS.
- Settings -> Eval adds switches for Sunrise/sunset, Air quality & UV, Public holidays, and DNS lookup; the default location field now also covers bare sun and air-quality queries, disabling a source clears loaded cards immediately, and changing default location or locale refreshes location-based cards. Bare `base64 decode` / `base64 encode` command words wait for input instead of encoding themselves.

## 0.7.1

- Keyboard navigation: Settings and every menu are now keyboard-first. Arrow keys and `Tab` move the orange focus highlight, `Enter` or `Space` activates the focused control, `Esc` goes back, and `Ctrl+Tab` / `Ctrl+Shift+Tab` cycles Settings tabs from anywhere. Hotkey recording, Eval fields, Library forms, Hidden & Pinned, Evaluation History, Script Output, and Text from Screen all keep focus on useful controls, and modals return focus to whatever opened them. Typing, `Backspace`, or `Delete` while focus is on a non-text sub-view control closes the sub-view and resumes search.
- Warm Carbon theme: Runecall's background and neutral surfaces are now warm charcoal instead of green-tinted carbon, matching lymbery.dev (`#0E0D0C` background, `#ECEAE5` text, `#A6A29A` muted text, `#2C2A27` hairlines) while keeping the existing orange and green accents, layout, and typography. The tray icon and Linux app icon use the same warm neutrals.

## 0.7.0

- Linux support: Runecall now runs natively on Linux with Hyprland, Sway, and X11 desktops, including app launching, window switching and snapping, clipboard history, Text from Screen, colour picking, audio, media, brightness, system actions, timers, notes, file search, and encrypted local storage. GNOME/KDE Plasma Wayland sessions have partial support for features that do not need compositor-specific protocols.
- Linux installer and auto-update: GitHub Releases now include Linux `x86_64` and `aarch64` `.tar.gz` archives with `install.sh`, which installs the binary, desktop entry, icon, and runtime helpers by default using pacman, apt, or dnf (`--skip-deps`/`--no-deps` skips system packages, and `--wayland`/`--x11` chooses session helpers). Runecall can also auto-update user-owned Linux installs from the release archive.
- Missing dependency dialog: when a Linux helper such as `grim`, `slurp`, `tesseract`, `playerctl`, or `wl-clipboard` is missing, explicit actions now show a keyboard-friendly dialog listing the tools and a copyable install command for your package manager (`Enter` or `Ctrl+C` copies, `Esc` closes). Background clipboard OCR stays silent.
- Release installers: tagged releases now publish Windows NSIS installers for x64 and ARM64 alongside the Linux archives, with `latest.json` and `SHA256SUMS.txt` covering both platforms.

## 0.6.0

- Background memory: Runecall now starts without a window, releases its window, GPU resources, decoded clipboard previews, and icon caches while hidden, streams clipboard image text decoding without a full-resolution buffer, and trims idle memory for a much smaller footprint between summons.
- Text from Screen: Screen OCR is now named Text from Screen with plain-language labels and helper copy. Queries accept natural phrases such as `text from screen`, `text in screenshot`, `copy text in screen`, `screenshot text`, and `screenshot to text` (with `from`, `in`, and `on` interchangeable, optional articles like `the` or `a`, and legacy `ocr` / `screen ocr` / `capture screen text` still working), and the region-selection flow freezes the screen with a dimmed snipping overlay; drag a rectangle and release to read text from just that area, with Esc or right-click to cancel.
- Text from copied images: the Settings toggle, image preview, and Action Panel now use plain-language names (**Text from copied images**, **TEXT FROM IMAGE**, and **Copy Text from Image** with `Ctrl+Shift+Enter`); Action Panel filters accept `text from image`, `text in image`, and `screenshot text`.

## 0.5.1

- Clipboard image OCR: extracted text now preserves line breaks and is more accurate on small or low-contrast screenshots; existing clipboard images are re-processed once after upgrading.
- Copy text from clipboard images: image entries with extracted text now offer a Copy Text action (Ctrl+Shift+Enter).
- Settings search: typing settings, or any query where an app whose name contains the word Settings would be the top application match and the Settings command also matches (including fuzzy abbreviations), now puts Runecall's own settings first.

## 0.5.0

- Patch notes: Runecall now shows a concise What's new dialog the first time you open it after an update. Reopen current and past notes anytime from Settings -> Patch notes.
- All Colours palette: type "show colours" or "all colours" to browse every CSS named colour with swatches, keyboard selection, and Enter or click to copy its hex code.
- CSS named colours: colour cards, conversions, contrast checks, and clipboard colour previews now recognise names like purple, yellowgreen, and yellow green.
- Direct app uninstall: Action Panels on app rows now include Uninstall... with confirmation for classic and packaged apps.
- Update notifications: update checks now show HUD toasts while checking, installing, and after relaunching into the updated version.

## 0.4.0

- Added the tabbed Settings view with General, Eval, Library, Guide, Aliases, and Diagnostics tabs.
- Added clipboard history with split previews, OCR for copied images, type filters, quick transforms, and Save as Snippet.
- Added the unified instant evaluation engine covering maths, units, currency, dates and time zones, generators, colours, and WCAG contrast.
- Added Notes, timers, brightness, audio controls, media controls, Screen OCR, and the eyedropper.
- Added background file search, path browsing, file previews, and file-management actions.
- Added script commands, quicklinks, snippets, emoji search, and the persistent Action Panel.
