#!/usr/bin/env python3
"""Generate src/emoji_data.rs from the vendored Unicode emoji + CLDR data."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Iterable

ROOT = Path(__file__).resolve().parent.parent
DATA = ROOT / "data" / "emoji"
OUT = ROOT / "src" / "emoji_data.rs"

SKIN_TONES = {
    0x1F3FB: 1,
    0x1F3FC: 2,
    0x1F3FD: 3,
    0x1F3FE: 4,
    0x1F3FF: 5,
}
TONE_HAIR_COMPONENTS = set(SKIN_TONES) | {0x1F9B0, 0x1F9B1, 0x1F9B2, 0x1F9B3}
CATEGORY_BY_GROUP = {
    "Smileys & Emotion": "SmileysPeople",
    "People & Body": "SmileysPeople",
    "Animals & Nature": "AnimalsNature",
    "Food & Drink": "FoodDrink",
    "Travel & Places": "TravelPlaces",
    "Activities": "Activities",
    "Objects": "Objects",
    "Symbols": "Symbols",
    "Flags": "Flags",
}
CATEGORY_LABELS = {
    "All": "All Categories",
    "SmileysPeople": "Smileys & People",
    "AnimalsNature": "Animals & Nature",
    "FoodDrink": "Food & Drink",
    "TravelPlaces": "Travel & Places",
    "Activities": "Activities",
    "Objects": "Objects",
    "Symbols": "Symbols",
    "Flags": "Flags",
}
LOWERCASE_WORDS = {
    "a",
    "an",
    "and",
    "as",
    "at",
    "but",
    "by",
    "for",
    "from",
    "in",
    "of",
    "on",
    "or",
    "per",
    "the",
    "to",
    "via",
    "with",
}


def rust_str(text: str) -> str:
    out = ['"']
    for ch in text:
        code = ord(ch)
        if ch == "\\":
            out.append("\\\\")
        elif ch == '"':
            out.append('\\"')
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif ch == "\t":
            out.append("\\t")
        elif 0x20 <= code < 0x7F:
            out.append(ch)
        else:
            out.append(f"\\u{{{code:x}}}")
    out.append('"')
    return "".join(out)


def title_case(name: str) -> str:
    words = name.split(" ")
    result = []
    for index, word in enumerate(words):
        low = word.lower()
        if index > 0 and low in LOWERCASE_WORDS:
            result.append(low)
        elif word:
            result.append(word[:1].upper() + word[1:])
        else:
            result.append(word)
    return " ".join(result)


def sequence_id(codepoints: Iterable[int]) -> str:
    return "-".join(f"{cp:04x}" for cp in codepoints)


def base_key(codepoints: tuple[int, ...]) -> tuple[int, ...]:
    return tuple(
        cp
        for cp in codepoints
        if cp not in SKIN_TONES and cp != 0xFE0F
    )


def parse_emoji_test():
    text = (DATA / "emoji-test.txt").read_text(encoding="utf-8")
    entries = []
    group = ""
    subgroup = ""
    for line in text.splitlines():
        if line.startswith("# group: "):
            group = line[len("# group: ") :].strip()
        elif line.startswith("# subgroup: "):
            subgroup = line[len("# subgroup: ") :].strip()
        elif ";" in line and not line.startswith("#"):
            cps_text, rest = line.split(";", 1)
            status, comment = rest.split("#", 1)
            if status.strip() != "fully-qualified":
                continue
            if group == "Component":
                continue
            codepoints = tuple(int(part, 16) for part in cps_text.split())
            ch = "".join(chr(cp) for cp in codepoints)
            parts = comment.strip().split(None, 2)
            name = parts[2] if len(parts) >= 3 else comment.strip()
            entries.append(
                {
                    "codepoints": codepoints,
                    "ch": ch,
                    "id": sequence_id(codepoints),
                    "name": title_case(name),
                    "raw_name": name.lower(),
                    "group": group,
                    "subgroup": subgroup,
                    "category": CATEGORY_BY_GROUP[group],
                }
            )
    return entries


def load_annotations(filename: str, root_key: str):
    data = json.loads((DATA / filename).read_text(encoding="utf-8"))
    return data[root_key]["annotations"]


def annotation_for(seq: str, annotations: dict, derived: dict):
    for lookup in (seq, seq.replace("\ufe0f", "")):
        if lookup in annotations:
            return annotations[lookup]
        if lookup in derived:
            return derived[lookup]
    return None


def parse_extra_symbols():
    path = DATA / "extra-symbols.tsv"
    if not path.exists():
        return []
    entries = []
    for line in path.read_text(encoding="utf-8").splitlines():
        parts = line.split("\t")
        if len(parts) != 3:
            continue
        ch, name, keywords = parts
        codepoints = tuple(ord(ch) for ch in ch)
        entries.append(
            {
                "codepoints": codepoints,
                "ch": ch,
                "id": sequence_id(codepoints),
                "name": name,
                "raw_name": name.lower(),
                "keywords_raw": keywords.split(),
                "category": "Symbols",
                "is_extra": True,
            }
        )
    return entries


def main():
    annotations = load_annotations("cldr-annotations-en.json", "annotations")
    derived = load_annotations(
        "cldr-annotations-derived-en.json", "annotationsDerived"
    )
    entries = parse_emoji_test()
    by_id = {entry["id"]: entry for entry in entries}
    base_by_key = {}
    for entry in entries:
        if not any(cp in SKIN_TONES for cp in entry["codepoints"]):
            base_by_key.setdefault(base_key(entry["codepoints"]), entry["id"])

    for entry in entries:
        cps = entry["codepoints"]
        tones = [SKIN_TONES[cp] for cp in cps if cp in SKIN_TONES]
        entry["has_skin_tone"] = bool(tones)
        entry["tone"] = tones[0] if tones and len(set(tones)) == 1 else 0
        if tones:
            entry["base_id"] = base_by_key.get(base_key(cps), entry["id"])
        else:
            entry["base_id"] = entry["id"]
        if entry["base_id"] not in by_id:
            entry["base_id"] = entry["id"]
        entry["words"] = []
        entry["group_label"] = CATEGORY_LABELS[entry["category"]]

    known_exact = {entry["codepoints"] for entry in entries}
    known_stripped = {base_key(entry["codepoints"]) for entry in entries}
    base_entry_by_key = {
        base_key(entry["codepoints"]): entry
        for entry in entries
        if not entry["has_skin_tone"]
    }
    extras = []
    for old in parse_extra_symbols():
        key = base_key(old["codepoints"])
        target = None if old["codepoints"] in known_exact else base_entry_by_key.get(key)
        if target is None and key in known_stripped and old["codepoints"] in known_exact:
            target = base_entry_by_key.get(key)
        if target is not None:
            target["words"].extend(
                [old["raw_name"]]
                + [word.lower() for word in old["keywords_raw"]]
            )
            continue
        if old["codepoints"] in known_exact or key in known_stripped:
            continue
        old["keywords_raw"] = old["keywords_raw"]
        old["words"] = [old["raw_name"]] + [
            word.lower() for word in old["keywords_raw"]
        ]
        old["has_skin_tone"] = False
        old["tone"] = 0
        old["base_id"] = old["id"]
        old["group_label"] = CATEGORY_LABELS[old["category"]]
        extras.append(old)

    all_entries = entries + extras
    for entry in all_entries:
        if "id" not in entry:
            continue
        if "keywords" in entry:
            continue
        ann = annotation_for(entry["ch"], annotations, derived) or {}
        words = list(entry.get("words", []))
        for source in (
            entry.get("raw_name", entry["name"].lower()),
            " ".join(ann.get("default", [])),
            " ".join(ann.get("tts", [])),
        ):
            words.extend(source.lower().split())
        words.extend(
            word.lower()
            for word in entry.get("group_label", "").split()
            if word.isalnum()
        )
        words = sorted(
            {word for word in words if word and any(ch.isalnum() for ch in word)}
        )
        entry["keywords"] = " ".join(words)
        entry["search"] = " ".join(words)
        entry["name_lower"] = entry.get("raw_name", entry["name"].lower())
    lines = [
        "//! Generated by scripts/generate_emoji_data.py. Do not edit by hand.",
        f"//! Unicode emoji-test version: {emoji_version()}",
        "",
        "use crate::emoji::EmojiCategory;",
        "use crate::emoji::EmojiItem;",
        "",
        "#[rustfmt::skip]",
        "pub const EMOJIS: &[EmojiItem] = &[",
    ]
    for entry in all_entries:
        has = "true" if entry["has_skin_tone"] else "false"
        lines.append(
            f"    EmojiItem {{ ch: {rust_str(entry['ch'])}, id: {rust_str(entry['id'])}, "
            f"name: {rust_str(entry['name'])}, name_lower: {rust_str(entry['name_lower'])}, "
            f"keywords: {rust_str(entry['keywords'])}, "
            f"search: {rust_str(entry['search'])}, category: EmojiCategory::{entry['category']}, "
            f"base_id: {rust_str(entry['base_id'])}, tone: {entry['tone']}, has_skin_tone: {has} }},"
        )
    lines.append("];")
    lines.append("")
    OUT.write_text("\n".join(lines), encoding="utf-8")
    print(
        f"wrote {OUT}: {len(all_entries)} entries "
        f"({len(entries)} Unicode + {len(extras)} extra symbols)"
    )


def emoji_version() -> str:
    for line in (DATA / "emoji-test.txt").read_text(encoding="utf-8").splitlines():
        if line.startswith("# Version: "):
            return line[len("# Version: ") :].strip()
    return "unknown"


if __name__ == "__main__":
    main()
