use crate::{
    catalog::{Catalog, Media, Page},
    ui::Theme,
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};

pub const TTL: u64 = 6 * 3600;
pub const MAX_PAGES: usize = 60;

pub fn directory(var: &str, fallback: &str) -> Result<PathBuf> {
    let dir = env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
        .context("No user directory")?
        .join("spotify-gpui");
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    Ok(dir)
}

pub fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: Theme,
    pub sidebar: bool,
    pub left_width: f32,
    pub right_width: f32,
    pub bindings: BTreeMap<String, String>,
    pub notifications: bool,
    pub remember_session: bool,
    pub keyring: bool,
    pub account_tag: Option<String>,
    pub compact: bool,
    pub pins: Vec<String>,
    pub volume: u8,
    pub lyric_size: f32,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            sidebar: true,
            left_width: 224.,
            right_width: 278.,
            bindings: BTreeMap::new(),
            notifications: false,
            remember_session: true,
            keyring: false,
            account_tag: None,
            compact: false,
            pins: vec![],
            volume: 65,
            lyric_size: 18.,
        }
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub page: Page,
    pub selected: usize,
    pub offset: f32,
    pub query: String,
    pub lineup: Vec<Media>,
    pub collection: Option<Media>,
}

type PageCache = Vec<(Page, Vec<Media>, u64)>;

#[derive(Default)]
pub struct InitialState {
    pub db: Option<Storage>,
    pub prefs: Preferences,
    pub session: Session,
    pub catalog: Catalog,
}

impl InitialState {
    pub fn load() -> Self {
        let Ok(db) = Storage::open() else {
            return Self::default();
        };
        Self::restore(db)
    }

    fn restore(db: Storage) -> Self {
        let prefs = db.preferences().unwrap_or_default();
        let (mut session, pages) = db.load().unwrap_or_default();
        let mut catalog = Catalog::default();
        for (page, items, updated) in pages {
            catalog.insert_at(page, items, updated);
        }
        if let Some(item) = session.collection.take() {
            catalog.remember_parent(item);
        }
        Self {
            db: Some(db),
            prefs,
            session,
            catalog,
        }
    }
}

pub struct Storage(Connection);

impl Storage {
    pub fn open() -> Result<Self> {
        Self::init(Connection::open(
            directory("XDG_DATA_HOME", ".local/share")?.join("client.sqlite3"),
        )?)
    }
    fn init(db: Connection) -> Result<Self> {
        db.busy_timeout(std::time::Duration::from_millis(150))?;
        db.execute_batch("PRAGMA secure_delete=ON;
            CREATE TABLE IF NOT EXISTS preferences (id INTEGER PRIMARY KEY, data BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS cache (key TEXT PRIMARY KEY, updated INTEGER NOT NULL, data BLOB NOT NULL);
            CREATE INDEX IF NOT EXISTS cache_updated ON cache(updated);")?;
        Ok(Self(db))
    }
    #[cfg(test)]
    pub fn memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }
    pub fn preferences(&self) -> Result<Preferences> {
        let data: Option<Vec<u8>> = self
            .0
            .query_row("SELECT data FROM preferences WHERE id=1", [], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(data
            .and_then(|v| serde_json::from_slice(&v).ok())
            .unwrap_or_default())
    }
    pub fn save(&self, prefs: &Preferences) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO preferences VALUES (1,?1)",
            [serde_json::to_vec(prefs)?],
        )?;
        if !prefs.remember_session {
            self.0
                .execute("DELETE FROM cache WHERE key='session'", [])?;
        }
        Ok(())
    }
    pub fn store_page(&self, page: &Page, items: &[Media]) -> Result<()> {
        if page.cacheable() {
            self.put(&serde_json::to_string(page)?, &items)?;
        }
        Ok(())
    }
    pub fn save_session(&self, state: &Session) -> Result<()> {
        self.put("session", state)
    }
    fn put(&self, key: &str, value: &impl Serialize) -> Result<()> {
        let data = serde_json::to_vec(value)?;
        if data.len() > 8 * 1024 * 1024 {
            self.0.execute("DELETE FROM cache WHERE key=?1", [key])?;
            return Ok(());
        }
        self.0.execute(
            "INSERT OR REPLACE INTO cache VALUES (?1,?2,?3)",
            params![key, timestamp() as i64, data],
        )?;
        self.purge(timestamp())
    }
    pub fn purge(&self, now: u64) -> Result<()> {
        self.0.execute(
            "DELETE FROM cache WHERE updated <= ?1 OR updated > ?2",
            params![now.saturating_sub(TTL) as i64, now as i64],
        )?;
        self.0.execute(
            "DELETE FROM cache WHERE key IN (
            SELECT key FROM (
                SELECT key,row_number() OVER (ORDER BY updated DESC,rowid DESC) AS number,
                sum(length(data)) OVER (ORDER BY updated DESC,rowid DESC) AS bytes
                FROM cache WHERE key!='session'
            ) WHERE number>?1 OR bytes>?2)",
            params![MAX_PAGES as i64, 12 * 1024 * 1024],
        )?;
        Ok(())
    }
    pub fn load(&self) -> Result<(Session, PageCache)> {
        self.purge(timestamp())?;
        let mut session = Session::default();
        let mut pages = vec![];
        let mut stmt = self
            .0
            .prepare("SELECT key,data,updated FROM cache ORDER BY updated, rowid")?;
        let mut cursor = stmt.query([])?;
        while let Some(row) = cursor.next()? {
            let key: String = row.get(0)?;
            let data = row.get_ref(1)?.as_blob()?;
            if key == "session" {
                session = serde_json::from_slice(data).unwrap_or_default()
            } else if let (Ok(page), Ok(items)) =
                (serde_json::from_str(&key), serde_json::from_slice(data))
            {
                pages.push((page, items, row.get::<_, i64>(2)? as u64));
            }
        }
        Ok((session, pages))
    }
    pub fn clear(&self) -> Result<()> {
        self.0.execute("DELETE FROM cache", [])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::synthetic;
    #[test]
    fn startup_returns_cached_rows_and_search_ready_for_the_first_frame() {
        let db = Storage::memory().unwrap();
        let songs = synthetic(35);
        db.store_page(&Page::Liked, &songs).unwrap();
        db.save_session(&Session {
            page: Page::Liked,
            selected: 12,
            ..Default::default()
        })
        .unwrap();
        let state = std::thread::spawn(move || InitialState::restore(db))
            .join()
            .unwrap();
        assert_eq!(
            state.catalog.list(&state.session.page)[state.session.selected],
            songs[12]
        );
        assert_eq!(state.catalog.search("liked: northern"), songs);
        assert!(state.db.is_some());
    }

    #[test]
    fn background_writer_drains_and_clear_is_a_barrier() {
        let mut unique = [0; 16];
        getrandom::fill(&mut unique).unwrap();
        let path = std::env::temp_dir().join(format!("spotify-gpui-storage-{unique:x?}.sqlite"));
        let open = || Storage::init(Connection::open(&path).unwrap()).unwrap();
        {
            let writer = crate::storage_writer::Writer::start(open());
            writer.store_page(&Page::Albums, &synthetic(30)).unwrap();
            writer
                .save(&Preferences {
                    notifications: true,
                    ..Default::default()
                })
                .unwrap();
            writer.clear().unwrap();
            assert!(open().load().unwrap().1.is_empty());
            writer.store_page(&Page::Recent, &synthetic(5)).unwrap();
        }
        let database = open();
        let (_session, items) = database.load().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].0, Page::Recent);
        assert!(database.preferences().unwrap().notifications);
        drop(database);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn cache_has_a_total_byte_limit_and_keeps_the_newest_pages() {
        let db = Storage::memory().unwrap();
        for n in 0..4 {
            db.0.execute(
                "INSERT INTO cache VALUES (?1,?2,zeroblob(5000000))",
                params![format!("row{n}"), timestamp() as i64],
            )
            .unwrap();
        }
        db.purge(timestamp()).unwrap();
        let keys: String =
            db.0.query_row(
                "SELECT group_concat(key,',') FROM (SELECT key FROM cache ORDER BY key)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(keys, "row2,row3");
    }

    #[test]
    fn cache_expires_independently_of_preferences() {
        let db = Storage::memory().unwrap();
        let prefs = Preferences {
            sidebar: false,
            ..Default::default()
        };
        db.save(&prefs).unwrap();
        db.store_page(&Page::Search, &synthetic(3)).unwrap();
        db.store_page(&Page::Liked, &synthetic(2)).unwrap();
        db.save_session(&Session {
            page: Page::Recent,
            ..Default::default()
        })
        .unwrap();
        let (session, lists) = db.load().unwrap();
        assert_eq!(session.page, Page::Recent);
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].1.len(), 2);
        db.purge(timestamp() + TTL + 1).unwrap();
        assert!(db.load().unwrap().1.is_empty());
        assert!(!db.preferences().unwrap().sidebar);
    }

    #[test]
    fn clear_and_disable_session_remove_old_activity() {
        let db = Storage::memory().unwrap();
        db.save_session(&Session {
            query: "private".into(),
            ..Default::default()
        })
        .unwrap();
        db.save(&Preferences {
            remember_session: false,
            ..Default::default()
        })
        .unwrap();
        assert!(db.load().unwrap().0.query.is_empty());
        db.store_page(&Page::Recent, &synthetic(1)).unwrap();
        db.clear().unwrap();
        assert!(db.load().unwrap().1.is_empty());
    }
}
