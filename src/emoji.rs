//! Compact offline emoji and symbol catalogue for the `em ` / `emoji ` picker.

#[derive(Clone, Copy, Debug)]
pub struct EmojiItem {
    pub ch: &'static str,
    pub name: &'static str,
    pub keywords: &'static str,
}

pub const EMOJIS: &[EmojiItem] = &[
    // Reactions & status
    EmojiItem {
        ch: "👍",
        name: "Thumbs Up",
        keywords: "ok yes approve good like",
    },
    EmojiItem {
        ch: "👎",
        name: "Thumbs Down",
        keywords: "no bad dislike",
    },
    EmojiItem {
        ch: "👏",
        name: "Clapping Hands",
        keywords: "bravo congrats applause",
    },
    EmojiItem {
        ch: "🙌",
        name: "Raising Hands",
        keywords: "hooray celebrate yay",
    },
    EmojiItem {
        ch: "🙏",
        name: "Folded Hands",
        keywords: "please thanks pray",
    },
    EmojiItem {
        ch: "👋",
        name: "Waving Hand",
        keywords: "hello hi bye wave",
    },
    EmojiItem {
        ch: "🤝",
        name: "Handshake",
        keywords: "deal agree partner",
    },
    EmojiItem {
        ch: "💪",
        name: "Flexed Biceps",
        keywords: "strong muscle power",
    },
    EmojiItem {
        ch: "✌️",
        name: "Victory Hand",
        keywords: "peace two",
    },
    EmojiItem {
        ch: "🤞",
        name: "Crossed Fingers",
        keywords: "luck hope wish",
    },
    EmojiItem {
        ch: "👌",
        name: "OK Hand",
        keywords: "ok good nice perfect",
    },
    EmojiItem {
        ch: "🫡",
        name: "Saluting Face",
        keywords: "salute yes sir respect",
    },
    EmojiItem {
        ch: "👀",
        name: "Eyes",
        keywords: "look watch see review",
    },
    EmojiItem {
        ch: "🧠",
        name: "Brain",
        keywords: "smart think mind idea",
    },
    EmojiItem {
        ch: "❤️",
        name: "Red Heart",
        keywords: "love heart like",
    },
    EmojiItem {
        ch: "🧡",
        name: "Orange Heart",
        keywords: "love heart orange",
    },
    EmojiItem {
        ch: "💚",
        name: "Green Heart",
        keywords: "love heart green",
    },
    EmojiItem {
        ch: "💙",
        name: "Blue Heart",
        keywords: "love heart blue",
    },
    EmojiItem {
        ch: "💜",
        name: "Purple Heart",
        keywords: "love heart purple",
    },
    EmojiItem {
        ch: "🖤",
        name: "Black Heart",
        keywords: "love heart dark",
    },
    EmojiItem {
        ch: "💔",
        name: "Broken Heart",
        keywords: "sad break heart",
    },
    // Faces
    EmojiItem {
        ch: "😀",
        name: "Grinning Face",
        keywords: "smile happy grin",
    },
    EmojiItem {
        ch: "😄",
        name: "Grinning Face with Smiling Eyes",
        keywords: "smile happy laugh",
    },
    EmojiItem {
        ch: "😁",
        name: "Beaming Face",
        keywords: "smile grin happy",
    },
    EmojiItem {
        ch: "😂",
        name: "Face with Tears of Joy",
        keywords: "lol laugh funny cry",
    },
    EmojiItem {
        ch: "🤣",
        name: "Rolling on the Floor Laughing",
        keywords: "rofl lmao laugh funny",
    },
    EmojiItem {
        ch: "😊",
        name: "Smiling Face with Smiling Eyes",
        keywords: "warm blush happy",
    },
    EmojiItem {
        ch: "😍",
        name: "Heart Eyes",
        keywords: "love adore crush",
    },
    EmojiItem {
        ch: "🥰",
        name: "Smiling Face with Hearts",
        keywords: "love adore warm",
    },
    EmojiItem {
        ch: "😎",
        name: "Smiling Face with Sunglasses",
        keywords: "cool sunglasses chill",
    },
    EmojiItem {
        ch: "🤩",
        name: "Star-Struck",
        keywords: "wow excited star amazing",
    },
    EmojiItem {
        ch: "🥳",
        name: "Partying Face",
        keywords: "party celebrate birthday",
    },
    EmojiItem {
        ch: "🤔",
        name: "Thinking Face",
        keywords: "think hmm wonder consider",
    },
    EmojiItem {
        ch: "🤨",
        name: "Raised Eyebrow",
        keywords: "sus skeptical doubt",
    },
    EmojiItem {
        ch: "😐",
        name: "Neutral Face",
        keywords: "meh blank flat",
    },
    EmojiItem {
        ch: "🙄",
        name: "Face with Rolling Eyes",
        keywords: "annoyed whatever sigh",
    },
    EmojiItem {
        ch: "😬",
        name: "Grimacing Face",
        keywords: "awkward cringe oof",
    },
    EmojiItem {
        ch: "😅",
        name: "Grinning Face with Sweat",
        keywords: "phew awkward nervous",
    },
    EmojiItem {
        ch: "😴",
        name: "Sleeping Face",
        keywords: "sleep tired zzz",
    },
    EmojiItem {
        ch: "😢",
        name: "Crying Face",
        keywords: "sad tear cry",
    },
    EmojiItem {
        ch: "😭",
        name: "Loudly Crying Face",
        keywords: "sob sad cry tears",
    },
    EmojiItem {
        ch: "😡",
        name: "Enraged Face",
        keywords: "angry mad rage",
    },
    EmojiItem {
        ch: "🤯",
        name: "Exploding Head",
        keywords: "mindblown shocked wow",
    },
    EmojiItem {
        ch: "😱",
        name: "Face Screaming in Fear",
        keywords: "shock omg scare",
    },
    EmojiItem {
        ch: "🤗",
        name: "Hugging Face",
        keywords: "hug warm friendly",
    },
    EmojiItem {
        ch: "😉",
        name: "Winking Face",
        keywords: "wink flirt playful",
    },
    EmojiItem {
        ch: "🙃",
        name: "Upside-Down Face",
        keywords: "sarcasm silly ironic",
    },
    EmojiItem {
        ch: "🫠",
        name: "Melting Face",
        keywords: "melt embarrassed hot",
    },
    EmojiItem {
        ch: "💀",
        name: "Skull",
        keywords: "dead funny lmao rip",
    },
    EmojiItem {
        ch: "👻",
        name: "Ghost",
        keywords: "boo spooky halloween",
    },
    EmojiItem {
        ch: "🤖",
        name: "Robot",
        keywords: "ai bot tech machine",
    },
    // Work / Dev / Shipping
    EmojiItem {
        ch: "✅",
        name: "Check Mark Button",
        keywords: "done pass ok yes green check",
    },
    EmojiItem {
        ch: "☑️",
        name: "Check Box with Check",
        keywords: "checked done todo",
    },
    EmojiItem {
        ch: "❌",
        name: "Cross Mark",
        keywords: "no fail error wrong red x",
    },
    EmojiItem {
        ch: "⚠️",
        name: "Warning",
        keywords: "alert caution warn yellow",
    },
    EmojiItem {
        ch: "🚨",
        name: "Police Car Light",
        keywords: "urgent alert siren emergency",
    },
    EmojiItem {
        ch: "ℹ️",
        name: "Information",
        keywords: "info help note",
    },
    EmojiItem {
        ch: "❓",
        name: "Question Mark",
        keywords: "question ask unknown",
    },
    EmojiItem {
        ch: "❗",
        name: "Exclamation Mark",
        keywords: "important alert bang",
    },
    EmojiItem {
        ch: "🔥",
        name: "Fire",
        keywords: "hot lit flame streak",
    },
    EmojiItem {
        ch: "🚀",
        name: "Rocket",
        keywords: "ship launch deploy fast",
    },
    EmojiItem {
        ch: "⚡",
        name: "High Voltage",
        keywords: "fast zap lightning energy",
    },
    EmojiItem {
        ch: "✨",
        name: "Sparkles",
        keywords: "magic new clean shine feature",
    },
    EmojiItem {
        ch: "💡",
        name: "Light Bulb",
        keywords: "idea tip hint",
    },
    EmojiItem {
        ch: "🎉",
        name: "Party Popper",
        keywords: "celebrate tada congrats release",
    },
    EmojiItem {
        ch: "🎯",
        name: "Bullseye",
        keywords: "goal target focus exact",
    },
    EmojiItem {
        ch: "📌",
        name: "Pushpin",
        keywords: "pin note important",
    },
    EmojiItem {
        ch: "📎",
        name: "Paperclip",
        keywords: "attach file link",
    },
    EmojiItem {
        ch: "🔗",
        name: "Link",
        keywords: "url chain hyperlink",
    },
    EmojiItem {
        ch: "🔒",
        name: "Locked",
        keywords: "secure private password lock",
    },
    EmojiItem {
        ch: "🔓",
        name: "Unlocked",
        keywords: "open unlock public",
    },
    EmojiItem {
        ch: "🔑",
        name: "Key",
        keywords: "password secret token auth",
    },
    EmojiItem {
        ch: "🛠️",
        name: "Hammer and Wrench",
        keywords: "fix tool build maintain",
    },
    EmojiItem {
        ch: "🔧",
        name: "Wrench",
        keywords: "config setting fix tool",
    },
    EmojiItem {
        ch: "⚙️",
        name: "Gear",
        keywords: "settings options cog config",
    },
    EmojiItem {
        ch: "🐛",
        name: "Bug",
        keywords: "issue error fix insect",
    },
    EmojiItem {
        ch: "🧪",
        name: "Test Tube",
        keywords: "test experiment lab",
    },
    EmojiItem {
        ch: "📦",
        name: "Package",
        keywords: "build release crate npm",
    },
    EmojiItem {
        ch: "📝",
        name: "Memo",
        keywords: "note write docs edit",
    },
    EmojiItem {
        ch: "📋",
        name: "Clipboard",
        keywords: "copy paste list",
    },
    EmojiItem {
        ch: "📁",
        name: "File Folder",
        keywords: "dir directory folder",
    },
    EmojiItem {
        ch: "📄",
        name: "Page Facing Up",
        keywords: "file doc document",
    },
    EmojiItem {
        ch: "🔍",
        name: "Magnifying Glass",
        keywords: "search find inspect",
    },
    EmojiItem {
        ch: "📊",
        name: "Bar Chart",
        keywords: "stats metrics graph data",
    },
    EmojiItem {
        ch: "📈",
        name: "Chart Increasing",
        keywords: "growth up profit trend",
    },
    EmojiItem {
        ch: "📉",
        name: "Chart Decreasing",
        keywords: "drop down loss trend",
    },
    EmojiItem {
        ch: "💻",
        name: "Laptop",
        keywords: "code dev computer pc",
    },
    EmojiItem {
        ch: "🖥️",
        name: "Desktop Computer",
        keywords: "pc monitor screen",
    },
    EmojiItem {
        ch: "⌨️",
        name: "Keyboard",
        keywords: "type shortcut input",
    },
    EmojiItem {
        ch: "🖱️",
        name: "Computer Mouse",
        keywords: "click pointer",
    },
    EmojiItem {
        ch: "🗑️",
        name: "Wastebasket",
        keywords: "delete trash remove bin",
    },
    EmojiItem {
        ch: "⏰",
        name: "Alarm Clock",
        keywords: "time reminder deadline",
    },
    EmojiItem {
        ch: "⏳",
        name: "Hourglass",
        keywords: "wait pending loading time",
    },
    EmojiItem {
        ch: "📅",
        name: "Calendar",
        keywords: "date schedule meeting",
    },
    EmojiItem {
        ch: "📧",
        name: "E-Mail",
        keywords: "mail message inbox",
    },
    EmojiItem {
        ch: "💬",
        name: "Speech Balloon",
        keywords: "chat comment message talk",
    },
    EmojiItem {
        ch: "📣",
        name: "Megaphone",
        keywords: "announce news release",
    },
    // Nature / Weather / Food
    EmojiItem {
        ch: "☀️",
        name: "Sun",
        keywords: "weather bright day light",
    },
    EmojiItem {
        ch: "🌙",
        name: "Crescent Moon",
        keywords: "night dark moon sleep",
    },
    EmojiItem {
        ch: "⭐",
        name: "Star",
        keywords: "favourite favorite rate best star",
    },
    EmojiItem {
        ch: "🌈",
        name: "Rainbow",
        keywords: "colour color pride weather",
    },
    EmojiItem {
        ch: "🌧️",
        name: "Cloud with Rain",
        keywords: "rain weather wet",
    },
    EmojiItem {
        ch: "❄️",
        name: "Snowflake",
        keywords: "cold winter snow freeze",
    },
    EmojiItem {
        ch: "🌿",
        name: "Herb",
        keywords: "green plant nature leaf",
    },
    EmojiItem {
        ch: "☕",
        name: "Hot Beverage",
        keywords: "coffee tea break caffeine",
    },
    EmojiItem {
        ch: "🍕",
        name: "Pizza",
        keywords: "food dinner slice",
    },
    EmojiItem {
        ch: "🍔",
        name: "Hamburger",
        keywords: "food burger lunch",
    },
    EmojiItem {
        ch: "🍺",
        name: "Beer Mug",
        keywords: "drink cheers pub",
    },
    EmojiItem {
        ch: "🎉",
        name: "Confetti",
        keywords: "party win done",
    },
    EmojiItem {
        ch: "🏆",
        name: "Trophy",
        keywords: "win award first prize",
    },
    EmojiItem {
        ch: "🎮",
        name: "Video Game",
        keywords: "game controller play",
    },
    EmojiItem {
        ch: "🎵",
        name: "Musical Note",
        keywords: "music song audio",
    },
    // Arrows & Symbols
    EmojiItem {
        ch: "→",
        name: "Right Arrow",
        keywords: "arrow next right pointer",
    },
    EmojiItem {
        ch: "←",
        name: "Left Arrow",
        keywords: "arrow back prev left",
    },
    EmojiItem {
        ch: "↑",
        name: "Up Arrow",
        keywords: "arrow up top",
    },
    EmojiItem {
        ch: "↓",
        name: "Down Arrow",
        keywords: "arrow down bottom",
    },
    EmojiItem {
        ch: "↗",
        name: "North East Arrow",
        keywords: "arrow external open link",
    },
    EmojiItem {
        ch: "⇄",
        name: "Swap Arrows",
        keywords: "arrow swap exchange convert",
    },
    EmojiItem {
        ch: "✓",
        name: "Check Mark",
        keywords: "tick check yes done",
    },
    EmojiItem {
        ch: "✗",
        name: "Ballot X",
        keywords: "cross no fail x",
    },
    EmojiItem {
        ch: "•",
        name: "Bullet",
        keywords: "dot bullet separator",
    },
    EmojiItem {
        ch: "·",
        name: "Middle Dot",
        keywords: "dot interpunct separator",
    },
    EmojiItem {
        ch: "—",
        name: "Em Dash",
        keywords: "dash punctuation long",
    },
    EmojiItem {
        ch: "–",
        name: "En Dash",
        keywords: "dash range punctuation",
    },
    EmojiItem {
        ch: "…",
        name: "Ellipsis",
        keywords: "dots more continuation",
    },
    EmojiItem {
        ch: "°",
        name: "Degree Sign",
        keywords: "temp angle degree celsius",
    },
    EmojiItem {
        ch: "±",
        name: "Plus-Minus",
        keywords: "math approx tolerance",
    },
    EmojiItem {
        ch: "×",
        name: "Multiplication Sign",
        keywords: "math multiply times x",
    },
    EmojiItem {
        ch: "÷",
        name: "Division Sign",
        keywords: "math divide",
    },
    EmojiItem {
        ch: "≠",
        name: "Not Equal To",
        keywords: "math compare inequality",
    },
    EmojiItem {
        ch: "≤",
        name: "Less-Than or Equal To",
        keywords: "math compare",
    },
    EmojiItem {
        ch: "≥",
        name: "Greater-Than or Equal To",
        keywords: "math compare",
    },
    EmojiItem {
        ch: "≈",
        name: "Almost Equal To",
        keywords: "math approx about",
    },
    EmojiItem {
        ch: "∞",
        name: "Infinity",
        keywords: "math forever endless",
    },
    EmojiItem {
        ch: "π",
        name: "Greek Pi",
        keywords: "math pi circle",
    },
    EmojiItem {
        ch: "©",
        name: "Copyright",
        keywords: "symbol legal c",
    },
    EmojiItem {
        ch: "®",
        name: "Registered",
        keywords: "symbol legal r trademark",
    },
    EmojiItem {
        ch: "™",
        name: "Trade Mark",
        keywords: "symbol legal tm",
    },
    EmojiItem {
        ch: "£",
        name: "Pound Sign",
        keywords: "currency gbp uk money",
    },
    EmojiItem {
        ch: "€",
        name: "Euro Sign",
        keywords: "currency eur europe money",
    },
    EmojiItem {
        ch: "¥",
        name: "Yen Sign",
        keywords: "currency jpy cny japan money",
    },
    EmojiItem {
        ch: "⌘",
        name: "Command Key",
        keywords: "mac apple key symbol",
    },
    EmojiItem {
        ch: "⌥",
        name: "Option Key",
        keywords: "mac alt key symbol",
    },
    EmojiItem {
        ch: "⇧",
        name: "Shift Key",
        keywords: "shift arrow key symbol",
    },
    EmojiItem {
        ch: "↵",
        name: "Return Symbol",
        keywords: "enter return newline key",
    },
];

/// Return matching emoji/symbol entries ordered by exact/prefix match quality.
pub fn search(needle: &str) -> Vec<&'static EmojiItem> {
    let q = needle.trim().to_ascii_lowercase();
    if q.is_empty() {
        return EMOJIS.iter().collect();
    }
    let mut scored: Vec<(u8, &'static EmojiItem)> = Vec::new();
    for item in EMOJIS {
        let name = item.name.to_ascii_lowercase();
        let score = if name == q || item.ch == q {
            0
        } else if name.starts_with(&q) {
            1
        } else if name.contains(&q) {
            2
        } else if item
            .keywords
            .split_whitespace()
            .any(|k| k == q || k.starts_with(&q))
        {
            3
        } else if item.keywords.contains(&q) {
            4
        } else {
            continue;
        };
        scored.push((score, item));
    }
    scored.sort_by_key(|(s, _)| *s);
    scored.into_iter().map(|(_, item)| item).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_search_matches_name_and_keywords() {
        assert_eq!(search("rocket")[0].ch, "🚀");
        assert!(search("ship").iter().any(|e| e.ch == "🚀"));
        assert!(search("gbp").iter().any(|e| e.ch == "£"));
        assert!(search("").len() > 100);
    }
}
