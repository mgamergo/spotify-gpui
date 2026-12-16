use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Track,
    Album,
    Artist,
    Playlist,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Track => "Track",
            Self::Album => "Album",
            Self::Artist => "Artist",
            Self::Playlist => "Playlist",
        }
    }
    pub fn from_uri(uri: &str) -> Option<Self> {
        let mut parts = uri.split(':');
        if parts.next()? != "spotify" {
            return None;
        }
        let kind = match parts.next()? {
            "track" => Self::Track,
            "album" => Self::Album,
            "artist" => Self::Artist,
            "playlist" => Self::Playlist,
            _ => return None,
        };
        let id = parts.next()?;
        (parts.next().is_none() && id.len() == 22 && id.bytes().all(|c| c.is_ascii_alphanumeric()))
            .then_some(kind)
    }
}

pub fn parse_link(text: &str) -> Option<String> {
    let text = text.trim();
    if Kind::from_uri(text).is_some() {
        return Some(text.to_owned());
    }
    let url = reqwest::Url::parse(text).ok()?;
    if url.scheme() != "https" || url.host_str() != Some("open.spotify.com") {
        return None;
    }
    let mut parts = url.path_segments()?;
    let first = parts.next()?;
    let kind = if first.starts_with("intl-") {
        parts.next()?
    } else {
        first
    };
    let uri = format!("spotify:{kind}:{}", parts.next()?);
    Kind::from_uri(&uri).map(|_| uri)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub uri: String,
    pub kind: Kind,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub artist_uri: String,
    pub album_uri: String,
    pub image: String,
    pub duration: u64,
    pub owner: String,
    pub description: String,
}

pub type Media = Arc<Item>;

impl Item {
    pub fn link(&self) -> Option<String> {
        Kind::from_uri(&self.uri)?;
        Some(format!(
            "https://open.spotify.com/{}",
            self.uri.strip_prefix("spotify:")?.replace(':', "/")
        ))
    }
    pub fn subtitle(&self) -> String {
        if self.artist.is_empty() {
            self.kind.name().to_owned()
        } else {
            self.artist.clone()
        }
    }
}

pub fn time(ms: u64) -> String {
    let sec = ms / 1000;
    format!("{}:{:02}", sec / 60, sec % 60)
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Page {
    #[default]
    Home,
    Discover,
    Liked,
    Playlists,
    Albums,
    Artists,
    Recent,
    Open(String),
    Search,
    Settings,
    Queue,
}

impl Page {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Discover => "Discover",
            Self::Liked => "Liked Songs",
            Self::Playlists => "Playlists",
            Self::Albums => "Albums",
            Self::Artists => "Artists",
            Self::Recent => "Recently played",
            Self::Open(_) => "Collection",
            Self::Search => "Search",
            Self::Settings => "Settings",
            Self::Queue => "Queue",
        }
    }
    pub fn cacheable(&self) -> bool {
        matches!(
            self,
            Self::Liked
                | Self::Playlists
                | Self::Albums
                | Self::Artists
                | Self::Recent
                | Self::Discover
                | Self::Open(_)
        )
    }
}

#[derive(Default)]
pub struct Catalog {
    lists: HashMap<Page, Arc<Vec<Media>>>,
    updated: HashMap<Page, u64>,
    liked: HashSet<String>,
    index: Index,
}

impl Catalog {
    pub fn get(&self, uri: &str) -> Option<Media> {
        self.index.get(uri).cloned()
    }
    pub fn list(&self, page: &Page) -> &[Media] {
        self.lists.get(page).map_or(&[], |list| list.as_slice())
    }
    pub fn snapshot(&self, page: &Page) -> Arc<Vec<Media>> {
        self.lists.get(page).cloned().unwrap_or_default()
    }
    pub fn liked(&self, uri: &str) -> bool {
        self.liked.contains(uri)
    }
    pub fn observe_likes(&mut self, observed: impl IntoIterator<Item = (String, bool)>) {
        for (uri, saved) in observed {
            if saved {
                self.liked.insert(uri);
            } else {
                self.liked.remove(&uri);
            }
        }
    }
    pub fn set_liked(&mut self, item: Media, like: bool) {
        self.updated
            .insert(Page::Liked, crate::storage::timestamp());
        let list = Arc::make_mut(self.lists.entry(Page::Liked).or_default());
        if like {
            self.liked.insert(item.uri.clone());
            if !list.iter().any(|i| i.uri == item.uri) {
                list.insert(0, item.clone());
            }
            self.remember(item);
        } else {
            self.liked.remove(&item.uri);
            list.retain(|i| i.uri != item.uri);
            self.drop_orphans();
        }
    }
    fn drop_orphans(&mut self) {
        let used: HashSet<_> = self
            .lists
            .values()
            .flat_map(|items| items.iter())
            .map(|i| i.uri.as_str())
            .chain(self.lists.keys().filter_map(|p| {
                if let Page::Open(uri) = p {
                    Some(uri.as_str())
                } else {
                    None
                }
            }))
            .collect();
        self.index.retain(&used);
    }
    pub fn forget(&mut self, uri: &str) {
        let page = Page::Open(uri.to_owned());
        self.lists.remove(&page);
        self.updated.remove(&page);
        self.drop_orphans();
    }
    pub fn prune(&mut self, now: u64) -> Vec<Page> {
        let mut expired: Vec<_> = self
            .updated
            .iter()
            .filter(|(_, time)| **time > now || now - **time >= crate::storage::TTL)
            .map(|(page, _)| page.clone())
            .collect();
        if self.lists.len() > crate::storage::MAX_PAGES {
            let mut recent: Vec<_> = self.updated.iter().collect();
            recent.sort_unstable_by_key(|(_, stamp)| std::cmp::Reverse(**stamp));
            expired.extend(
                recent
                    .into_iter()
                    .skip(crate::storage::MAX_PAGES)
                    .map(|(page, _)| page.clone()),
            );
        }
        for page in &expired {
            self.updated.remove(page);
            self.lists.remove(page);
            if *page == Page::Liked {
                self.liked.clear();
            }
        }
        if !expired.is_empty() {
            self.drop_orphans();
        }
        expired
    }
    pub fn remember_parent(&mut self, item: Media) {
        let page = Page::Open(item.uri.clone());
        self.lists.entry(page.clone()).or_default();
        self.updated
            .entry(page)
            .or_insert_with(crate::storage::timestamp);
        self.remember(item);
    }
    pub fn remember(&mut self, item: Media) {
        self.index.add(item);
    }
    pub fn insert(&mut self, page: Page, items: Vec<Media>) {
        self.insert_at(page, items, crate::storage::timestamp())
    }
    pub fn insert_at(&mut self, page: Page, items: Vec<Media>, updated: u64) {
        self.updated.insert(page.clone(), updated);
        if page == Page::Liked {
            self.liked = items.iter().map(|i| i.uri.clone()).collect();
        }
        if self.index.rows.is_empty() {
            self.index.rows.reserve(items.len());
            self.index.positions.reserve(items.len());
        }
        for item in &items {
            self.remember(item.clone());
        }
        if self.lists.insert(page, Arc::new(items)).is_some() {
            self.drop_orphans();
        }
    }
    pub fn search(&self, q: &str) -> Vec<Media> {
        self.index.search(q, &self.liked)
    }
}

#[derive(Default)]
struct Index {
    rows: Vec<(Media, String)>,
    positions: HashMap<String, usize>,
}

impl Index {
    fn get(&self, uri: &str) -> Option<&Media> {
        self.positions.get(uri).map(|&pos| &self.rows[pos].0)
    }

    fn retain(&mut self, used: &HashSet<&str>) {
        // Keep the original tie order for equally ranked search results.
        let mut position = 0;
        self.rows.retain(|(item, _)| {
            if !used.contains(item.uri.as_str()) {
                self.positions.remove(&item.uri);
                return false;
            }
            *self.positions.get_mut(&item.uri).unwrap() = position;
            position += 1;
            true
        });
    }

    fn add(&mut self, item: Media) {
        let existing = self.positions.get(&item.uri).copied();
        if existing.is_some_and(|pos| self.rows[pos].0 == item) {
            return;
        }
        let words = format!("{} {} {}", item.title, item.artist, item.album).to_lowercase();
        if let Some(pos) = existing {
            self.rows[pos] = (item, words);
        } else {
            self.positions.insert(item.uri.clone(), self.rows.len());
            self.rows.push((item, words));
        }
    }

    pub fn search(&self, query: &str, liked: &HashSet<String>) -> Vec<Media> {
        let (kind, only_liked, text) = query_parts(query);
        const LIMIT: usize = 200;
        let needle = text.to_lowercase();
        let finder = memchr::memmem::Finder::new(needle.as_bytes());
        let mut perfect = 0;
        let mut matches = Vec::with_capacity(LIMIT);
        for (index, (item, haystack)) in self.rows.iter().enumerate() {
            if kind.is_some_and(|k| k != item.kind) || only_liked && !liked.contains(&item.uri) {
                continue;
            }
            let exact = finder.find(haystack.as_bytes()).map(|pos| pos.min(255));
            if let Some(score) = exact.or_else(|| fuzzy_rank(haystack, &needle)) {
                matches.push((score, index));
                if score == 0 {
                    perfect += 1;
                    // Later rows cannot beat these prefix matches, even in a tie.
                    if perfect == LIMIT {
                        break;
                    }
                }
            }
        }
        if matches.len() > LIMIT {
            matches.select_nth_unstable(LIMIT);
            matches.truncate(LIMIT);
        }
        matches.sort_unstable();
        matches
            .into_iter()
            .map(|(_, i)| self.rows[i].0.clone())
            .collect()
    }
}

pub fn query_parts(q: &str) -> (Option<Kind>, bool, &str) {
    let q = q.trim();
    if let Some(s) = q.strip_prefix('@') {
        (Some(Kind::Artist), false, s.trim())
    } else if let Some(s) = q.strip_prefix('#') {
        (Some(Kind::Playlist), false, s.trim())
    } else if let Some(s) = q.strip_prefix("liked:") {
        (Some(Kind::Track), true, s.trim())
    } else {
        (None, false, q)
    }
}

fn fuzzy_rank(haystack: &str, needle: &str) -> Option<usize> {
    let mut tail = haystack;
    let mut gap = 0;
    for c in needle.chars() {
        let distance = tail.find(c)?;
        gap += distance;
        if gap > 32 {
            return None;
        }
        tail = &tail[distance + c.len_utf8()..];
    }
    Some(256 + gap)
}

pub fn synthetic(count: usize) -> Vec<Media> {
    (0..count)
        .map(|i| {
            Arc::new(Item {
                uri: format!("sample:{i}"),
                title: format!("Northern Lights {i:05}"),
                artist: format!("Ensemble {}", i % 1200),
                album: format!("Session {}", i % 2700),
                duration: 123000 + i as u64 % 100000,
                ..Default::default()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lookup_and_search_keep_the_same_order_and_metadata_after_cache_eviction() {
        let mut catalog = Catalog::default();
        let songs = synthetic(7);
        catalog.insert(Page::Recent, songs.clone());
        let mut remaining = vec![songs[1].clone(), songs[3].clone(), songs[5].clone()];
        Arc::make_mut(&mut remaining[1]).title = "Renamed".into();
        catalog.insert(Page::Recent, remaining.clone());
        assert_eq!(catalog.search(""), remaining);
        assert_eq!(catalog.search("renamed"), vec![remaining[1].clone()]);
        for song in remaining {
            assert_eq!(catalog.get(&song.uri).as_ref(), Some(&song));
        }
        assert!(catalog.get(&songs[2].uri).is_none());
    }
    #[test]
    fn refresh_and_expiry_drop_only_unreferenced_search_entries() {
        let mut catalog = Catalog::default();
        let tracks = synthetic(4);
        catalog.insert_at(Page::Recent, tracks[..3].to_vec(), 50);
        catalog.insert_at(Page::Liked, tracks[2..].to_vec(), 70);
        catalog.insert_at(Page::Recent, tracks[..1].to_vec(), 55);
        assert_eq!(catalog.search("").len(), 3);
        catalog.prune(56 + crate::storage::TTL);
        assert_eq!(catalog.search("").len(), 2);
        assert!(catalog.get(&tracks[0].uri).is_none());
        assert!(catalog.get(&tracks[2].uri).is_some());
        catalog.prune(70 + crate::storage::TTL);
        assert!(catalog.search("").is_empty());
        assert!(!catalog.liked(&tracks[3].uri));
        catalog.insert(Page::Recent, tracks);
        assert_eq!(catalog.search("").len(), 4);
    }
    #[test]
    fn spotify_links_only() {
        let id = "2TpxZ7JUBn3uw46aR7qd6V";
        assert_eq!(
            parse_link(&format!(
                "https://open.spotify.com/intl-fr/track/{id}?si=xyz"
            ))
            .unwrap(),
            format!("spotify:track:{id}")
        );
        for bad in [
            "spotify:track:bad",
            "https://example.com/track/2TpxZ7JUBn3uw46aR7qd6V",
            "spotify:local:x",
            "spotify:track:2TpxZ7JUBn3uw46aR7qd6V:extra",
        ] {
            assert!(parse_link(bad).is_none());
        }
    }
    #[test]
    fn cached_views_share_lists_until_a_local_edit() {
        let mut catalog = Catalog::default();
        catalog.insert(Page::Liked, synthetic(8));
        let mut view = catalog.snapshot(&Page::Liked);
        assert!(Arc::ptr_eq(&view, &catalog.snapshot(&Page::Liked)));
        Arc::make_mut(&mut view).reverse();
        assert_eq!(catalog.list(&Page::Liked)[0], view[7]);
        catalog.set_liked(view[0].clone(), false);
        assert_eq!(view.len(), 8);
        assert_eq!(catalog.list(&Page::Liked).len(), 7);
    }

    #[test]
    fn exact_unicode_matches_sort_before_subsequences_and_prefix_ties_are_stable() {
        let mut catalog = Catalog::default();
        let mut songs = synthetic(420);
        Arc::make_mut(&mut songs[0]).title = "Café au lait".into();
        Arc::make_mut(&mut songs[1]).title = "Élan".into();
        catalog.insert(Page::Recent, songs.clone());
        assert_eq!(
            catalog.search("él")[..2],
            [songs[1].clone(), songs[0].clone()]
        );
        assert_eq!(catalog.search("nor"), songs[2..202]);
        assert_eq!(catalog.search(""), songs[..200]);
    }

    #[test]
    fn ranked_search_and_likes() {
        let mut c = Catalog::default();
        c.insert(Page::Recent, synthetic(300));
        assert_eq!(c.search("north lights").len(), 200);
        let track = c.list(&Page::Recent)[4].clone();
        c.set_liked(track.clone(), true);
        assert_eq!(c.search("liked: norLig"), vec![track.clone()]);
        c.set_liked(track, false);
        assert!(c.search("liked:").is_empty());
        assert!(c.search("@northern").is_empty());
    }
}
