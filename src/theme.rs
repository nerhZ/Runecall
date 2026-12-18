//! Visual tokens for the frosted obsidian panel.
//!
//! Keeping colours, spacing, and type weights here makes the view read like a design spec.

use rune::{Color, Spring, TextStyle};

/// Outer window size in logical points. The 14 pt inset leaves room for the card shadow.
pub const WINDOW_SIZE: (f32, f32) = (728.0, 512.0);
pub const PANEL_INSET: f32 = 14.0;
/// Outer window offset from the top of the monitor work area.
pub const PANEL_TOP: f32 = 80.0;
pub const CARD_RADIUS: f32 = 20.0;

pub const HEADER_HEIGHT: f32 = 62.0;
pub const TABS_HEIGHT: f32 = 42.0;
pub const FOOTER_HEIGHT: f32 = 34.0;
pub const ROW_HEIGHT: f32 = 46.0;
pub const ROW_GAP: f32 = 2.0;

// Rune's `Color` stores linear-light sRGB. These constants are authored from sRGB hex values
// (#F4F6FB, #9BA3B8, #7C88FF, …) and stored decoded so the rendered colours match the palette.

// Core inks.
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

/// Translucent obsidian glass painted over the native Acrylic material (sRGB #141720 at 60%).
pub const CARD_TINT: Color = Color {
    r: 0.007,
    g: 0.009,
    b: 0.015,
    a: 0.60,
};
/// Slightly deeper inset surface for previews, icon wells, and inputs.
pub const INSET_TINT: Color = Color {
    r: 0.002,
    g: 0.003,
    b: 0.005,
    a: 0.42,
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
pub const ENTRANCE_LIFT: f32 = 10.0;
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

/// First visible alphanumeric character, uppercased, for monogram tiles.
pub fn monogram(text: &str) -> String {
    text.chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "•".to_owned())
}
