use super::*;
use crate::api::Profile;
use crate::player::Device;
use crate::runtime::{Event, Job, Runtime};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Connection {
    pub runtime: Option<Runtime>,
    pub profile: Option<Profile>,
    pub authenticating: bool,
    pub logging_out: bool,
    pub error: Option<String>,
    pub desktop: Option<Playback>,
    pub connect: Option<Playback>,
    pub devices: Vec<Device>,
    pub requested: Option<Control>,
    pub discovery: Option<Task<()>>,
    pub output: Option<Result<crate::audio::Output, String>>,
    pub output_busy: bool,
    pub remote_queue: Vec<Media>,
    pub loading: HashSet<Page>,
    pub checked: HashMap<String, (Instant, bool)>,
    checking: HashSet<String>,
    pub cursors: HashMap<Page, String>,
    pub totals: HashMap<Page, usize>,
    pub refreshed: HashMap<Page, Instant>,
    pub failures: HashMap<Page, String>,
    pub online: bool,
    pub writing: bool,
    pub searching: bool,
}

impl Connection {
    fn queue_needs_refresh(&mut self, previous: &Playback, current: &Playback, open: bool) -> bool {
        let device_changed =
            previous.backend != current.backend || previous.device_id != current.device_id;
        if device_changed
            || previous.item.as_ref().map(|i| &i.uri) != current.item.as_ref().map(|i| &i.uri)
        {
            self.remote_queue.clear();
        }
        current.backend == Backend::Connect && (device_changed || open)
    }

    pub fn send(&self, job: Job) {
        if let Some(runtime) = &self.runtime {
            runtime.send(job);
        }
    }
}

impl Music {
    pub(super) fn library_cache(&self) -> Option<&crate::storage_writer::Writer> {
        self.db.as_ref().filter(|_| {
            self.connection.profile.as_ref().is_some_and(|p| p.saved)
                && !self.connection.logging_out
        })
    }

    pub(super) fn attach(&mut self, cx: &mut Context<Self>) {
        let (tx, rx) = async_channel::unbounded();
        self.connection.runtime = Some(Runtime::start(tx));
        cx.spawn(async move |this, cx| {
            while let Ok(event) = rx.recv().await {
                if this.update(cx, |this, cx| this.receive(event, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        let (art, ready) = Artwork::online();
        self.art = art;
        cx.spawn(async move |this, cx| {
            while let Ok(image) = ready.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if this.art.accept(image, cx) {
                            cx.notify()
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_secs(60))
                    .await;
                if this.update(cx, |this, cx| this.expire_cache(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        if self.prefs.keyring {
            self.connection.authenticating = true;
            if let Some(service) = &mut self.connection.runtime {
                service.sign_in(None);
            }
        }
    }

    fn expire_cache(&mut self, cx: &mut Context<Self>) {
        let expired = self.catalog.prune(crate::storage::timestamp());
        if let Some(db) = &self.db {
            db.prune();
        }
        self.connection
            .checked
            .retain(|_, (age, _)| age.elapsed().as_secs() < crate::storage::TTL);
        if !expired.is_empty() {
            for page in expired {
                self.connection.refreshed.remove(&page);
                self.connection.cursors.remove(&page);
                self.connection.totals.remove(&page);
            }
            self.remote_results.clear();
            self.update_rows();
            if self.connection.online {
                self.request(self.page.clone(), false, false);
                if self.page == Page::Home {
                    self.refresh();
                }
            }
            cx.notify()
        }
    }
    pub(super) fn login(&mut self, cx: &mut Context<Self>) {
        if self.connection.authenticating {
            if let Some(service) = &mut self.connection.runtime {
                service.cancel();
            }
            return;
        }
        self.connection.error = None;
        let id = self.client_id.read(cx).value().trim().to_owned();
        if id.is_empty() && self.prefs.keyring {
            if let Some(service) = &mut self.connection.runtime {
                service.sign_in(None);
            }
        } else if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
            if let Some(service) = &mut self.connection.runtime {
                service.sign_in(Some(id));
            }
        } else {
            self.connection.error =
                Some("Enter the 32-character client ID from your Spotify app.".into());
            cx.notify();
            return;
        }
        self.connection.authenticating = true;
        cx.notify()
    }

    pub(super) fn logout(&mut self, cx: &mut Context<Self>) {
        if self.connection.logging_out {
            return;
        }
        if let Some(runtime) = &mut self.connection.runtime {
            runtime.cancel();
        }
        self.connection.logging_out = true;
        self.connection.online = false;
        self.prefs.keyring = false;
        self.prefs.account_tag = None;
        self.connection.send(Job::Logout);
        self.clear_library(cx);
        cx.notify()
    }

    pub(super) fn clear_library(&mut self, cx: &mut Context<Self>) {
        self.catalog = Catalog::default();
        self.art.clear(cx);
        self.page = Page::Home;
        self.prefs.pins.clear();
        self.queue.clear();
        self.debounce = None;
        self.dialog = None;
        self.lyrics = super::lyrics::Lyrics::default();
        self.rows = Arc::default();
        self.history.clear();
        self.forward.clear();
        self.query.clear();
        self.remote_results.clear();
        self.selected = 0;
        self.marked.clear();
        self.close_panel();
        self.undo = None;
        self.filter = None;
        self.input.update(cx, |field, cx| field.set("", cx));
        self.client_id.update(cx, |field, cx| field.set("", cx));
        self.connection.cursors.clear();
        self.connection.totals.clear();
        self.connection.refreshed.clear();
        self.connection.loading.clear();
        self.connection.checking.clear();
        self.connection.checked.clear();
        self.connection.failures.clear();
        self.connection.remote_queue.clear();
        self.connection.devices.clear();
        if let Some(db) = &self.db
            && db.clear().is_err()
        {
            self.notice("Could not clear the local library cache", cx);
        }
        self.save();
    }

    pub(super) fn refresh(&mut self) {
        self.connection.send(Job::Poll);
        self.refresh_library();
    }

    fn refresh_library(&mut self) {
        for page in [
            self.page.clone(),
            Page::Playlists,
            Page::Recent,
            Page::Albums,
            Page::Liked,
            Page::Artists,
        ] {
            self.request(page, false, true);
        }
    }
    pub(super) fn request(&mut self, page: Page, more: bool, force: bool) {
        if self.connection.profile.is_none()
            || self.connection.logging_out
            || !page.cacheable()
            || self.connection.loading.contains(&page)
        {
            return;
        }
        if !more
            && !force
            && self
                .connection
                .refreshed
                .get(&page)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(180))
        {
            return;
        }
        let cursor = if more {
            let Some(cursor) = self.connection.cursors.get(&page) else {
                return;
            };
            Some(cursor.clone())
        } else {
            None
        };
        let parent = if let Page::Open(uri) = &page {
            self.catalog.get(uri)
        } else {
            None
        };
        self.connection.loading.insert(page.clone());
        self.connection.failures.remove(&page);
        self.connection.send(Job::Page(page, cursor, parent))
    }

    pub(super) fn check_likes(&mut self) {
        if !self.connection.online || self.connection.logging_out {
            return;
        }
        let mut uris = vec![];
        let recent = self.catalog.list(&Page::Recent);
        let source = if self.page == Page::Home {
            recent
        } else {
            &self.rows
        };
        for item in self.player.item.iter().chain(source.iter().take(40)) {
            if item.kind != Kind::Track
                || Kind::from_uri(&item.uri).is_none()
                || self.catalog.liked(&item.uri)
                || self
                    .connection
                    .checked
                    .get(&item.uri)
                    .is_some_and(|(age, _)| age.elapsed() < Duration::from_secs(180))
            {
                continue;
            }
            if self.connection.checking.insert(item.uri.clone()) {
                uris.push(item.uri.clone());
                if uris.len() == 40 {
                    break;
                }
            }
        }
        if !uris.is_empty() {
            self.connection.send(Job::Saved(uris));
        }
    }
    fn receive(&mut self, event: Event, cx: &mut Context<Self>) {
        if self.connection.logging_out && !matches!(event, Event::LoggedOut(_) | Event::Desktop(_))
        {
            return;
        }
        match event {
            Event::Account(response) => {
                self.connection.authenticating = false;
                match response {
                    Ok(profile) => {
                        use sha2::{Digest, Sha256};
                        let tag = format!("{:x}", Sha256::digest(profile.id.as_bytes()));
                        if self
                            .prefs
                            .account_tag
                            .as_ref()
                            .is_some_and(|old| old != &tag)
                        {
                            self.clear_library(cx);
                        }
                        self.prefs.account_tag = Some(tag);
                        self.prefs.keyring = profile.saved;
                        self.connection.error=(!profile.saved).then(||"Connected for this session. Unlock the desktop keyring to remember sign-in.".into());
                        self.connection.profile = Some(profile);
                        self.connection.online = true;
                        self.client_id.update(cx, |id, cx| id.set("", cx));
                        self.save();
                        // The worker polls playback immediately on successful login.
                        self.refresh_library();
                        if self.page == Page::Settings {
                            self.go(Page::Home, cx);
                        }
                        if self.page == Page::Search {
                            self.start_search(cx);
                        }
                    }
                    Err(e) => {
                        self.connection.error = Some(e.to_string());
                        self.notice(e.to_string(), cx)
                    }
                }
            }
            Event::LoggedOut(result) => {
                let runtime = self.connection.runtime.take();
                let desktop = self.connection.desktop.take();
                self.connection = Connection {
                    runtime,
                    desktop,
                    ..Default::default()
                };
                self.replace_playback(self.connection.desktop.clone().unwrap_or_default(), cx);
                self.prefs.keyring = false;
                self.save();
                if let Err(e) = result {
                    self.connection.error = Some(e.to_string());
                    self.go(Page::Settings, cx);
                    self.notice(e.to_string(), cx)
                } else {
                    self.notice("Signed out and cleared local Spotify data", cx)
                }
            }
            Event::Page(page, append, result) => {
                if !self.connection.loading.remove(&page) {
                    return;
                }
                match result {
                    Ok(batch) => {
                        self.connection
                            .refreshed
                            .insert(page.clone(), Instant::now());
                        self.connection.cursors.remove(&page);
                        if let Some(url) = batch.next {
                            self.connection.cursors.insert(page.clone(), url);
                        }
                        self.connection.totals.remove(&page);
                        if let Some(n) = batch.total {
                            self.connection.totals.insert(page.clone(), n);
                        }
                        let mut items = if append {
                            self.catalog.list(&page).to_vec()
                        } else {
                            vec![]
                        };
                        items.extend(batch.items);
                        if let Some(db) = self.library_cache() {
                            let _ = db.store_page(&page, &items);
                        }
                        self.catalog.insert(page.clone(), items);
                        if page == Page::Liked {
                            self.catalog.observe_likes(
                                self.connection
                                    .checked
                                    .iter()
                                    .filter(|(_, (age, _))| {
                                        age.elapsed() < Duration::from_secs(180)
                                    })
                                    .map(|(uri, (_, flag))| (uri.clone(), *flag)),
                            );
                        }
                        self.continue_add(&page, cx);
                        if self.page == page || self.page == Page::Search {
                            self.update_rows();
                        }
                        if self.page == page || (self.page == Page::Home && page == Page::Recent) {
                            self.check_likes();
                        }
                    }
                    Err(error) => {
                        self.connection
                            .failures
                            .insert(page.clone(), error.to_string());
                        if matches!(&self.dialog,Some(Dialog::Check(item,_)) if page==Page::Open(item.uri.clone()))
                        {
                            self.dialog = None;
                            self.notice(error.to_string(), cx);
                        }
                        if self.page == page {
                            self.notice(error.to_string(), cx);
                        }
                    }
                }
            }
            Event::Results(query, result) => {
                if query != self.query || self.page != Page::Search {
                    return;
                }
                self.connection.searching = false;
                match result {
                    Ok(items) => {
                        self.remote_results = items;
                        self.update_rows();
                        self.check_likes();
                    }
                    Err(e) => self.notice(e.to_string(), cx),
                }
            }
            Event::Found(uri, result) => {
                if self.page != Page::Search
                    || catalog::parse_link(&self.query).as_ref() != Some(&uri)
                {
                    return;
                }
                self.connection.searching = false;
                match result {
                    Ok(item) => {
                        self.remote_results = vec![item];
                        self.update_rows();
                        self.check_likes();
                    }
                    Err(e) => self.notice(e.to_string(), cx),
                }
            }
            Event::Saved(uris, result) => {
                for uri in &uris {
                    self.connection.checking.remove(uri);
                }
                if let Ok(flags) = result {
                    for (uri, saved) in uris.iter().zip(&flags) {
                        self.connection
                            .checked
                            .insert(uri.clone(), (Instant::now(), *saved));
                    }
                    self.catalog.observe_likes(uris.into_iter().zip(flags));
                }
            }
            Event::Desktop(state) => {
                let before = self.connection.desktop.is_some();
                self.connection.desktop = state.clone();
                if !before
                    && state.is_some()
                    && self.panel == Some(Panel::Devices)
                    && self.connection.online
                {
                    self.connection.send(Job::Devices);
                }
                if self.connection.connect.is_none() {
                    let next = state.unwrap_or_default();
                    if next.item == self.player.item
                        && next.playing == self.player.playing
                        && next.volume == self.player.volume
                        && next.shuffle == self.player.shuffle
                        && next.repeat == self.player.repeat
                        && next.backend == self.player.backend
                        && next.restricted == self.player.restricted
                        && next.disallowed == self.player.disallowed
                        && next.position().abs_diff(self.player.position()) < 400
                    {
                        return;
                    }
                    self.replace_playback(next, cx);
                }
                if self.connection.connect.is_some()
                    && before != self.connection.desktop.is_some()
                    && let Some(shell) = &self.shell
                {
                    shell.update(&self.player, !before, false);
                }
            }
            Event::Connect(result) => {
                match result {
                    Ok(state) => {
                        self.connection.online = true;
                        self.connection.connect = state;
                    }
                    Err(error) => {
                        if self.connection.online {
                            self.notice(error.to_string(), cx);
                        }
                        self.connection.online = false;
                        self.connection.connect = None;
                    }
                }
                let state = self
                    .connection
                    .connect
                    .clone()
                    .or_else(|| self.connection.desktop.clone())
                    .unwrap_or_default();
                self.replace_playback(state, cx)
            }
            Event::Edited(edit, result) => {
                if !matches!(edit, Edit::Enqueue { .. }) {
                    self.connection.writing = false;
                }
                match result {
                    Ok(effect) => self.apply_edit(edit, effect, cx),
                    Err(e) => self.notice(e.to_string(), cx),
                }
            }
            Event::Devices(result) => match result {
                Ok(devices) => self.connection.devices = devices,
                Err(e) => {
                    self.connection.devices.clear();
                    self.notice(e.to_string(), cx);
                }
            },
            Event::Queue(_) if self.player.backend != Backend::Connect => return,
            Event::Queue(result) => match result {
                Ok(items) => self.connection.remote_queue = items,
                Err(e) => {
                    if self.panel == Some(Panel::Queue) || self.page == Page::Queue {
                        self.notice(e.to_string(), cx)
                    }
                }
            },
            Event::Restarted => {
                self.notice("Spotify can’t skip back here. Restarting this track.", cx)
            }
            Event::Error(e) => {
                self.notice(e, cx);
                self.connection.send(Job::Poll);
            }
        }
        cx.notify()
    }

    pub(super) fn replace_playback(&mut self, state: Playback, cx: &mut Context<Self>) {
        let changed =
            state.item.as_ref().map(|i| &i.uri) != self.player.item.as_ref().map(|i| &i.uri);
        if self.connection.queue_needs_refresh(
            &self.player,
            &state,
            self.panel == Some(Panel::Queue),
        ) {
            self.connection.send(Job::Queue);
        }
        if let Some(shell) = &self.shell {
            shell.update(
                &state,
                self.connection.desktop.is_some(),
                changed && self.player.item.is_some() && state.playing && self.prefs.notifications,
            );
        }
        self.player = state;
        if changed {
            self.check_likes();
        }
        self.tick(cx);
    }

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.player.playing {
            self.clock = None;
            return;
        }
        if self.clock.is_some() {
            return;
        }
        self.clock = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(500))
                    .await;
                if !this
                    .update(cx, |this, cx| {
                        if !this.player.playing {
                            return false;
                        }
                        if this.player.duration() > 0
                            && this.player.position() >= this.player.duration()
                        {
                            if this.player.backend == Backend::Demo {
                                if this.player.repeat == "track" {
                                    this.control(Control::Seek(0), cx);
                                } else {
                                    this.control(Control::Next, cx);
                                }
                            } else if this.player.backend == Backend::Connect
                                && this.last_poll.elapsed() > Duration::from_secs(4)
                            {
                                this.connection.send(Job::Poll);
                                this.last_poll = Instant::now();
                            }
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        }));
    }
}

impl Music {
    pub(super) fn shell_action(
        &mut self,
        action: crate::shell::Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::shell::Action;
        match action {
            Action::Raise => {
                window.activate_window();
                cx.activate(true);
                cx.background_executor()
                    .spawn(async { crate::shell::niri::focus() })
                    .detach();
            }
            Action::Mini => {
                self.mini(window, cx);
                window.activate_window();
            }
            Action::Quit => window.remove_window(),
            Action::Next => self.control(Control::Next, cx),
            Action::Previous => self.control(Control::Previous, cx),
            Action::Play if self.player.playing => {}
            Action::Pause if !self.player.playing => {}
            _ => self.control(Control::Toggle, cx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Backend, Connection, Playback};

    #[test]
    fn open_queue_refreshes_each_poll_and_new_devices_invalidate_old_queue() {
        let mut connection = Connection {
            remote_queue: crate::catalog::synthetic(3),
            ..Default::default()
        };
        let mut state = Playback {
            backend: Backend::Connect,
            device_id: Some("old".into()),
            item: crate::catalog::synthetic(1).pop(),
            ..Default::default()
        };
        assert!(!connection.queue_needs_refresh(&state, &state, false));
        assert!(connection.queue_needs_refresh(&state, &state, true));
        assert_eq!(connection.remote_queue.len(), 3);
        let prior = state.clone();
        state.device_id = Some("new".into());
        assert!(connection.queue_needs_refresh(&prior, &state, false));
        assert!(connection.remote_queue.is_empty());
        connection.remote_queue = crate::catalog::synthetic(2);
        assert!(!connection.queue_needs_refresh(&state, &Playback::default(), true));
        assert!(connection.remote_queue.is_empty());
    }
}
