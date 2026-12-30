<h1 align="center">
  <img src="packaging/linux/runecall.svg" width="88" height="88" alt="Runecall logo" />
  <br />
  Runecall
</h1>

<p align="center">
  <img src="docs/images/stats.svg" alt="Runecall at a glance: about 5 MB of resident private memory while hidden, an approximately 20 MB download (14-16 MB on Windows, 21-22 MB on Linux), x64 and ARM64 builds for Windows and Linux, and automatic updates for Runecall and verified Marketplace plugins; new plugin permissions still require review." />
</p>

A fast, keyboard-first launcher for Windows and Linux - launch apps, switch and snap windows, search clipboard history, convert currencies, check the weather, and run instant calculations from one frosted dark overlay.

Press **Alt+Space** anywhere to call it up, get your answer, and get straight back to what you were doing.

<p align="center">
  <img src="docs/images/default.png" width="49%" alt="Runecall default view" />
  <img src="docs/images/search.png" width="49%" alt="Fuzzy app search" />
</p>
<p align="center">
  <img src="docs/images/clipboard.png" width="49%" alt="Clipboard split preview" />
  <img src="docs/images/weather-view.png" width="49%" alt="Live weather forecast view for London" />
</p>
<p align="center">
  <img src="docs/images/action-panel.png" width="49%" alt="Overlay Action Drawer" />
  <img src="docs/images/settings.png" width="49%" alt="Standalone Settings window" />
</p>
<p align="center">
  <img src="docs/images/preview-window.png" width="49%" alt="Detached log preview window" />
</p>

## Plugins <a href="https://github.com/nerhZ/Runecall-Plugin-Template/generate"><img src=".github/assets/use-the-template.svg" alt="Use the template" align="absbottom"></a>

Runecall is built to be extended. **Settings -> Plugins** is the home for installed plugins, with compact collapsible cards that expand to show enable/disable, restart, uninstall, keyword aliases, global summon hotkeys, preferences, permissions, and developer folders. Collapsed cards keep the primary effective keyword and registrable hotkey visible; select either badge to jump straight to that command's editor. The built-in **Marketplace** tab browses the community registry with on-demand registry icons, shows requested permissions before install, verifies every download with SHA-256, and installs or updates plugins in place.

Want to build or submit your own plugin? Start from the **[Runecall Plugin Template](https://github.com/nerhZ/Runecall-Plugin-Template)** (pre-wired with a 4-platform GitHub Actions release workflow), or head to **[Runecall Plugins](https://github.com/nerhZ/Runecall-Plugins)** for the developer and AI-agent guide, manifest reference, icon list, and Marketplace submission steps.

Plugins bring rich, native-feeling experiences right into the launcher:

### [Runecall Spotify](https://github.com/nerhZ/Runecall-Spotify)

Search tracks, browse saved albums, and control playback without leaving Runecall.

<p align="center">
  <img src="docs/images/plugin-spotify-home.png" width="49%" alt="Runecall Spotify plugin home view" />
  <img src="docs/images/plugin-spotify-saved-albums.png" width="49%" alt="Runecall Spotify plugin saved albums view" />
</p>

**[View Runecall Spotify on GitHub](https://github.com/nerhZ/Runecall-Spotify)**

### [Runecall Steam](https://github.com/nerhZ/Runecall-Steam)

Browse your Steam library, inspect game details, and launch games straight from Runecall.

<p align="center">
  <img src="docs/images/plugin-steam-library.png" width="49%" alt="Runecall Steam plugin library view" />
  <img src="docs/images/plugin-steam-detail.png" width="49%" alt="Runecall Steam plugin game detail view" />
</p>

**[View Runecall Steam on GitHub](https://github.com/nerhZ/Runecall-Steam)**

## Highlights

- **Dashboard & view prefixes** - The empty overlay opens on a clean dashboard with **Recent**, **Tools & Views**, and **Commands** and no permanent tab bar. Type `app`, `cb`, `f`, `win`, `em`, `sys`, or `cmd` followed by Space to open that full view (or press Enter on the bare keyword); `sys ` lists every system command and `app ` opens Applications with the rest of the text as a filter. Esc returns to the empty dashboard, and `snip ` narrows root searches without leaving All.
- **Direct result shortcuts** - The first nine result rows show subtle `Alt+1` through `Alt+9` badges, and pressing the matching shortcut opens that result directly, so you can jump to an item further down the list without arrowing. Numbered shortcuts work across search views, Clipboard, Files, and path browsing whenever the Action Drawer and modals are closed; the Emoji grid keeps its own arrow-key navigation.
- **Clean app launcher** - Fuzzy-searches installed and packaged apps while hiding noisy Start Menu clutter (uninstallers, docs, VS command prompts, dead shortcuts) until you specifically search for them. Application Action Panels add **Uninstall…** with confirmation: classic apps launch their matched registered uninstaller, and packaged apps are removed directly.
- **Unified instant evaluation** - One live engine with syntax highlighting right in the search bar, 90-day history, and Windows-locale defaults:
  - **Maths:** `52% of 900`, `20% off 80`, `square root of 625`, `3.14159 to nearest hundredth`, `255 to hex`, trig (`sin`, `cot`, `asin`, `sinh`…)
  - **Units, CSS & print:** `10 km to mi`, `23C to F`, `2rem in px`, `2 inches in px at 72 ppi`
  - **Currency & crypto:** `100 usd in gbp`, `USD1K`, `5 btc in gbp`, `8 dollars/hour in gbp`, or just `40 usd` to convert into your local currency
  - **Dates & time zones:** `tod`, `now`, `time São Paulo`, `time Minnesota`, `time at London`, `3pm to minnesota`, `5pm ldn in sf`, `days until 31 Mar`, `145 mins to timespan`, `workhours 2026`
  - **Colours & WCAG contrast:** `#ff6363`, `purple`, `yellow green` / `yellowgreen`, `oklch(0.7 0.15 20)`, `contrast #fff on #12F999`; run `show colours` or `all colours` to browse every CSS named colour with swatches, arrow-key selection, and Enter or click to copy hex
  - **Developer generators:** type `gen` to list every generator, or run `uuid` / `uuid v7`, `password 24`, `lorem 3`, `hash sha256 ...`, `hash md5 ...`, `cron "*/15 * * * *"`, and IPv4 CIDR maths (`192.168.1.10/24`)
  - **Developer one-liners:** `base64 hello`, `base64 decode aGVsbG8=`, `urlencode ...`, `jwt <token>`, `json {"a":1}`, `unicode U+1F600` / `unicode snowman`, and `1994 to roman` / `roman MCMXCIV`
  - **Live weather, travel & public IP (no API keys):** weather is prewarmed and appears from the first `w` with a persisted cache, then opens as a full forecast view with flexible 5-day range bars, an 8-hour am/pm strip, six extra detail metrics, city search with stationary location changes, a header °F/°C toggle or `Tab` for units, up to five pinned locations (`Ctrl+P` toggles the pin button beside the location, `Alt+1..5` switches) shown in the footer bar, and a rolling hero temperature (`Enter`, or `Space` while typing a weather prefix such as `w`); `weather Tokyo`, `drive Bristol to Bath`, and `my ip` work too
  - **Sunrise, air quality, holidays & DNS (no API keys):** `sunrise`, `sunset Tokyo`, `golden hour Lisbon`, `aqi` / `air quality London`, `uv Lisbon`, `next bank holiday`, `holidays Japan`, `dns github.com`, `mx example.com`, and `aaaa`, `cname`, `ns`, `txt`, `srv`, `caa`, `soa` record lookups via Open-Meteo, Nager.Date and Google Public DNS
- **Timers, stopwatch & Pomodoro** - `timer 15m tea`, `stopwatch`, and `pomodoro 25/5` run in the background with live countdown rows, Pause/Reset/Cancel panel controls, completion notifications, and encrypted persistence.
- **System status** - `battery`, `disk` / `free space` (a list of every local drive with free, total, and used percentage), `uptime`, and `local ip` show instant cards.
- **Display brightness** - Type `bright` or `brightness` to see the current level, then use `brightness 50`, `brightness up`, `brightness down`, or Action Panel controls (+10%, -10%, 100%, 50%). Unsupported external or virtual displays show a clear message with an **Open Display Settings** action.
- **Audio devices & volume** - `output devices` and `input devices` list active endpoints and switch the default on Enter; `volume` / `volume 30` / `volume up` / `volume down` / `volume mute` control the default output, with Action Panel controls for +/-10%, mute, 100%, 50%, and jumping straight to the device lists.
- **Now Playing & media controls** - `now playing` shows the active media session (Windows SMTC or Linux MPRIS) with live title, artist, album, app, and playback state; Enter toggles play/pause, and the Action Panel adds **Next Track**, **Previous Track**, and **Copy Track Info**. Explicit commands use `media play`, `media pause`, `media next`, and `media previous` (unambiguous phrases such as `play/pause`, `next track`, and `skip previous` also work); bare `pause` stays the clipboard-history toggle.
- **Text from Screen** - Type `text from screen`, `text in screenshot`, `copy text in screen`, `screenshot text`, or `ocr` to capture text from the screen. On Windows (and Hyprland/Sway when the optional `hyprpicker` freeze helper is installed), Runecall hides, freezes the screen, and lets you drag a rectangle over the text you want (Esc or right-click cancels); on Sway/Hyprland without `hyprpicker` and on X11 it shows the selection tool over the live screen; on GNOME/KDE Wayland it opens the desktop's own interactive screenshot dialog. `from`, `in`, and `on` all work, including phrases like `grab text in screenshot` and `screenshot to text`. Text from the capture is read locally into a scrollable view with **Copy Text**, **Retry**, empty-text handling, and clear errors when text recognition is unavailable. On Linux, missing capture or OCR helpers open a dialog with a copyable install command before capture starts. Enter copies and closes Runecall; Ctrl+Enter (or **Copy Text**) copies and keeps the view open.
- **Colour finder / eyedropper** - Type `eyedropper`, `pick colour`, `pick a colour`, or `colour picker` to pick a colour from the screen. On Windows, Runecall freezes the full desktop with a crosshair cursor and left-click picks the pixel as `#rrggbb`; on Hyprland with the optional `hyprpicker` helper, or via `slurp -p` + `grim` on Sway and Hyprland without it, or `xcolor`/`grabc` on X11, the picker helper samples the pixel; on GNOME/KDE Wayland the desktop's own colour picker opens. The picked colour opens the existing colour card with conversions and contrast suggestions. American spellings (`pick color`, `pick a color`, and `color picker`) trigger the same search. Cancel with Escape or right-click in the overlay, or in the desktop dialog.
- **Near-command hints** - Typing a partial keyword, an argument-taking eval command (`time <city>`, `base64 decode`), a close typo (`tiem in`, `weathr`), or a mid-conversion query (`45 yen in`, `10 km to`, `#ff6363 to`, `3pm to`, `255 to`, `3.14159 to nearest`) puts an orange `ALMOST` suggestion in the results, showing the template and what to add. While the argument is still incomplete or ambiguous, the hint stays visible as the second result directly below the strongest local match (or first if there is no local match), then promotes to Top Result once the argument is recognized. The hint stays visible while you type the argument (`time m`, `time mi` -> `time min`, `time jap`, `45 yen in gb`) until the evaluator recognizes it. Typo hints only appear when no strong non-clipboard local match exists and only cover omissions of a vowel/whitespace/repeated letter or adjacent swaps. Enter fills the command or preserves the typed prefix, while the web search fallback stays visible below (`Down` + `Enter` searches the web). Exact standalone commands still evaluate directly.
- **Discoverable commands** - Partial queries surface the closest built-in command above clipboard results: `my` shows **My IP**, `tim` shows **Timer**, `stopw` shows **Stopwatch**, `pomo` shows **Pomodoro**, `bright` shows Brightness, `outp` / `inpu` / `volu` show the audio commands, `now p` shows **Now Playing**, `nex` / `previ` show **Next Track** / **Previous Track**, `screen o` or `screenshot` shows **Text from Screen**, `eyed` shows **Pick Colour**, `hib` shows Hibernate, and more. `Alt+Up` / `Alt+Down` jump between result sections and the footer shows `Alt+↑↓ Section` when applicable.
- **Power extras** - Keep Awake (Caffeine), Hibernate, and Sign Out join the System scope, with confirmations for destructive actions.
- **Overlay Action Drawer & Right-click Menu** - Full-width search and clean 2-column Clipboard/File previews keep the deck calm; the contextual footer surfaces top shortcuts beside a prominent **Actions** pill (with a matching micro-pill on the selected row). Press `→` or `Ctrl+K` to open the filterable drawer over the right edge, or right-click any result, card, preview pane, emoji tile, or plugin item to open a floating context menu at the cursor with the exact same actions. Press `Esc`, `←`, or click outside to close. The Emoji picker keeps its shortcuts directly in the footer.
- **Clipboard history** - Captures text, links, colours, screenshots, and copied files in an encrypted store with a split preview and **Text from copied images** (toggle in Settings -> General): copied screenshots show their text under **TEXT FROM IMAGE** with line breaks preserved, become searchable, and expose **Copy Text from Image** via `Ctrl+Shift+Enter`. Includes type filters (`Ctrl+T`), quick transforms (case styles, JSON, URL, Base64, hashes, JWT, sort/dedupe lines), **Save as Snippet**, and privacy exclusions.
- **Automatic file search & Files view** - Built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) plus any custom folders are indexed in the background by default; whole-drive indexing is opt-in with **Index entire drives** in **Settings -> Files**. Unless **Include system and app folders** is enabled, OS, app, game-library, dependency, and cache folders, `CACHEDIR.TAG` directories, generated build/cache/VCS noise, common config types such as `*.toml`, `*.yaml`, `*.yml`, `*.ini`, `*.cfg`, `*.conf`, `*.config`, `*.properties`, and `*.env`, and `.gitignore`/`.runeignore`d paths are skipped. Images, documents, media, data files, archives, JSON, and XML are not removed by the built-in content filters. You can exclude specific folders in **Settings -> Files** or from the Action Drawer with **Exclude Folder from File Search** (`Ctrl+K`). Folders that need administrator or sudo access are skipped by default; press **Add privileged routes** to authorize one elevation and index those too. The compact encrypted cache (keyed by roots, system-folder scope, and excludes) loads immediately without rescanning, and the index updates live as files are created, renamed, removed, or `.gitignore`/`.runeignore` rules change; **Refresh file index** forces a full rescan. Open the dedicated **Files** view from **Tools & Views** or by typing `f ` (showing a `Files [f]` header pill), or type `f <query>` directly; Files waits for a query before listing, ranks path-aware with recently opened and recently modified files boosted and app/game/SDK/cache assets demoted, and shows debounced theme-coloured loading/searching pills in the header.
- **Lightweight while hidden** - Runecall starts without a window, releases its window, graphics resources, and decoded image and icon caches when hidden, and trims idle memory so it stays out of the way in the background.
- **Automatic updates** - On by default for installed builds. Checks GitHub Releases in the background on launch, from Settings, or with `update` / `updates` / `check for updates` in search, verifies the signed manifest and platform asset with Minisign plus SHA-256, installs it, relaunches, and after relaunch reports the version it updated to. A manual check also updates verified Marketplace plugins with unchanged permissions even when automatic plugin updates are off; permission increases always require review. If an install is already running, the registry check still runs and any authorized plugin update waits in the existing install queue. Its in-progress Marketplace notice clears when the check and queued updates finish; unrelated successful installs do not overwrite it. A later check retires the previous manual terminal notice only if it is still displayed, preserving newer unrelated notices. Type `windows update` for OS updates instead. Windows uses the NSIS installer; Linux uses the release `.tar.gz` when installed under your home directory.
- **Patch notes on update** - The first time you open Runecall after an update, a concise What's new dialogue shows the latest changes. Reopen current and past notes from **What's new** in Settings, or type `patch notes` / `what's new` / `changelog` / `release notes` in search.
- **Path browsing, previews & file manager** - Type an explicit path like `~/Downloads` (Windows `C:\` and `C:/dev` work too) to browse folders directly without using the background index. Enter or Ctrl+Tab drills into folders (Ctrl+Shift+Tab goes to the parent), Alt+Up goes to the parent, Alt+Left/Right walks path history, and selecting files or folders shows a bounded preview (text, images, folder counts) with the Action Drawer overlaid when opened. Press `Ctrl+Enter` (or choose **Open Preview** in the Action Panel) to read log and text files in a detached borderless preview window with metadata, monospaced content, arrow/PageUp/PageDown scrolling, `Ctrl+Y` line-wrap toggle, and `Space`/`Esc` to close. Ctrl+Space multi-selects rows for batch copy/cut/move/recycle; drag one row, the checked batch, or the preview pane out into Explorer, the desktop, or a browser as a copy. Copy files inside Runecall and paste them into another folder with Ctrl+Shift+V (or **Paste Files Here**), create folders/files inline with Ctrl+Shift+N / Ctrl+Alt+N, rename, move, or move to the Bin (Recycle Bin on Windows).
- **Window switcher & snapping** - Switch open windows or snap/tile them (Left/Right/Top/Bottom halves, Top Left/Right and Bottom Left/Right quarters, Maximise, Centre, Next/Previous Display, and Always on Top on Windows and X11).
- **Aliases, snippets & quicklinks** - View keywords (`app `, `cb `, `f `, `win `, `em `/`emojis `, `sys `, `cmd `) open full first-class views, root filters (`snip `) narrow searches, and custom aliases (which keep their Top ranking through prefixes and close typos, with one-character partials requiring a relevant target field, but not multi-token or unrelated queries), plugin view keywords such as Spotify's `sp` (which keep their Top ranking through intermediate prefixes and close typos, while exact bare keywords and full-name searches keep their existing placement), reusable text snippets, a full **Emoji** picker (`em ` or the dashboard row) with the complete Unicode Emoji 18.0 catalogue, categories, pinned favourites, skin tones, and grid search, and multi-argument quicklinks with inline Tab-navigable argument pills. Emoji are rendered with a bundled Noto Color Emoji 18.0 font on both Windows and Linux.
- **Script commands** - Run shell scripts with inline arguments, either silently, with a completion HUD toast, or in a scrollable output view with copy, cancel, and rerun controls.
- **Custom global hotkeys** - Assign a global shortcut to any installed app from **Settings -> Applications**, any command, quicklink, snippet, plugin command, or Tools & Views shortcut from **Settings -> Hotkeys** (or `hotkey = "..."` on entries in `commands.toml`), alongside Toggle Runecall and Clipboard History. Duplicate or unavailable chords are rejected with a clear message, and type `hotkeys` to jump straight to the Hotkeys section.
- **Discoverable Help & Guide** - Type `help`, `?`, `guide`, `docs`, `documentation`, `manual`, `tutorial`, `shortcuts`, or `how to` to open the in-app Guide above other results.
- **Rich clipboard transforms** - Besides case, JSON, URL, Base64, hash, JWT, sort, and dedupe transforms, the Action Panel adds HTML entity encode/decode, slugify, reverse lines, number lines, remove blank lines, and extract URLs or emails when relevant.
- **UI-first Settings window** - **Ctrl+,**, the header cog, or the tray icon opens a standalone Settings window with a spacious Raycast-style sidebar, section icons, grouped cards, inset separators, and an aggressively rounded frameless card matching the launcher's 28 pt continuous corners. The custom frame keeps native resize edges, Aero Snap, and Alt+Space while drawing its own close control. The window always opens centered on the same monitor as Runecall, remembers its size, shares the active theme, hides the launcher while open, and lets the hotkey summon the launcher over it. Configure hotkeys (live rebinding, no restart), start on sign-in, appearance, evaluation options, and aliases without touching text files. **Applications** lists installed apps with search, alias, global hotkey, and show-in-search controls. **Files** controls file search, **Include system and app folders**, whole-drive and per-drive indexing, built-in and custom specific folders, excluded folders, **Refresh file index**, privileged routes, and live indexing progress, and **Commands & Snippets** manages custom commands, quicklinks, and snippets, and **Plugins** manages installed plugins with expandable cards plus a Marketplace browser with permission review and SHA-256 verified installs and updates. Closing Settings or pressing **Esc** summons and focuses Runecall, while **Esc** first unwinds any open form or dialog.
- **Appearance & first-run onboarding** - **Settings -> Appearance** (or type `appearance` / `theme`) switches between full themes: Warm Carbon, Paper (light), Blush (light pink), Frutiger Aero (animated water, bubbles, skyline, and grass), Ocean, Violet, Rose, Forest, and OLED (pure black), plus Windows Acrylic and type-on-select panel opacity and font scale percentage fields with a Defaults button. An eight-slide animated tour (including the Actions button walkthrough and the plugins hotkey slide) appears once per onboarding version, so fresh installs and upgrades from older tours see it once until dismissed, with a live hotkey test, progress dots, Back/Skip/Next controls, and reduced-motion fallbacks; hiding the launcher resumes the tour at the same slide until it is explicitly dismissed, and it can be replayed anytime from **Settings -> Guide**.

## Themes

Nine full themes change the whole palette. Type `appearance` or `theme`, or press `Ctrl+,`, to switch. Previews below show Paper, Blush, Frutiger Aero, Ocean, Forest, Rose, and OLED; Warm Carbon is shown above, and Violet is also available.

<p align="center">
  <img src="docs/images/theme-paper.png" width="49%" alt="Paper light theme" />
  <img src="docs/images/theme-blush.png" width="49%" alt="Blush light pink theme" />
</p>
<p align="center">
  <img src="docs/images/theme-aero.png" width="49%" alt="Frutiger Aero animated water theme" />
  <img src="docs/images/theme-ocean.png" width="49%" alt="Ocean deep navy theme" />
</p>
<p align="center">
  <img src="docs/images/theme-forest.png" width="49%" alt="Forest deep green theme" />
  <img src="docs/images/theme-rose.png" width="49%" alt="Rose theme" />
</p>
<p align="center">
  <img src="docs/images/theme-oled.png" width="49%" alt="OLED pure black theme" />
</p>

## Quick Start

**Requirements:**
- **Windows:** Windows 10 or 11 (x64/ARM64). Building from source needs stable Rust with the MSVC toolchain.
- **Linux:** Hyprland, Sway, or X11 for full feature parity; GNOME/KDE Plasma Wayland has partial support. Building from source needs stable Rust (edition 2024).
  - **Full parity:** Hyprland, Sway, and X11 (with `wmctrl`/`xdotool`). Snapped windows are placed as floating windows.
  - **Partial Wayland (GNOME/KDE Plasma):** app launching, evaluation, clipboard history, clipboard-image OCR, audio, media, system actions, Text from Screen, and colour picking work. Text from Screen and colour picking use the desktop's own `xdg-desktop-portal` dialogs. Window switching/snapping, foreground focus restore, and clipboard source-app filtering need a compositor-specific backend and are unavailable without one.
  - Desktop launcher files live in `packaging/linux/`.

#### Linux dependencies

Cargo downloads and compiles all Rust crates automatically, but system build libraries and optional runtime helpers must be installed with your package manager. Missing optional helpers do not stop Runecall from running; explicit helper failures open a dialog listing the missing tools with a copyable install command for pacman, apt or dnf, while auto-paste falls back to a clipboard HUD hint. Background clipboard-image OCR and other background polling stay silent when a helper is missing.

**Arch / CachyOS:**

```sh
# Build libraries
sudo pacman -S --needed wayland libxkbcommon fontconfig dbus pkgconf

# Shared runtime helpers
sudo pacman -S --needed dbus tesseract tesseract-data-eng libpulse wireplumber playerctl \
  brightnessctl ddcutil librsvg imagemagick glib2 curl libsecret

# Wayland-only helpers (install hyprpicker too on Hyprland)
sudo pacman -S --needed wl-clipboard grim slurp wtype

# X11-only helpers
sudo pacman -S --needed xclip maim xcolor grabc wmctrl xdotool
```

**Debian / Ubuntu:**

```sh
# Build libraries
sudo apt install libwayland-dev libxkbcommon-dev libfontconfig1-dev libdbus-1-dev pkg-config

# Shared runtime helpers
sudo apt install libdbus-1-3 tesseract-ocr tesseract-ocr-eng pulseaudio-utils wireplumber \
  playerctl brightnessctl ddcutil librsvg2-bin imagemagick libglib2.0-bin curl libsecret-tools

# Wayland-only helpers (install hyprpicker if packaged on Hyprland)
sudo apt install wl-clipboard grim slurp wtype

# X11-only helpers (install xcolor or grabc if packaged)
sudo apt install xclip maim wmctrl xdotool
```

**Fedora:**

```sh
# Build libraries
sudo dnf install wayland-devel libxkbcommon-devel fontconfig-devel dbus-devel pkgconf-pkg-config

# Shared runtime helpers
sudo dnf install dbus-libs tesseract tesseract-langpack-eng pulseaudio-utils wireplumber \
  playerctl brightnessctl ddcutil librsvg2-tools ImageMagick glib2 curl libsecret

# Wayland-only helpers (install hyprpicker if packaged on Hyprland)
sudo dnf install wl-clipboard grim slurp wtype

# X11-only helpers (install xcolor or grabc if packaged)
sudo dnf install xclip maim wmctrl xdotool
```

| Feature | Wayland | X11 |
|---|---|---|
| Clipboard history & copy | `wl-clipboard` (`wl-copy`/`wl-paste`) | `xclip` (or `xsel`) |
| Text from Screen (OCR) | Hyprland/Sway: `grim` + `slurp` + `tesseract` (+ language data); GNOME/KDE: desktop portal + `tesseract`; optional `hyprpicker` for screen freeze | `maim` + `tesseract` (+ language data) |
| Colour picker / eyedropper | Hyprland: `hyprpicker` or `grim` + `slurp`; Sway: `grim` + `slurp`; GNOME/KDE: desktop portal | `xcolor` (or `grabc`) |
| Auto-paste | `wtype` (or `ydotool` / `hyprctl`) | `xdotool` |
| Window switching & snapping | `hyprctl` (Hyprland) / `swaymsg` (Sway) | `wmctrl` / `xdotool` |
| Audio devices & volume | `pactl` (full) or `wpctl` fallback | `pactl` (full) or `wpctl` fallback |
| Media (Now Playing) | `playerctl` | `playerctl` |
| Display brightness | `brightnessctl` / `ddcutil` | `brightnessctl` / `ddcutil` |
| SVG icons & non-PNG previews | `rsvg-convert`, `magick` (ImageMagick) | `rsvg-convert`, `magick` (ImageMagick) |
| Encryption at rest | `secret-tool` (`0600` keyfile fallback) | `secret-tool` (`0600` keyfile fallback) |
| Live eval, trash & keep awake | `curl`, `gio` (or `trash-put`), `systemd-inhibit` | `curl`, `gio` (or `trash-put`), `systemd-inhibit` |

Text from Screen and colour picking use a wlroots-style capture stack (`grim` + `slurp`, or `hyprpicker` on Hyprland) on Hyprland/Sway, the desktop's own `xdg-desktop-portal` capture and colour-picker dialogs on GNOME/KDE Wayland, and `maim`/`xcolor` on X11. OCR needs `tesseract` and its language data on every Linux desktop. The prebuilt binary also needs the libdbus runtime library (`dbus` on Arch, `libdbus-1-3` on Debian/Ubuntu, `dbus-libs` on Fedora); the installer includes it. Linux auto-updates require `curl` and a user-owned install from the release `.tar.gz`.

**Install a release build:**
- **Windows:** download `Runecall_<version>_x64-setup.exe` (or `arm64`) from GitHub Releases and run it.
- **Linux:** download `Runecall_<version>_linux-x86_64.tar.gz` (or `aarch64`), extract it, and run `./install.sh`. This installs the prebuilt binary to `~/.local/bin/runecall`, the desktop entry to `~/.local/share/applications/runecall.desktop`, and the SVG icon to `~/.local/share/icons/hicolor/scalable/apps/runecall.svg`. Use `./install.sh --uninstall` to remove them while keeping your config and data. By default `install.sh` installs the optional runtime helpers with pacman, apt or dnf (and build libraries when building from source); pass `--skip-deps` (or `--no-deps`) to install only Runecall without touching system packages, `--deps-only` to install dependencies only, `--wayland`/`--x11` to choose session-specific helpers explicitly, or `--bin-dir DIR` to install elsewhere. Run from a source checkout with no prebuilt binary, `install.sh` builds with Cargo first.

**Run from source:**

```sh
cargo run --release
```

On Windows, press **Alt+Space** to open Runecall, or click its icon in the system tray. On Linux, press **Alt+Space** on Hyprland/Sway/X11, or bind a compositor key to Runecall's Vicinae-style CLI commands:

```sh
runecall toggle     # Open or hide the launcher
runecall open       # Show the launcher (or focus the query)
runecall close      # Hide the launcher
runecall clipboard  # Toggle directly into Clipboard History
runecall emoji      # Toggle directly into the Emoji picker
runecall state      # Print "open" or "closed"
runecall quit       # Stop the running daemon
```

## Everyday Shortcuts

| Shortcut | Action |
|---|---|
| `Alt+Space` | Open or hide Runecall (customisable in Settings) |
| `↑` / `↓` | Move selection in results, between Settings sidebar sections, in sub-views, and in menus |
| `←` / `→` | Move between horizontal controls; in Settings, Right enters the active section body |
| `Enter` | Open a result, or activate the focused Settings, sub-view, or dialogue control |
| `Alt+1` .. `Alt+9` | Open the 1st to 9th result directly using the badges shown on the result rows |
| `Space` | Toggle or activate the focused Settings, sub-view, or dialogue control |
| `Esc` | Go back one step: close a Settings form/dialog/window, close a modal or sub-view, return from a view to the empty dashboard, clear the query, or hide |
| `app ` / `cb ` / `win ` / `em ` or `emojis ` / `sys ` / `cmd ` | Open Applications, Clipboard History, Switch Windows, Emoji & Symbols, System & Controls, or Commands & Snippets. The keyword plus Space opens the view with any remaining text as its filter; Enter on a bare keyword opens it too |
| `Ctrl+,` | Open or focus the standalone Settings window |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | Cycle Settings sidebar sections from anywhere in the Settings window; while browsing a path, open the highlighted folder / go to the parent folder |
| `Ctrl+Enter` | Copy clipboard item, or paste an evaluation result into your active app |
| `Tab` / `Shift+Tab` | Cycle controls in Settings, sub-views, and dialogues, or move between quicklink/script arguments when one is active. The launcher no longer binds Tab to scope switching, and Alt+1-9 activates numbered results instead of switching views |
| `Alt+Up` | Go to the parent folder while browsing a path |
| `Alt+Up` / `Alt+Down` | Jump to the previous / next result section (for example Runecall Commands -> Search & Run -> Clipboard), wrapping at the ends; outside path browsing |
| `Alt+Left` / `Alt+Right` | Go back / forward through path history |
| `Ctrl+Space` | Toggle multi-select while browsing a path |
| `Ctrl+Shift+N` / `Ctrl+Alt+N` | Create a new folder / new file in the current path |
| `Ctrl+Shift+V` | Paste copied or cut files into the current folder |
| `→` / `Ctrl+K` | Open the Action Drawer (type to filter; pin, transform, copy path, reveal, swap units…) |
| Right-click | Open a floating context menu at the cursor with the exact same actions as the Action Drawer |
| `←` / `Esc` | Close the Action Drawer back to the query, or go back one step |
| `Ctrl+T` | Filter clipboard history by type (All, Text, URL, Colour, Image, Files) |
| `Ctrl+/` | Open the in-app Guide |

## Quick Examples

Try typing any of these directly into Runecall:

| Type | What you get |
|---|---|
| `wea` | Local live weather + `weather <city>` right below |
| `40 usd` | Converted into your local currency |
| `10ft in m` | `3.048 m` (with `Swap Units` in the Action Panel) |
| `contrast #fff on #12F999` | Exact WCAG 2.1 ratio + `AAA`/`AA`/`Fail` badge |
| `tod` | Today's date + `tomorrow` and `days until <date>` |
| `time minnesota` / `time at london` | Current time for a city, US state, Canadian province, or country |
| `3pm to minnesota` | Convert a local time to another location's timezone (`3pm london to minnesota` works too) |
| `timer 15m tea` | Start a named countdown; `stopwatch` and `pomodoro 25/5` work the same way |
| `brightness` / `brightness 50` | Show or set the display under the pointer; `brightness up` / `brightness down` adjust by 10% |
| `volume` / `volume 30` | Show or set the default output volume; `volume up` / `volume down` / `volume mute` / `volume unmute` also work |
| `output devices` / `input devices` | List active playback or recording endpoints; Enter or **Set as Default** switches the default device |
| `now playing` | Show the active media session; Enter toggles play/pause and the Action Panel offers Next/Previous/Copy Info |
| `sunrise` / `sunset Tokyo` / `golden hour Lisbon` | Local or city sunrise and sunset times plus morning and evening golden hour windows |
| `aqi` / `uv Lisbon` | Current US AQI with category, PM2.5 and EU AQI, or UV index with severity category |
| `next bank holiday` / `holidays Japan` | Next public holiday for your locale country, or the next public holiday in a named country |
| `dns github.com` / `mx example.com` | Keyless DNS A or MX lookup (`dns aaaa`, `dns txt …`, `ns example.com`, etc.) |
| `media play` / `media pause` / `media next` / `media previous` | Control the active media app (`play/pause`, `next track`, and `skip previous` also work; bare `pause` still pauses clipboard history) |
| `text from screen` / `text in screenshot` / `copy text in screen` (also `screenshot text`, `screenshot to text`, `ocr`) | Capture text from the screen with the region selector (or the GNOME/KDE portal dialog) and read it into a copyable **Text from Screen** view |
| `eyedropper` / `pick colour` / `pick a colour` | Pick a pixel from the desktop and open it as a `#rrggbb` colour card (`pick color`, `pick a color`, `color picker`, `colour picker`, `color pick`, and `colour pick` also work) |
| `gen` | List every generator: UUID, password, lorem, hash, cron, and CIDR |
| `uuid` / `password 24` | Copy a fresh UUID or strong random password (Regenerate in the Action Panel) |
| `hash sha256 hello` / `192.168.1.10/24` | Hash text or inspect an IPv4 CIDR block |
| `base64 hello` / `jwt <token>` / `unicode snowman` / `roman MCMXCIV` | Developer one-liners for Base64, URL, JWT, JSON, Unicode, and Roman numerals |
| `battery` / `disk` / `uptime` / `local ip` | System status cards; `disk` lists every local drive with free and total space |
| `snap top left` / `always on top` | Tile the active window to a corner quarter, or toggle topmost |
| `update` / `check for updates` | Check Runecall and verified Marketplace plugins for updates (new plugin permissions always require review) |
| `windows update` | Open Windows Update (or System Updates on Linux), separately from Runecall updates |
| `help` / `?` / `guide` / `hotkeys` / `patch notes` | Open the Guide or Hotkeys section in the Settings window, or open the Patch notes modal directly |
| `my` / `my ip` | Typing `my` surfaces **My IP** above clipboard; Enter starts the keyless live public IP lookup |
| `em rocket` | Full emoji & symbol picker, searchable and copy-to-clipboard |
| `f report` | Open the Files view filtered to indexed files (built-in user folders and custom folders by default, or enabled drives) |
| `app code` | Open Applications filtered to matching apps |
| `cb ` / `win ` / `sys ` | Open Clipboard History, Switch Windows, or System & Controls with every system command listed |
| `C:\` or `C:/dev` | Browse a folder directly; drill in, go back/forward, multi-select, copy/paste, or create folders/files |
| `=` | Explicit calculator mode (or recent evaluation history when empty) |

## Documentation

For configuration schemas (`config.toml`, `commands.toml`), data locations, clipboard privacy details, architecture, development tooling, testing, and known limitations, see the **[Runecall documentation](https://lymbery.dev/projects/runecall/docs)**.

## Licence

MIT licence - see [LICENSE](LICENSE). Built with [Rune](https://github.com/anomalyco/rune) (© Anomaly, MIT). Bundled Noto Color Emoji font is licensed under SIL Open Font License 1.1 (see `data/fonts/LICENSE-Noto-Emoji.txt`).
