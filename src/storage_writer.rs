//! Serialize database writes outside the frame loop. Dropping the last writer
//! drains pending commits, so closing the window cannot lose the last change.
use crate::{
    catalog::{Media, Page},
    storage::{Preferences, Session, Storage, timestamp},
};
use anyhow::{Context, Result};
use std::{
    sync::mpsc::{self, Sender},
    thread::{self, JoinHandle},
};

enum Change {
    Page(Page, Vec<Media>),
    Preferences(Preferences),
    Session(Session),
    Clear(Sender<Result<()>>),
    Prune,
    Close,
}

pub struct Writer {
    tx: Sender<Change>,
    worker: Option<JoinHandle<()>>,
}
impl Writer {
    pub fn start(db: Storage) -> Self {
        let (tx, rx) = mpsc::channel();
        let worker = thread::spawn(move || {
            while let Ok(change) = rx.recv() {
                let result = match change {
                    Change::Page(page, items) => db.store_page(&page, &items),
                    Change::Session(state) => db.save_session(&state),
                    Change::Preferences(prefs) => db.save(&prefs),
                    Change::Prune => db.purge(timestamp()),
                    Change::Clear(result) => {
                        let _ = result.send(db.clear());
                        continue;
                    }
                    Change::Close => break,
                };
                if result.is_err() {
                    eprintln!("Could not update the local cache or preferences.");
                }
            }
        });
        Self {
            tx,
            worker: Some(worker),
        }
    }
    fn submit(&self, change: Change) -> Result<()> {
        self.tx
            .send(change)
            .map_err(|_| anyhow::anyhow!("Local storage unavailable"))
    }
    pub fn store_page(&self, page: &Page, items: &[Media]) -> Result<()> {
        self.submit(Change::Page(page.clone(), items.to_vec()))
    }
    pub fn save(&self, prefs: &Preferences) -> Result<()> {
        self.submit(Change::Preferences(prefs.clone()))
    }
    pub fn save_session(&self, session: &Session) -> Result<()> {
        self.submit(Change::Session(session.clone()))
    }
    pub fn prune(&self) {
        let _ = self.submit(Change::Prune);
    }
    pub fn clear(&self) -> Result<()> {
        let (send, recv) = mpsc::channel();
        self.submit(Change::Clear(send))?;
        recv.recv().context("Local storage unavailable")?
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        let _ = self.tx.send(Change::Close);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
