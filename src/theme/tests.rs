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
