# Bundled Emoji Fonts

Runecall bundles Noto Color Emoji from Google's `noto-emoji` repository so emoji rendering is identical on Windows and Linux.

- **Upstream release:** `v2026-09-24-unicode18_0` (Emoji 18.0 / Unicode 18.0)
- **Full font:** `Noto-COLRv1.ttf`, SHA-256 `B8E25EA68DB82F9E4D0AEE921F4420BE2BE39887BD5C893A2AD98710531F9D0C`
- **License:** SIL Open Font License 1.1, see `LICENSE-Noto-Emoji.txt`

`RunecallEmoji18.ttf` is a local 9-codepoint COLRv1 subset containing the Emoji 18.0 base glyphs (`U+1FAEB`, `U+1FAF9`, `U+1FAFA`, `U+1FACC`, `U+1FADD`, `U+1F6D9`, `U+1FA8B`, `U+1FA8C`, `U+1FA8D`) that Rune's Unicode 17 property tables do not classify as emoji yet. It is renamed to family `Runecall Emoji 18` and placed first in the fallback stack so those glyphs still render while regular text stays on Inter.

Regenerate the subset from the repository root:

```powershell
py -3 -m fontTools.subset data/fonts/Noto-COLRv1.ttf --unicodes=U+1FAEB,U+1FAF9,U+1FAFA,U+1FACC,U+1FADD,U+1F6D9,U+1FA8B,U+1FA8C,U+1FA8D --layout-features='*' --glyph-names --symbol-cmap --legacy-cmap --notdef-glyph --notdef-outline --recommended-glyphs --name-IDs='*' --name-legacy --name-languages='*' --output-file=data/fonts/RunecallEmoji18.ttf
```

Then rename name IDs 1 and 4 to `Runecall Emoji 18`, name ID 6 to `RunecallEmoji18`, and name ID 3 to `RunecallEmoji18;RunecallEmoji18`.
