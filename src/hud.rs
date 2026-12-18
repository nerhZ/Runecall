//! Small non-activating feedback toast shown after the overlay hides.

use rune::{Align, Color, Cx, El, Spring, SystemMaterial, col, el, row, text};

use crate::theme;

#[derive(Clone, Default)]
pub struct HudState {
    pub title: String,
    pub body: String,
    pub seq: u64,
}

pub const HUD_SIZE: (f32, f32) = (392.0, 64.0);

pub fn hud_view(s: &HudState, _cx: &mut Cx<HudState>) -> El {
    let is_error = s.title.contains("couldn't") || s.title.contains("Could not");
    let badge_accent = if is_error {
        theme::ORANGE
    } else {
        theme::GREEN
    };
    let card = row()
        .key("hud-card")
        .w_full()
        .h_full()
        .px(14.0)
        .gap(10.0)
        .radius(14.0)
        .center_y()
        .system_material(SystemMaterial::Popover)
        .fill(theme::CARD_TINT)
        .border(1.0, theme::BORDER_SOFT)
        .shadow(
            10.0,
            26.0,
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.55,
            },
        )
        .motion(Spring::new(0.2, 0.0))
        .child(
            el().size(28.0, 28.0)
                .radius(8.0)
                .fill(theme::SURFACE_RAISED)
                .border(1.0, theme::alpha(badge_accent, 0.42))
                .center()
                .child(
                    text(if is_error { "!" } else { "✓" })
                        .font(theme::style(13.0, 750.0))
                        .color(badge_accent),
                ),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .justify_center()
                .child(
                    text(s.title.clone())
                        .font(theme::style(12.5, 650.0))
                        .color(theme::INK)
                        .truncate(),
                )
                .child(
                    text(s.body.clone())
                        .font(theme::style(11.0, 450.0))
                        .color(theme::MUTED)
                        .truncate(),
                ),
        );

    row()
        .key("hud-root")
        .w_full()
        .h_full()
        .padding(6.0)
        .child(card)
}

/// Placement for the HUD: centered just above the taskbar on the active monitor.
pub fn overlay_placement() -> rune::OverlayPlacement {
    rune::OverlayPlacement::Edge {
        edge: rune::ScreenEdge::Bottom,
        margin: 72.0,
        align: Align::Center,
        inset: 0.0,
    }
}
