use super::AppState;
use crate::model::SubView;
use rune::Key;
use rune::KeyEvent;
use rune::Tx;

impl AppState {
    /// Copy the selected palette colour hex and close with the shared HUD toast.
    pub fn copy_palette_color(&mut self, index: usize, tx: &mut Tx) {
        let colors = crate::eval::color::named_colors();
        let Some(&(_, rgba)) = colors.get(index) else {
            return;
        };
        self.overlays.palette_selected = index;
        let hex = crate::color_palette::hex_for(rgba);
        self.copy_with_hud(&hex, "Copied colour", tx);
    }

    /// Keyboard navigation inside `SubView::ColorPalette`: arrows, PageUp/PageDown, Home/End,
    /// and Space to copy the selected swatch. Enter is handled by the query submit path.
    pub(super) fn handle_color_palette_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.overlays.subview != Some(SubView::ColorPalette)
            || ev.mods.ctrl
            || ev.mods.cmd
            || ev.mods.alt
        {
            return false;
        }
        let colors = crate::eval::color::named_colors();
        if colors.is_empty() {
            return false;
        }
        let len = colors.len();
        let current = self.overlays.palette_selected.min(len - 1);
        let columns = crate::color_palette::COLUMNS;
        let page = columns * crate::color_palette::PAGE_ROWS;
        let next = match &ev.key {
            Key::Left => current.saturating_sub(1),
            Key::Right => (current + 1).min(len - 1),
            Key::Up => current.saturating_sub(columns),
            Key::Down => (current + columns).min(len - 1),
            Key::PageUp => current.saturating_sub(page),
            Key::PageDown => (current + page).min(len - 1),
            Key::Home => 0,
            Key::End => len - 1,
            Key::Text(text) if text == " " => {
                self.copy_palette_color(current, tx);
                return true;
            }
            _ => return false,
        };
        if self.overlays.palette_selected != next {
            self.overlays.palette_selected = next;
            let (name, _) = colors[next];
            tx.scroll_into_view(format!("color-palette-{name}"));
        }
        true
    }
}
