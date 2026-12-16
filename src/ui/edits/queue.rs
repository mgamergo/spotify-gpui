use super::*;

fn shuffle(items: &mut [Media]) -> anyhow::Result<()> {
    // Draw each remaining index exactly once, independent of Spotify shuffle.
    for i in (1..items.len()).rev() {
        let mut bytes = [0u8; 8];
        getrandom::fill(&mut bytes).map_err(|_| anyhow::anyhow!("Randomness unavailable"))?;
        let j = (u64::from_ne_bytes(bytes) % (i + 1) as u64) as usize;
        items.swap(i, j);
    }
    Ok(())
}

impl Music {
    pub(in crate::ui) fn selection(&self) -> Vec<Media> {
        if self.marked.is_empty() {
            self.rows.get(self.selected).cloned().into_iter().collect()
        } else {
            self.marked
                .iter()
                .filter_map(|index| self.rows.get(*index).cloned())
                .collect()
        }
    }
    pub(in crate::ui) fn select_row(&mut self, index: usize, mods: Modifiers) {
        if mods.shift {
            let start = self.anchor.min(index);
            let end = self
                .anchor
                .max(index)
                .min(self.rows.len().saturating_sub(1));
            self.marked = (start..=end).collect();
        } else if mods.control {
            if self.marked.is_empty() && !self.rows.is_empty() {
                self.marked.insert(self.selected);
            }
            if !self.marked.insert(index) {
                self.marked.remove(&index);
            }
            self.anchor = index;
        } else {
            self.marked.clear();
            self.anchor = index;
        }
        self.selected = index;
    }
    pub(in crate::ui) fn queue_selection(&mut self, next: bool, cx: &mut Context<Self>) {
        self.enqueue_local(self.selection(), next, cx);
    }
    pub(in crate::ui) fn enqueue_local(
        &mut self,
        items: Vec<Media>,
        next: bool,
        cx: &mut Context<Self>,
    ) {
        if items.is_empty() || items.iter().any(|t| t.kind != Kind::Track) {
            self.notice("Select tracks to add to the local queue", cx);
            return;
        }
        if items.len() + self.queue.len() > 100 {
            self.notice("The local queue holds up to 100 tracks", cx);
            return;
        }
        self.undo = Some(Undo::Local(self.queue.clone()));
        let index = if next { 0 } else { self.queue.len() };
        let n = items.len();
        self.queue.splice(index..index, items);
        if self.page == Page::Queue {
            self.update_rows();
        }
        self.notice(format!("Added {n} to the local queue"), cx);
    }
    pub(in crate::ui) fn clear_queue(&mut self, cx: &mut Context<Self>) {
        if self.queue.is_empty() {
            return;
        }
        self.undo = Some(Undo::Local(std::mem::take(&mut self.queue)));
        if self.page == Page::Queue {
            self.update_rows();
        }
        self.notice("Cleared local queue", cx);
    }
    pub(in crate::ui) fn remove_selected(&mut self, cx: &mut Context<Self>) {
        let tracks = self.selection();
        if tracks.is_empty() {
            return;
        }
        if self.page == Page::Queue {
            if self.sort != Sort::Original || self.filter.is_some() {
                self.notice(
                    "Return to the original order and clear the filter to remove tracks",
                    cx,
                );
                return;
            }
            self.undo = Some(Undo::Local(self.queue.clone()));
            if self.marked.is_empty() {
                self.queue.remove(self.selected);
            } else {
                for &i in self.marked.iter().rev() {
                    self.queue.remove(i);
                }
            }
            self.update_rows();
            self.notice("Removed from local queue", cx);
        } else if self.page == Page::Liked && tracks.len() == 1 {
            self.edit(Edit::Like(tracks[0].clone(), false), cx);
        } else if let Some(playlist) = self.collection_item().filter(|i| self.mine(i)) {
            if !self.complete_playlist() {
                self.notice("Load the complete playlist before removing tracks", cx);
                return;
            }
            if tracks.len() > 100 {
                self.notice("Choose at most 100 tracks to remove", cx);
                return;
            }
            let list = self.catalog.list(&self.page);
            let matching = list
                .iter()
                .filter(|item| tracks.iter().any(|t| t.uri == item.uri))
                .count();
            let edit = Edit::Remove {
                playlist,
                tracks: tracks.clone(),
                original: self.catalog.snapshot(&self.page),
            };
            if matching > tracks.len() {
                self.dialog = Some(Dialog::Confirm(
                    "Remove all copies?".into(),
                    format!(
                        "Spotify removes by track URI. All {matching} matching entries will be removed."
                    ),
                    edit,
                ));
                cx.notify();
            } else {
                self.edit(edit, cx);
            }
        } else {
            self.notice("Remove tracks in your own playlist or local queue", cx);
        }
    }
    pub(in crate::ui) fn complete_playlist(&self) -> bool {
        matches!(self.mode, Mode::Demo(_))
            || (self.connection.refreshed.contains_key(&self.page)
                && !self.connection.loading.contains(&self.page)
                && !self.connection.cursors.contains_key(&self.page)
                && self
                    .connection
                    .totals
                    .get(&self.page)
                    .is_some_and(|n| *n == self.catalog.list(&self.page).len()))
    }
    pub(in crate::ui) fn move_row(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from == to || from >= self.rows.len() || to >= self.rows.len() {
            return;
        }
        if self.filter.is_some() || self.sort != Sort::Original || self.marked.len() > 1 {
            self.notice(
                "Reorder one track at a time in the unfiltered original order",
                cx,
            );
            return;
        }
        if self.page == Page::Queue {
            self.undo = Some(Undo::Local(self.queue.clone()));
            let song = self.queue.remove(from);
            self.queue.insert(to, song);
            self.selected = to;
            self.anchor = to;
            self.update_rows();
            self.list.scroll_to_item(to, ScrollStrategy::Nearest);
            self.notice("Reordered local queue", cx);
        } else if let Some(playlist) = self.collection_item().filter(|i| self.mine(i)) {
            if !self.complete_playlist() {
                self.notice("Load the complete playlist before reordering", cx);
                return;
            }
            self.edit(
                Edit::Move {
                    playlist,
                    track: self.rows[from].clone(),
                    from,
                    to,
                },
                cx,
            )
        }
    }
    pub(in crate::ui) fn play_list(&mut self, random: bool, cx: &mut Context<Self>) {
        if self.rows.is_empty() {
            return;
        }
        if !random
            && self.filter.is_none()
            && self.sort == Sort::Original
            && let Some(item) = self.collection_item()
            && item.kind != Kind::Artist
        {
            self.control(Control::Play(item), cx);
            return;
        }
        let mut items: Vec<_> = self
            .rows
            .iter()
            .filter(|i| i.kind == Kind::Track)
            .cloned()
            .collect();
        if items.is_empty() {
            self.open(self.rows[0].clone(), cx);
            return;
        }
        if items.len() > 100 {
            self.notice(
                "Choose or filter to at most 100 tracks to play a custom order",
                cx,
            );
            return;
        }
        if random && shuffle(&mut items).is_err() {
            self.notice("Unable to shuffle", cx);
            return;
        }
        self.control(Control::Sequence(items), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::shuffle;
    #[test]
    fn one_pass_shuffle_preserves_every_entry() {
        let original = crate::catalog::synthetic(100);
        let mut mix = original.clone();
        shuffle(&mut mix).unwrap();
        assert_eq!(mix.len(), original.len());
        assert!(original.iter().all(|song| mix.contains(song)));
        shuffle(&mut []).unwrap();
        let mut repeated = vec![
            original[0].clone(),
            original[1].clone(),
            original[0].clone(),
        ];
        shuffle(&mut repeated).unwrap();
        assert_eq!(
            repeated.iter().filter(|item| **item == original[0]).count(),
            2
        );
    }
}
