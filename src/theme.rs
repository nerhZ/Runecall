//! Visual tokens for the frosted obsidian command deck.
//!
//! Rune `Color` stores linear-light sRGB. Hex values noted in comments are decoded with
//! `from_srgb8` / pre-decoded constants so rendered colours match the intended palette.

use rune::{Color, Spring, TextStyle};

/// Outer window size in logical points. The 12 pt inset leaves room for the card shadow.
pub const WINDOW_SIZE: (f32, f32) = (752.0, 632.0);
pub const PANEL_INSET: f32 = 12.0;
/// Fallback outer window offset from the top of the monitor work area.
pub const PANEL_TOP: f32 = 80.0;
/// Fraction of the active monitor's work area used for the fixed top anchor.
pub const TOP_ANCHOR_FRACTION: f32 = 0.22;
pub const CARD_RADIUS: f32 = 18.0;

pub const HEADER_HEIGHT: f32 = 58.0;
pub const TABS_HEIGHT: f32 = 34.0;
pub const FOOTER_HEIGHT: f32 = 34.0;
/// Compact single-line row height. 10 rows + 2 section headers fit inside the list viewport.
pub const ROW_HEIGHT: f32 = 38.0;
pub const CALC_CARD_HEIGHT: f32 = 56.0;
pub const SECTION_HEIGHT: f32 = 24.0;
pub const ROW_GAP: f32 = 0.0;
pub const ICON_SIZE: f32 = 24.0;
pub const SPLIT_LIST_WIDTH: f32 = 328.0;
pub const PANEL_WIDTH: f32 = 238.0;

// Core inks (sRGB #F4F6FB, #9BA3B8, #5A6076).
pub const INK: Color = Color {
    r: 0.905,
    g: 0.922,
    b: 0.965,
    a: 1.0,
};
pub const MUTED: Color = Color {
    r: 0.328,
    g: 0.366,
    b: 0.479,
    a: 1.0,
};
pub const FAINT: Color = Color {
    r: 0.159,
    g: 0.188,
    b: 0.279,
    a: 1.0,
};

// Accents.
pub const IRIS: Color = Color {
    r: 0.202,
    g: 0.246,
    b: 1.0,
    a: 1.0,
};
pub const IRIS_SOFT: Color = Color {
    r: 0.484,
    g: 0.527,
    b: 1.0,
    a: 1.0,
};
pub const VIOLET: Color = Color {
    r: 0.456,
    g: 0.266,
    b: 1.0,
    a: 1.0,
};
pub const MINT: Color = Color {
    r: 0.168,
    g: 0.745,
    b: 0.445,
    a: 1.0,
};
pub const AMBER: Color = Color {
    r: 1.0,
    g: 0.515,
    b: 0.141,
    a: 1.0,
};
pub const ROSE: Color = Color {
    r: 1.0,
    g: 0.219,
    b: 0.283,
    a: 1.0,
};
pub const CYAN: Color = Color {
    r: 0.159,
    g: 0.68,
    b: 0.905,
    a: 1.0,
};

pub const TILE_COLORS: [Color; 6] = [IRIS, VIOLET, MINT, AMBER, ROSE, CYAN];

/// Translucent obsidian glass painted over the native Acrylic material (sRGB #171A24 at 62%).
pub const CARD_TINT: Color = Color {
    r: 0.007,
    g: 0.009,
    b: 0.015,
    a: 0.62,
};
/// Slightly deeper inset surface for previews, icon wells, and panels.
pub const INSET_TINT: Color = Color {
    r: 0.003,
    g: 0.004,
    b: 0.007,
    a: 0.46,
};
pub const BORDER_FAINT: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.2,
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

/// Convert 8-bit sRGB (as stored in `#rrggbb` clipboard colors) to Rune's linear-light Color.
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

/// sRGB #7C88FF used behind the active scope/selection (linear-light).
pub const SELECTION_TINT: Color = Color {
    r: 0.20,
    g: 0.25,
    b: 1.0,
    a: 0.16,
};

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
        assert!(ROW_HEIGHT >= 36.0 && ROW_HEIGHT <= 44.0);
    }
}
