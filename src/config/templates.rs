#[cfg(not(target_os = "linux"))]
pub const DEFAULT_CONFIG_TEMPLATE: &str = r#"# Runecall settings.
# hotkey uses Rune shortcut syntax, for example:
#   "alt+space", "ctrl+alt+space", "ctrl+shift+k", "win+alt+k"
# Restart Runecall after changing either hotkey.
hotkey = "alt+space"

# Optional global hotkey that opens directly into Clipboard History (e.g. "ctrl+shift+v").
# Leave empty to disable.
clipboard_hotkey = ""

# Set to false to pause clipboard history recording. The built-in
# "Pause clipboard history" command and the tray toggle update this value.
clipboard_history = true

# Process names whose clipboard copies are never recorded (case-insensitive).
# clipboard_denylist = ["keepass", "1password", "bitwarden"]

# Start Menu noise (Help, Uninstall, ReadMe, Manual, URL-only bookmarks) stays out of
# default results unless explicitly searched. Set true to always include it.
include_start_menu_noise = false

# Background file search. Set to false to turn file search off.
# file_search = true

# Whole-drive indexing is off by default; set true to scan every enabled local drive.
# file_search_index_drives = false

# Drive roots turned off when whole-drive indexing is enabled.
# file_search_disabled_drives = ["D:/"]

# Index built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) and the folders below.
# file_search_specific_folders = true

# Optional folders used when specific-folder indexing is enabled.
# file_search_roots = ["C:/Users/you/projects"]

# Include OS, app, dependency, game library, and cache folders in file search.
# file_search_include_system = false

# Folder paths excluded from file search scanning and watching.
# file_search_excludes = ["C:/flutter", "C:/Users/you/curseforge"]

# Read searchable text from copied images locally (Windows text recognition).
# ocr_images = true

# Offer a web search row when local matches are weak.
web_fallback = true

# Offer a "run command" fallback row. Off by default so typing never executes implicitly.
run_command_fallback = false

# Hide Runecall automatically when another window takes focus.
# Defaults to false on Linux (focus-follows-mouse compositors) and true on Windows.
# close_on_focus_loss = true

# Set to true to turn off typing, list, and panel animations (animations are enabled by default).
reduced_motion = false

# Check GitHub Releases on startup and install newer releases automatically.
auto_update = true
# Automatically update verified Marketplace plugins on launch unless new permissions are requested.
# auto_update_plugins = true

# Theme: "warm" (Warm Carbon default), "paper" (light), "blush" (light pink), "aero" (Frutiger Aero animated water), "ocean", "violet", "rose", "forest", or "oled".
# theme = "warm"
# Panel background opacity percentage (60 to 100).
# panel_opacity = 92
# Global font scale percentage (80 to 140).
# font_scale = 100
# Use the Windows Acrylic popover material behind the panel and HUD (dark themes).
# acrylic_material = true
# Plugin Marketplace registry index URL (HTTPS).
# plugin_registry_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json"
"#;

#[cfg(target_os = "linux")]
pub const DEFAULT_CONFIG_TEMPLATE: &str = r#"# Runecall settings.
# hotkey uses Rune shortcut syntax, for example:
#   "super+space", "alt+space", "ctrl+alt+space", "ctrl+shift+k"
# On Hyprland and Sway, Runecall binds via compositor IPC; on other Wayland desktops
# you can also bind `runecall toggle` and `runecall clipboard` in your desktop settings.
hotkey = "alt+space"

# Optional global hotkey that opens directly into Clipboard History (e.g. "ctrl+shift+v").
# Leave empty to disable.
clipboard_hotkey = ""

# Set to false to pause clipboard history recording. The built-in
# "Pause clipboard history" command and the tray toggle update this value.
clipboard_history = true

# Window classes whose clipboard copies are never recorded (case-insensitive).
# clipboard_denylist = ["keepassxc", "1password", "bitwarden"]

# Hide noisy app entries (Help, Uninstall, docs) from default results unless searched.
include_start_menu_noise = false

# Background file search. Set to false to turn file search off.
# file_search = true

# Whole-drive indexing is off by default; set true to scan every enabled mounted root.
# file_search_index_drives = false

# Roots turned off when whole-drive indexing is enabled.
# file_search_disabled_drives = ["/mnt/data"]

# Index built-in user folders (Desktop, Documents, Downloads, Pictures, Videos, Music, OneDrive) and the folders below.
# file_search_specific_folders = true

# Optional folders used when specific-folder indexing is enabled.
# file_search_roots = ["/home/you/Projects"]

# Include OS, app, dependency, game library, and cache folders in file search.
# file_search_include_system = false

# Folder paths excluded from file search scanning and watching.
# file_search_excludes = ["/home/you/.cache"]

# Read searchable text from copied images locally (requires tesseract).
# ocr_images = true

# Offer a web search row when local matches are weak.
web_fallback = true

# Offer a "run command" fallback row. Off by default so typing never executes implicitly.
run_command_fallback = false

# Hide Runecall automatically when another window takes focus.
# Defaults to false on Linux (focus-follows-mouse compositors) and true on Windows.
# close_on_focus_loss = false

# Set to true to turn off typing, list, and panel animations (animations are enabled by default).
reduced_motion = false

# Check GitHub Releases on startup and install newer versions automatically.
auto_update = true

# Theme: "warm" (Warm Carbon default), "paper" (light), "blush" (light pink), "aero" (Frutiger Aero animated water), "ocean", "violet", "rose", "forest", or "oled".
# theme = "warm"
# Panel background opacity percentage (60 to 100).
# panel_opacity = 92
# Global font scale percentage (80 to 140).
# font_scale = 100
# Use the Windows Acrylic popover material behind the panel and HUD (dark themes).
# acrylic_material = true
# Plugin Marketplace registry index URL (HTTPS).
# plugin_registry_url = "https://raw.githubusercontent.com/nerhZ/Runecall-Plugins/main/index.json"
"#;

#[cfg(not(target_os = "linux"))]
pub const DEFAULT_COMMANDS_TEMPLATE: &str = r#"# Runecall custom launchers.
# Save this file, then choose "Reload commands & apps" (or reopen the overlay).
# Each command needs a unique-feeling `name` and one `action`; optional `hotkey = "ctrl+alt+g"`
# binds a global shortcut to any command, quicklink, or snippet (also editable in Settings -> Hotkeys).
#   { type = "url", url = "https://example.com" }
#   { type = "app", path = "C:/Windows/System32/notepad.exe", args = [] }
#   { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "C:/scripts/build.ps1"], cwd = "C:/dev/project" }
#
# Script actions can capture output with `output = "toast"` (HUD summary) or `output = "panel"`
# (scrollable in-app output view), and accept inline arguments with `pattern`:
#   { type = "script", program = "pwsh", args = ["-File", "deploy.ps1", "{env}"], pattern = "deploy {env}", output = "panel" }
#
# Examples (uncomment to use):
#
# [[commands]]
# name = "Open GitHub"
# subtitle = "Repositories and pull requests"
# keywords = ["git", "web"]
# action = { type = "url", url = "https://github.com" }
#
# [[commands]]
# name = "Deploy blog"
# subtitle = "Publish and purge cache"
# keywords = ["ship", "release"]
# action = { type = "script", program = "pwsh", args = ["-NoProfile", "-File", "C:/scripts/deploy.ps1"], cwd = "C:/dev/blog" }
#
# [[commands]]
# name = "Calculator"
# keywords = ["maths"]
# action = { type = "app", path = "C:/Windows/System32/calc.exe" }
#
# [[commands]]
# name = "GitHub Search"
# keywords = ["gh"]
# action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }
#
# Multi-argument quicklinks use named placeholders; Tab/Shift+Tab cycles arguments:
# action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }
#
# [[snippets]]
# name = "Today's date"
# keyword = ";date"
# text = "{date}"
#
# [[snippets]]
# name = "Email sign-off"
# keyword = ";sig"
# text = "Best,\nAlex{cursor}"
"#;

#[cfg(target_os = "linux")]
pub const DEFAULT_COMMANDS_TEMPLATE: &str = r#"# Runecall custom launchers.
# Save this file, then choose "Reload commands & apps" (or reopen the overlay).
# Each command needs a unique-feeling `name` and one `action`; optional `hotkey = "ctrl+alt+g"`
# binds a global shortcut to any command, quicklink, or snippet (also editable in Settings -> Hotkeys).
#   { type = "url", url = "https://example.com" }
#   { type = "app", path = "/usr/bin/kitty", args = [] }
#   { type = "script", program = "sh", args = ["/home/you/scripts/build.sh"], cwd = "/home/you/Projects/app" }
#
# Script actions can capture output with `output = "toast"` (HUD summary) or `output = "panel"`
# (scrollable in-app output view), and accept inline arguments with `pattern`:
#   { type = "script", program = "sh", args = ["deploy.sh", "{env}"], pattern = "deploy {env}", output = "panel" }
#
# Examples (uncomment to use):
#
# [[commands]]
# name = "Open GitHub"
# subtitle = "Repositories and pull requests"
# keywords = ["git", "web"]
# action = { type = "url", url = "https://github.com" }
#
# [[commands]]
# name = "Deploy blog"
# subtitle = "Publish and purge cache"
# keywords = ["ship", "release"]
# action = { type = "script", program = "sh", args = ["/home/you/scripts/deploy.sh"], cwd = "/home/you/blog" }
#
# [[commands]]
# name = "Calculator"
# keywords = ["maths"]
# action = { type = "app", path = "/usr/bin/gnome-calculator" }
#
# [[commands]]
# name = "GitHub Search"
# keywords = ["gh"]
# action = { type = "quicklink", pattern = "gh {query}", url = "https://github.com/search?q={query}" }
#
# Multi-argument quicklinks use named placeholders; Tab/Shift+Tab cycles arguments:
# action = { type = "quicklink", pattern = "ghrepo {owner} {repo} {query}", url = "https://github.com/{owner}/{repo}/search?q={query}" }
#
# [[snippets]]
# name = "Today's date"
# keyword = ";date"
# text = "{date}"
#
# [[snippets]]
# name = "Email sign-off"
# keyword = ";sig"
# text = "Best,\nAlex{cursor}"
"#;
