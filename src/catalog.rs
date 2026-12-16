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
    pub lists: HashMap<Page, Vec<Media>>,
    by_uri: HashMap<String, Media>,
    liked: HashSet<String>,
    pub index: Index,
}

impl Catalog {
    pub fn get(&self, uri: &str) -> Option<Media> {
        self.by_uri.get(uri).cloned()
    }
    pub fn list(&self, page: &Page) -> &[Media] {
        self.lists.get(page).map_or(&[], Vec::as_slice)
    }
    pub fn liked(&self, uri: &str) -> bool {
        self.liked.contains(uri)
    }
    pub fn set_liked(&mut self, item: Media, like: bool) {
        let list = self.lists.entry(Page::Liked).or_default();
        if like {
            if self.liked.insert(item.uri.clone()) {
                list.insert(0, item.clone());
            }
            self.remember(item);
        } else {
            self.liked.remove(&item.uri);
            list.retain(|i| i.uri != item.uri);
        }
    }
    pub fn forget(&mut self, uri: &str) {
        self.by_uri.remove(uri);
        self.lists.remove(&Page::Open(uri.to_owned()));
        self.index = Index::default();
        for item in self.by_uri.values() {
            self.index.add(item.clone());
        }
    }
    pub fn remember(&mut self, item: Media) {
        if self.by_uri.get(&item.uri) == Some(&item) {
            return;
        }
        self.index.add(item.clone());
        self.by_uri.insert(item.uri.clone(), item);
    }
    pub fn insert(&mut self, page: Page, items: Vec<Media>) {
        if page == Page::Liked {
            self.liked = items.iter().map(|i| i.uri.clone()).collect();
        }
        for item in &items {
            self.remember(item.clone());
        }
        self.lists.insert(page, items);
    }
    pub fn search(&self, q: &str) -> Vec<Media> {
        self.index.search(q, &self.liked)
    }
}

#[derive(Default)]
pub struct Index {
    rows: Vec<(Media, String)>,
    positions: HashMap<String, usize>,
}

impl Index {
    pub fn add(&mut self, item: Media) {
        let words = format!("{} {} {}", item.title, item.artist, item.album).to_lowercase();
        let pos = self
            .positions
            .entry(item.uri.clone())
            .or_insert(self.rows.len());
        if *pos == self.rows.len() {
            self.rows.push((item, words))
        } else {
            self.rows[*pos] = (item, words)
        }
    }

    pub fn search(&self, query: &str, liked: &HashSet<String>) -> Vec<Media> {
        let (kind, only_liked, text) = query_parts(query);
        let needle = text.to_lowercase();
        let mut matches = Vec::new();
        for (index, (item, haystack)) in self.rows.iter().enumerate() {
            if kind.is_some_and(|k| k != item.kind) || only_liked && !liked.contains(&item.uri) {
                continue;
            }
            if let Some(score) = rank(haystack, &needle) {
                matches.push((score, index));
            }
        }
        const LIMIT: usize = 200;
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

fn rank(haystack: &str, needle: &str) -> Option<usize> {
    if let Some(pos) = haystack.find(needle) {
        return Some(pos.min(255));
    }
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
