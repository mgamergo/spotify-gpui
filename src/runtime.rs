//! Blocking network and D-Bus work lives off the GPUI thread. Only explicit user
//! actions can change playback. Observing or reconnecting never starts playback.
use crate::{
    api::{self, Batch, Edit, Profile, SpotifyApi},
    catalog::{Media, Page},
    desktop::{Observer, Spotify, Update},
    player::{Control, Device, Playback},
};
use anyhow::{Context, Result};
use async_channel::Sender;
use std::{
    collections::VecDeque,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::{Duration, Instant},
};

pub enum Job {
    Login(Option<String>, Arc<AtomicBool>),
    Logout,
    Page(Page, Option<String>, Option<Media>),
    Search(String),
    Lookup(String),
    Saved(Vec<String>),
    Command(Control, Playback),
    Edit(Edit),
    Devices,
    Queue,
    Poll,
}

pub enum Event {
    Account(Result<Profile>),
    LoggedOut(Result<()>),
    Page(Page, bool, Result<Batch>),
    Results(String, Result<Vec<Media>>),
    Found(String, Result<Media>),
    Saved(Vec<String>, Result<Vec<bool>>),
    Edited(Edit, Result<api::Effect>),
    Devices(Result<Vec<Device>>),
    Queue(Result<Vec<Media>>),
    Connect(Result<Option<Playback>>),
    Desktop(Option<Playback>),
    Restarted,
    Error(String),
}

enum DesktopRequest {
    Command(Control, Option<Media>),
    Refresh(Update),
    Stop,
}

pub struct Runtime {
    desktop: mpsc::Sender<DesktopRequest>,
    web: mpsc::Sender<Job>,
    login: Option<Arc<AtomicBool>>,
}

impl Runtime {
    pub fn start(events: Sender<Event>) -> Self {
        let (desktop, rx) = mpsc::channel();
        let tx = events.clone();
        let wake = desktop.clone();
        thread::spawn(move || {
            let Ok(observer) = Observer::listen() else {
                return;
            };
            while !tx.is_closed() {
                match observer.next(Duration::from_secs(5)) {
                    Ok(Some(update)) => {
                        if wake.send(DesktopRequest::Refresh(update)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => {}
                    Err(_) => break,
                }
            }
        });
        let tx = events.clone();
        thread::spawn(move || desktop_worker(rx, tx));
        let (web, rx) = mpsc::channel();
        thread::spawn(move || web_worker(rx, events));
        Self {
            desktop,
            web,
            login: None,
        }
    }
    pub fn send(&self, job: Job) {
        let _ = self.web.send(job);
    }
    pub fn desktop(&self, action: Control, displayed: &Playback) {
        let restart = displayed.restart_target(&action).cloned();
        let _ = self.desktop.send(DesktopRequest::Command(action, restart));
    }
    pub fn sign_in(&mut self, id: Option<String>) {
        self.cancel();
        let flag = Arc::new(AtomicBool::new(false));
        self.login = Some(flag.clone());
        self.send(Job::Login(id, flag));
    }
    pub fn cancel(&mut self) {
        if let Some(flag) = self.login.take() {
            flag.store(true, Ordering::Release)
        }
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.cancel();
        let _ = self.desktop.send(DesktopRequest::Stop);
    }
}

fn desktop_worker(rx: mpsc::Receiver<DesktopRequest>, tx: Sender<Event>) {
    let mut desktop = None;
    let mut was_attached = false;
    let mut delay = Duration::ZERO;
    loop {
        let action = match rx.recv_timeout(delay) {
            Ok(DesktopRequest::Command(action, restart)) => Some((action, restart)),
            Ok(DesktopRequest::Stop) => break,
            Ok(DesktopRequest::Refresh(update)) => {
                if update == Update::Owner {
                    desktop = None;
                }
                // Coalesce the metadata, status and position signals for one track change.
                delay = Duration::from_millis(20);
                continue;
            }
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };
        if desktop.is_none() {
            desktop = Spotify::attach().ok();
        }
        if let Some((action, restart)) = action {
            let result = desktop
                .as_ref()
                .context("Open Spotify desktop first")
                .and_then(|d| match &restart {
                    Some(track) => d.restart(track),
                    None => d.command(&action),
                });
            if let Err(error) = result {
                let message = if restart.is_some() {
                    error.to_string()
                } else {
                    "Spotify desktop could not apply that command".into()
                };
                let _ = tx.send_blocking(Event::Error(message));
            } else if restart.is_some() {
                let _ = tx.send_blocking(Event::Restarted);
            }
            delay = Duration::from_millis(160);
            continue;
        }
        let state = desktop.as_ref().and_then(|d| d.playback().ok());
        let attached = state.is_some();
        if !attached {
            desktop = None;
        }
        delay = Duration::from_secs(if attached { 2 } else { 5 });
        if (attached || was_attached) && tx.send_blocking(Event::Desktop(state)).is_err() {
            break;
        }
        was_attached = attached;
    }
}

fn enqueue(queue: &mut VecDeque<Job>, job: Job) {
    match &job {
        Job::Logout => queue.clear(),
        Job::Search(_) | Job::Lookup(_) => {
            queue.retain(|j| !matches!(j, Job::Search(_) | Job::Lookup(_)))
        }
        Job::Devices => queue.retain(|j| !matches!(j, Job::Devices)),
        Job::Queue => queue.retain(|j| !matches!(j, Job::Queue)),
        Job::Poll => queue.retain(|j| !matches!(j, Job::Poll)),
        Job::Page(p, c, _) => queue.retain(|j| !matches!(j,Job::Page(q,d,_) if p==q && c==d)),
        _ => {}
    }
    // User controls jump ahead of bulk reads. Never reorder or discard writes.
    let priority = |job: &Job| match job {
        Job::Page(Page::Open(_), _, _)
        | Job::Search(_)
        | Job::Lookup(_)
        | Job::Devices
        | Job::Queue
        | Job::Poll => 1,
        Job::Page(_, _, _) => 2,
        Job::Saved(_) => 3,
        _ => 0,
    };
    let pos = queue
        .iter()
        .position(|j| priority(j) > priority(&job))
        .unwrap_or(queue.len());
    queue.insert(pos, job);
}

enum TrackChange {
    Start { device_id: String, item: Media },
    Leave(Media),
}

impl TrackChange {
    fn after(action: &Control, previous: &Playback) -> Option<Self> {
        match action {
            Control::Next | Control::Previous if previous.permits(action) => {
                previous.item.clone().map(Self::Leave)
            }
            _ => Some(Self::Start {
                item: action.selection()?.clone(),
                device_id: previous.device_id.clone()?,
            }),
        }
    }

    fn still_pending(&self, state: Option<&Playback>) -> bool {
        match self {
            Self::Start { device_id, item } => !state.is_some_and(|s| {
                s.playing
                    && s.device_id.as_ref() == Some(device_id)
                    && (item.kind != crate::catalog::Kind::Track || s.same(item))
            }),
            Self::Leave(track) => state.is_none_or(|s| s.item.is_none() || s.same(track)),
        }
    }
}

fn web_worker(rx: mpsc::Receiver<Job>, tx: Sender<Event>) {
    let mut api: Option<SpotifyApi> = None;
    let mut pending = VecDeque::new();
    let mut next_poll = Instant::now();
    let mut transition: Option<TrackChange> = None;
    loop {
        if pending.is_empty() {
            let wait = if api.is_some() {
                next_poll.saturating_duration_since(Instant::now())
            } else {
                Duration::from_secs(3600)
            };
            match rx.recv_timeout(wait) {
                Ok(job) => enqueue(&mut pending, job),
                Err(RecvTimeoutError::Timeout) if api.is_some() => pending.push_back(Job::Poll),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        while let Ok(job) = rx.try_recv() {
            enqueue(&mut pending, job);
        }
        if api.is_some()
            && Instant::now() >= next_poll
            && !pending.iter().any(|job| matches!(job, Job::Poll))
        {
            enqueue(&mut pending, Job::Poll);
        }
        let Some(job) = pending.pop_front() else {
            continue;
        };
        if tx.is_closed() {
            break;
        }
        let event = match job {
            Job::Login(id, flag) => {
                let login = || -> Result<Profile> {
                    anyhow::ensure!(!flag.load(Ordering::Acquire), "Authorization cancelled");
                    let mut candidate = match id {
                        Some(id) => SpotifyApi::sign_in(id, &flag)?,
                        None => SpotifyApi::restore()?
                            .context("Sign in to Spotify to connect your library")?,
                    };
                    let profile = candidate.profile(&flag)?;
                    api = Some(candidate);
                    next_poll = Instant::now();
                    Ok(profile)
                };
                Event::Account(login())
            }
            Job::Logout => {
                api = None;
                transition = None;
                Event::LoggedOut(api::forget())
            }
            job => {
                let Some(service) = api.as_mut() else {
                    continue;
                };
                match job {
                    Job::Poll => {
                        let state = service.playback();
                        // Connect can acknowledge a skip before reporting the new
                        // track and its permissions. Recheck once without replaying the command.
                        let delay = match (&state, transition.take()) {
                            (Err(_), _) => Duration::from_secs(45),
                            (Ok(state), Some(change)) if change.still_pending(state.as_ref()) => {
                                Duration::from_millis(450)
                            }
                            _ => Duration::from_secs(12),
                        };
                        next_poll = Instant::now() + delay;
                        Event::Connect(state)
                    }
                    Job::Command(action, previous) => match service.control(&action, &previous) {
                        Ok(()) => {
                            transition = TrackChange::after(&action, &previous);
                            next_poll = Instant::now() + Duration::from_millis(350);
                            if previous.restart_target(&action).is_some() {
                                Event::Restarted
                            } else {
                                continue;
                            }
                        }
                        Err(err) => Event::Error(err.to_string()),
                    },
                    Job::Edit(edit) => {
                        let result = service.edit(&edit);
                        if matches!(edit, Edit::Transfer(_)) {
                            next_poll = Instant::now() + Duration::from_millis(600);
                        }
                        Event::Edited(edit, result)
                    }
                    Job::Page(page, next, parent) => {
                        let result = service.page(&page, next.as_deref(), parent.as_ref());
                        Event::Page(page, next.is_some(), result)
                    }
                    Job::Search(text) => {
                        let result = service.search(&text);
                        Event::Results(text, result)
                    }
                    Job::Lookup(uri) => {
                        let result = service.lookup(&uri);
                        Event::Found(uri, result)
                    }
                    Job::Saved(uris) => {
                        let result = service.saved(&uris);
                        Event::Saved(uris, result)
                    }
                    Job::Devices => Event::Devices(service.devices()),
                    Job::Queue => Event::Queue(service.queue()),
                    _ => unreachable!(),
                }
            }
        };
        if tx.send_blocking(event).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_stale_skip_or_start_needs_another_read_but_a_restart_does_not() {
        let songs = crate::catalog::synthetic(2);
        let mut current = Playback {
            item: Some(songs[0].clone()),
            device_id: Some("laptop".into()),
            playing: true,
            ..Playback::default()
        };
        let skip = TrackChange::after(&Control::Next, &current).unwrap();
        let start = TrackChange::after(&Control::Play(songs[1].clone()), &current).unwrap();
        for change in [&skip, &start] {
            assert!(change.still_pending(None));
            assert!(change.still_pending(Some(&current)));
        }
        current.item = Some(songs[1].clone());
        assert!(!skip.still_pending(Some(&current)));
        assert!(!start.still_pending(Some(&current)));
        current.device_id = Some("phone".into());
        assert!(start.still_pending(Some(&current)));
        current.device_id = None;
        assert!(start.still_pending(Some(&current)));
        current.disallowed.push("skipping_prev".into());
        assert!(TrackChange::after(&Control::Previous, &current).is_none());
    }

    #[test]
    fn interactive_writes_are_ordered_and_search_is_coalesced() {
        let mut q = VecDeque::new();
        for job in [
            Job::Page(Page::Albums, None, None),
            Job::Search("old".into()),
            Job::Edit(Edit::Transfer("1".into())),
            Job::Search("new".into()),
            Job::Edit(Edit::Transfer("2".into())),
        ] {
            enqueue(&mut q, job);
        }
        assert_eq!(q.len(), 4);
        for expected in ["1", "2"] {
            assert!(matches!(q.pop_front(),Some(Job::Edit(Edit::Transfer(id))) if id==expected));
        }
        assert!(matches!(q.pop_front(),Some(Job::Search(s)) if s=="new"));
        enqueue(&mut q, Job::Logout);
        assert_eq!(q.len(), 1);
    }
}
