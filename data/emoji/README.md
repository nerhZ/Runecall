# Vendored emoji data

These files are used by `scripts/generate_emoji_data.py` to generate
`src/emoji_data.rs`.

- `emoji-test.txt`: Unicode Emoji 18.0 test data
  (`https://www.unicode.org/Public/emoji/latest/emoji-test.txt`)
- `cldr-annotations-en.json`: CLDR English emoji annotations
  (`cldr-annotations-full/annotations/en/annotations.json`)
- `cldr-annotations-derived-en.json`: CLDR English derived emoji annotations
  (`cldr-annotations-derived-full/annotationsDerived/en/annotations.json`)
- `extra-symbols.tsv`: Legacy Runecall extra text/math symbol entries retained
  in the Symbols category for backward-compatible `em ` searches.

Unicode data is © Unicode, Inc. and distributed under the Unicode Terms of
Use; see `LICENSE-UNICODE.txt`.

Run the generator from the repository root:

```powershell
py -3 scripts/generate_emoji_data.py
```
