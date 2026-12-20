# Runecall Changelog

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
