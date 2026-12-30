# AGENTS.md - Runecall

Runecall is a keyboard-first Windows command overlay built with Rust (`edition = "2024"`) and [Rune](https://github.com/anomalyco/rune).

## Before Finishing Changes
- Run all checks and fix every issue:
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test --quiet`
  - Run tests on Linux if WSL is available:
    - Keep Windows builds native to Windows. Do not run Cargo or other I/O-intensive builds through WSL on Windows drives (`/mnt/c/...`); performance is poor.
    - Use a verified-identical temporary copy on the Linux filesystem (excluding `.git` and `target/`) and set `CARGO_TARGET_DIR` to a Linux-native cache. Remove the copy afterward.
    - Never move the actual checkout for convenience. Report when WSL tested a verified copy rather than the checkout directly.
- On Windows, stop any running `runecall.exe` before running `cargo build --release` (executable file lock).
- Never commit temporary scratch outputs in `target/`.

## Docs & Screenshots
- Keep `README.md` short, attractive, and user-focused, with feature screenshots and theme previews under `docs/images/`.
- Put technical details, config schemas, architecture notes, testing instructions, and limitations in `DOCS.md`. Update both when adding or changing user-visible features or config keys.
- When UI changes visibly, regenerate screenshots with the **debug** binary (release uses `windows_subsystem = "windows"`) after every round of changes, before reporting done:
  - Refresh the README screenshots in `docs\images\`: `powershell -NoProfile -ExecutionPolicy Bypass -File scripts\snapshots.ps1 -Readme -Build` (omit `-Build` if the debug binary is already current).
  - Single scene: `target\debug\runecall.exe --scene <name> --snap docs\images\<name>.png --size 960x608 --scale 2`
  - Full verification set (`target\snapshots`): `scripts\snapshots.ps1`. Scene names live in `scripts/snapshots.ps1` and `src/fixtures/`.
- README scene names are defined by `readmeScenes` in `scripts/snapshots.ps1`. Visually inspect regenerated PNGs before committing.

## Architecture & Safety Boundaries
- `#![deny(unsafe_code)]` outside `src/platform/windows/*` (all `src/platform/linux/*` modules are pure safe Rust). Every `unsafe` block needs a clear `// SAFETY:` comment.
- Keep all OS side effects behind `UiHost` (`src/platform/mod.rs`) so headless tests and snapshots remain deterministic through `FakeHost`.
- Preserve `build.rs`'s `/STACK:8388608` stack size for Rune on Windows.
- All instant evaluation (maths, units/CSS/PPI, FX/crypto, dates/TZ, colours/WCAG, live weather/travel) belongs in `src/eval/`. Async live resolvers must remain debounced, cancellable, and keyless.
- Keep `config.toml` backwards-compatible using `#[serde(default)]` and keep legacy migration from prior names working in `src/config/`.
- Plugin key convention: plain `Right` is the default plugin action-drawer shortcut whenever it is available, and `Ctrl+K` always opens the drawer as the universal fallback. A plugin that declares `grid` at handshake reserves `Right`/`Left` for navigation plugin-wide, so its drawer stays on `Ctrl+K`. A list with `showing_detail` uses `Right` to enter the split detail pane and `Left` or `Escape` returns; from a focused pane `Right` again opens the action drawer for non-grid plugins, with `Ctrl+K` always available. Editable forms keep normal caret behavior. When adding any new plugin view component or framework change, explicitly decide whether it consumes `Right`/`Left`; if so, cover it with a declared capability (today `grid`; constants in crates/runecall-plugin-proto/src/lib.rs) or document the host-owned fallback so `Ctrl+K` remains reliable and one plugin never unexpectedly changes what `Right` does. Host: `plugin_declares_grid` in `src/app/plugin_drawer.rs` and `handle_plugin_key` in `src/app/plugin_input.rs`; capabilities arrive through `PluginHostEvent::Capabilities` (stored in `src/app/plugin_events.rs`). Never leave this implicit.

## Rune UI Gotchas
- `on_input_change` forces instant commits and background worker `handle.update(...)` callbacks skip transitions by default; call `self.animate_if_enabled(tx)` in `src/app/search_runtime.rs` when typing or async results should animate.
- Always apply `mask_fade_y` on a **non-scrolling wrapper** around `.scroll(...)` (use `scroll_fade_wrap`), driven by measured scroll offset/max - never directly on the scroll viewport.
- Gate every new `.motion(...)`, `.scale_motion(...)`, `.offset_motion(...)`, `.opacity_motion(...)`, and `.transition(...)` through `spring_or_none`, `enter_anim`, or `tab_enter_anim` so `reduced_motion` disables them cleanly (default is `reduced_motion = false`, animations on).
- Keep tab switches and rows mounted by tab switches crisp via `TAB_MOTION` / `TAB_ENTER_SPRINGS` / `tab_switch_anim`; reserve `ENTER_SPRINGS` for typing/card entrances.
- Never conditionally wrap/unwrap the focused header `text_input` (`query-slot` must keep a stable tree path so toggling highlighting or edge fades never remounts it).
- Keep `PANEL_INSET = 0.0` with no outer `.shadow(...)` on the main card (`src/view.rs`) or HUD toast (`src/hud.rs`) - large blur radii clip flat against the transparent Windows HWND bounds.
- Rune `Color` stores linear-light sRGB, not raw sRGB; use pre-decoded constants or `theme::from_srgb8`.
- Never put an auto-activating `focus_group` (such as the Settings tab strip) in the same `.directional_focus()` scope as scrolling content; give content and navigation chrome separate scopes and set `focus_group_axis(FocusGroupAxis::Horizontal)` on horizontal tab strips.

## Product & UX Conventions
- Warm Carbon remains the default palette (`src/theme/presets.rs`): ~92% warm charcoal/off-white/grey anchored to lymbery.dev (`#0E0D0C`, `#ECEAE5`, `#A6A29A`, `#2C2A27`), warm orange (`#EB7B3E`) secondary, muted green accents. Full alternate themes are Paper (light), Ocean, Violet, Rose, Forest (deep green), and OLED (pure black with monochrome white and carbon green prompts).
- UI-first Settings: never nudge users to manually edit `.toml` files in normal UI screens.
- Search ordering: `Section::Fallbacks` (web search) comes **above** `Section::Clipboard` (last in query results). Bare domains (e.g. `youtube.com`) and `web <domain>` open directly; `web `, `g `, and `search ` launch the default browser's configured search engine (`--search` on Gecko/Firefox/Zen).
