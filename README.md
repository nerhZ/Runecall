# Runecall

A fast, keyboard-first command palette for Windows - launch apps, switch and snap windows, search clipboard history, convert currencies, check the weather, and run instant calculations from one frosted dark overlay.

Press **Alt+Space** anywhere to call it up, get your answer, and get straight back to what you were doing.

<p align="center">
  <img src="docs/images/default.png" width="49%" alt="Runecall default view" />
  <img src="docs/images/search.png" width="49%" alt="Fuzzy app search" />
</p>
<p align="center">
  <img src="docs/images/clipboard.png" width="49%" alt="Clipboard split preview" />
  <img src="docs/images/calc.png" width="49%" alt="Instant unit conversion card" />
</p>
<p align="center">
  <img src="docs/images/action-panel.png" width="49%" alt="Contextual Action Panel" />
  <img src="docs/images/settings.png" width="49%" alt="Tabbed Settings view" />
</p>

## Highlights

- **Clean app launcher** - Fuzzy-searches installed and packaged apps while hiding noisy Start Menu clutter (uninstallers, docs, VS command prompts, dead shortcuts) until you specifically search for them. Application Action Panels add **Uninstall…** with confirmation: classic apps launch their matched registered uninstaller, and packaged apps are removed directly.
- **Unified instant evaluation** - One live engine with syntax highlighting right in the search bar, 90-day history, and Windows-locale defaults:
  - **Math:** `52% of 900`, `20% off 80`, `square root of 625`, `3.14159 to nearest hundredth`, `255 to hex`, trig (`sin`, `cot`, `asin`, `sinh`…)
  - **Units, CSS & print:** `10 km to mi`, `23C to F`, `2rem in px`, `2 inches in px at 72 ppi`
  - **Currency & crypto:** `100 usd in gbp`, `USD1K`, `5 btc in gbp`, `8 dollars/hour in gbp`, or just `40 usd` to convert into your local currency
  - **Dates & time zones:** `tod`, `now`, `time in São Paulo`, `time in JFK`, `5pm ldn in sf`, `days until 31 Mar`, `145 mins to timespan`, `workhours in 2026`
  - **Colours & WCAG contrast:** `#ff6363`, `purple`, `yellow green` / `yellowgreen`, `oklch(0.7 0.15 20)`, `contrast #fff on #12F999`; run `show colours` or `all colours` to browse every CSS named colour with swatches, arrow-key selection, and Enter or click to copy hex
  - **Developer generators:** type `gen` to list every generator, or run `uuid` / `uuid v7`, `password 24`, `lorem 3`, `hash sha256 ...`, `hash md5 ...`, `cron "*/15 * * * *"`, and IPv4 CIDR math (`192.168.1.10/24`)
  - **Live weather, travel & public IP (no API keys):** `wea` / `weather`, `weather in Tokyo`, `drive from Bristol to Bath`, `my ip`
- **Timers, stopwatch & Pomodoro** - `timer 15m tea`, `stopwatch`, and `pomodoro 25/5` run in the background with live countdown rows, Pause/Reset/Cancel panel controls, completion notifications, and encrypted persistence.
- **Display brightness** - Type `bright` or `brightness` to see the current level, then use `brightness 50`, `brightness up`, `brightness down`, or Action Panel controls (+10%, -10%, 100%, 50%). Unsupported external or virtual displays show a clear message with an **Open Display Settings** action.
- **Audio devices & volume** - `output devices` and `input devices` list active endpoints and switch the default on Enter; `volume` / `volume 30` / `volume up` / `volume down` / `volume mute` control the default output, with Action Panel controls for +/-10%, mute, 100%, 50%, and jumping straight to the device lists.
- **Now Playing & media controls** - `now playing` shows the active Windows media session with live title, artist, album, app, and playback state; Enter toggles play/pause, and the Action Panel adds **Next Track**, **Previous Track**, and **Copy Track Info**. Explicit commands use `media play`, `media pause`, `media next`, and `media previous` (unambiguous phrases such as `play/pause`, `next track`, and `skip previous` also work); bare `pause` stays the clipboard-history toggle.
- **Text from Screen** - Type `text from screen`, `text in screenshot`, `copy text in screen`, `screenshot text`, or `ocr` to hide Runecall, freeze the screen, and drag a rectangle over the text you want (Esc or right-click cancels). `from`, `in`, and `on` all work, including phrases like `grab text in screenshot` and `screenshot to text`. Text from just that region is read locally into a scrollable view with **Copy Text**, **Retry**, empty-text handling, and clear errors when text recognition is unavailable. Enter copies and closes Runecall; Ctrl+Enter (or **Copy Text**) copies and keeps the view open.
- **Colour finder / eyedropper** - Type `eyedropper`, `pick colour`, `pick a colour`, or `colour picker` to freeze the full desktop with a crosshair cursor; left-click picks the pixel as `#rrggbb` and opens the existing colour card with conversions and contrast suggestions. American spellings (`pick color`, `pick a color`, and `color picker`) trigger the same search. Escape or right-click cancels cleanly.
- **Named notes scratchpad** - The **Notes** tab after Files (`Alt+8`) lists and searches notes; press Enter to open the split-pane editor. You can also type `note`, `notes`, or `scratchpad`, with `Ctrl+N` new, `Ctrl+Del` delete, `Alt+Up/Down` switch, autosave, and DPAPI-encrypted local storage.
- **Discoverable commands** - Partial queries surface the closest built-in command above clipboard results: `my` shows **My IP**, `tim` shows **Timer**, `stopw` shows **Stopwatch**, `pomo` shows **Pomodoro**, `bright` shows Brightness, `outp` / `inpu` / `volu` show the audio commands, `now p` shows **Now Playing**, `nex` / `previ` show **Next Track** / **Previous Track**, `screen o` or `screenshot` shows **Text from Screen**, `eyed` shows **Pick Colour**, `hib` shows Hibernate, and more. `Alt+Up` / `Alt+Down` jump between result sections and the footer shows `Alt+↑↓ Section` when applicable.
- **Power extras** - Keep Awake (Caffeine), Hibernate, and Sign Out join the System scope, with confirmations for destructive actions.
- **Persistent Action Panel** - Contextual actions stay visible beside results and the clipboard preview. Press `→` or `Ctrl+K` to focus it, type to filter, and `←` / `Esc` to return to the list.
- **Clipboard history** - Captures text, links, colours, screenshots, and copied files (`CF_HDROP`) in a DPAPI-encrypted store with a split preview and **Text from copied images** (toggle in Settings -> General): copied screenshots show their text under **TEXT FROM IMAGE** with line breaks preserved, become searchable, and expose **Copy Text from Image** via `Ctrl+Shift+Enter`. Includes type filters (`Ctrl+T`), quick transforms (case styles, JSON, URL, Base64, hashes, JWT, sort/dedupe lines), **Save as Snippet**, and privacy exclusions.
- **Automatic file search** - Desktop, Documents, and Downloads are indexed automatically in the background, with an on-disk cache for instant startup and live incremental updates as files are created, renamed, or removed. Search with `f ` or `file ` (type bare `f` for a hint); images, documents, and code rank ahead of generated blobs, and every indexed file stays searchable. Add extra folders or toggle indexing in Settings.
- **Lightweight while hidden** - Runecall starts without a window, releases its window, graphics resources, and decoded image and icon caches when hidden, and trims idle memory so it stays out of the way in the background.
- **Automatic updates** - Checks GitHub Releases in the background on launch (or from Settings), shows HUD toasts while checking, installing the new version, and after relaunch reports the version it updated to.
- **Patch notes on update** - The first time you open Runecall after an update, a concise What's new dialog shows the latest changes. Reopen current and past notes anytime from **Patch notes** in Settings.
- **Path browsing, previews & file manager** - Type an explicit path like `C:\` or `~/Downloads` (forward slashes like `C:/dev` work too) to browse folders directly without using the background index. Enter/Tab drills into folders, Alt+Up goes to the parent, Alt+Left/Right walks path history, and selecting files or folders shows a bounded preview (text, images, folder counts) beside the Action Panel. Ctrl+Space multi-selects rows for batch copy/cut/move/recycle; copy files inside Runecall and paste them into another folder with Ctrl+Shift+V (or **Paste Files Here**), create folders/files inline with Ctrl+Shift+N / Ctrl+Alt+N, rename, move, or move to the Recycle Bin.
- **Window switcher & snapping** - Switch open windows or snap/tile them (Left/Right/Top/Bottom, Maximise, Centre, Next/Previous Display).
- **Aliases, snippets & quicklinks** - Short built-in section prefixes (`app `, `win `, `cb `, `cmd `, `sys `, `f `) plus custom aliases, reusable text snippets, emoji picker (`em `), and multi-argument quicklinks with inline Tab-navigable argument pills.
- **Script commands** - Run PowerShell/command scripts with inline arguments, either silently, with a completion HUD toast, or in a scrollable output view with copy, cancel, and rerun controls.
- **UI-first Settings** - Configure hotkeys (live rebinding, no restart), Start with Windows, evaluation options, custom commands, snippets, file search folders and toggle, and aliases directly inside the app (**Alt+S** / **Ctrl+,** or the header cog).

## Quick Start

**Requirements:**
- **Windows:** Windows 10 or 11 (x64/ARM64), stable Rust with the MSVC toolchain.
- **Linux:** Stable Rust (edition 2024).
  - **Full parity:** Hyprland, Sway, and X11 (with `wmctrl`/`xdotool`).
  - **Partial Wayland (GNOME/KDE Plasma):** app launching, evaluation, clipboard history, OCR, and system actions work, but window switching/snapping, foreground focus restore, and clipboard source-app filtering are unavailable without a compositor-specific window protocol.

#### Linux dependencies

**Automatic installer (Linux):**

Run the installer script to install system build libraries and optional runtime helpers (auto-detecting Arch/CachyOS, Debian/Ubuntu, or Fedora), build the release binary, and install the `.desktop` entry and icon per-user:

```sh
./packaging/linux/install.sh              # Install dependencies, build release binary, install .desktop entry
./packaging/linux/install.sh --deps-only  # Install system dependencies only
./packaging/linux/install.sh --skip-deps  # Build and install without touching system packages
./packaging/linux/install.sh --uninstall  # Remove binary, .desktop entry, icon, and autostart entry
```

Pass `--x11` or `--wayland` to choose runtime helpers explicitly (auto-detected from your session by default), and `-y` / `--yes` to skip package-manager prompts.

**Manual installation:**

Cargo downloads and compiles all Rust crates automatically, but system build libraries and optional runtime helpers must be installed with your package manager. Missing optional helpers do not stop Runecall from running; the affected feature reports which tool to install.

**Arch / CachyOS:**

```sh
# Build libraries
sudo pacman -S wayland libxkbcommon fontconfig dbus pkgconf

# Recommended runtime helpers (Wayland)
sudo pacman -S wl-clipboard grim slurp hyprpicker tesseract tesseract-data-eng \
  libpulse wireplumber playerctl brightnessctl ddcutil wtype \
  librsvg imagemagick glib2 curl libsecret

# Extra helpers if running on X11
sudo pacman -S xclip maim xcolor wmctrl xdotool
```

**Debian / Ubuntu:**

```sh
# Build libraries
sudo apt install libwayland-dev libxkbcommon-dev libfontconfig1-dev libdbus-1-dev pkg-config

# Recommended runtime helpers (Wayland)
sudo apt install wl-clipboard grim slurp tesseract-ocr tesseract-ocr-eng \
  pulseaudio-utils wireplumber playerctl brightnessctl ddcutil wtype \
  librsvg2-bin imagemagick libglib2.0-bin curl libsecret-tools

# Extra helpers if running on X11 (or Hyprland: install hyprpicker if packaged)
sudo apt install xclip maim wmctrl xdotool
```

**Fedora:**

```sh
# Build libraries
sudo dnf install wayland-devel libxkbcommon-devel fontconfig-devel dbus-devel pkgconf-pkg-config

# Recommended runtime helpers (Wayland)
sudo dnf install wl-clipboard grim slurp tesseract tesseract-langpack-eng \
  pulseaudio-utils wireplumber playerctl brightnessctl ddcutil wtype \
  librsvg2-tools ImageMagick glib2 curl libsecret

# Extra helpers if running on X11 (or Hyprland: install hyprpicker if packaged)
sudo dnf install xclip maim wmctrl xdotool
```

| Feature | Wayland | X11 |
|---|---|---|
| Clipboard history & copy | `wl-clipboard` (`wl-copy`/`wl-paste`) | `xclip` (or `xsel`) |
| Text from Screen (OCR) | `grim` + `slurp` + `tesseract` (+ language data) | `maim` + `tesseract` |
| Colour picker / eyedropper | `hyprpicker` (Hyprland) or `grim` + `slurp` | `xcolor` (or `grabc`) |
| Auto-paste | `wtype` (or `ydotool` / `hyprctl`) | `xdotool` |
| Window switching & snapping | `hyprctl` (Hyprland) / `swaymsg` (Sway) | `wmctrl` / `xdotool` |
| Audio devices & volume | `pactl` (full) or `wpctl` fallback | `pactl` (full) or `wpctl` fallback |
| Media (Now Playing) | `playerctl` | `playerctl` |
| Display brightness | `brightnessctl` / `ddcutil` | `brightnessctl` / `ddcutil` |
| SVG icons & non-PNG previews | `rsvg-convert`, `magick` (ImageMagick) | `rsvg-convert`, `magick` (ImageMagick) |
| Encryption at rest | `secret-tool` (`0600` keyfile fallback) | `secret-tool` (`0600` keyfile fallback) |
| Live eval, trash & keep awake | `curl`, `gio` (or `trash-put`), `systemd-inhibit` | `curl`, `gio` (or `trash-put`), `systemd-inhibit` |

```sh
cargo run --release
```

On Windows, press **Alt+Space** to open Runecall, or click its icon in the system tray. On Wayland compositors such as Hyprland where apps cannot grab global shortcuts directly, bind compositor keys to Runecall's Vicinae-style CLI commands:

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
| `↑` / `↓` | Move selection |
| `Enter` | Open / switch / paste / copy the selected result |
| `Ctrl+Enter` | Copy clipboard item, or paste an evaluation result into your active app |
| `Tab` / `Shift+Tab` | Switch between **All**, **Windows**, **Clipboard**, **System**, **Commands**, **Emoji**, **Files**, and **Notes** (`Alt+1-8`); move between quicklink/script arguments when one is active; drill into a highlighted folder while browsing a path |
| `Alt+Up` | Go to the parent folder while browsing a path |
| `Alt+Up` / `Alt+Down` | Jump to the previous / next result section (for example Runecall Commands -> Search & Run -> Clipboard), wrapping at the ends; outside path browsing |
| `Alt+Left` / `Alt+Right` | Go back / forward through path history |
| `Ctrl+Space` | Toggle multi-select while browsing a path |
| `Ctrl+Shift+N` / `Ctrl+Alt+N` | Create a new folder / new file in the current path |
| `Ctrl+Shift+V` | Paste copied or cut files into the current folder |
| `→` / `Ctrl+K` | Focus the Action Panel (type to filter; pin, transform, copy path, reveal, swap units…) |
| `←` / `Esc` | Return from the Action Panel to results, or go back one step |
| `Ctrl+T` | Filter clipboard history by type (All, Text, URL, Colour, Image, Files) |
| `Alt+S` / `Ctrl+,` | Open Settings |
| `Ctrl+/` | Open the in-app Guide |
| `Esc` | Go back one step, clear query, or hide |

## Quick Examples

Try typing any of these directly into Runecall:

| Type | What you get |
|---|---|
| `wea` | Local live weather + `weather in <city>` right below |
| `40 usd` | Converted into your local currency |
| `10ft in m` | `3.048 m` (with `Swap Units` in the Action Panel) |
| `contrast #fff on #12F999` | Exact WCAG 2.1 ratio + `AAA`/`AA`/`Fail` badge |
| `tod` | Today's date + `tomorrow` and `days until <date>` |
| `timer 15m tea` | Start a named countdown; `stopwatch` and `pomodoro 25/5` work the same way |
| `brightness` / `brightness 50` | Show or set the display under the pointer; `brightness up` / `brightness down` adjust by 10% |
| `volume` / `volume 30` | Show or set the default output volume; `volume up` / `volume down` / `volume mute` / `volume unmute` also work |
| `output devices` / `input devices` | List active playback or recording endpoints; Enter or **Set as Default** switches the default device |
| `now playing` | Show the active media session; Enter toggles play/pause and the Action Panel offers Next/Previous/Copy Info |
| `media play` / `media pause` / `media next` / `media previous` | Control the active media app (`play/pause`, `next track`, and `skip previous` also work; bare `pause` still pauses clipboard history) |
| `text from screen` / `text in screenshot` / `copy text in screen` (also `screenshot text`, `screenshot to text`, `ocr`) | Drag a rectangular snip on the frozen screen and read its visible text into a copyable **Text from Screen** view |
| `eyedropper` / `pick colour` / `pick a colour` | Pick a pixel from the desktop and open it as a `#rrggbb` colour card (`pick color`, `pick a color`, `color picker`, `colour picker`, `color pick`, and `colour pick` also work) |
| `notes` | Open named scratchpad notes (also `note` or `scratchpad`, or the Notes tab after Files) |
| `gen` | List every generator: UUID, password, lorem, hash, cron, and CIDR |
| `uuid` / `password 24` | Copy a fresh UUID or strong random password (Regenerate in the Action Panel) |
| `hash sha256 hello` / `192.168.1.10/24` | Hash text or inspect an IPv4 CIDR block |
| `my` / `my ip` | Typing `my` surfaces **My IP** above clipboard; Enter starts the keyless live public IP lookup |
| `em rocket` | Emoji & symbol picker |
| `f report` | Search indexed files across Desktop, Documents, Downloads, and extra folders |
| `cb ` / `win ` / `sys ` | Jump straight to Clipboard, Open Windows, or System commands |
| `C:\` or `C:/dev` | Browse a folder directly; drill in, go back/forward, multi-select, copy/paste, or create folders/files |
| `=` | Explicit calculator mode (or recent evaluation history when empty) |

## Documentation

For configuration schemas (`config.toml`, `commands.toml`), data locations, clipboard privacy details, architecture, development tooling, testing, and known limitations, see **[DOCS.md](DOCS.md)**.

## Licence

MIT licence - see [LICENSE](LICENSE). Built with [Rune](https://github.com/anomalyco/rune) (© Anomaly, MIT).
