use super::AppState;
use crate::model::RowKind;
use crate::model::Scope;
use rune::Tx;

impl AppState {
    pub fn emoji_pinned_count(&self) -> usize {
        self.search
            .results
            .iter()
            .take_while(|row| row.pinned && row.kind == RowKind::Emoji)
            .count()
    }

    pub fn emoji_grid_columns(&self) -> usize {
        match self.search.emoji_tab {
            crate::emoji::EmojiTab::Emoji => crate::emoji::GRID_COLUMNS,
            crate::emoji::EmojiTab::Emoticons => crate::emoji::EMOTICON_GRID_COLUMNS,
        }
    }

    pub fn emoji_menu_option_count(&self, dropdown: crate::emoji::EmojiDropdown) -> usize {
        match (dropdown, self.search.emoji_tab) {
            (crate::emoji::EmojiDropdown::Category, crate::emoji::EmojiTab::Emoticons) => {
                crate::kaomoji::EmoticonCategory::ALL.len()
            }
            _ => dropdown.option_count(),
        }
    }

    pub fn set_emoji_tab(&mut self, tab: crate::emoji::EmojiTab, tx: &mut Tx) {
        if self.search.emoji_tab == tab {
            tx.focus("query", false);
            return;
        }
        // The emoji and emoticon grids share no geometry; land the switch in a single frame
        // instead of animating between two unrelated layouts. Results are recomputed inline so
        // the tab, geometry, and content all change in this one instant commit (an async worker
        // commit would crossfade the wholesale result swap).
        tx.instant();
        self.search.emoji_tab = tab;
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        self.search.selected = 0;
        self.scroll.list.reset();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn toggle_emoji_tab(&mut self, tx: &mut Tx) {
        let next = match self.search.emoji_tab {
            crate::emoji::EmojiTab::Emoji => crate::emoji::EmojiTab::Emoticons,
            crate::emoji::EmojiTab::Emoticons => crate::emoji::EmojiTab::Emoji,
        };
        self.set_emoji_tab(next, tx);
    }

    pub fn set_emoticon_category(
        &mut self,
        category: crate::kaomoji::EmoticonCategory,
        tx: &mut Tx,
    ) {
        // Category switches remount the grid; land the change in a single frame with inline
        // results (see set_emoji_tab) so two unrelated result sets never superimpose.
        tx.instant();
        self.search.emoticon_category = category;
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        self.search.selected = 0;
        self.scroll.list.reset();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn emoji_dropdown_open(&self, dropdown: crate::emoji::EmojiDropdown) -> bool {
        self.search.emoji_menu == Some(dropdown)
    }

    pub(super) fn open_emoji_dropdown(
        &mut self,
        dropdown: crate::emoji::EmojiDropdown,
        tx: &mut Tx,
    ) {
        if self.search.scope != Scope::Emoji
            || self.overlays.modal.is_open()
            || self.overlays.subview.is_some()
        {
            return;
        }
        if dropdown == crate::emoji::EmojiDropdown::Tone
            && self.search.emoji_tab == crate::emoji::EmojiTab::Emoticons
        {
            return;
        }
        if self.overlays.panel_open || self.overlays.context_menu.is_some() {
            self.reset_panel_state();
        }
        self.search.emoji_menu = Some(dropdown);
        self.search.emoji_menu_index = match dropdown {
            crate::emoji::EmojiDropdown::Category => match self.search.emoji_tab {
                crate::emoji::EmojiTab::Emoji => self.search.emoji_category.index(),
                crate::emoji::EmojiTab::Emoticons => self.search.emoticon_category.index(),
            },
            crate::emoji::EmojiDropdown::Tone => usize::from(self.local.emoji_skin_tone.min(5)),
        };
        self.overlays.notice = None;
        tx.focus("query", false);
    }

    pub fn toggle_emoji_dropdown(&mut self, dropdown: crate::emoji::EmojiDropdown, tx: &mut Tx) {
        if self.search.emoji_menu == Some(dropdown) {
            self.close_emoji_dropdown(tx);
        } else {
            self.open_emoji_dropdown(dropdown, tx);
        }
    }

    pub fn close_emoji_dropdown(&mut self, tx: &mut Tx) {
        self.search.emoji_menu = None;
        tx.focus("query", false);
    }

    pub fn hover_emoji_menu(&mut self, index: usize) {
        let Some(dropdown) = self.search.emoji_menu else {
            return;
        };
        if index < self.emoji_menu_option_count(dropdown) && self.search.emoji_menu_index != index {
            self.search.emoji_menu_index = index;
        }
    }

    pub fn move_emoji_menu(&mut self, delta: isize) {
        let Some(dropdown) = self.search.emoji_menu else {
            return;
        };
        let len = self.emoji_menu_option_count(dropdown) as isize;
        if len > 0 {
            self.search.emoji_menu_index =
                (self.search.emoji_menu_index as isize + delta).rem_euclid(len) as usize;
        }
    }

    pub fn select_emoji_menu_option(&mut self, index: usize, tx: &mut Tx) {
        let Some(dropdown) = self.search.emoji_menu else {
            return;
        };
        if index >= self.emoji_menu_option_count(dropdown) {
            return;
        }
        self.search.emoji_menu_index = index;
        match dropdown {
            crate::emoji::EmojiDropdown::Category => match self.search.emoji_tab {
                crate::emoji::EmojiTab::Emoji => {
                    self.set_emoji_category(crate::emoji::EmojiCategory::from_index(index), tx);
                }
                crate::emoji::EmojiTab::Emoticons => {
                    self.set_emoticon_category(
                        crate::kaomoji::EmoticonCategory::from_index(index),
                        tx,
                    );
                }
            },
            crate::emoji::EmojiDropdown::Tone => self.set_emoji_skin_tone(index as u8, tx),
        }
    }

    pub(super) fn confirm_emoji_menu(&mut self, tx: &mut Tx) {
        self.select_emoji_menu_option(self.search.emoji_menu_index, tx);
    }

    pub fn set_emoji_category(&mut self, category: crate::emoji::EmojiCategory, tx: &mut Tx) {
        // Category switches remount the grid; land the change in a single frame with inline
        // results (see set_emoji_tab) so two unrelated result sets never superimpose.
        tx.instant();
        self.search.emoji_category = category;
        self.local.emoji_category = category.index() as u8;
        self.persist_local();
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        self.search.selected = 0;
        self.scroll.list.reset();
        self.invalidate_snapshot();
        self.recompute_sync(true);
        tx.scroll_to_instant("emoji-scroll", 0.0, 0.0);
        tx.focus("query", false);
    }

    pub fn set_emoji_skin_tone(&mut self, tone: u8, tx: &mut Tx) {
        let tone = tone.min(5);
        self.search.emoji_menu = None;
        self.search.emoji_menu_index = 0;
        if self.local.emoji_skin_tone == tone {
            tx.focus("query", false);
            return;
        }
        let previous_id = self.selected_row().map(|row| row.id.clone());
        self.local.emoji_skin_tone = tone;
        self.persist_local();
        self.invalidate_snapshot();
        self.recompute(false);
        if self.search.service.is_none() {
            self.select_preserving_id(previous_id);
        } else {
            self.search.pending_selection = previous_id;
        }
        tx.focus("query", false);
    }
}
