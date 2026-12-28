//! Offline Emoticon / Kaomoji catalogue matching Windows 11 "Emoji and more" categories.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmoticonCategory {
    #[default]
    All,
    ClassicAscii,
    Happy,
    Greeting,
    Cute,
    Sad,
    Angry,
    Surprise,
}

impl EmoticonCategory {
    /// Display and cycling order, least significant last: Classic ASCII emoticons sit at the
    /// bottom of the category list and of unfiltered "All" results.
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Happy,
        Self::Greeting,
        Self::Cute,
        Self::Sad,
        Self::Angry,
        Self::Surprise,
        Self::ClassicAscii,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::All => "All emoticons",
            Self::ClassicAscii => "Classic ASCII Emoticons",
            Self::Happy => "Happy",
            Self::Greeting => "Greeting",
            Self::Cute => "Cute",
            Self::Sad => "Sad",
            Self::Angry => "Angry",
            Self::Surprise => "Surprise & Speechless",
        }
    }

    /// Position in [`Self::ALL`]. The emoticon category is session state (never persisted), so
    /// these indices only map dropdown rows to categories.
    pub const fn index(self) -> usize {
        match self {
            Self::All => 0,
            Self::Happy => 1,
            Self::Greeting => 2,
            Self::Cute => 3,
            Self::Sad => 4,
            Self::Angry => 5,
            Self::Surprise => 6,
            Self::ClassicAscii => 7,
        }
    }

    pub const fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Happy,
            2 => Self::Greeting,
            3 => Self::Cute,
            4 => Self::Sad,
            5 => Self::Angry,
            6 => Self::Surprise,
            7 => Self::ClassicAscii,
            _ => Self::All,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EmoticonItem {
    pub id: &'static str,
    pub ch: &'static str,
    pub name: &'static str,
    pub keywords: &'static str,
    pub category: EmoticonCategory,
}

const fn item(
    id: &'static str,
    ch: &'static str,
    name: &'static str,
    keywords: &'static str,
    category: EmoticonCategory,
) -> EmoticonItem {
    EmoticonItem {
        id,
        ch,
        name,
        keywords,
        category,
    }
}

use EmoticonCategory::{Angry, ClassicAscii, Cute, Greeting, Happy, Sad, Surprise};

pub const EMOTICONS: &[EmoticonItem] = &[
    // Classic ASCII Emoticons
    item(
        "ascii-smile",
        ":-)",
        "Classic smile",
        "smile happy ascii nose",
        ClassicAscii,
    ),
    item(
        "ascii-simple-smile",
        ":)",
        "Smile",
        "smile happy ascii",
        ClassicAscii,
    ),
    item(
        "ascii-wink",
        ";)",
        "Wink",
        "wink playful ascii",
        ClassicAscii,
    ),
    item(
        "ascii-wink-nose",
        ";-)",
        "Wink with nose",
        "wink playful ascii nose",
        ClassicAscii,
    ),
    item(
        "ascii-grin",
        ":-D",
        "Big grin",
        "grin laugh happy excited ascii",
        ClassicAscii,
    ),
    item(
        "ascii-laugh",
        ":D",
        "Laugh",
        "laugh grin happy ascii",
        ClassicAscii,
    ),
    item(
        "ascii-xd",
        "xD",
        "XD laugh",
        "laugh funny lol rofl ascii",
        ClassicAscii,
    ),
    item(
        "ascii-tongue",
        ":-P",
        "Tongue out",
        "tongue silly playful blep ascii",
        ClassicAscii,
    ),
    item(
        "ascii-simple-tongue",
        ":P",
        "Sticking out tongue",
        "tongue silly playful ascii",
        ClassicAscii,
    ),
    item(
        "ascii-frown",
        ":-(",
        "Frown",
        "sad frown unhappy ascii nose",
        ClassicAscii,
    ),
    item(
        "ascii-sad",
        ":(",
        "Sad",
        "sad frown unhappy ascii",
        ClassicAscii,
    ),
    item(
        "ascii-cry",
        ":'(",
        "Crying",
        "cry tear sad ascii",
        ClassicAscii,
    ),
    item(
        "ascii-surprise",
        ":-O",
        "Surprised",
        "surprise gasp shock ascii",
        ClassicAscii,
    ),
    item(
        "ascii-open-mouth",
        ":O",
        "Open mouth",
        "surprise gasp wow ascii",
        ClassicAscii,
    ),
    item(
        "ascii-unsure",
        ":/",
        "Unsure",
        "unsure skeptic meh confused ascii",
        ClassicAscii,
    ),
    item(
        "ascii-neutral",
        ":|",
        "Neutral face",
        "neutral blank meh straight ascii",
        ClassicAscii,
    ),
    item(
        "ascii-kiss",
        ":-*",
        "Kiss",
        "kiss love muah ascii",
        ClassicAscii,
    ),
    item(
        "ascii-heart",
        "<3",
        "Heart",
        "heart love affection ascii",
        ClassicAscii,
    ),
    item(
        "ascii-broken-heart",
        "</3",
        "Broken heart",
        "broken heart sad breakup ascii",
        ClassicAscii,
    ),
    item(
        "ascii-cool",
        "B-)",
        "Cool sunglasses",
        "cool sunglasses shades ascii",
        ClassicAscii,
    ),
    item(
        "ascii-angry",
        ">:(",
        "Angry frown",
        "angry mad annoyed ascii",
        ClassicAscii,
    ),
    item(
        "ascii-mischief",
        ">:)",
        "Mischievous grin",
        "evil mischief grin devil ascii",
        ClassicAscii,
    ),
    item(
        "ascii-blush",
        ":\">",
        "Blushing",
        "blush shy embarrassed ascii",
        ClassicAscii,
    ),
    item(
        "ascii-sealed",
        ":X",
        "Lips sealed",
        "quiet secret lips sealed mute ascii",
        ClassicAscii,
    ),
    item(
        "ascii-money",
        ":-$",
        "Money mouth",
        "money dollar rich ascii",
        ClassicAscii,
    ),
    item(
        "ascii-caret",
        "^_^",
        "Happy eyes",
        "happy cute smile joy ascii",
        ClassicAscii,
    ),
    item(
        "ascii-caret-wide",
        "^___^",
        "Wide happy smile",
        "happy grin wide smile ascii",
        ClassicAscii,
    ),
    item(
        "ascii-caret-wink",
        "^_~",
        "Playful wink",
        "wink happy playful ascii",
        ClassicAscii,
    ),
    item(
        "ascii-cat",
        ":3",
        "Cat smile",
        "cat cute smile uwu ascii",
        ClassicAscii,
    ),
    item(
        "ascii-uwu",
        "UwU",
        "UwU",
        "uwu cute happy soft ascii",
        ClassicAscii,
    ),
    item(
        "ascii-owo",
        "OwO",
        "OwO",
        "owo curious notice surprise ascii",
        ClassicAscii,
    ),
    item(
        "ascii-deadpan",
        "-_-",
        "Deadpan",
        "deadpan tired unimpressed sleepy ascii",
        ClassicAscii,
    ),
    item(
        "ascii-shrug-ascii",
        "o_O",
        "Raised eyebrow",
        "confused eyebrow curious huh ascii",
        ClassicAscii,
    ),
    item(
        "ascii-sweat",
        "^_^;",
        "Nervous smile",
        "nervous sweat awkward embarrassed ascii",
        ClassicAscii,
    ),
    item(
        "ascii-glasses",
        "8-)",
        "Glasses smile",
        "nerd glasses smile ascii",
        ClassicAscii,
    ),
    item(
        "ascii-angel",
        "O:-)",
        "Angel",
        "angel innocent halo good ascii",
        ClassicAscii,
    ),
    item(
        "ascii-party",
        "<:o)",
        "Party clown",
        "party hat clown fun ascii",
        ClassicAscii,
    ),
    item(
        "ascii-rose",
        "@}-,-'--",
        "Rose",
        "rose flower love romance ascii",
        ClassicAscii,
    ),
    // Happy
    item(
        "happy-flower-smile",
        "(❁´◡`❁)",
        "Flower smile",
        "happy smile flower cute warm",
        Happy,
    ),
    item(
        "happy-soft-smile",
        "(●'◡'●)",
        "Soft smile",
        "happy cute soft gentle smile",
        Happy,
    ),
    item(
        "happy-cheer",
        "╰(*°▽°*)╯",
        "Cheering joy",
        "happy yay cheer excited arms up",
        Happy,
    ),
    item(
        "happy-sparkle-joy",
        "☆*: .｡. o(≧▽≦)o .｡.:*☆",
        "Sparkling joy",
        "happy excited sparkle joy stars yay",
        Happy,
    ),
    item(
        "happy-excited-wave",
        "(≧∇≦)ﾉ",
        "Excited wave",
        "happy excited hello wave cheer",
        Happy,
    ),
    item(
        "happy-star-smile",
        "(*^▽^*)",
        "Starry smile",
        "happy joyful bright smile",
        Happy,
    ),
    item(
        "happy-big-grin",
        "（￣︶￣）↗",
        "Satisfied grin",
        "happy proud satisfied grin",
        Happy,
    ),
    item(
        "happy-sparkle-eyes",
        "✧*｡٩(ˊᗜˋ*)و✧*｡",
        "Victory celebration",
        "happy celebrate sparkle yay win",
        Happy,
    ),
    item(
        "happy-dance",
        "♪(^∇^*)",
        "Singing happily",
        "happy music sing note dance",
        Happy,
    ),
    item(
        "happy-hooray",
        "ヽ(✿ﾟ▽ﾟ)ノ",
        "Hooray",
        "happy hooray celebration flower",
        Happy,
    ),
    item(
        "happy-bliss",
        "(o^▽^o)",
        "Blissful smile",
        "happy blissful grin glad",
        Happy,
    ),
    item(
        "happy-ecstatic",
        "(*≧▽≦)",
        "Ecstatic",
        "happy ecstatic thrilled laugh",
        Happy,
    ),
    item(
        "happy-content",
        "（＾∀＾●）ﾉｼ",
        "Content wave",
        "happy friendly wave content",
        Happy,
    ),
    item(
        "happy-delight",
        "(p≧w≦q)",
        "Delighted",
        "happy delighted cute excited",
        Happy,
    ),
    item(
        "happy-glee",
        "o(*^＠^*)o",
        "Gleeful",
        "happy glee blush smile",
        Happy,
    ),
    item(
        "happy-yay",
        "\\(^o^)/",
        "Hands up yay",
        "happy yay celebration arms up",
        Happy,
    ),
    item(
        "happy-peace",
        "(≧∀≦)ゞ",
        "Cheerful salute",
        "happy salute yes ok aye",
        Happy,
    ),
    item(
        "happy-glow",
        "( ˘▽˘)っ♨",
        "Cozy tea",
        "happy cozy tea coffee warm relax",
        Happy,
    ),
    item(
        "happy-thumbs",
        "d(^_^)b",
        "Thumbs up",
        "happy thumbs up ok good yes",
        Happy,
    ),
    item(
        "happy-music",
        "〜(￣▽￣〜)",
        "Grooving",
        "happy dance groove music vibe",
        Happy,
    ),
    item(
        "happy-sunglasses",
        "(▀̿Ĺ̯▀̿ ̿)",
        "Deal with it",
        "cool shades sunglasses boss",
        Happy,
    ),
    item(
        "happy-winking-joy",
        "(^_-)db(-_^)",
        "Fist bump",
        "happy friends fist bump cheers",
        Happy,
    ),
    // Greeting
    item(
        "greet-hi",
        "ヾ(•ω•`)o",
        "Friendly wave",
        "hi hello hey wave greet",
        Greeting,
    ),
    item(
        "greet-wave",
        "(^_^)/",
        "Hello wave",
        "hi hello bye wave greet",
        Greeting,
    ),
    item(
        "greet-hug",
        "(づ｡◕‿‿◕｡)づ",
        "Warm hug",
        "hug embrace love cuddle greet",
        Greeting,
    ),
    item(
        "greet-open-arms",
        "o(*￣▽￣*)ブ",
        "Cheerful hello",
        "hi hello hey wave greet cheer",
        Greeting,
    ),
    item(
        "greet-kiss",
        "(*￣3￣)╭",
        "Blowing kiss",
        "kiss muah love bye greet",
        Greeting,
    ),
    item(
        "greet-welcome",
        "(✿◡‿◡)",
        "Warm welcome",
        "welcome kind smile gentle greet",
        Greeting,
    ),
    item(
        "greet-bye",
        "( ^_^ )/~~",
        "Goodbye wave",
        "bye goodbye farewell wave",
        Greeting,
    ),
    item(
        "greet-bow",
        "m(_ _)m",
        "Polite bow",
        "bow sorry thanks respect please",
        Greeting,
    ),
    item(
        "greet-salute",
        "(￣^￣)ゞ",
        "Salute",
        "salute sir aye yes ready greet",
        Greeting,
    ),
    item(
        "greet-cheers",
        "（ ^_^）o自自o（^_^ ）",
        "Cheers toast",
        "cheers toast drink friends celebrate",
        Greeting,
    ),
    item(
        "greet-pat",
        "(っ´ω`)ﾉ(╥ω╥)",
        "Comfort pat",
        "comfort pat head hug support",
        Greeting,
    ),
    item(
        "greet-hi-there",
        "(*￣▽￣)b",
        "Hey nice job",
        "hi hey nice thumbs up greet",
        Greeting,
    ),
    item(
        "greet-peek-hi",
        "|•'-'•)و✧",
        "You got this",
        "cheer support good luck hi",
        Greeting,
    ),
    item(
        "greet-gift",
        "(っ◔◡◔)っ",
        "Giving hug",
        "hug reach offer give love",
        Greeting,
    ),
    item(
        "greet-pray",
        "人(_ _*)",
        "Thank you",
        "thanks please pray grateful bow",
        Greeting,
    ),
    item(
        "greet-morning",
        "ヾ(≧▽≦*)o",
        "Excited hello",
        "hello hi excited greet morning",
        Greeting,
    ),
    item(
        "greet-sleep-well",
        "(つ✧ω✧)つ",
        "Big hug",
        "hug cuddle excited greet",
        Greeting,
    ),
    item(
        "greet-wink-bye",
        "(｡•̀ᴗ-)✧",
        "Got it wink",
        "ok wink got it greet bye",
        Greeting,
    ),
    // Cute
    item(
        "cute-shy-cover",
        "(*/ω\\*)",
        "Shy peek",
        "shy blush cute embarrassed hide",
        Cute,
    ),
    item(
        "cute-blush",
        "(^///^)",
        "Big blush",
        "blush shy cute embarrassed love",
        Cute,
    ),
    item(
        "cute-bear",
        "ʕ•ᴥ•ʔ",
        "Teddy bear",
        "bear animal cute teddy fluffy",
        Cute,
    ),
    item(
        "cute-cat",
        "(=^･ω･^=)",
        "Kitty cat",
        "cat kitty meow animal cute",
        Cute,
    ),
    item(
        "cute-flower",
        "(◕‿◕✿)",
        "Flower face",
        "cute flower happy sweet pretty",
        Cute,
    ),
    item(
        "cute-heart-hands",
        "(´▽`ʃ♡ƪ)",
        "Heart offer",
        "heart love cute sweet affection",
        Cute,
    ),
    item(
        "cute-puppy",
        "U・ᴥ・U",
        "Puppy dog",
        "dog puppy woof animal cute",
        Cute,
    ),
    item(
        "cute-bunny",
        "(\\_/)\n( •_•)",
        "Tiny bunny",
        "bunny rabbit animal cute ears",
        Cute,
    ),
    item(
        "cute-uwu-blush",
        "(˘͈ᵕ ˘͈❀)",
        "Soft blush",
        "cute blush soft flower uwu",
        Cute,
    ),
    item(
        "cute-sparkle-plea",
        "(｡･ω･｡)",
        "Innocent look",
        "cute innocent soft sweet",
        Cute,
    ),
    item(
        "cute-cat-paw",
        "(=^･ｪ･^=)",
        "Cat face",
        "cat meow cute whiskers animal",
        Cute,
    ),
    item(
        "cute-blush-hug",
        "(✿ ♥‿♥)",
        "Heart eyes",
        "love heart eyes cute adore",
        Cute,
    ),
    item(
        "cute-cheek",
        "(っ˘з(˘⌣˘ )",
        "Cheek kiss",
        "kiss love couple cute sweet",
        Cute,
    ),
    item(
        "cute-tiny-smile",
        "(•'‿'•)",
        "Tiny smile",
        "cute simple smile tiny happy",
        Cute,
    ),
    item(
        "cute-sparkle-cat",
        "(^・ω・^ )",
        "Cute kitty",
        "cat kitty cute animal",
        Cute,
    ),
    item(
        "cute-love-bear",
        "ʕ·ᴥ·ʔ",
        "Sweet bear",
        "bear cute animal soft",
        Cute,
    ),
    item(
        "cute-kissy",
        "(♥ω♥*)",
        "In love",
        "love heart cute swoon crush",
        Cute,
    ),
    item(
        "cute-star",
        "(｡•̀ᴗ-)☆",
        "Star wink",
        "cute wink star playful",
        Cute,
    ),
    item(
        "cute-fish",
        "><(((º>",
        "Little fish",
        "fish animal swim ocean cute",
        Cute,
    ),
    item(
        "cute-shy-hands",
        "(⁄ ⁄•⁄ω⁄•⁄ ⁄)",
        "Super blushing",
        "blush shy embarrassed flustered cute",
        Cute,
    ),
    item(
        "cute-pleading",
        "(´･ω･`)",
        "Shy pleading",
        "cute shy sorry puppy eyes please",
        Cute,
    ),
    item(
        "cute-sparkle-face",
        "(☆▽☆)",
        "Starry eyed",
        "cute amazed sparkle star eyes",
        Cute,
    ),
    // Sad
    item(
        "sad-sob",
        "(┬┬﹏┬┬)",
        "Sobbing",
        "sad cry sob tears waterfall",
        Sad,
    ),
    item(
        "sad-pout",
        "(；′⌒`)",
        "Holding tears",
        "sad cry pout upset hurt",
        Sad,
    ),
    item(
        "sad-crying-eyes",
        "(ಥ_ಥ)",
        "Tearful eyes",
        "sad cry tears emotional",
        Sad,
    ),
    item(
        "sad-waterfall",
        "(╥﹏╥)",
        "Heavy crying",
        "sad cry sob tears miserable",
        Sad,
    ),
    item(
        "sad-sniff",
        "(ノへ￣、)",
        "Wiping tears",
        "sad cry sniff wipe tears",
        Sad,
    ),
    item(
        "sad-depressed",
        "(︶︹︺)",
        "Downcast",
        "sad depressed down unhappy",
        Sad,
    ),
    item(
        "sad-sigh",
        "(´-﹏-`；)",
        "Stressed sigh",
        "sad sigh stressed tired worried",
        Sad,
    ),
    item(
        "sad-droopy",
        "(｡•́︿•̀｡)",
        "Droopy pout",
        "sad pout disappointed upset",
        Sad,
    ),
    item(
        "sad-lonely",
        "(っ- ‸ - ς)",
        "Lonely",
        "sad lonely gloomy tired down",
        Sad,
    ),
    item(
        "sad-heartbreak",
        "(｡╯︵╰｡)",
        "Heartbroken",
        "sad heartbreak upset hurt",
        Sad,
    ),
    item(
        "sad-cry-loud",
        "(っ˘̩╭╮˘̩)っ",
        "Needing a hug",
        "sad cry hug comfort upset",
        Sad,
    ),
    item(
        "sad-tears",
        "(T_T)",
        "Classic crying",
        "sad cry tears classic",
        Sad,
    ),
    item(
        "sad-single-tear",
        "(;_;)",
        "Single tear",
        "sad cry tear sniff",
        Sad,
    ),
    item(
        "sad-sorry",
        "(>_<)",
        "Wincing",
        "sad ouch sorry cringe wince",
        Sad,
    ),
    item(
        "sad-exhausted",
        "(×_×)",
        "Exhausted",
        "tired dead exhausted faint sad",
        Sad,
    ),
    item(
        "sad-sweat-drop",
        "(；一_一)",
        "Disappointed stare",
        "sad disappointed tired annoyed",
        Sad,
    ),
    item(
        "sad-melting",
        "(っ´ཀ`)っ",
        "Overwhelmed",
        "sad overwhelmed tired dramatic",
        Sad,
    ),
    item(
        "sad-broken",
        "o(〒﹏〒)o",
        "Wailing",
        "sad cry wail sob tears",
        Sad,
    ),
    // Angry
    item(
        "angry-table-flip",
        "(╯°□°）╯︵ ┻━┻",
        "Table flip",
        "angry rage mad flip table throw",
        Angry,
    ),
    item(
        "angry-put-table-back",
        "┬─┬ノ( º _ ºノ)",
        "Put table back",
        "calm table respect fix sorry",
        Angry,
    ),
    item(
        "angry-disapproval",
        "ಠ_ಠ",
        "Look of disapproval",
        "angry disapproval stare judge wtf",
        Angry,
    ),
    item(
        "angry-vein",
        "(╬▔皿▔)╯",
        "Popping vein",
        "angry furious mad rage vein",
        Angry,
    ),
    item(
        "angry-side-eye",
        "(¬_¬\")",
        "Annoyed side-eye",
        "angry annoyed side eye skeptical",
        Angry,
    ),
    item(
        "angry-glare",
        "(ಠ_ಠ)",
        "Glare",
        "angry glare stare mad judge",
        Angry,
    ),
    item(
        "angry-rage",
        "(ノಠ益ಠ)ノ彡┻━┻",
        "Rage flip",
        "angry rage furious flip table",
        Angry,
    ),
    item(
        "angry-fuming",
        "(｀Д´*)",
        "Fuming",
        "angry mad fuming shout",
        Angry,
    ),
    item(
        "angry-grumpy",
        "(￣へ￣)",
        "Grumpy",
        "angry grumpy hmph pout mad",
        Angry,
    ),
    item(
        "angry-scowl",
        "(▼皿▼#)",
        "Scowl",
        "angry scowl mad irritated",
        Angry,
    ),
    item(
        "angry-hmph",
        "(`皿´＃)",
        "Hmph",
        "angry hmph frustrated mad",
        Angry,
    ),
    item(
        "angry-fight",
        "(ง •̀_•́)ง",
        "Ready to fight",
        "angry fight determined punch",
        Angry,
    ),
    item(
        "angry-double-flip",
        "┻━┻ ︵ヽ(`Д´)ﾉ︵ ┻━┻",
        "Double table flip",
        "angry rage double flip table",
        Angry,
    ),
    item(
        "angry-suspicious",
        "(¬‿¬)",
        "Smug side-eye",
        "smug sneaky side eye sarcastic",
        Angry,
    ),
    item(
        "angry-unimpressed",
        "(눈_눈)",
        "Unimpressed glare",
        "angry unimpressed glare bored",
        Angry,
    ),
    item(
        "angry-punch",
        "(╯°益°)╯",
        "Outraged",
        "angry outrage furious mad",
        Angry,
    ),
    item(
        "angry-mad-cat",
        "(=｀ω´=)",
        "Angry cat",
        "angry cat grumpy mad hiss",
        Angry,
    ),
    item(
        "angry-shouting",
        "ヽ( `д´*)ノ",
        "Shouting",
        "angry shout mad yell",
        Angry,
    ),
    // Surprise & Speechless
    item(
        "surp-shrug",
        "¯\\_(ツ)_/¯",
        "Shrug",
        "shrug idk dunno whatever meh speechless",
        Surprise,
    ),
    item(
        "surp-lenny",
        "( ͡° ͜ʖ ͡°)",
        "Lenny face",
        "lenny smirk cheeky meme eyebrows",
        Surprise,
    ),
    item(
        "surp-shock",
        "(⊙_⊙;)",
        "Shocked stare",
        "surprise shock wide eyes stunned",
        Surprise,
    ),
    item(
        "surp-panic",
        "Σ(っ °Д °;)っ",
        "Panicked shock",
        "surprise panic shock gasp omg",
        Surprise,
    ),
    item(
        "surp-speechless",
        "(・_・;)",
        "Speechless",
        "speechless awkward sweat huh",
        Surprise,
    ),
    item(
        "surp-confused",
        "(・・?)",
        "Confused",
        "confused question huh what curious",
        Surprise,
    ),
    item(
        "surp-blank",
        "(°_°)",
        "Blank stare",
        "blank surprise stunned speechless",
        Surprise,
    ),
    item(
        "surp-omg",
        "(ΩДΩ)",
        "OMG gasp",
        "surprise omg gasp shock scream",
        Surprise,
    ),
    item(
        "surp-thinking",
        "(￣～￣;)",
        "Thinking hard",
        "thinking hmm confused unsure",
        Surprise,
    ),
    item(
        "surp-awkward",
        "(´-ω-`)",
        "Mildly confused",
        "confused awkward hmm sigh",
        Surprise,
    ),
    item(
        "surp-amazed",
        "(°o°)",
        "Amazed",
        "surprise amazed wow gasp",
        Surprise,
    ),
    item(
        "surp-mindblown",
        "(*_*)",
        "Dazed",
        "surprise dazed mind blown dizzy",
        Surprise,
    ),
    item(
        "surp-sus",
        "(•_•) ( •_•)>⌐■-■ (⌐■_■)",
        "Putting on shades",
        "sunglasses cool meme reveal shades",
        Surprise,
    ),
    item(
        "surp-peek",
        "|･ω･)",
        "Peeking",
        "peek lurk curious shy surprise",
        Surprise,
    ),
    item(
        "surp-jaw-drop",
        "(ﾟДﾟ≡ﾟДﾟ)",
        "Wait what",
        "surprise confused frantic look around",
        Surprise,
    ),
    item(
        "surp-meh",
        "╮(￣～￣)╭",
        "Casual shrug",
        "shrug meh dunno whatever",
        Surprise,
    ),
    item(
        "surp-blink",
        "(o_O)",
        "Wait really",
        "surprise disbelief eyebrow huh",
        Surprise,
    ),
    item(
        "surp-dots",
        "( •̀ - •́ )",
        "Serious pause",
        "serious speechless stare pause",
        Surprise,
    ),
    item(
        "surp-sparkles",
        "ヽ(°〇°)ﾉ",
        "Whoa",
        "surprise whoa omg amazed",
        Surprise,
    ),
];

/// Case-insensitive multi-token search across emoticon text, name, keywords, and category label.
pub fn query(category: EmoticonCategory, query: &str) -> Vec<&'static EmoticonItem> {
    let trimmed = query.trim().to_lowercase();
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let mut matches: Vec<&'static EmoticonItem> = EMOTICONS
        .iter()
        .filter(|entry| category == EmoticonCategory::All || entry.category == category)
        .filter(|entry| {
            if tokens.is_empty() {
                return true;
            }
            let name = entry.name.to_lowercase();
            let kw = entry.keywords.to_lowercase();
            let cat = entry.category.label().to_lowercase();
            let ch = entry.ch.to_lowercase();
            tokens.iter().all(|tok| {
                ch.contains(tok) || name.contains(tok) || kw.contains(tok) || cat.contains(tok)
            })
        })
        .collect();
    if category == EmoticonCategory::All {
        // Classic ASCII emoticons are the least significant entries: keep them after every other
        // category in unfiltered browsing and search alike. The stable sort preserves catalog
        // order within each group.
        matches.sort_by_key(|entry| entry.category == EmoticonCategory::ClassicAscii);
    }
    matches
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn emoticon_ids_are_unique_and_all_categories_populated() {
        let mut seen = HashSet::new();
        for entry in EMOTICONS {
            assert!(seen.insert(entry.id), "duplicate emoticon id: {}", entry.id);
            assert!(!entry.ch.trim().is_empty());
            assert!(!entry.name.trim().is_empty());
        }
        for cat in EmoticonCategory::ALL {
            if cat == EmoticonCategory::All {
                continue;
            }
            assert!(
                EMOTICONS.iter().any(|e| e.category == cat),
                "empty category: {cat:?}"
            );
        }
    }

    #[test]
    fn keyword_search_finds_signature_emoticons() {
        let shrug = query(EmoticonCategory::All, "shrug");
        assert!(shrug.iter().any(|e| e.ch.contains("ツ")));

        let flip = query(EmoticonCategory::All, "table flip");
        assert!(flip.iter().any(|e| e.ch.contains("┻━┻")));

        let stare = query(EmoticonCategory::All, "disapproval");
        assert!(stare.iter().any(|e| e.ch == "ಠ_ಠ"));
    }

    #[test]
    fn classic_ascii_category_is_last_in_display_order() {
        let all = EmoticonCategory::ALL;
        assert_eq!(all.first(), Some(&EmoticonCategory::All));
        assert_eq!(all.last(), Some(&EmoticonCategory::ClassicAscii));
        for (position, category) in all.iter().enumerate() {
            assert_eq!(
                category.index(),
                position,
                "index() must match ALL position"
            );
            assert_eq!(
                EmoticonCategory::from_index(position),
                *category,
                "from_index() must invert index()"
            );
        }
    }

    #[test]
    fn all_category_query_demotes_classic_ascii_to_the_end() {
        let results = query(EmoticonCategory::All, "");
        assert_eq!(results.len(), EMOTICONS.len());
        let first_classic = results
            .iter()
            .position(|e| e.category == EmoticonCategory::ClassicAscii)
            .expect("classic entries exist");
        assert!(
            results[..first_classic]
                .iter()
                .all(|e| e.category != EmoticonCategory::ClassicAscii),
            "no classic entry before the classic block"
        );
        assert!(
            results[first_classic..]
                .iter()
                .all(|e| e.category == EmoticonCategory::ClassicAscii),
            "classic entries form one trailing block"
        );

        // A specific category filter is unaffected by the demotion.
        let happy = query(EmoticonCategory::Happy, "");
        assert!(!happy.is_empty());
        assert!(happy.iter().all(|e| e.category == EmoticonCategory::Happy));

        // Search under All demotes classic matches too, keeping relative order otherwise.
        let searched = query(EmoticonCategory::All, "smile");
        assert!(!searched.is_empty());
        if let Some(pos) = searched
            .iter()
            .position(|e| e.category == EmoticonCategory::ClassicAscii)
        {
            assert!(
                searched[..pos]
                    .iter()
                    .all(|e| e.category != EmoticonCategory::ClassicAscii)
            );
            assert!(
                searched[pos..]
                    .iter()
                    .all(|e| e.category == EmoticonCategory::ClassicAscii)
            );
        }
    }
}
