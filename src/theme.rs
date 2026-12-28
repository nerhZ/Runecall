//! Visual tokens and full theme palettes for the Runecall command deck.
//!
//! Warm Carbon is the default dark palette (lymbery.dev charcoal surfaces, solar orange,
//! terminal mint-green). Paper, Blush, and Frutiger Aero are the light themes, with Ocean,
//! Violet, Rose, Forest, and OLED (pure black and monochrome white) as full alternate palettes. Rune
//! `Color` stores linear-light sRGB; hex values are decoded through `from_srgb8`.

use std::cell::Cell;

use rune::{Color, Spring, SpringPair, TextStyle};

/// Outer window size in logical points. Fits the card flush with zero outer padding so no
/// clipped rectangular shadow halo appears around rounded corners on Windows.
pub const WINDOW_SIZE: (f32, f32) = (960.0, 608.0);
pub const PANEL_INSET: f32 = 0.0;
pub const CARD_RADIUS: f32 = 28.0;

pub const HEADER_HEIGHT: f32 = 58.0;
pub const FOOTER_HEIGHT: f32 = 36.0;
/// Compact single-line row height. 10 rows + 2 section headers fit inside the list viewport.
pub const ROW_HEIGHT: f32 = 38.0;
pub const CALC_CARD_HEIGHT: f32 = 56.0;
pub const SECTION_HEIGHT: f32 = 24.0;
pub const ICON_SIZE: f32 = 24.0;
pub const SPLIT_LIST_WIDTH: f32 = 368.0;
/// Overlay Action Drawer width shown over the right side of the deck when opened.
pub const PANEL_WIDTH: f32 = 284.0;

// Core inks (sRGB #ECEAE5, #A6A29A, #706B64, #B0ACA3).
pub const INK: Color = Color {
    r: 0.8388,
    g: 0.8228,
    b: 0.7835,
    a: 1.0,
};
pub const MUTED: Color = Color {
    r: 0.3813,
    g: 0.3613,
    b: 0.3231,
    a: 1.0,
};
pub const FAINT: Color = Color {
    r: 0.1620,
    g: 0.1470,
    b: 0.1274,
    a: 1.0,
};
/// Neutral light grey for keycaps, active counts, and selected category labels.
pub const KEYCAP_TEXT: Color = Color {
    r: 0.434154,
    g: 0.412543,
    b: 0.366253,
    a: 1.0,
};

// Brand accents: warm solar orange secondary + quiet terminal green flavour.
// ORANGE: sRGB #EB7B3E
pub const ORANGE: Color = Color {
    r: 0.831,
    g: 0.198,
    b: 0.048,
    a: 1.0,
};
// ORANGE_SOFT: sRGB #F59D6B
pub const ORANGE_SOFT: Color = Color {
    r: 0.913,
    g: 0.337,
    b: 0.147,
    a: 1.0,
};
// GREEN: sRGB #6AD496
pub const GREEN: Color = Color {
    r: 0.144,
    g: 0.658,
    b: 0.305,
    a: 1.0,
};
// GREEN_SOFT: sRGB #88E0AC
pub const GREEN_SOFT: Color = Color {
    r: 0.246,
    g: 0.745,
    b: 0.413,
    a: 1.0,
};
// Quiet muted sage for `$` section prompt prefixes (sRGB #4EA873).
pub const PROMPT_GREEN: Color = Color {
    r: 0.076,
    g: 0.391,
    b: 0.171,
    a: 1.0,
};

// Semantic aliases kept consistent across the warm carbon / orange / green system.
pub const IRIS: Color = GREEN;
pub const IRIS_SOFT: Color = GREEN_SOFT;
pub const VIOLET: Color = ORANGE;
pub const MINT: Color = GREEN;
pub const AMBER: Color = ORANGE;
pub const ROSE: Color = Color {
    r: 0.896,
    g: 0.095,
    b: 0.136,
    a: 1.0,
};
pub const CYAN: Color = GREEN_SOFT;
/// Warm warning copy used on amber notice/banner surfaces (sRGB #FFC98A, linear-light).
pub const WARNING_TEXT: Color = Color {
    r: 1.0,
    g: 0.5841,
    b: 0.2542,
    a: 1.0,
};
/// Soft rose copy used on error notice surfaces (sRGB #FFA3AB, linear-light).
pub const ERROR_TEXT: Color = Color {
    r: 1.0,
    g: 0.3663,
    b: 0.4072,
    a: 1.0,
};

pub const TILE_COLORS: [Color; 6] = [MUTED, ORANGE, PROMPT_GREEN, KEYCAP_TEXT, ORANGE_SOFT, MUTED];

/// Warm carbon glass painted over native Acrylic (sRGB #0E0D0C at 92%).
pub const CARD_TINT: Color = Color {
    r: 0.0044,
    g: 0.0040,
    b: 0.0037,
    a: 0.92,
};
/// Slightly deeper inset surface for previews and panels (sRGB #080807 at 88%).
pub const INSET_TINT: Color = Color {
    r: 0.0024,
    g: 0.0024,
    b: 0.0021,
    a: 0.88,
};
/// Elevated warm charcoal surface for the brand mark and keycaps (sRGB #151412).
pub const SURFACE_RAISED: Color = Color {
    r: 0.0075,
    g: 0.0070,
    b: 0.0060,
    a: 0.98,
};
/// Neutral raised fill for active scope tabs (sRGB #1D1B18).
pub const TAB_ACTIVE_FILL: Color = Color {
    r: 0.0123,
    g: 0.0110,
    b: 0.0091,
    a: 1.0,
};
/// Neutral warm hairline border for active scope tabs (sRGB #2C2A27).
pub const TAB_ACTIVE_BORDER: Color = Color {
    r: 0.0252,
    g: 0.0232,
    b: 0.0203,
    a: 1.0,
};
/// Neutral warm hairline border for the selected row / option (sRGB #2C2A27).
pub const SELECTION_BORDER: Color = Color {
    r: 0.0252,
    g: 0.0232,
    b: 0.0203,
    a: 1.0,
};
/// Warm-tinted hairline border (sRGB #ECEAE5 at 8.5%).
pub const BORDER_FAINT: Color = Color {
    r: 0.8388,
    g: 0.8228,
    b: 0.7835,
    a: 0.085,
};
/// Warm-tinted soft border (sRGB #ECEAE5 at 12%).
pub const BORDER_SOFT: Color = Color {
    r: 0.8388,
    g: 0.8228,
    b: 0.7835,
    a: 0.12,
};

// Motion.
pub const ENTRANCE_LIFT: f32 = 8.0;
pub const ENTRANCE_FADE: Spring = Spring::new(0.22, 0.0);
pub const ENTRANCE_RISE: Spring = Spring::new(0.32, 0.07);

/// Map a user/config theme spelling to its canonical key, or `None` when unknown.
pub fn canonical_theme_key(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "warm" | "warm carbon" | "carbon" => Some("warm"),
        "paper" | "light" | "daylight" => Some("paper"),
        "blush" | "petal" | "lightpink" | "light pink" => Some("blush"),
        "aero" | "frutiger aero" | "frutiger" | "aqua" | "water" => Some("aero"),
        "ocean" | "blue" => Some("ocean"),
        "violet" | "purple" => Some("violet"),
        "rose" | "pink" => Some("rose"),
        "forest" | "green" | "emerald" => Some("forest"),
        "oled" | "black" | "pure black" | "pureblack" => Some("oled"),
        _ => None,
    }
}

/// Lower and upper bounds for panel opacity and font scale, shared by config, backup, and UI.
pub const PANEL_OPACITY_MIN: u8 = 60;
pub const PANEL_OPACITY_MAX: u8 = 100;
pub const FONT_SCALE_MIN: u8 = 80;
pub const FONT_SCALE_MAX: u8 = 140;
/// Highest font scale the Appearance stepper exposes; above this the Settings tab bar clips.
pub const FONT_SCALE_UI_MAX: u8 = 120;
/// Defaults restored by the appearance Defaults button and fresh installs.
pub const DEFAULT_PANEL_OPACITY: u8 = 92;
pub const DEFAULT_FONT_SCALE: u8 = 100;

/// Selectable full themes. Warm Carbon is the default dark theme; Paper is the light theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePreset {
    Warm,
    Paper,
    Blush,
    Aero,
    Ocean,
    Violet,
    Rose,
    Forest,
    Oled,
}

impl ThemePreset {
    pub const ALL: [ThemePreset; 9] = [
        ThemePreset::Warm,
        ThemePreset::Paper,
        ThemePreset::Blush,
        ThemePreset::Aero,
        ThemePreset::Ocean,
        ThemePreset::Violet,
        ThemePreset::Rose,
        ThemePreset::Forest,
        ThemePreset::Oled,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            ThemePreset::Warm => "warm",
            ThemePreset::Paper => "paper",
            ThemePreset::Blush => "blush",
            ThemePreset::Aero => "aero",
            ThemePreset::Ocean => "ocean",
            ThemePreset::Violet => "violet",
            ThemePreset::Rose => "rose",
            ThemePreset::Forest => "forest",
            ThemePreset::Oled => "oled",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            ThemePreset::Warm => "Warm Carbon",
            ThemePreset::Paper => "Paper",
            ThemePreset::Blush => "Blush",
            ThemePreset::Aero => "Frutiger Aero",
            ThemePreset::Ocean => "Ocean",
            ThemePreset::Violet => "Violet",
            ThemePreset::Rose => "Rose",
            ThemePreset::Forest => "Forest",
            ThemePreset::Oled => "OLED",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            ThemePreset::Warm => "Dark, warm charcoal and solar orange",
            ThemePreset::Paper => "Light, warm paper and burnt orange",
            ThemePreset::Blush => "Light, pale blush pink and deep berry",
            ThemePreset::Aero => "Light, glossy water, bubbles and green horizon",
            ThemePreset::Ocean => "Dark, deep navy and azure",
            ThemePreset::Violet => "Dark, indigo and violet",
            ThemePreset::Rose => "Dark, berry and rose",
            ThemePreset::Forest => "Dark, deep forest green and emerald",
            ThemePreset::Oled => "Dark, pure black with carbon green prompts",
        }
    }

    pub const fn is_light(self) -> bool {
        matches!(
            self,
            ThemePreset::Paper | ThemePreset::Blush | ThemePreset::Aero
        )
    }

    /// Whether the theme paints an animated backdrop layer behind the UI.
    pub const fn uses_animated_backdrop(self) -> bool {
        matches!(self, ThemePreset::Aero)
    }

    pub fn from_key(raw: &str) -> Self {
        match canonical_theme_key(raw) {
            Some("paper") => ThemePreset::Paper,
            Some("blush") => ThemePreset::Blush,
            Some("aero") => ThemePreset::Aero,
            Some("ocean") => ThemePreset::Ocean,
            Some("violet") => ThemePreset::Violet,
            Some("rose") => ThemePreset::Rose,
            Some("forest") => ThemePreset::Forest,
            Some("oled") => ThemePreset::Oled,
            _ => ThemePreset::Warm,
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            ThemePreset::Warm => Palette {
                ink: INK,
                muted: MUTED,
                faint: FAINT,
                keycap_text: KEYCAP_TEXT,
                accent: ORANGE,
                accent_soft: ORANGE_SOFT,
                green: GREEN,
                green_soft: GREEN_SOFT,
                prompt_green: PROMPT_GREEN,
                iris: IRIS,
                iris_soft: IRIS_SOFT,
                violet: VIOLET,
                mint: MINT,
                amber: AMBER,
                rose: ROSE,
                cyan: CYAN,
                warning_text: WARNING_TEXT,
                error_text: ERROR_TEXT,
                panel: Color {
                    r: CARD_TINT.r,
                    g: CARD_TINT.g,
                    b: CARD_TINT.b,
                    a: 1.0,
                },
                inset: INSET_TINT,
                surface_raised: SURFACE_RAISED,
                surface_soft: Color {
                    r: 0.005,
                    g: 0.005,
                    b: 0.004,
                    a: 1.0,
                },
                surface_selected: Color {
                    r: 0.008,
                    g: 0.007,
                    b: 0.006,
                    a: 1.0,
                },
                surface_hover: Color {
                    r: 0.010,
                    g: 0.009,
                    b: 0.008,
                    a: 1.0,
                },
                thumbnail_fill: Color {
                    r: 0.018,
                    g: 0.021,
                    b: 0.030,
                    a: 0.92,
                },
                preview_fill: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.24,
                },
                media_fill: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.28,
                },
                editor_fill: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.15,
                },
                tab_active_fill: TAB_ACTIVE_FILL,
                tab_active_border: TAB_ACTIVE_BORDER,
                selection_tint: SELECTION_TINT,
                selection_border: SELECTION_BORDER,
                border_faint: BORDER_FAINT,
                border_soft: BORDER_SOFT,
                dialog_fill: Color {
                    r: 0.006,
                    g: 0.007,
                    b: 0.006,
                    a: 0.985,
                },
                footer_fill: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.34,
                },
                scrim: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.46,
                },
                shadow: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.56,
                },
                brand_shadow: Color {
                    r: 0.0,
                    g: 0.0,
                    b: 0.0,
                    a: 0.42,
                },
                overlay: Color::WHITE,
                selected_ink: Color::WHITE,
                selected_muted: Color::WHITE.alpha(0.62),
                dialog_primary_text: Color::WHITE,
                tile_colors: TILE_COLORS,
            },
            ThemePreset::Paper => {
                let ink = rgb(0x1F1B16);
                let accent = rgb(0xC75A20);
                Palette {
                    ink,
                    muted: rgb(0x6C6256),
                    // Darkened from 0x857A6C: the old value measured ~3.8:1 on the paper panel,
                    // below WCAG AA for the subtitles and labels that use faint.
                    faint: rgb(0x75695B),
                    keycap_text: rgb(0x5A5146),
                    accent,
                    accent_soft: rgb(0xA84714),
                    green: rgb(0x3A8A5C),
                    green_soft: rgb(0x246B47),
                    prompt_green: rgb(0x3D7A56),
                    iris: rgb(0x3A8A5C),
                    iris_soft: rgb(0x246B47),
                    violet: rgb(0x6F4BA8),
                    mint: rgb(0x2E8B57),
                    amber: rgb(0xA86612),
                    rose: rgb(0xB32636),
                    cyan: rgb(0x1F7A8C),
                    warning_text: rgb(0x8A5A12),
                    error_text: rgb(0xA61B2B),
                    panel: rgb(0xF7F2E8),
                    inset: rgba(0xEEE7DA, 0.94),
                    surface_raised: rgba(0xFFFDF8, 0.98),
                    surface_soft: rgb(0xF1EADF),
                    surface_selected: rgb(0xFDF6EA),
                    surface_hover: rgb(0xF9F1E3),
                    thumbnail_fill: rgba(0xE6DED1, 0.95),
                    preview_fill: rgba(0xEAE2D4, 0.96),
                    media_fill: rgba(0xE5DCCD, 0.96),
                    editor_fill: rgba(0xEEE7DA, 0.96),
                    tab_active_fill: rgb(0xE8DFD0),
                    tab_active_border: rgb(0xC9BBA5),
                    selection_tint: rgb(0xF5E7D7),
                    selection_border: rgb(0xC8B49A),
                    border_faint: ink.alpha(0.10),
                    border_soft: ink.alpha(0.16),
                    dialog_fill: rgba(0xFCF8F0, 0.985),
                    footer_fill: rgba(0xE9E0D1, 0.55),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.18,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.14,
                    },
                    overlay: ink,
                    selected_ink: rgb(0x1A1612),
                    selected_muted: rgb(0x5F5549),
                    // Dark red stays readable on the pale rose primary dialog button tint.
                    dialog_primary_text: rgb(0xA61B2B),
                    tile_colors: [
                        rgb(0x6C6256),
                        accent,
                        rgb(0x3D7A56),
                        rgb(0x5A5146),
                        rgb(0xA84714),
                        rgb(0x6C6256),
                    ],
                }
            }
            ThemePreset::Blush => {
                let ink = rgb(0x2F1722);
                let accent = rgb(0x9D2548);
                Palette {
                    ink,
                    muted: rgb(0x68424F),
                    // Darkened from 0x8F6B77: the old value measured 3.30:1 on the blush panel,
                    // below WCAG AA for the subtitles and labels that use faint.
                    faint: rgb(0x755060),
                    keycap_text: rgb(0x5F3A47),
                    accent,
                    accent_soft: rgb(0x7E1B3A),
                    green: rgb(0x2D7C5E),
                    green_soft: rgb(0x236349),
                    prompt_green: rgb(0x2D7C5E),
                    iris: rgb(0x2D7C5E),
                    iris_soft: rgb(0x236349),
                    violet: rgb(0x72449B),
                    mint: rgb(0x2D7C5E),
                    amber: rgb(0x995E1A),
                    rose: rgb(0xA82042),
                    cyan: rgb(0x1F6F7C),
                    warning_text: rgb(0x805010),
                    error_text: rgb(0x991A33),
                    panel: rgb(0xF6D0DB),
                    inset: rgb(0xFBE3EA),
                    surface_raised: rgba(0xFFF1F5, 0.98),
                    surface_soft: rgb(0xEFC5D2),
                    surface_selected: rgb(0xFBE3EA),
                    surface_hover: rgb(0xF8D9E3),
                    thumbnail_fill: rgba(0xEBC0CE, 0.95),
                    preview_fill: rgba(0xF0C5D3, 0.96),
                    media_fill: rgba(0xEABDCC, 0.96),
                    editor_fill: rgba(0xF1C2D1, 0.96),
                    tab_active_fill: rgb(0xEFC0CF),
                    tab_active_border: rgb(0xC88EA1),
                    selection_tint: rgb(0xFBE3EA),
                    selection_border: rgb(0xC9899D),
                    border_faint: ink.alpha(0.10),
                    border_soft: ink.alpha(0.16),
                    dialog_fill: rgba(0xFFF2F6, 0.985),
                    footer_fill: rgba(0xEAB9C8, 0.55),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.18,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.14,
                    },
                    overlay: ink,
                    selected_ink: rgb(0x2A1420),
                    selected_muted: rgb(0x603B48),
                    dialog_primary_text: rgb(0x7E1B3A),
                    tile_colors: [
                        rgb(0x68424F),
                        accent,
                        rgb(0x2D7C5E),
                        rgb(0x5F3A47),
                        rgb(0x7E1B3A),
                        rgb(0x68424F),
                    ],
                }
            }
            ThemePreset::Aero => {
                // Text roles sit over the live water backdrop, not just the flat panel, so they
                // are deliberately darker than a panel-only contrast pass would require.
                let ink = rgb(0x03151F);
                let accent = rgb(0x0077B6);
                Palette {
                    ink,
                    muted: rgb(0x071E2A),
                    faint: rgb(0x0E2836),
                    keycap_text: rgb(0x051B28),
                    accent,
                    accent_soft: rgb(0x003B66),
                    green: rgb(0x168A45),
                    green_soft: rgb(0x0F6B35),
                    prompt_green: rgb(0x0F6E38),
                    iris: rgb(0x168A45),
                    iris_soft: rgb(0x0F6B35),
                    violet: rgb(0x4D54C8),
                    mint: rgb(0x168A45),
                    amber: rgb(0x965E06),
                    rose: rgb(0xB8294A),
                    cyan: rgb(0x007EA7),
                    warning_text: rgb(0x7A4B00),
                    error_text: rgb(0x991934),
                    panel: rgb(0xC6ECFC),
                    inset: rgba(0xF5FDFF, 0.88),
                    surface_raised: rgba(0xFFFFFF, 0.93),
                    surface_soft: rgba(0xE8F8FF, 0.76),
                    surface_selected: rgba(0xFFFFFF, 0.88),
                    surface_hover: rgba(0xFFFFFF, 0.72),
                    thumbnail_fill: rgba(0xE6F8FF, 0.92),
                    preview_fill: rgba(0xEFFBFF, 0.56),
                    media_fill: rgba(0xDCF5FE, 0.84),
                    editor_fill: rgba(0xEFFBFF, 0.86),
                    tab_active_fill: rgba(0xFFFFFF, 0.88),
                    tab_active_border: rgb(0x2F9ED8),
                    selection_tint: rgba(0xFFFFFF, 0.86),
                    selection_border: rgb(0x1E92D2),
                    border_faint: ink.alpha(0.12),
                    border_soft: ink.alpha(0.22),
                    dialog_fill: rgba(0xF2FCFF, 0.97),
                    footer_fill: rgba(0xEEFBFF, 0.72),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.20,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.16,
                    },
                    overlay: ink,
                    selected_ink: rgb(0x021018),
                    selected_muted: rgb(0x071E2A),
                    dialog_primary_text: rgb(0x7F1730),
                    tile_colors: [
                        rgb(0x1C5A73),
                        accent,
                        rgb(0x168A45),
                        rgb(0x0087A8),
                        rgb(0x00588A),
                        rgb(0x2B7A4B),
                    ],
                }
            }
            ThemePreset::Ocean => {
                let ink = rgb(0xE2EEF6);
                let accent = rgb(0x3D9EFF);
                Palette {
                    ink,
                    muted: rgb(0x8FA7B8),
                    faint: rgb(0x526B7D),
                    keycap_text: rgb(0xA8C0D0),
                    accent,
                    accent_soft: rgb(0x7EC8FF),
                    green: rgb(0x45C7B8),
                    green_soft: rgb(0x7FE3D4),
                    prompt_green: rgb(0x3FA7A0),
                    iris: rgb(0x45C7B8),
                    iris_soft: rgb(0x7FE3D4),
                    violet: rgb(0x8C7DFF),
                    mint: rgb(0x45C7B8),
                    amber: rgb(0xF0B44C),
                    rose: rgb(0xFF647C),
                    cyan: rgb(0x5FD6E8),
                    warning_text: rgb(0xFFD18A),
                    error_text: rgb(0xFFA0AC),
                    panel: rgb(0x07131D),
                    inset: rgba(0x050E16, 0.90),
                    surface_raised: rgba(0x0D2230, 0.98),
                    surface_soft: rgb(0x081824),
                    surface_selected: rgb(0x0A1E2D),
                    surface_hover: rgb(0x0C2232),
                    thumbnail_fill: rgba(0x0A1A27, 0.92),
                    preview_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.24,
                    },
                    media_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    editor_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.15,
                    },
                    tab_active_fill: rgb(0x0F2A3B),
                    tab_active_border: rgb(0x1C4560),
                    selection_tint: rgb(0x0B2232),
                    selection_border: rgb(0x1D4A63),
                    border_faint: ink.alpha(0.09),
                    border_soft: ink.alpha(0.14),
                    dialog_fill: rgba(0x07131D, 0.985),
                    footer_fill: rgba(0x020A10, 0.42),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.50,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.58,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.45,
                    },
                    overlay: Color::WHITE,
                    selected_ink: rgb(0xF4FBFF),
                    selected_muted: rgb(0xB9D2E2),
                    dialog_primary_text: Color::WHITE,
                    tile_colors: [
                        rgb(0x8FA7B8),
                        accent,
                        rgb(0x3FA7A0),
                        rgb(0xA8C0D0),
                        rgb(0x7EC8FF),
                        rgb(0x8FA7B8),
                    ],
                }
            }
            ThemePreset::Violet => {
                let ink = rgb(0xEFE8FA);
                let accent = rgb(0x9C6BFF);
                Palette {
                    ink,
                    muted: rgb(0xAC9FC2),
                    faint: rgb(0x655A7A),
                    keycap_text: rgb(0xC0B3D4),
                    accent,
                    accent_soft: rgb(0xC3A2FF),
                    green: rgb(0x56D6A4),
                    green_soft: rgb(0x8CEAC2),
                    prompt_green: rgb(0x6CB89A),
                    iris: rgb(0x56D6A4),
                    iris_soft: rgb(0x8CEAC2),
                    violet: accent,
                    mint: rgb(0x56D6A4),
                    amber: rgb(0xF0B45A),
                    rose: rgb(0xFF6B8E),
                    cyan: rgb(0x7CD8E8),
                    warning_text: rgb(0xFFD18A),
                    error_text: rgb(0xFFA3B8),
                    panel: rgb(0x100B1A),
                    inset: rgba(0x0A0712, 0.90),
                    surface_raised: rgba(0x191226, 0.98),
                    surface_soft: rgb(0x120D1E),
                    surface_selected: rgb(0x171026),
                    surface_hover: rgb(0x1B132B),
                    thumbnail_fill: rgba(0x130E20, 0.92),
                    preview_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.24,
                    },
                    media_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    editor_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.15,
                    },
                    tab_active_fill: rgb(0x1F1630),
                    tab_active_border: rgb(0x352654),
                    selection_tint: rgb(0x1B132B),
                    selection_border: rgb(0x3A2A5C),
                    border_faint: ink.alpha(0.09),
                    border_soft: ink.alpha(0.14),
                    dialog_fill: rgba(0x100B1A, 0.985),
                    footer_fill: rgba(0x06030C, 0.42),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.50,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.58,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.45,
                    },
                    overlay: Color::WHITE,
                    selected_ink: rgb(0xF7F2FF),
                    selected_muted: rgb(0xC8BBDD),
                    dialog_primary_text: Color::WHITE,
                    tile_colors: [
                        rgb(0xAC9FC2),
                        accent,
                        rgb(0x6CB89A),
                        rgb(0xC0B3D4),
                        rgb(0xC3A2FF),
                        rgb(0xAC9FC2),
                    ],
                }
            }
            ThemePreset::Rose => {
                let ink = rgb(0xFAE9EE);
                let accent = rgb(0xFF5C7A);
                Palette {
                    ink,
                    muted: rgb(0xC09AA6),
                    faint: rgb(0x77535F),
                    keycap_text: rgb(0xD6B0BC),
                    accent,
                    accent_soft: rgb(0xFF9AAE),
                    green: rgb(0x58D2A0),
                    green_soft: rgb(0x8CE8C0),
                    prompt_green: rgb(0x6DB894),
                    iris: rgb(0x58D2A0),
                    iris_soft: rgb(0x8CE8C0),
                    violet: rgb(0xC48BFF),
                    mint: rgb(0x58D2A0),
                    amber: rgb(0xF2B45E),
                    rose: rgb(0xFF4D6D),
                    cyan: rgb(0x77D8E0),
                    warning_text: rgb(0xFFD18A),
                    error_text: rgb(0xFFA8B4),
                    panel: rgb(0x190B11),
                    inset: rgba(0x10060B, 0.90),
                    surface_raised: rgba(0x241118, 0.98),
                    surface_soft: rgb(0x1D0D14),
                    surface_selected: rgb(0x26121A),
                    surface_hover: rgb(0x2B151E),
                    thumbnail_fill: rgba(0x200F16, 0.92),
                    preview_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.24,
                    },
                    media_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    editor_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.15,
                    },
                    tab_active_fill: rgb(0x2E1620),
                    tab_active_border: rgb(0x4C2434),
                    selection_tint: rgb(0x2A141D),
                    selection_border: rgb(0x532739),
                    border_faint: ink.alpha(0.09),
                    border_soft: ink.alpha(0.14),
                    dialog_fill: rgba(0x190B11, 0.985),
                    footer_fill: rgba(0x090306, 0.42),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.50,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.58,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.45,
                    },
                    overlay: Color::WHITE,
                    selected_ink: rgb(0xFFF4F7),
                    selected_muted: rgb(0xD8B9C2),
                    dialog_primary_text: Color::WHITE,
                    tile_colors: [
                        rgb(0xC09AA6),
                        accent,
                        rgb(0x6DB894),
                        rgb(0xD6B0BC),
                        rgb(0xFF9AAE),
                        rgb(0xC09AA6),
                    ],
                }
            }
            ThemePreset::Forest => {
                let ink = rgb(0xE6F2EA);
                let accent = rgb(0x4FD68A);
                Palette {
                    ink,
                    muted: rgb(0x92AD9D),
                    faint: rgb(0x566E60),
                    keycap_text: rgb(0xA8C2B2),
                    accent,
                    accent_soft: rgb(0x8CEAB4),
                    green: rgb(0x45C7B8),
                    green_soft: rgb(0x7FE3D4),
                    prompt_green: rgb(0x46B083),
                    iris: rgb(0x45C7B8),
                    iris_soft: rgb(0x7FE3D4),
                    violet: rgb(0xB18BFF),
                    mint: rgb(0x45C7B8),
                    amber: rgb(0xF2B45E),
                    rose: rgb(0xFF667E),
                    cyan: rgb(0x63DBD6),
                    warning_text: rgb(0xFFD18A),
                    error_text: rgb(0xFFA3AE),
                    panel: rgb(0x09150E),
                    inset: rgba(0x050E08, 0.90),
                    surface_raised: rgba(0x11261A, 0.98),
                    surface_soft: rgb(0x0B1A11),
                    surface_selected: rgb(0x0E2116),
                    surface_hover: rgb(0x12291B),
                    thumbnail_fill: rgba(0x0D2015, 0.92),
                    preview_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.24,
                    },
                    media_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.28,
                    },
                    editor_fill: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.15,
                    },
                    tab_active_fill: rgb(0x123021),
                    tab_active_border: rgb(0x1E4D35),
                    selection_tint: rgb(0x0E2618),
                    selection_border: rgb(0x21523A),
                    border_faint: ink.alpha(0.09),
                    border_soft: ink.alpha(0.14),
                    dialog_fill: rgba(0x09150E, 0.985),
                    footer_fill: rgba(0x030A06, 0.42),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.50,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.58,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.45,
                    },
                    overlay: Color::WHITE,
                    selected_ink: rgb(0xF0FBF4),
                    selected_muted: rgb(0xB6D2C1),
                    dialog_primary_text: Color::WHITE,
                    tile_colors: [
                        rgb(0x92AD9D),
                        accent,
                        rgb(0x46B083),
                        rgb(0xA8C2B2),
                        rgb(0x8CEAB4),
                        rgb(0x92AD9D),
                    ],
                }
            }
            ThemePreset::Oled => {
                let ink = rgb(0xF7F7F7);
                let accent = rgb(0xF5F5F5);
                Palette {
                    ink,
                    muted: rgb(0xA6A6A6),
                    faint: rgb(0x6E6E6E),
                    keycap_text: rgb(0xC4C4C4),
                    accent,
                    accent_soft: rgb(0xCFCFCF),
                    green: rgb(0x8F8F8F),
                    green_soft: rgb(0xCFCFCF),
                    prompt_green: PROMPT_GREEN,
                    iris: accent,
                    iris_soft: rgb(0xCFCFCF),
                    violet: rgb(0xC58BFF),
                    mint: rgb(0x8F8F8F),
                    amber: rgb(0xFFC857),
                    rose: rgb(0xFF5C72),
                    cyan: rgb(0x62E6F0),
                    warning_text: rgb(0xFFD18A),
                    error_text: rgb(0xFFA3AE),
                    panel: rgb(0x000000),
                    inset: rgba(0x030303, 0.95),
                    surface_raised: rgba(0x0D0D0D, 0.98),
                    surface_soft: rgb(0x050505),
                    surface_selected: rgb(0x0E0E0E),
                    surface_hover: rgb(0x111111),
                    thumbnail_fill: rgba(0x0A0A0A, 0.95),
                    preview_fill: rgba(0x0E0E0E, 0.96),
                    media_fill: rgba(0x111111, 0.96),
                    editor_fill: rgba(0x0B0B0B, 0.96),
                    tab_active_fill: rgb(0x141414),
                    tab_active_border: rgb(0x3A3A3A),
                    selection_tint: rgb(0x121212),
                    selection_border: rgb(0x454545),
                    border_faint: ink.alpha(0.10),
                    border_soft: ink.alpha(0.16),
                    dialog_fill: rgba(0x050505, 0.985),
                    footer_fill: rgba(0x000000, 0.55),
                    scrim: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.65,
                    },
                    shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.65,
                    },
                    brand_shadow: Color {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.50,
                    },
                    overlay: Color::WHITE,
                    selected_ink: rgb(0xFFFFFF),
                    selected_muted: rgb(0xBDBDBD),
                    dialog_primary_text: Color::WHITE,
                    tile_colors: [
                        rgb(0xA6A6A6),
                        accent,
                        rgb(0x8F8F8F),
                        rgb(0xC4C4C4),
                        rgb(0xCFCFCF),
                        rgb(0xA6A6A6),
                    ],
                }
            }
        }
    }
}

/// Complete colour palette for the active theme.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub ink: Color,
    pub muted: Color,
    pub faint: Color,
    pub keycap_text: Color,
    pub accent: Color,
    pub accent_soft: Color,
    pub green: Color,
    pub green_soft: Color,
    pub prompt_green: Color,
    pub iris: Color,
    pub iris_soft: Color,
    pub violet: Color,
    pub mint: Color,
    pub amber: Color,
    pub rose: Color,
    pub cyan: Color,
    pub warning_text: Color,
    pub error_text: Color,
    pub panel: Color,
    pub inset: Color,
    pub surface_raised: Color,
    pub surface_soft: Color,
    pub surface_selected: Color,
    pub surface_hover: Color,
    pub thumbnail_fill: Color,
    pub preview_fill: Color,
    pub media_fill: Color,
    pub editor_fill: Color,
    pub tab_active_fill: Color,
    pub tab_active_border: Color,
    pub selection_tint: Color,
    pub selection_border: Color,
    pub border_faint: Color,
    pub border_soft: Color,
    pub dialog_fill: Color,
    pub footer_fill: Color,
    pub scrim: Color,
    pub shadow: Color,
    pub brand_shadow: Color,
    pub overlay: Color,
    pub selected_ink: Color,
    pub selected_muted: Color,
    pub dialog_primary_text: Color,
    pub tile_colors: [Color; 6],
}

fn rgb(hex: u32) -> Color {
    from_srgb8([
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    ])
}

fn rgba(hex: u32, alpha: f32) -> Color {
    rgb(hex).alpha(alpha)
}

#[derive(Clone, Copy, Debug)]
struct AppearanceState {
    theme: ThemePreset,
    palette: Palette,
    panel_opacity: u8,
    font_scale: u8,
    acrylic: bool,
}

impl AppearanceState {
    fn new(theme: ThemePreset, panel_opacity: u8, font_scale: u8, acrylic: bool) -> Self {
        Self {
            theme,
            palette: theme.palette(),
            panel_opacity: panel_opacity.clamp(PANEL_OPACITY_MIN, PANEL_OPACITY_MAX),
            font_scale: font_scale.clamp(FONT_SCALE_MIN, FONT_SCALE_MAX),
            acrylic,
        }
    }
}

impl Default for AppearanceState {
    fn default() -> Self {
        Self::new(
            ThemePreset::Warm,
            DEFAULT_PANEL_OPACITY,
            DEFAULT_FONT_SCALE,
            true,
        )
    }
}

thread_local! {
    static APPEARANCE: Cell<AppearanceState> = Cell::new(AppearanceState::default());
}

/// Apply live appearance settings (stored per thread so tests stay isolated).
pub fn set_appearance(theme: &str, panel_opacity: u8, font_scale: u8, acrylic: bool) {
    APPEARANCE.with(|cell| {
        cell.set(AppearanceState::new(
            ThemePreset::from_key(theme),
            panel_opacity,
            font_scale,
            acrylic,
        ));
    });
}

fn with_palette<R>(f: impl FnOnce(&Palette) -> R) -> R {
    APPEARANCE.with(|cell| f(&cell.get().palette))
}

#[cfg(test)]
pub fn theme_key() -> &'static str {
    APPEARANCE.with(|cell| cell.get().theme.key())
}

pub fn theme_is_light() -> bool {
    APPEARANCE.with(|cell| cell.get().theme.is_light())
}

/// Whether the active theme paints an animated shader backdrop behind the card contents.
pub fn animated_backdrop_enabled() -> bool {
    APPEARANCE.with(|cell| cell.get().theme.uses_animated_backdrop())
}

/// Soft text halo `(blur_radius, color)` behind floating text for legibility across themes.
pub fn text_glow() -> (f32, Color) {
    if animated_backdrop_enabled() {
        (3.5, from_srgb8([255, 255, 255]).alpha(0.88))
    } else if theme_is_light() {
        (3.0, from_srgb8([255, 255, 255]).alpha(0.72))
    } else {
        (
            3.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.62,
            },
        )
    }
}

/// Opaque background for the standalone Settings window content pane.
pub fn settings_window_bg() -> Color {
    with_palette(|p| Color {
        r: p.surface_soft.r,
        g: p.surface_soft.g,
        b: p.surface_soft.b,
        a: 1.0,
    })
}

/// Opaque sidebar surface for the standalone Settings window.
pub fn settings_sidebar_bg() -> Color {
    with_palette(|p| Color {
        r: p.panel.r,
        g: p.panel.g,
        b: p.panel.b,
        a: 1.0,
    })
}

/// Card surface used for grouped Settings rows.
pub fn settings_card_fill() -> Color {
    with_palette(|p| Color {
        r: p.surface_raised.r,
        g: p.surface_raised.g,
        b: p.surface_raised.b,
        a: 1.0,
    })
}

/// Card border used for grouped Settings rows.
pub fn settings_card_border() -> Color {
    border_soft()
}

pub fn ink() -> Color {
    with_palette(|p| p.ink)
}

pub fn muted() -> Color {
    with_palette(|p| p.muted)
}

pub fn faint() -> Color {
    with_palette(|p| p.faint)
}

pub fn keycap_text() -> Color {
    with_palette(|p| p.keycap_text)
}

pub fn accent() -> Color {
    with_palette(|p| p.accent)
}

pub fn accent_soft() -> Color {
    with_palette(|p| p.accent_soft)
}

pub fn green() -> Color {
    with_palette(|p| p.green)
}

pub fn green_soft() -> Color {
    with_palette(|p| p.green_soft)
}

pub fn prompt_green() -> Color {
    with_palette(|p| p.prompt_green)
}

pub fn iris() -> Color {
    with_palette(|p| p.iris)
}

pub fn iris_soft() -> Color {
    with_palette(|p| p.iris_soft)
}

pub fn violet() -> Color {
    with_palette(|p| p.violet)
}

pub fn mint() -> Color {
    with_palette(|p| p.mint)
}

pub fn amber() -> Color {
    with_palette(|p| p.amber)
}

pub fn rose() -> Color {
    with_palette(|p| p.rose)
}

pub fn cyan() -> Color {
    with_palette(|p| p.cyan)
}

pub fn warning_text() -> Color {
    with_palette(|p| p.warning_text)
}

pub fn error_text() -> Color {
    with_palette(|p| p.error_text)
}

pub fn inset_tint() -> Color {
    with_palette(|p| p.inset)
}

pub fn surface_raised() -> Color {
    with_palette(|p| p.surface_raised)
}

pub fn surface_soft() -> Color {
    with_palette(|p| p.surface_soft)
}

pub fn surface_selected() -> Color {
    with_palette(|p| p.surface_selected)
}

pub fn surface_hover() -> Color {
    with_palette(|p| p.surface_hover)
}

pub fn thumbnail_fill() -> Color {
    with_palette(|p| p.thumbnail_fill)
}

pub fn preview_fill() -> Color {
    with_palette(|p| p.preview_fill)
}

pub fn media_fill() -> Color {
    with_palette(|p| p.media_fill)
}

pub fn editor_fill() -> Color {
    with_palette(|p| p.editor_fill)
}

pub fn tab_active_fill() -> Color {
    with_palette(|p| p.tab_active_fill)
}

pub fn tab_active_border() -> Color {
    with_palette(|p| p.tab_active_border)
}

pub fn selection_tint() -> Color {
    with_palette(|p| p.selection_tint)
}

pub fn selection_border() -> Color {
    with_palette(|p| p.selection_border)
}

pub fn border_faint() -> Color {
    with_palette(|p| p.border_faint)
}

pub fn border_soft() -> Color {
    with_palette(|p| p.border_soft)
}

pub fn dialog_fill() -> Color {
    with_palette(|p| p.dialog_fill)
}

pub fn footer_fill() -> Color {
    with_palette(|p| p.footer_fill)
}

pub fn scrim() -> Color {
    with_palette(|p| p.scrim)
}

pub fn shadow() -> Color {
    with_palette(|p| p.shadow)
}

pub fn brand_shadow() -> Color {
    with_palette(|p| p.brand_shadow)
}

pub fn overlay() -> Color {
    with_palette(|p| p.overlay)
}

/// Translucent surface overlay. Uses white on dark themes and ink on light themes.
pub fn veil(alpha: f32) -> Color {
    alpha_color(overlay(), alpha)
}

pub fn selected_ink() -> Color {
    with_palette(|p| p.selected_ink)
}

pub fn selected_muted() -> Color {
    with_palette(|p| p.selected_muted)
}

pub fn dialog_primary_text() -> Color {
    with_palette(|p| p.dialog_primary_text)
}

pub fn panel_opacity_percent() -> u8 {
    APPEARANCE.with(|cell| cell.get().panel_opacity)
}

pub fn font_scale_percent() -> u8 {
    APPEARANCE.with(|cell| cell.get().font_scale)
}

pub fn acrylic_enabled() -> bool {
    APPEARANCE.with(|cell| {
        let state = cell.get();
        state.acrylic && !state.theme.is_light()
    })
}

/// Opaque panel fill for themes that paint their own backdrop layer.
pub fn panel_solid() -> Color {
    with_palette(|p| Color {
        r: p.panel.r,
        g: p.panel.g,
        b: p.panel.b,
        a: 1.0,
    })
}

/// Light themes never render below this panel opacity: they have no Acrylic blur to soften
/// whatever shows through, so the desktop or live scenery would cut straight across text.
/// The configured value still applies above the floor, and dark themes are unaffected.
pub const LIGHT_PANEL_OPACITY_FLOOR: f32 = 0.98;

/// Static border alpha for the footer Actions button on light themes while the glow shader is
/// active. Deliberately subtle (Carbon-style): the vivid animated ring carries the button's
/// visibility there, so the static ring stays quiet instead of masking the animation.
pub const LIGHT_ACTIONS_BORDER_ALPHA: f32 = 0.6;

/// Static border alpha on light themes when the glow shader is unavailable (reduced motion,
/// software CPU, compile failure): with no animation to carry visibility, the border goes
/// near-solid so the button stays defined (3:1+ as rendered against the footer backdrop).
pub const LIGHT_ACTIONS_BORDER_ALPHA_FALLBACK: f32 = 0.95;

pub fn panel_opacity_fraction() -> f32 {
    let configured = f32::from(panel_opacity_percent()) / 100.0;
    if theme_is_light() {
        configured.max(LIGHT_PANEL_OPACITY_FLOOR)
    } else {
        configured
    }
}

/// Panel tint with the configured opacity applied.
pub fn panel_tint() -> Color {
    let alpha = panel_opacity_fraction();
    with_palette(|p| Color {
        r: p.panel.r,
        g: p.panel.g,
        b: p.panel.b,
        a: alpha,
    })
}

pub fn style(size: f32, weight: f32) -> TextStyle {
    let scale = f32::from(font_scale_percent()) / 100.0;
    TextStyle::new(size * scale, weight)
}

fn alpha_color(color: Color, a: f32) -> Color {
    color.alpha(a.clamp(0.0, 1.0))
}

pub fn alpha(color: Color, a: f32) -> Color {
    color.alpha(a.clamp(0.0, 1.0))
}

pub fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn actions_count_fg(p: &Palette) -> Color {
    mix(p.accent, p.ink, 0.55)
}

fn glow_color_for(preset: ThemePreset, p: &Palette) -> Color {
    match preset {
        ThemePreset::Paper => rgb(0xFF6A00),
        ThemePreset::Blush => rgb(0xD6337F),
        ThemePreset::Aero => rgb(0x0EA5E9),
        _ => p.accent,
    }
}

/// Vivid glow color for the footer Actions button's animated ring. Light themes use a
/// brighter, more saturated variant of the accent: on a near-white panel a ring cannot be
/// brighter than its surroundings, so the moving outline reads as bright through vivid chroma
/// plus a near-white comet core instead of luminance. Dark themes use the plain accent,
/// matching the existing Carbon look.
pub fn actions_glow_color() -> Color {
    APPEARANCE.with(|cell| {
        let state = cell.get();
        glow_color_for(state.theme, &state.palette)
    })
}

/// Count badge color inside the footer Actions button. Light themes darken the accent toward
/// ink: pure accent on the translucent fill measured as low as 2.4:1 on hover (below AA),
/// while the darkened mix keeps the accent hue and stays above 4.5:1 in every state.
pub fn actions_button_count_fg() -> Color {
    if theme_is_light() {
        with_palette(actions_count_fg)
    } else {
        accent_soft()
    }
}

fn srgb_channel_to_linear(v: u8) -> f32 {
    let s = f32::from(v) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

/// Convert 8-bit sRGB (as stored in `#rrggbb` clipboard colours) to Rune's linear-light Color.
pub fn from_srgb8(rgb: [u8; 3]) -> Color {
    Color {
        r: srgb_channel_to_linear(rgb[0]),
        g: srgb_channel_to_linear(rgb[1]),
        b: srgb_channel_to_linear(rgb[2]),
        a: 1.0,
    }
}

/// Stable FNV-1a hash so tile colours never depend on `RandomState`.
pub fn stable_hash(text: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Deterministic accent colour for an item id.
pub fn tile_color(id: &str) -> Color {
    let index = (stable_hash(id) % 6) as usize;
    with_palette(|p| p.tile_colors[index])
}

/// First visible alphanumeric character, uppercased, for monogram fallbacks.
pub fn monogram(text: &str) -> String {
    text.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "•".to_owned())
}

/// Warm charcoal behind the active row / option (sRGB #181614).
pub const SELECTION_TINT: Color = Color {
    r: 0.0091,
    g: 0.0080,
    b: 0.0070,
    a: 1.0,
};

/// Smooth, unhurried spring pair for typing and UI content entrances (instant exit prevents ghosting).
pub const ENTER_SPRINGS: SpringPair = SpringPair::new(Spring::new(0.50, 0.0), Spring::NONE);
pub const ROW_MOTION: Spring = Spring::new(0.32, 0.0);
pub const CARD_MOTION: Spring = Spring::new(0.36, 0.0);
/// Crisp, non-jelly springs for scope/settings/filter tab switching.
pub const TAB_MOTION: Spring = Spring::new(0.14, 0.0);
pub const TAB_ENTER_SPRINGS: SpringPair = SpringPair::new(Spring::new(0.18, 0.0), Spring::NONE);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_decoding_matches_known_linear_values() {
        let black = from_srgb8([0, 0, 0]);
        assert_eq!(black.r, 0.0);
        let white = from_srgb8([255, 255, 255]);
        assert!((white.r - 1.0).abs() < 1e-5);
        let mid = from_srgb8([128, 128, 128]);
        assert!(mid.r > 0.2 && mid.r < 0.23, "128 sRGB ≈ 0.216 linear");
    }

    fn relative_luminance(color: Color) -> f32 {
        0.2126 * color.r + 0.7152 * color.g + 0.0722 * color.b
    }

    fn contrast_ratio(a: Color, b: Color) -> f32 {
        let la = relative_luminance(a);
        let lb = relative_luminance(b);
        let (light, dark) = if la >= lb { (la, lb) } else { (lb, la) };
        (light + 0.05) / (dark + 0.05)
    }

    #[test]
    fn light_theme_text_roles_meet_wcag_aa_on_their_panels() {
        // Guards the legibility pass: faint/muted text and the translucent Actions button must
        // stay readable on every light theme panel (paper, blush, aero). Note: aero text really
        // renders over the live water backdrop, not the flat panel color - the strengthened
        // frosted veil (aero_water.wgsl) plus the 98% panel opacity floor are what protect that
        // case; this test guards the palette-level roles and the button's pure-color states.
        for preset in [ThemePreset::Paper, ThemePreset::Blush, ThemePreset::Aero] {
            let p = preset.palette();
            let panel = Color {
                r: p.panel.r,
                g: p.panel.g,
                b: p.panel.b,
                a: 1.0,
            };
            for (role, color) in [
                ("ink", p.ink),
                ("muted", p.muted),
                ("faint", p.faint),
                ("keycap_text", p.keycap_text),
            ] {
                let ratio = contrast_ratio(color, panel);
                assert!(
                    ratio >= 4.5,
                    "{preset:?} {role} measures {ratio:.2}:1 on the panel, below WCAG AA"
                );
            }
            // The translucent light-theme Actions button, measured as rendered: linear-space
            // compositing over the footer backdrop (footer_fill over the panel), the chain the
            // button actually paints in. Ink label on the rest and hover fills, the count
            // badge (the same mix actions_button_count_fg wires up) on both fills, and the
            // static accent border (LIGHT_ACTIONS_BORDER_ALPHA) against the footer backdrop.
            let footer_bg = mix(
                panel,
                Color {
                    r: p.footer_fill.r,
                    g: p.footer_fill.g,
                    b: p.footer_fill.b,
                    a: 1.0,
                },
                p.footer_fill.a,
            );
            let rest_fill = mix(footer_bg, p.accent, 0.20);
            let hover_fill = mix(footer_bg, p.accent, 0.32);
            for (state, fill) in [("rest", rest_fill), ("hover", hover_fill)] {
                let label = contrast_ratio(p.ink, fill);
                assert!(
                    label >= 4.5,
                    "{preset:?} ink label on the {state} button fill measures {label:.2}:1, below WCAG AA"
                );
                let count = contrast_ratio(actions_count_fg(&p), fill);
                assert!(
                    count >= 4.5,
                    "{preset:?} count badge on the {state} button fill measures {count:.2}:1, below WCAG AA"
                );
            }
            // Carbon-style light treatment: while the glow shader is active the static border
            // is deliberately quiet (the vivid animated ring carries the button's visibility),
            // so it keeps only a documented floor; the no-animation fallback path goes
            // near-solid and must hold 3:1. The vivid ring itself must never wash out.
            let quiet = contrast_ratio(
                mix(footer_bg, p.accent, LIGHT_ACTIONS_BORDER_ALPHA),
                footer_bg,
            );
            assert!(
                quiet >= 1.5,
                "{preset:?} quiet static border measures {quiet:.2}:1 against the footer backdrop, below the documented floor"
            );
            let fallback = contrast_ratio(
                mix(footer_bg, p.accent, LIGHT_ACTIONS_BORDER_ALPHA_FALLBACK),
                footer_bg,
            );
            assert!(
                fallback >= 3.0,
                "{preset:?} fallback border measures {fallback:.2}:1 against the footer backdrop, below WCAG non-text contrast"
            );
            let ring = contrast_ratio(glow_color_for(preset, &p), footer_bg);
            assert!(
                ring >= 2.0,
                "{preset:?} vivid glow ring measures {ring:.2}:1 against the footer backdrop, below the documented floor"
            );
        }
    }

    #[test]
    fn appearance_controls_theme_panel_opacity_font_scale_and_acrylic() {
        assert_eq!(theme_key(), "warm");
        assert_eq!(accent(), ORANGE);
        assert_eq!(accent_soft(), ORANGE_SOFT);
        assert_eq!(panel_opacity_percent(), 92);
        assert_eq!(font_scale_percent(), 100);
        assert!(acrylic_enabled());
        assert_eq!(style(10.0, 500.0).size, 10.0);

        set_appearance("ocean", 75, 120, false);
        assert_eq!(theme_key(), "ocean");
        assert_eq!(accent(), ThemePreset::Ocean.palette().accent);
        assert_eq!(accent_soft(), ThemePreset::Ocean.palette().accent_soft);
        assert_ne!(accent(), ORANGE);
        assert_eq!(panel_opacity_percent(), 75);
        assert!((panel_tint().a - 0.75).abs() < 1e-6);
        assert_eq!(font_scale_percent(), 120);
        assert!((style(10.0, 500.0).size - 12.0).abs() < 1e-6);
        assert!(!acrylic_enabled());

        // Paper is light and always uses a solid tint instead of dark Acrylic.
        set_appearance("paper", 92, 100, true);
        assert_eq!(theme_key(), "paper");
        assert!(theme_is_light());
        assert!(!acrylic_enabled());
        assert!(relative_luminance(panel_tint()) > 0.7);
        assert!(relative_luminance(veil(0.25)) < 0.1);
        // Light themes render at the 98% floor regardless of the configured value; the
        // configured percent is preserved as-is (Settings and config round-trips see it).
        assert_eq!(panel_opacity_percent(), 92);
        assert!((panel_opacity_fraction() - LIGHT_PANEL_OPACITY_FLOOR).abs() < 1e-6);
        set_appearance("paper", 60, 100, true);
        assert_eq!(panel_opacity_percent(), 60);
        assert!((panel_opacity_fraction() - LIGHT_PANEL_OPACITY_FLOOR).abs() < 1e-6);
        set_appearance("paper", 100, 100, true);
        assert!((panel_opacity_fraction() - 1.0).abs() < 1e-6);
        set_appearance("paper", 92, 100, true);

        // Blush is the second light theme: pale pink panel with dark plum ink.
        set_appearance("petal", 92, 100, true);
        assert_eq!(theme_key(), "blush");
        assert!(theme_is_light());
        assert!(!acrylic_enabled());
        assert!(relative_luminance(panel_tint()) > 0.6);
        assert!(ink().r < 0.1);

        // Frutiger Aero is the animated light aqua theme; it never uses Acrylic.
        set_appearance("frutiger aero", 92, 100, true);
        assert_eq!(theme_key(), "aero");
        assert!(theme_is_light());
        assert!(!acrylic_enabled());
        assert!(animated_backdrop_enabled());
        assert!(relative_luminance(panel_tint()) > 0.6);
        assert!(ink().r < 0.1);
        set_appearance("blush", 92, 100, true);
        assert!(!animated_backdrop_enabled());

        // Unknown themes and out-of-range values fall back/clamp.
        set_appearance("nonsense", 10, 250, true);
        assert_eq!(theme_key(), "warm");
        assert_eq!(accent(), ORANGE);
        assert_eq!(panel_opacity_percent(), 60);
        assert_eq!(font_scale_percent(), 140);
        assert!(acrylic_enabled());
        set_appearance("warm", 92, 100, true);
    }

    #[test]
    fn themes_have_distinct_palettes_and_readable_contrast() {
        let mut panels = Vec::new();
        let mut accents = Vec::new();
        for theme in ThemePreset::ALL {
            let palette = theme.palette();
            panels.push((
                palette.panel.r.to_bits(),
                palette.panel.g.to_bits(),
                palette.panel.b.to_bits(),
            ));
            accents.push((
                palette.accent.r.to_bits(),
                palette.accent.g.to_bits(),
                palette.accent.b.to_bits(),
            ));
            assert!(
                contrast_ratio(palette.ink, palette.panel) >= 7.0,
                "{} ink contrast too low",
                theme.key()
            );
            assert!(
                contrast_ratio(palette.muted, palette.panel) >= 4.0,
                "{} muted contrast too low",
                theme.key()
            );
            assert_eq!(
                theme.is_light(),
                matches!(
                    theme,
                    ThemePreset::Paper | ThemePreset::Blush | ThemePreset::Aero
                )
            );
            assert_eq!(
                theme.uses_animated_backdrop(),
                matches!(theme, ThemePreset::Aero)
            );
        }
        panels.sort_unstable();
        panels.dedup();
        accents.sort_unstable();
        accents.dedup();
        assert_eq!(panels.len(), ThemePreset::ALL.len());
        assert_eq!(accents.len(), ThemePreset::ALL.len());

        assert!(relative_luminance(ThemePreset::Warm.palette().panel) < 0.05);
        assert!(relative_luminance(ThemePreset::Paper.palette().panel) > 0.7);
        assert!(relative_luminance(ThemePreset::Paper.palette().preview_fill) > 0.5);
        assert!(relative_luminance(ThemePreset::Blush.palette().panel) > 0.6);
        assert!(relative_luminance(ThemePreset::Blush.palette().preview_fill) > 0.5);
        assert!(
            relative_luminance(ThemePreset::Blush.palette().inset)
                > relative_luminance(ThemePreset::Blush.palette().panel),
            "Blush side panels should be lighter than the blush background"
        );
        assert_eq!(
            ThemePreset::Blush.palette().inset,
            ThemePreset::Blush.palette().selection_tint,
            "Blush side panels should match the selected-row tint exactly"
        );
        assert!(
            relative_luminance(ThemePreset::Oled.palette().media_fill)
                > relative_luminance(ThemePreset::Oled.palette().panel)
        );
        assert_eq!(canonical_theme_key(" Warm Carbon "), Some("warm"));
        assert_eq!(canonical_theme_key("daylight"), Some("paper"));
        assert_eq!(canonical_theme_key("blush"), Some("blush"));
        assert_eq!(canonical_theme_key("petal"), Some("blush"));
        assert_eq!(canonical_theme_key("light pink"), Some("blush"));
        assert_eq!(canonical_theme_key("aero"), Some("aero"));
        assert_eq!(canonical_theme_key("frutiger aero"), Some("aero"));
        assert_eq!(canonical_theme_key("frutiger"), Some("aero"));
        assert_eq!(canonical_theme_key("aqua"), Some("aero"));
        assert_eq!(canonical_theme_key("water"), Some("aero"));
        assert!(relative_luminance(ThemePreset::Aero.palette().panel) > 0.6);
        assert!(relative_luminance(ThemePreset::Aero.palette().inset) > 0.7);
        assert_eq!(canonical_theme_key("pink"), Some("rose"));
        assert_eq!(canonical_theme_key("blue"), Some("ocean"));
        assert_eq!(canonical_theme_key("green"), Some("forest"));
        assert_eq!(canonical_theme_key("emerald"), Some("forest"));
        assert_eq!(canonical_theme_key("pure black"), Some("oled"));
        assert_eq!(canonical_theme_key("neon"), None);
        assert!(relative_luminance(ThemePreset::Forest.palette().panel) < 0.05);
        assert!(relative_luminance(ThemePreset::Oled.palette().panel) < 0.001);

        // Text glow and Settings container tokens adapt across Aero, light, and dark themes.
        set_appearance("aero", 92, 100, true);
        let (aero_r, aero_c) = text_glow();
        assert!((aero_r - 3.5).abs() < 1e-6);
        assert!((aero_c.r - 1.0).abs() < 1e-5 && (aero_c.a - 0.88).abs() < 1e-6);
        assert!((settings_window_bg().a - 1.0).abs() < 1e-6);
        assert!((settings_sidebar_bg().a - 1.0).abs() < 1e-6);
        assert!((settings_card_fill().a - 1.0).abs() < 1e-6);

        set_appearance("paper", 92, 100, true);
        let (paper_r, paper_c) = text_glow();
        assert!((paper_r - 3.0).abs() < 1e-6);
        assert!((paper_c.r - 1.0).abs() < 1e-5 && (paper_c.a - 0.72).abs() < 1e-6);
        assert_eq!(settings_window_bg(), surface_soft());
        assert_eq!(settings_sidebar_bg(), panel_solid());
        let card = settings_card_fill();
        let raised = surface_raised();
        assert!((card.r - raised.r).abs() < 1e-6 && (card.a - 1.0).abs() < 1e-6);

        set_appearance("warm", 92, 100, true);
        let (warm_r, warm_c) = text_glow();
        assert_eq!(warm_r, 3.0);
        assert_eq!(warm_c.r, 0.0);
        assert_eq!(warm_c.g, 0.0);
        assert_eq!(warm_c.b, 0.0);
        assert!((warm_c.a - 0.62).abs() < 1e-6);
        assert_eq!(settings_window_bg(), surface_soft());
        assert_eq!(settings_sidebar_bg(), panel_solid());
        let card = settings_card_fill();
        let raised = surface_raised();
        assert!((card.r - raised.r).abs() < 1e-6 && (card.a - 1.0).abs() < 1e-6);
    }

    #[test]
    fn layout_tokens_fit_ten_rows_and_two_headers() {
        // Inner card height = window - 2*inset.
        let card_h = WINDOW_SIZE.1 - 2.0 * PANEL_INSET;
        let chrome = HEADER_HEIGHT + FOOTER_HEIGHT + 2.0;
        let list_h = card_h - chrome - 12.0; // list padding
        let content = 10.0 * ROW_HEIGHT + 2.0 * SECTION_HEIGHT;
        assert!(
            content <= list_h,
            "10 rows + 2 headers ({content}) must fit list viewport ({list_h})"
        );
        const { assert!(ROW_HEIGHT >= 36.0 && ROW_HEIGHT <= 44.0) };
    }
}
