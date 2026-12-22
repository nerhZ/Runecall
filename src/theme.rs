//! Visual tokens for the warm carbon terminal command deck (`lymbery.dev` palette).
//!
//! Warm charcoal surfaces anchored to lymbery.dev (`#0E0D0C` background, `#ECEAE5` ink),
//! solar orange secondary colour, and terminal mint-green accents. Rune `Color` stores
//! linear-light sRGB; hex values noted in comments are decoded via pre-decoded constants or
//! `from_srgb8`.

use std::cell::Cell;

use rune::{Color, Spring, SpringPair, TextStyle};

/// Outer window size in logical points. Fits the card flush with zero outer padding so no
/// clipped rectangular shadow halo appears around rounded corners on Windows.
pub const WINDOW_SIZE: (f32, f32) = (960.0, 608.0);
pub const PANEL_INSET: f32 = 0.0;
pub const CARD_RADIUS: f32 = 18.0;

pub const HEADER_HEIGHT: f32 = 58.0;
pub const TABS_HEIGHT: f32 = 34.0;
pub const FOOTER_HEIGHT: f32 = 34.0;
/// Compact single-line row height. 10 rows + 2 section headers fit inside the list viewport.
pub const ROW_HEIGHT: f32 = 38.0;
pub const CALC_CARD_HEIGHT: f32 = 56.0;
pub const SECTION_HEIGHT: f32 = 24.0;
pub const ICON_SIZE: f32 = 24.0;
pub const SPLIT_LIST_WIDTH: f32 = 328.0;
/// Persistent contextual Action Panel rail shown beside results (and clipboard preview).
pub const PANEL_WIDTH: f32 = 264.0;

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

/// Map a user/config accent spelling to its canonical key, or `None` when unknown.
pub fn canonical_accent_key(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "warm" | "warm carbon" => Some("warm"),
        "ocean" | "blue" => Some("ocean"),
        "violet" | "purple" => Some("violet"),
        "rose" | "pink" => Some("rose"),
        _ => None,
    }
}

/// Selectable accent presets (Warm Carbon's solar orange stays the default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentPreset {
    Warm,
    Ocean,
    Violet,
    Rose,
}

impl AccentPreset {
    pub const ALL: [AccentPreset; 4] = [
        AccentPreset::Warm,
        AccentPreset::Ocean,
        AccentPreset::Violet,
        AccentPreset::Rose,
    ];

    pub const fn key(self) -> &'static str {
        match self {
            AccentPreset::Warm => "warm",
            AccentPreset::Ocean => "ocean",
            AccentPreset::Violet => "violet",
            AccentPreset::Rose => "rose",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            AccentPreset::Warm => "Warm Carbon",
            AccentPreset::Ocean => "Ocean",
            AccentPreset::Violet => "Violet",
            AccentPreset::Rose => "Rose",
        }
    }

    pub fn from_key(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ocean" | "blue" => AccentPreset::Ocean,
            "violet" | "purple" => AccentPreset::Violet,
            "rose" | "pink" => AccentPreset::Rose,
            _ => AccentPreset::Warm,
        }
    }

    pub const fn accent(self) -> Color {
        match self {
            AccentPreset::Warm => ORANGE,
            AccentPreset::Ocean => Color {
                r: 0.0722,
                g: 0.3887,
                b: 0.8309,
                a: 1.0,
            },
            AccentPreset::Violet => Color {
                r: 0.3276,
                g: 0.1981,
                b: 0.8715,
                a: 1.0,
            },
            AccentPreset::Rose => Color {
                r: 0.8069,
                g: 0.1330,
                b: 0.2542,
                a: 1.0,
            },
        }
    }

    pub const fn soft(self) -> Color {
        match self {
            AccentPreset::Warm => ORANGE_SOFT,
            AccentPreset::Ocean => Color {
                r: 0.2013,
                g: 0.4794,
                b: 0.8880,
                a: 1.0,
            },
            AccentPreset::Violet => Color {
                r: 0.4675,
                g: 0.3276,
                b: 1.0,
                a: 1.0,
            },
            AccentPreset::Rose => Color {
                r: 0.8880,
                g: 0.2622,
                b: 0.3916,
                a: 1.0,
            },
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct AppearanceState {
    accent: AccentPreset,
    panel_opacity: u8,
    font_scale: u8,
    acrylic: bool,
}

impl Default for AppearanceState {
    fn default() -> Self {
        Self {
            accent: AccentPreset::Warm,
            panel_opacity: 92,
            font_scale: 100,
            acrylic: true,
        }
    }
}

thread_local! {
    static APPEARANCE: Cell<AppearanceState> = const { Cell::new(AppearanceState {
        accent: AccentPreset::Warm,
        panel_opacity: 92,
        font_scale: 100,
        acrylic: true,
    }) };
}

/// Apply live appearance settings (stored per thread so tests stay isolated).
pub fn set_appearance(accent: &str, panel_opacity: u8, font_scale: u8, acrylic: bool) {
    APPEARANCE.with(|cell| {
        cell.set(AppearanceState {
            accent: AccentPreset::from_key(accent),
            panel_opacity: panel_opacity.clamp(60, 100),
            font_scale: font_scale.clamp(80, 140),
            acrylic,
        });
    });
}

pub fn accent() -> Color {
    APPEARANCE.with(|cell| cell.get().accent.accent())
}

pub fn accent_soft() -> Color {
    APPEARANCE.with(|cell| cell.get().accent.soft())
}

pub fn panel_opacity_percent() -> u8 {
    APPEARANCE.with(|cell| cell.get().panel_opacity)
}

pub fn font_scale_percent() -> u8 {
    APPEARANCE.with(|cell| cell.get().font_scale)
}

pub fn acrylic_enabled() -> bool {
    APPEARANCE.with(|cell| cell.get().acrylic)
}

/// Panel tint with the configured opacity applied.
pub fn panel_tint() -> Color {
    let alpha = f32::from(panel_opacity_percent()) / 100.0;
    Color {
        r: CARD_TINT.r,
        g: CARD_TINT.g,
        b: CARD_TINT.b,
        a: alpha,
    }
}

pub fn style(size: f32, weight: f32) -> TextStyle {
    let scale = f32::from(font_scale_percent()) / 100.0;
    TextStyle::new(size * scale, weight)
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
    let index = (stable_hash(id) % TILE_COLORS.len() as u64) as usize;
    TILE_COLORS[index]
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

    #[test]
    fn appearance_controls_accent_panel_opacity_font_scale_and_acrylic() {
        let default = AppearanceState::default();
        assert_eq!(accent(), ORANGE);
        assert_eq!(accent_soft(), ORANGE_SOFT);
        assert_eq!(panel_opacity_percent(), 92);
        assert_eq!(font_scale_percent(), 100);
        assert!(acrylic_enabled());
        assert_eq!(style(10.0, 500.0).size, 10.0);

        set_appearance("ocean", 75, 120, false);
        assert_eq!(accent(), AccentPreset::Ocean.accent());
        assert_eq!(accent_soft(), AccentPreset::Ocean.soft());
        assert_ne!(accent(), ORANGE);
        assert_eq!(panel_opacity_percent(), 75);
        assert!((panel_tint().a - 0.75).abs() < 1e-6);
        assert_eq!(font_scale_percent(), 120);
        assert!((style(10.0, 500.0).size - 12.0).abs() < 1e-6);
        assert!(!acrylic_enabled());

        // Unknown presets and out-of-range values fall back/clamp.
        set_appearance("nonsense", 10, 250, true);
        assert_eq!(accent(), ORANGE);
        assert_eq!(panel_opacity_percent(), 60);
        assert_eq!(font_scale_percent(), 140);
        set_appearance(
            default.accent.key(),
            default.panel_opacity,
            default.font_scale,
            default.acrylic,
        );
    }

    #[test]
    fn layout_tokens_fit_ten_rows_and_two_headers() {
        // Inner card height = window - 2*inset.
        let card_h = WINDOW_SIZE.1 - 2.0 * PANEL_INSET;
        let chrome = HEADER_HEIGHT + TABS_HEIGHT + FOOTER_HEIGHT + 2.0;
        let list_h = card_h - chrome - 12.0; // list padding
        let content = 10.0 * ROW_HEIGHT + 2.0 * SECTION_HEIGHT;
        assert!(
            content <= list_h,
            "10 rows + 2 headers ({content}) must fit list viewport ({list_h})"
        );
        const { assert!(ROW_HEIGHT >= 36.0 && ROW_HEIGHT <= 44.0) };
    }
}
