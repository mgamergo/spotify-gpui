mod dialogs;
mod queue;
use super::*;
use std::{collections::HashSet, sync::Arc};

pub(super) enum Undo {
    Local(Vec<Media>),
    Remote(Edit),
}

#[derive(Clone)]
pub(super) enum Dialog {
    Item(Media),
    Details(Option<Media>, Vec<Media>),
    Choose(Vec<Media>),
    Check(Media, Vec<Media>),
    Confirm(String, String, Edit),
}

pub(super) fn duplicates(existing: &[Media], songs: &[Media]) -> bool {
    let mut seen: HashSet<_> = existing.iter().map(|i| &i.uri).collect();
    songs.iter().any(|item| !seen.insert(&item.uri))
}

impl Music {
    pub(super) fn can_edit(&self) -> bool {
        matches!(self.mode, Mode::Demo(_)) || self.connection.online
    }
    pub(super) fn mine(&self, item: &Media) -> bool {
        item.kind == Kind::Playlist
            && (matches!(self.mode, Mode::Demo(_))
                || self
                    .connection
                    .profile
                    .as_ref()
                    .is_some_and(|profile| !item.owner.is_empty() && profile.id == item.owner))
    }
    pub(super) fn collection_item(&self) -> Option<Media> {
        if let Page::Open(uri) = &self.page {
            self.catalog.get(uri)
        } else {
            None
        }
    }
    pub(super) fn like(&mut self, item: Media, cx: &mut Context<Self>) {
        let save = !self.catalog.liked(&item.uri);
        self.edit(Edit::Like(item, save), cx)
    }
    pub(super) fn edit(&mut self, edit: Edit, cx: &mut Context<Self>) {
        if !self.can_edit() {
            self.notice(
                "Connect your account to edit Spotify. Offline changes are disabled.",
                cx,
            );
            return;
        }
        if matches!(self.mode, Mode::Demo(_)) {
            self.apply_edit(edit, crate::api::Effect::Applied, cx);
            return;
        }
        let ordered = !matches!(edit, Edit::Enqueue { .. });
        if ordered && self.connection.writing {
            self.notice("Wait for the previous Spotify change to finish", cx);
            return;
        }
        if ordered {
            self.connection.writing = true;
        }
        // A transfer response may arrive after a different chooser has opened.
        if matches!(edit, Edit::Transfer(_)) {
            self.close_panel();
        }
        self.connection.send(Job::Edit(edit));
        self.notice("Sending to Spotify…", cx)
    }
    pub(super) fn undo(&mut self, cx: &mut Context<Self>) {
        match self.undo.take() {
            Some(Undo::Local(previous)) => {
                self.queue = previous;
                self.update_rows();
                self.notice("Local queue restored", cx)
            }
            Some(Undo::Remote(edit)) if self.can_edit() && !self.connection.writing => {
                self.edit(edit, cx)
            }
            Some(action) => {
                self.undo = Some(action);
                self.notice("Reconnect and wait for pending edits before undoing", cx)
            }
            None => self.notice("Nothing to undo", cx),
        }
    }
    fn replace_list(&mut self, page: Page, items: Vec<Media>) {
        if let Some(db) = self.library_cache() {
            let _ = db.store_page(&page, &items);
        }
        self.catalog.insert(page.clone(), items);
        if self.page == page || self.page == Page::Search {
            self.update_rows();
        }
    }
    fn update_playlist(&mut self, item: Media) {
        let mut lists = self.catalog.list(&Page::Playlists).to_vec();
        if let Some(entry) = lists.iter_mut().find(|i| i.uri == item.uri) {
            *entry = item;
        } else {
            lists.insert(0, item);
        }
        self.replace_list(Page::Playlists, lists);
    }
    pub(super) fn apply_edit(
        &mut self,
        edit: Edit,
        effect: crate::api::Effect,
        cx: &mut Context<Self>,
    ) {
        self.undo = None;
        match edit {
            Edit::Like(item, save) => {
                self.catalog.set_liked(item.clone(), save);
                self.connection
                    .checked
                    .insert(item.uri.clone(), (Instant::now(), save));
                if let Some(db) = self.library_cache() {
                    let _ = db.store_page(&Page::Liked, self.catalog.list(&Page::Liked));
                }
                let changed = effect == crate::api::Effect::Applied;
                if changed {
                    self.undo = Some(Undo::Remote(Edit::Like(item, !save)));
                }
                if self.page == Page::Liked || self.page == Page::Search {
                    self.update_rows();
                }
                self.notice(
                    match (changed, save) {
                        (true, true) => "Added to Liked Songs",
                        (true, false) => "Removed from Liked Songs",
                        (false, true) => "Already in Liked Songs",
                        (false, false) => "Already removed from Liked Songs",
                    },
                    cx,
                )
            }
            Edit::Transfer(_) => {
                self.notice("Transfer requested. Waiting for Spotify.", cx);
            }
            Edit::Enqueue { .. } => {
                self.connection.send(Job::Queue);
                self.notice("Added to Spotify queue", cx)
            }
            Edit::Create {
                title,
                description,
                tracks,
            } => {
                if matches!(self.mode, Mode::Demo(_)) {
                    let uri = format!(
                        "demo:playlist:created-{}",
                        self.started.elapsed().as_nanos()
                    );
                    let image = tracks.first().map(|i| i.image.clone()).unwrap_or_default();
                    let item = catalog::Item {
                        uri: uri.clone(),
                        kind: Kind::Playlist,
                        title,
                        description,
                        owner: "demo".into(),
                        artist: "You".into(),
                        image,
                        ..Default::default()
                    };
                    self.update_playlist(item.into());
                    self.replace_list(Page::Open(uri.clone()), tracks);
                    self.go(Page::Open(uri), cx)
                } else {
                    self.go(Page::Playlists, cx);
                    self.request(Page::Playlists, false, true);
                }
                self.notice("Created a private playlist", cx)
            }
            Edit::Details {
                mut playlist,
                title,
                description,
            } => {
                let item = Arc::make_mut(&mut playlist);
                item.title = title;
                item.description = description;
                self.update_playlist(playlist);
                self.notice("Playlist details saved", cx);
            }
            Edit::Cover(playlist, _) => {
                self.connection.refreshed.remove(&Page::Playlists);
                self.notice(
                    format!(
                        "Artwork accepted for {}. Spotify may take a moment to update.",
                        playlist.title
                    ),
                    cx,
                )
            }
            Edit::Unfollow(playlist) => {
                let mut lists = self.catalog.list(&Page::Playlists).to_vec();
                lists.retain(|i| i.uri != playlist.uri);
                let page = Page::Open(playlist.uri.clone());
                self.replace_list(page.clone(), vec![]);
                self.catalog.forget(&playlist.uri);
                self.prefs.pins.retain(|i| i != &playlist.uri);
                self.save();
                self.replace_list(Page::Playlists, lists);
                if self.page == page {
                    self.go(Page::Playlists, cx);
                }
                self.notice("Removed playlist from your library", cx);
            }
            Edit::Add {
                playlist,
                tracks,
                position,
            } => {
                let page = Page::Open(playlist.uri.clone());
                let mut list = self.catalog.list(&page).to_vec();
                let count = tracks.len();
                let pos = position.unwrap_or(list.len()).min(list.len());
                list.splice(pos..pos, tracks);
                self.connection.totals.insert(page.clone(), list.len());
                self.replace_list(page, list);
                self.notice(format!("Added {count} to {}", playlist.title), cx);
            }
            Edit::Remove {
                playlist, tracks, ..
            } => {
                let page = Page::Open(playlist.uri.clone());
                let mut list = self.catalog.list(&page).to_vec();
                if tracks.len() == 1
                    && let Some(position) = list.iter().position(|i| i.uri == tracks[0].uri)
                    && list.iter().filter(|i| i.uri == tracks[0].uri).count() == 1
                {
                    self.undo = Some(Undo::Remote(Edit::Add {
                        playlist: playlist.clone(),
                        tracks: tracks.clone(),
                        position: Some(position),
                    }));
                }
                list.retain(|i| !tracks.iter().any(|t| t.uri == i.uri));
                self.connection.totals.insert(page.clone(), list.len());
                self.replace_list(page, list);
                self.notice(format!("Removed selection from {}", playlist.title), cx);
            }
            Edit::Move {
                playlist,
                track,
                from,
                to,
            } => {
                let page = Page::Open(playlist.uri.clone());
                let mut list = self.catalog.list(&page).to_vec();
                if list.get(from).is_some_and(|song| song.uri == track.uri) && to < list.len() {
                    let item = list.remove(from);
                    list.insert(to, item);
                    self.replace_list(page.clone(), list);
                    if self.page == page {
                        self.selected = to;
                        self.list.scroll_to_item(to, ScrollStrategy::Nearest);
                    }
                    self.undo = Some(Undo::Remote(Edit::Move {
                        playlist,
                        track,
                        from: to,
                        to: from,
                    }));
                    self.notice("Playlist order updated", cx);
                } else {
                    self.request(page, false, true);
                }
            }
        }
        cx.notify()
    }

    pub(super) fn pin(&mut self, item: &Media, cx: &mut Context<Self>) {
        let pins = &mut self.prefs.pins;
        if let Some(index) = pins.iter().position(|uri| *uri == item.uri) {
            pins.remove(index);
            self.notice("Unpinned from Home", cx);
        } else {
            pins.insert(0, item.uri.clone());
            self.notice("Pinned to Home", cx);
        }
        self.save();
    }
    pub(super) fn choose_playlist(&mut self, tracks: Vec<Media>, cx: &mut Context<Self>) {
        if !self.can_edit() {
            self.notice("Connect to Spotify to manage playlists", cx);
            return;
        }
        if tracks.is_empty() || tracks.iter().any(|i| i.kind != Kind::Track) {
            self.notice("Select one or more tracks first", cx);
            return;
        }
        self.dialog = Some(Dialog::Choose(tracks));
        cx.notify()
    }
    pub(super) fn add_to(&mut self, playlist: Media, tracks: Vec<Media>, cx: &mut Context<Self>) {
        if !self.can_edit() || !self.mine(&playlist) {
            self.notice("Choose one of your own playlists while connected", cx);
            return;
        }
        if tracks.is_empty()
            || tracks.len() > 100
            || tracks.iter().any(|item| item.kind != Kind::Track)
        {
            self.notice("Select between 1 and 100 tracks", cx);
            return;
        }
        self.dialog = Some(Dialog::Check(playlist.clone(), tracks));
        let page = Page::Open(playlist.uri.clone());
        if matches!(self.mode, Mode::Demo(_)) {
            self.continue_add(&page, cx);
        } else {
            self.request(page, false, true);
        }
        cx.notify()
    }
    pub(super) fn continue_add(&mut self, page: &Page, cx: &mut Context<Self>) {
        let Some(Dialog::Check(playlist, tracks)) = &self.dialog else {
            return;
        };
        if *page != Page::Open(playlist.uri.clone()) {
            return;
        }
        let repeated = duplicates(self.catalog.list(page), tracks);
        if self.connection.cursors.contains_key(page) {
            self.request(page.clone(), true, false);
            return;
        }
        let title = playlist.title.clone();
        let edit = Edit::Add {
            playlist: playlist.clone(),
            tracks: tracks.clone(),
            position: None,
        };
        self.dialog = None;
        if repeated {
            self.dialog = Some(Dialog::Confirm(
                "Add duplicates?".into(),
                format!("At least one track would appear more than once in {title}."),
                edit,
            ));
        } else {
            self.edit(edit, cx)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::duplicates;
    use crate::catalog::synthetic;
    #[test]
    fn duplicate_detection_includes_repeated_selections() {
        let songs = synthetic(3);
        assert!(!duplicates(&songs[..1], &songs[1..]));
        assert!(duplicates(&songs[1..], &songs[..2]));
        assert!(duplicates(&[], &[songs[0].clone(), songs[0].clone()]));
    }
}
