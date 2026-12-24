//! Bundled Noto Color Emoji fonts so emoji rendering is identical on Windows and Linux.
//!
//! Source: Google `noto-emoji` release `v2026-09-24-unicode18_0`:
//! - `2D/fonts/Noto-COLRv1.ttf` (Emoji 18.0 / Unicode 18.0, full COLRv1 vector font).
//! - `data/fonts/RunecallEmoji18.ttf` is a 9-codepoint COLRv1 subset of that font for the
//!   Emoji 18.0 characters Rune's Unicode 17 property tables do not yet classify as emoji.
//!
//! Licensed under SIL Open Font License 1.1; see `data/fonts/LICENSE-Noto-Emoji.txt`.

/// Family name declared by the full bundled font and selected for emoji graphemes.
pub const FAMILY: &str = "Noto Color Emoji";

/// Family name of the Emoji 18 fallback subset (asserted in tests).
#[cfg(test)]
pub const EMOJI18_FAMILY: &str = "Runecall Emoji 18";

/// Primary sans stack. The Emoji 18 subset comes first so unassigned-to-Unicode-17 emoji
/// codepoints fall back to it; it has no letters or digits, so body text still uses Inter.
pub const SANS_STACK: &str = "Runecall Emoji 18, Inter";

/// Primary mono stack with the same Emoji 18 fallback.
pub const MONO_STACK: &str = "Runecall Emoji 18, ui-monospace";

/// Full bundled Noto Color Emoji 18.0 COLRv1 font.
pub static BYTES: &[u8] = include_bytes!("../data/fonts/Noto-COLRv1.ttf");

/// Nine Emoji 18.0 base glyphs Rune's Unicode 17 tables do not classify as emoji yet.
pub static EMOJI18_BYTES: &[u8] = include_bytes!("../data/fonts/RunecallEmoji18.ttf");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_noto_emoji_fonts_register_with_expected_families() {
        rune::ensure_el_hooks();
        let full = rune::text::add_static_font(BYTES);
        assert!(
            full.iter().any(|family| family == FAMILY),
            "full font families: {full:?}"
        );
        let fallback = rune::text::add_static_font(EMOJI18_BYTES);
        assert!(
            fallback.iter().any(|family| family == EMOJI18_FAMILY),
            "Emoji 18 fallback families: {fallback:?}"
        );
        assert!(SANS_STACK.starts_with(EMOJI18_FAMILY));
        assert!(MONO_STACK.starts_with(EMOJI18_FAMILY));
    }
}
