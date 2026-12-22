//! Small non-activating feedback toast shown after the overlay hides.

use std::time::Duration;

use rune::{Align, Cx, El, Spring, SystemMaterial, col, el, row, text};

use crate::theme;

/// Standard HUD toast visibility after hide/notification actions.
pub const DEFAULT_TOAST_DURATION: Duration = Duration::from_millis(2500);
/// Longer visibility for update lifecycle and result toasts.
pub const UPDATE_TOAST_DURATION: Duration = Duration::from_millis(3500);

#[derive(Clone, Default)]
pub struct HudState {
    pub title: String,
    pub body: String,
    pub seq: u64,
    pub reduced_motion: bool,
}

pub const HUD_SIZE: (f32, f32) = (380.0, 52.0);

fn title_is_error(title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    lower.contains("could not") || lower.contains("couldn't") || lower.contains("failed")
}

pub fn hud_view(s: &HudState, _cx: &mut Cx<HudState>) -> El {
    let is_error = title_is_error(&s.title);
    let badge_accent = if is_error {
        theme::accent()
    } else {
        theme::green()
    };
    let mut card = row()
        .key("hud-card")
        .w_full()
        .h_full()
        .px(14.0)
        .gap(10.0)
        .radius(14.0)
        .center_y();
    if theme::acrylic_enabled() {
        card = card.system_material(SystemMaterial::Popover);
    }
    let card = card
        .fill(theme::panel_tint())
        .border(1.0, theme::border_soft())
        .motion(if s.reduced_motion {
            Spring::NONE
        } else {
            Spring::new(0.2, 0.0)
        })
        .child(
            el().size(28.0, 28.0)
                .radius(8.0)
                .fill(theme::surface_raised())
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
                        .color(theme::ink())
                        .truncate(),
                )
                .child(
                    text(s.body.clone())
                        .font(theme::style(11.0, 450.0))
                        .color(theme::muted())
                        .truncate(),
                ),
        );

    row().key("hud-root").w_full().h_full().child(card)
}

/// Placement for the HUD: centred just above the taskbar on the active monitor.
pub fn overlay_placement() -> rune::OverlayPlacement {
    rune::OverlayPlacement::Edge {
        edge: rune::ScreenEdge::Bottom,
        margin: 72.0,
        align: Align::Center,
        inset: 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_error_titles_cover_failed_and_could_not_phrasing() {
        for title in [
            "Uninstall failed",
            "Install failed",
            "Could not check for updates",
            "Could not install update",
            "Copied - couldn't paste here",
            "timer failed",
        ] {
            assert!(
                title_is_error(title),
                "{title:?} should use the error badge"
            );
        }
        for title in [
            "Copied result",
            "Up to date",
            "Pasted",
            "Updated to version 0.4.0",
        ] {
            assert!(
                !title_is_error(title),
                "{title:?} should use the success badge"
            );
        }
    }
}
