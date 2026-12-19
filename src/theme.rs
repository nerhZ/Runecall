//! Visual tokens for the carbon-black terminal command deck (`lymbery.dev` palette).
//!
//! Deep carbon black/charcoal surfaces, crisp warm-white text, solar orange secondary colour,
//! and terminal mint-green accents. Rune `Color` stores linear-light sRGB; hex values noted in
//! comments are decoded via pre-decoded constants or `from_srgb8`.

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

// Core inks (sRGB #F0F0EC, #8C918B, #5E635D, #B8BDB7).
pub const INK: Color = Color {
    r: 0.871,
    g: 0.871,
    b: 0.840,
    a: 1.0,
};
pub const MUTED: Color = Color {
    r: 0.262,
    g: 0.283,
    b: 0.258,
    a: 1.0,
};
pub const FAINT: Color = Color {
    r: 0.112,
    g: 0.125,
    b: 0.109,
    a: 1.0,
};
/// Neutral light grey for keycaps, active counts, and selected category labels.
pub const KEYCAP_TEXT: Color = Color {
    r: 0.480,
    g: 0.509,
    b: 0.474,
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

// Semantic aliases kept consistent across the carbon / orange / green system.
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

/// Deep carbon obsidian glass painted over native Acrylic (sRGB #0B0C0B at 92%).
pub const CARD_TINT: Color = Color {
    r: 0.0033,
    g: 0.0037,
    b: 0.0033,
    a: 0.92,
};
/// Slightly deeper inset surface for previews and panels (sRGB #080908 at 88%).
pub const INSET_TINT: Color = Color {
    r: 0.0022,
    g: 0.0026,
    b: 0.0022,
    a: 0.88,
};
/// Elevated charcoal surface for the brand mark and keycaps (sRGB #141514).
pub const SURFACE_RAISED: Color = Color {
    r: 0.007,
    g: 0.0075,
    b: 0.007,
    a: 0.98,
};
/// Neutral raised fill for active scope tabs (sRGB #1B1D1B).
pub const TAB_ACTIVE_FILL: Color = Color {
    r: 0.011,
    g: 0.012,
    b: 0.011,
    a: 1.0,
};
/// Neutral hairline border for active scope tabs (sRGB #323532).
pub const TAB_ACTIVE_BORDER: Color = Color {
    r: 0.032,
    g: 0.036,
    b: 0.032,
    a: 1.0,
};
/// Neutral hairline border for the selected row / option (sRGB #2D302D).
pub const SELECTION_BORDER: Color = Color {
    r: 0.026,
    g: 0.030,
    b: 0.026,
    a: 1.0,
};
pub const BORDER_FAINT: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.075,
};
pub const BORDER_SOFT: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.12,
};

// Motion.
pub const ENTRANCE_LIFT: f32 = 8.0;
pub const ENTRANCE_FADE: Spring = Spring::new(0.22, 0.0);
pub const ENTRANCE_RISE: Spring = Spring::new(0.32, 0.07);

pub fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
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

/// Neutral charcoal behind the active row / option (sRGB #161816).
pub const SELECTION_TINT: Color = Color {
    r: 0.008,
    g: 0.009,
    b: 0.008,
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
