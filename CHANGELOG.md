# Runecall Changelog

## Unreleased

- Background memory: Runecall now starts without a window, releases its window, GPU resources, decoded clipboard previews, and icon caches while hidden, streams clipboard OCR decoding without a full-resolution buffer, and trims idle memory for a much smaller footprint between summons.
- Screen OCR region selection: `ocr` now freezes the screen with a dimmed snipping overlay; drag a rectangle and release to extract text from just that area, with Esc or right-click to cancel.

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
