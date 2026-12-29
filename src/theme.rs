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
mod presets;

use presets::rgb;
pub use presets::{Palette, ThemePreset, canonical_theme_key};

pub const ENTRANCE_LIFT: f32 = 8.0;
pub const ENTRANCE_FADE: Spring = Spring::new(0.22, 0.0);
pub const ENTRANCE_RISE: Spring = Spring::new(0.32, 0.07);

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
mod tests;
