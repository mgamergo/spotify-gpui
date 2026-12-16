mod auth;
mod parse;
use crate::{
    catalog::{Kind, Media, Page, query_parts},
    player::{Control, Device, Playback},
};
use anyhow::{Context, Result, bail, ensure};
use auth::{Auth, Credentials};
use reqwest::{Method, StatusCode, Url, blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use std::{
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub enum Edit {
    Like(Media, bool),
    Create {
        title: String,
        description: String,
        tracks: Vec<Media>,
    },
    Details {
        playlist: Media,
        title: String,
        description: String,
    },
    Cover(Media, Vec<u8>),
    Unfollow(Media),
    Add {
        playlist: Media,
        tracks: Vec<Media>,
        position: Option<usize>,
    },
    Remove {
        playlist: Media,
        tracks: Vec<Media>,
        original: Arc<Vec<Media>>,
    },
    Move {
        playlist: Media,
        track: Media,
        from: usize,
        to: usize,
    },
    Enqueue {
        track: Media,
        device_id: String,
    },
    Transfer(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    Applied,
    AlreadySet,
}

#[derive(Clone, Debug)]
pub struct Batch {
    pub items: Vec<Media>,
    pub next: Option<String>,
    pub total: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub saved: bool,
}

pub struct SpotifyApi {
    client: Client,
    auth: Auth,
    retry: Option<Instant>,
    base: String,
}

fn client() -> Result<Client> {
    Ok(Client::builder()
        .timeout(Duration::from_secs(12))
        .connect_timeout(Duration::from_secs(5))
        .redirect(Policy::none())
        .build()?)
}

fn id(uri: &str, kind: Kind) -> Result<&str> {
    ensure!(
        Kind::from_uri(uri) == Some(kind),
        "Unsupported Spotify link"
    );
    Ok(uri.rsplit(':').next().unwrap_or_default())
}

pub fn forget() -> Result<()> {
    Credentials::forget()
}

impl SpotifyApi {
    pub fn restore() -> Result<Option<Self>> {
        let Some(credentials) = Credentials::restore()? else {
            return Ok(None);
        };
        Ok(Some(Self {
            client: client()?,
            auth: Auth::from_credentials(credentials),
            retry: None,
            base: "https://api.spotify.com/v1/".into(),
        }))
    }

    pub fn sign_in(id: String, cancel: &AtomicBool) -> Result<Self> {
        let client = client()?;
        let auth = Auth::sign_in(&client, id, cancel)?;
        Ok(Self {
            client,
            auth,
            retry: None,
            base: "https://api.spotify.com/v1/".into(),
        })
    }

    pub fn profile(&mut self, cancel: &AtomicBool) -> Result<Profile> {
        let response = self.get("me")?;
        let id = response["id"]
            .as_str()
            .context("Spotify did not return an account")?
            .into();
        let name = response["display_name"]
            .as_str()
            .unwrap_or("Spotify")
            .to_owned();
        ensure!(
            !cancel.load(std::sync::atomic::Ordering::Acquire),
            "Authorization cancelled"
        );
        self.auth.save();
        Ok(Profile {
            id,
            name,
            saved: self.auth.saved,
        })
    }

    fn get(&mut self, path: &str) -> Result<Value> {
        self.send(Method::GET, path, None)
    }

    fn send(&mut self, method: Method, path: &str, body: Option<Value>) -> Result<Value> {
        self.send_with_retry(method, path, body, true)
    }

    fn send_with_retry(
        &mut self,
        method: Method,
        path: &str,
        body: Option<Value>,
        retry_after_refresh: bool,
    ) -> Result<Value> {
        if let Some(wait) = self
            .retry
            .and_then(|deadline| deadline.checked_duration_since(Instant::now()))
        {
            bail!(
                "Spotify rate limit. Retry in {} seconds.",
                wait.as_secs() + 1
            )
        }
        let base = Url::parse(&self.base)?;
        let url = base.join(path)?;
        ensure!(
            url.origin() == base.origin() && url.path().starts_with(base.path()),
            "Unexpected API URL"
        );
        for attempt in 0..=1 {
            let token = self.auth.bearer(&self.client)?;
            let mut request = self
                .client
                .request(method.clone(), url.clone())
                .bearer_auth(token);
            if let Some(data) = body.as_ref() {
                request = if let Value::String(encoded) = data {
                    request
                        .header("Content-Type", "image/jpeg")
                        .body(encoded.clone())
                } else {
                    request.json(data)
                };
            } else if matches!(method, Method::POST | Method::PUT) {
                // Spotify can reject an empty player command with 411 if the
                // client omits the length, even when the endpoint takes no body.
                request = request.header(reqwest::header::CONTENT_LENGTH, 0);
            }
            let response = request
                .send()
                .context("Spotify is unreachable. Check your connection.")?;
            match response.status() {
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    self.auth.invalidate();
                    ensure!(
                        retry_after_refresh,
                        "Refreshing playback. Try Previous again."
                    );
                    continue;
                }
                StatusCode::UNAUTHORIZED => bail!("Sign in to Spotify again"),
                StatusCode::FORBIDDEN => {
                    bail!("Spotify denied this action. Check account, device and app permissions.")
                }
                StatusCode::NOT_FOUND => {
                    bail!("Spotify could not find the requested music or player.")
                }
                StatusCode::TOO_MANY_REQUESTS => {
                    let secs = response
                        .headers()
                        .get("Retry-After")
                        .and_then(|v| v.to_str().ok()?.parse::<u32>().ok())
                        .unwrap_or(60)
                        .max(1);
                    self.retry = Some(Instant::now() + Duration::from_secs(secs.into()));
                    bail!("Spotify rate limit. Retry in {secs} seconds.")
                }
                StatusCode::NO_CONTENT => return Ok(Value::Null),
                status if !status.is_success() => bail!("Spotify returned {status}"),
                _ => {}
            }
            let bytes = response.bytes().context("Spotify response interrupted")?;
            return if bytes.is_empty() {
                Ok(Value::Null)
            } else {
                serde_json::from_slice(&bytes).context("Unexpected Spotify response")
            };
        }
        bail!("Sign in again")
    }

    pub fn page(
        &mut self,
        page: &Page,
        next: Option<&str>,
        parent: Option<&Media>,
    ) -> Result<Batch> {
        let (path, container) = match page {
            Page::Liked => ("me/tracks?limit=50".into(), ""),
            Page::Albums => ("me/albums?limit=50".into(), ""),
            Page::Artists => ("me/following?type=artist&limit=50".into(), "artists"),
            Page::Recent => ("me/player/recently-played?limit=50".into(), ""),
            Page::Playlists => ("me/playlists?limit=50".into(), ""),
            Page::Discover => ("search?q=tag%3Anew&type=album&limit=10".into(), "albums"),
            Page::Open(uri) => match Kind::from_uri(uri) {
                Some(Kind::Album) => (
                    format!("albums/{}/tracks?limit=50", id(uri, Kind::Album)?),
                    "",
                ),
                Some(Kind::Artist) => (
                    format!(
                        "artists/{}/albums?include_groups=album,single&limit=10",
                        id(uri, Kind::Artist)?
                    ),
                    "",
                ),
                Some(Kind::Playlist) => (
                    format!("playlists/{}/items?limit=100", id(uri, Kind::Playlist)?),
                    "",
                ),
                _ => bail!("Unsupported collection"),
            },
            _ => bail!("No library data on this page"),
        };
        let response = self.get(next.unwrap_or(&path))?;
        let data = if container.is_empty() {
            &response
        } else {
            &response[container]
        };
        ensure!(
            data["items"].is_array(),
            "This Spotify collection is unavailable"
        );
        let items = parse::page(data, parent.filter(|item| item.kind == Kind::Album));
        let next = data["next"].as_str().map(str::to_owned);
        let total = data["total"].as_u64().map(|n| n as usize);
        Ok(Batch { items, next, total })
    }

    pub fn search(&mut self, q: &str) -> Result<Vec<Media>> {
        let (kind, only_liked, text) = query_parts(q);
        if only_liked || text.is_empty() || text.starts_with('>') {
            return Ok(vec![]);
        }
        let types = match kind {
            Some(Kind::Artist) => "artist",
            Some(Kind::Playlist) => "playlist",
            _ => "track,artist,album,playlist",
        };
        let mut url = Url::parse(&self.base)?.join("search")?;
        url.query_pairs_mut()
            .extend_pairs([("q", text), ("type", types), ("limit", "10")]);
        let value = self.get(url.as_str())?;
        let mut items = vec![];
        for key in ["tracks", "artists", "albums", "playlists"] {
            items.extend(parse::page(&value[key], None));
        }
        Ok(items)
    }

    pub fn lookup(&mut self, uri: &str) -> Result<Media> {
        let kind = Kind::from_uri(uri).context("Unsupported Spotify URI")?;
        let path = format!("{}s/{}", kind.name().to_lowercase(), id(uri, kind)?);
        parse::item(&self.get(&path)?).context("Spotify item unavailable")
    }

    pub fn saved(&mut self, uris: &[String]) -> Result<Vec<bool>> {
        ensure!(
            (1..=40).contains(&uris.len()),
            "Select up to 40 tracks for a library check"
        );
        for uri in uris {
            id(uri, Kind::Track)?;
        }
        let mut url = Url::parse(&self.base)?.join("me/library/contains")?;
        url.query_pairs_mut().append_pair("uris", &uris.join(","));
        let result: Vec<bool> =
            serde_json::from_value(self.get(url.as_str())?).context("Invalid library status")?;
        ensure!(result.len() == uris.len(), "Incomplete library status");
        Ok(result)
    }
    pub fn playback(&mut self) -> Result<Option<Playback>> {
        Ok(parse::playback(&self.get("me/player")?))
    }
    pub fn devices(&mut self) -> Result<Vec<Device>> {
        Ok(parse::devices(&self.get("me/player/devices")?))
    }
    pub fn queue(&mut self) -> Result<Vec<Media>> {
        let data = self.get("me/player/queue")?;
        Ok(data["queue"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(parse::item)
            .collect())
    }

    fn player_target(&self, path: &str, device_id: &str) -> Result<Url> {
        ensure!(
            !device_id.is_empty(),
            "Refresh playback and choose a Spotify device"
        );
        let mut url = Url::parse(&self.base)?.join(&format!("me/player/{path}"))?;
        url.query_pairs_mut().append_pair("device_id", device_id);
        Ok(url)
    }

    pub fn control(&mut self, action: &Control, previous: &Playback) -> Result<()> {
        let target = previous
            .device_id
            .as_deref()
            .context("Refresh playback and choose a Spotify device")?;
        let restart = previous.restart_target(action);
        let action = if let Some(expected) = restart {
            let current = self.playback()?;
            ensure!(
                current.is_some_and(|state| state.device_id == previous.device_id
                    && state.same(expected)
                    && state.restart_target(action).is_some()),
                "Playback changed. Try Previous again."
            );
            &Control::Seek(0)
        } else {
            action
        };
        ensure!(previous.permits(action), "Playback action unavailable");
        let (method, path, body) = match action {
            Control::Play(item) => {
                let body = if item.kind == Kind::Track {
                    json!({"uris":[item.uri]})
                } else {
                    json!({"context_uri":item.uri})
                };
                (Method::PUT, "play".into(), Some(body))
            }
            Control::Context(uri, track) => {
                let mut data = json!({"context_uri":uri});
                if let Some(item) = track {
                    data["offset"] = json!({"uri":item.uri})
                }
                (Method::PUT, "play".into(), Some(data))
            }
            Control::Sequence(list) => {
                ensure!(
                    !list.is_empty() && list.len() <= 100,
                    "Choose between 1 and 100 tracks for playback"
                );
                (
                    Method::PUT,
                    "play".into(),
                    Some(json!({"uris":track_uris(list)?})),
                )
            }
            Control::Toggle => (
                Method::PUT,
                if previous.playing { "pause" } else { "play" }.into(),
                None,
            ),
            Control::Next => (Method::POST, "next".into(), None),
            Control::Previous => (Method::POST, "previous".into(), None),
            // The Connect API requires a positive position, including on restart.
            Control::Seek(ms) => (
                Method::PUT,
                format!("seek?position_ms={}", (*ms).max(1)),
                None,
            ),
            Control::Volume(n) => (Method::PUT, format!("volume?volume_percent={n}"), None),
            Control::Shuffle => (
                Method::PUT,
                format!("shuffle?state={}", !previous.shuffle),
                None,
            ),
            Control::Repeat => (
                Method::PUT,
                format!("repeat?state={}", previous.next_repeat()),
                None,
            ),
        };
        let url = self.player_target(&path, target)?;
        // A refreshed token may belong to a later playback state. Never
        // replay a restart using a track check from before renewal.
        self.send_with_retry(method, url.as_str(), body, restart.is_none())?;
        Ok(())
    }
    fn verify_playlist(&mut self, id: &str, original: &[Media]) -> Result<String> {
        // Spotify deletes every copy of each URI. Verify the complete order the user
        // reviewed and bind the delete to that version, including across pagination.
        const CHANGED: &str = "Playlist changed. Refresh it and confirm your selection again.";
        let version_path = format!("playlists/{id}?fields=snapshot_id");
        let version = self.get(&version_path)?;
        let snapshot = version["snapshot_id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .context(CHANGED)?;
        let mut path =
            format!("playlists/{id}/items?limit=100&fields=next,total,items(item(uri),track(uri))");
        let mut offset = 0;
        loop {
            let page = self.get(&path)?;
            ensure!(
                page["total"].as_u64() == Some(original.len() as u64),
                CHANGED
            );
            let rows = page["items"].as_array().context(CHANGED)?;
            ensure!(!rows.is_empty(), CHANGED);
            for row in rows {
                let uri = row["item"]["uri"]
                    .as_str()
                    .or_else(|| row["track"]["uri"].as_str());
                let expected = original.get(offset).context(CHANGED)?;
                ensure!(uri == Some(expected.uri.as_str()), CHANGED);
                offset += 1;
            }
            let Some(next) = page["next"].as_str() else {
                break;
            };
            ensure!(offset < original.len(), CHANGED);
            path = next.to_owned();
        }
        ensure!(
            offset == original.len() && self.get(&version_path)?["snapshot_id"] == snapshot,
            CHANGED
        );
        Ok(snapshot.to_owned())
    }

    pub fn edit(&mut self, edit: &Edit) -> Result<Effect> {
        match edit {
            Edit::Like(item, save) => {
                // A stale hollow heart must never offer an undo that deletes an existing like.
                if self.saved(std::slice::from_ref(&item.uri))?[0] == *save {
                    return Ok(Effect::AlreadySet);
                }
                self.send(
                    if *save { Method::PUT } else { Method::DELETE },
                    &format!("me/library?uris={}", item.uri),
                    None,
                )?;
            }
            Edit::Unfollow(item) => {
                id(&item.uri, Kind::Playlist)?;
                self.send(
                    Method::DELETE,
                    &format!("me/library?uris={}", item.uri),
                    None,
                )?;
            }
            Edit::Enqueue { track, device_id } => {
                id(&track.uri, Kind::Track)?;
                let mut url = self.player_target("queue", device_id)?;
                url.query_pairs_mut().append_pair("uri", &track.uri);
                self.send(Method::POST, url.as_str(), None)?;
            }
            Edit::Transfer(id) => {
                self.send(Method::PUT, "me/player", Some(json!({"device_ids":[id]})))?;
            }
            Edit::Create {
                title,
                description,
                tracks,
            } => {
                let uris = track_uris(tracks)?;
                let p = self.send(
                    Method::POST,
                    "me/playlists",
                    Some(json!({"name":title,"description":description,"public":false})),
                )?;
                let playlist = p["uri"]
                    .as_str()
                    .context("Playlist created. Refresh your library.")?;
                let target = id(playlist, Kind::Playlist)?;
                for chunk in uris.chunks(100) {
                    self.send(Method::POST,&format!("playlists/{target}/items"),Some(json!({"uris":chunk}))).context("Playlist created but some tracks could not be added. Refresh before retrying.")?;
                }
            }
            Edit::Details {
                playlist,
                title,
                description,
            } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                self.send(
                    Method::PUT,
                    &format!("playlists/{id}"),
                    Some(json!({"name":title,"description":description})),
                )?;
            }
            Edit::Cover(playlist, bytes) => {
                use base64::Engine;
                let id = id(&playlist.uri, Kind::Playlist)?;
                let jpg = base64::engine::general_purpose::STANDARD.encode(bytes);
                ensure!(jpg.len() <= 256 * 1024, "Choose a JPEG smaller than 192 KB");
                self.send(
                    Method::PUT,
                    &format!("playlists/{id}/images"),
                    Some(Value::String(jpg)),
                )?;
            }
            Edit::Add {
                playlist,
                tracks,
                position,
            } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                let uris = track_uris(tracks)?;
                ensure!(uris.len() <= 100, "Add up to 100 tracks at once");
                let mut data = json!({"uris":uris});
                if let Some(pos) = position {
                    data["position"] = json!(pos);
                }
                self.send(Method::POST, &format!("playlists/{id}/items"), Some(data))?;
            }
            Edit::Remove {
                playlist,
                tracks,
                original,
            } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                ensure!(
                    (1..=100).contains(&tracks.len()),
                    "Remove up to 100 tracks at once"
                );
                let snapshot = self.verify_playlist(id, original)?;
                let items: Vec<_> = track_uris(tracks)?
                    .iter()
                    .map(|uri| json!({"uri":uri}))
                    .collect();
                self.send(
                    Method::DELETE,
                    &format!("playlists/{id}/items"),
                    Some(json!({"items":items, "snapshot_id":snapshot})),
                )?;
            }
            Edit::Move {
                playlist,
                track,
                from,
                to,
            } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                // A positional edit can move a different song after a change on another device.
                let version = self.get(&format!("playlists/{id}?fields=snapshot_id"))?;
                let snapshot = version["snapshot_id"]
                    .as_str()
                    .context("Refresh the playlist before reordering")?;
                let row = self.get(&format!("playlists/{id}/items?offset={from}&limit=1"))?;
                let actual = parse::page(&row, None);
                ensure!(
                    actual.first().is_some_and(|item| item.uri == track.uri)
                        && row["total"]
                            .as_u64()
                            .is_some_and(|total| (*to as u64) < total),
                    "The playlist changed on Spotify. Refresh it before reordering."
                );
                let before = if to > from { to + 1 } else { *to };
                self.send(
                    Method::PUT,
                    &format!("playlists/{id}/items"),
                    Some(json!({"range_start":from,"insert_before":before,"range_length":1,"snapshot_id":snapshot})),
                )?;
            }
        }
        Ok(Effect::Applied)
    }
}

fn track_uris(items: &[Media]) -> Result<Vec<&str>> {
    items
        .iter()
        .map(|item| {
            id(&item.uri, Kind::Track)?;
            Ok(item.uri.as_str())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::thread;

    type Requests = thread::JoinHandle<Vec<(String, String)>>;

    fn fixture(status: &'static str, body: &str) -> (SpotifyApi, Requests) {
        script(vec![(status, body)])
    }

    fn script(replies: Vec<(&'static str, &str)>) -> (SpotifyApi, Requests) {
        let replies: Vec<_> = replies
            .into_iter()
            .map(|(status, body)| (status, body.to_owned()))
            .collect();
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1/", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let mut requests = vec![];
            for (status, body) in replies {
                let (mut stream, _) = server.accept().unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut path = String::new();
                reader.read_line(&mut path).unwrap();
                let mut length = None;
                let mut auth = false;
                for line in reader.by_ref().lines() {
                    let line = line.unwrap().to_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(s) = line.strip_prefix("content-length: ") {
                        assert!(length.replace(s.parse::<usize>().unwrap()).is_none());
                    }
                    if line == "authorization: bearer fixture" {
                        auth = true;
                    }
                }
                assert!(auth);
                if path.starts_with("POST ") || path.starts_with("PUT ") {
                    assert!(length.is_some(), "Missing Content-Length for {path}");
                }
                let mut content = vec![0; length.unwrap_or(0)];
                reader.read_exact(&mut content).unwrap();
                write!(stream,"HTTP/1.1 {status}\r\nConnection: close\r\nRetry-After: 13\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
                requests.push((path, String::from_utf8(content).unwrap()));
            }
            requests
        });
        (
            SpotifyApi {
                client: client().unwrap(),
                auth: Auth::fixture(),
                base,
                retry: None,
            },
            worker,
        )
    }
    #[test]
    fn cancelled_profile_does_not_create_a_session() {
        let (mut api, worker) =
            fixture("200 OK", r#"{"id":"demo","display_name":"Test listener"}"#);
        let cancel = AtomicBool::new(true);
        assert!(api.profile(&cancel).is_err());
        worker.join().unwrap();
    }
    #[test]
    fn origin_cannot_be_overridden_by_page_cursor() {
        let mut api = SpotifyApi {
            client: client().unwrap(),
            auth: Auth::fixture(),
            base: "https://api.spotify.com/v1/".into(),
            retry: None,
        };
        for path in [
            "https://untrusted.invalid/v1/",
            "//example.com/v1/",
            "/other/request",
        ] {
            assert_eq!(api.get(path).unwrap_err().to_string(), "Unexpected API URL");
        }
    }
    #[test]
    fn busy_server_suppresses_follow_up_requests() {
        let (mut api, worker) = fixture("429 Too Many Requests", "");
        assert!(
            api.devices()
                .unwrap_err()
                .to_string()
                .contains("13 seconds")
        );
        worker.join().unwrap();
        assert!(
            api.playback()
                .unwrap_err()
                .to_string()
                .contains("rate limit")
        );
    }
    #[test]
    fn playback_transfer_does_not_force_play() {
        let (mut api, worker) = fixture("204 No Content", "");
        api.edit(&Edit::Transfer("speaker".into())).unwrap();
        let (method, body) = worker.join().unwrap().remove(0);
        assert!(method.starts_with("PUT /v1/me/player "));
        assert_eq!(
            serde_json::from_str::<Value>(&body).unwrap(),
            json!({"device_ids":["speaker"]})
        );
    }
    #[test]
    fn reads_likes_in_order_and_rejects_partial_replies() {
        let uris = [
            "spotify:track:0123456789012345678901".into(),
            "spotify:track:1123456789012345678901".into(),
        ];
        let (mut api, worker) = fixture("200 OK", "[false,true]");
        assert_eq!(api.saved(&uris).unwrap(), vec![false, true]);
        let path = worker.join().unwrap()[0].0.clone();
        assert!(path.starts_with("GET /v1/me/library/contains?uris=spotify%3Atrack%3A"));
        let (mut api, worker) = fixture("200 OK", "[true]");
        assert!(api.saved(&uris).is_err());
        worker.join().unwrap();
    }
    #[test]
    fn reads_library_without_unwrapping_empty_slots() {
        let (mut api, worker) = fixture(
            "200 OK",
            r#"{"items":[{"track":null},{"track":{"uri":"spotify:track:0123456789012345678901","name":"Tune"}}],"total":2,"next":null}"#,
        );
        let page = api.page(&Page::Liked, None, None).unwrap();
        assert_eq!(page.items.len(), 1);
        assert!(page.next.is_none());
        assert_eq!(page.total, Some(2));
        assert!(
            worker.join().unwrap()[0]
                .0
                .starts_with("GET /v1/me/tracks?limit=50 ")
        );
    }

    fn track() -> Media {
        parse::item(&json!({"uri":"spotify:track:0123456789012345678901","name":"Test song"}))
            .unwrap()
    }
    fn playlist() -> Media {
        parse::item(&json!({"uri":"spotify:playlist:2123456789012345678901","name":"Reading"}))
            .unwrap()
    }
    fn json_body(request: &(String, String)) -> Value {
        serde_json::from_str(&request.1).unwrap()
    }

    #[test]
    fn existing_like_is_not_an_undoable_change() {
        let (mut api, worker) = fixture("200 OK", "[true]");
        assert_eq!(
            api.edit(&Edit::Like(track(), true)).unwrap(),
            Effect::AlreadySet
        );
        assert_eq!(worker.join().unwrap().len(), 1);
        let (mut api, worker) = script(vec![("200 OK", "[true]"), ("204 No Content", "")]);
        assert_eq!(
            api.edit(&Edit::Like(track(), false)).unwrap(),
            Effect::Applied
        );
        let requests = worker.join().unwrap();
        assert!(
            requests[1]
                .0
                .starts_with("DELETE /v1/me/library?uris=spotify:track:0123456789012345678901 ")
        );
    }

    #[test]
    fn reorder_pins_the_current_track_and_uses_snapshot_and_spotify_offsets() {
        let edit = Edit::Move {
            playlist: playlist(),
            track: track(),
            from: 1,
            to: 3,
        };
        let (mut api, worker) = script(vec![
            ("200 OK", r#"{"snapshot_id":"v1"}"#),
            (
                "200 OK",
                r#"{"total":4,"items":[{"item":{"uri":"spotify:track:0123456789012345678901","name":"Tune"}}]}"#,
            ),
            ("200 OK", r#"{"snapshot_id":"v2"}"#),
        ]);
        api.edit(&edit).unwrap();
        let requests = worker.join().unwrap();
        assert!(requests[0].0.contains("?fields=snapshot_id"));
        assert!(requests[1].0.contains("/items?offset=1&limit=1"));
        assert!(
            requests[2]
                .0
                .starts_with("PUT /v1/playlists/2123456789012345678901/items ")
        );
        assert_eq!(
            json_body(&requests[2]),
            json!({"range_start":1,"range_length":1,"insert_before":4,"snapshot_id":"v1"})
        );
        let (mut api, worker) = script(vec![
            ("200 OK", r#"{"snapshot_id":"v2"}"#),
            (
                "200 OK",
                r#"{"total":4,"items":[{"item":{"uri":"spotify:track:1123456789012345678901","name":"Changed"}}]}"#,
            ),
        ]);
        assert!(api.edit(&edit).unwrap_err().to_string().contains("changed"));
        assert!(
            worker
                .join()
                .unwrap()
                .iter()
                .all(|(path, _)| path.starts_with("GET "))
        );
    }

    #[test]
    fn private_playlist_creation_chunks_preserve_intentional_duplicates() {
        let (mut api, worker) = script(vec![
            (
                "201 Created",
                r#"{"uri":"spotify:playlist:2123456789012345678901"}"#,
            ),
            ("201 Created", "{}"),
            ("201 Created", "{}"),
        ]);
        api.edit(&Edit::Create {
            title: "New".into(),
            description: "Books".into(),
            tracks: vec![track(); 101],
        })
        .unwrap();
        let requests = worker.join().unwrap();
        assert!(requests[0].0.starts_with("POST /v1/me/playlists "));
        assert_eq!(
            json_body(&requests[0]),
            json!({"public":false,"description":"Books","name":"New"})
        );
        for (request, count) in requests[1..].iter().zip([100, 1]) {
            assert!(
                request
                    .0
                    .starts_with("POST /v1/playlists/2123456789012345678901/items ")
            );
            assert_eq!(
                json_body(request),
                json!({"uris":vec![track().uri.clone();count]})
            );
        }
    }

    fn remove_one() -> Edit {
        Edit::Remove {
            playlist: playlist(),
            tracks: vec![track()],
            original: Arc::new(vec![track()]),
        }
    }

    const SNAPSHOT: &str = r#"{"snapshot_id":"previous"}"#;
    const ONE_TRACK: &str =
        r#"{"items":[{"item":{"uri":"spotify:track:0123456789012345678901"}}],"total":1}"#;

    #[test]
    fn playlist_removal_checks_snapshot_and_reinsertion_has_an_explicit_position() {
        let (mut api, worker) = script(vec![
            ("200 OK", SNAPSHOT),
            ("200 OK", ONE_TRACK),
            ("200 OK", SNAPSHOT),
            ("200 OK", "{}"),
            ("201 Created", "{}"),
        ]);
        api.edit(&remove_one()).unwrap();
        api.edit(&Edit::Add {
            playlist: playlist(),
            tracks: vec![track()],
            position: Some(4),
        })
        .unwrap();
        let requests = worker.join().unwrap();
        assert!(
            requests[3]
                .0
                .starts_with("DELETE /v1/playlists/2123456789012345678901/items ")
        );
        assert_eq!(
            json_body(&requests[3]),
            json!({"items":[{"uri":track().uri}],"snapshot_id":"previous"})
        );
        assert_eq!(
            json_body(&requests[4]),
            json!({"uris":[track().uri],"position":4})
        );
    }

    #[test]
    fn removal_stops_for_new_copies_replacements_and_changes_during_validation() {
        let extra_copy = r#"{"items":[{"item":{"uri":"spotify:track:0123456789012345678901"}},{"item":{"uri":"spotify:track:0123456789012345678901"}}],"total":2}"#;
        let replacement =
            r#"{"items":[{"track":{"uri":"spotify:track:1123456789012345678901"}}],"total":1}"#;
        for replies in [
            vec![("200 OK", SNAPSHOT), ("200 OK", extra_copy)],
            vec![("200 OK", SNAPSHOT), ("200 OK", replacement)],
            vec![
                ("200 OK", SNAPSHOT),
                ("200 OK", ONE_TRACK),
                ("200 OK", r#"{"snapshot_id":"changed"}"#),
            ],
        ] {
            let (mut api, worker) = script(replies);
            assert!(
                api.edit(&remove_one())
                    .unwrap_err()
                    .to_string()
                    .contains("confirm")
            );
            assert!(
                worker
                    .join()
                    .unwrap()
                    .iter()
                    .all(|(method, _)| method.starts_with("GET "))
            );
        }
    }

    #[test]
    fn playlist_verification_follows_cursors_and_accepts_both_item_shapes() {
        let (mut api, worker) = script(vec![
            ("200 OK", SNAPSHOT),
            (
                "200 OK",
                r#"{"total":2,"items":[{"track":{"uri":"spotify:track:0123456789012345678901"}}],"next":"playlists/test/items?offset=1"}"#,
            ),
            (
                "200 OK",
                r#"{"total":2,"items":[{"item":{"uri":"spotify:track:0123456789012345678901"}}]}"#,
            ),
            ("200 OK", SNAPSHOT),
        ]);
        assert_eq!(
            api.verify_playlist("test", &[track(), track()]).unwrap(),
            "previous"
        );
        assert!(worker.join().unwrap()[2].0.contains("offset=1"));
    }

    #[test]
    fn artist_albums_follow_the_personal_limit_and_server_cursor() {
        let (mut api, worker) = script(vec![
            (
                "200 OK",
                r#"{"items":[],"next":"artists/test/albums?offset=10&limit=10"}"#,
            ),
            ("200 OK", r#"{"items":[],"next":null}"#),
        ]);
        let artist = Page::Open("spotify:artist:2123456789012345678901".into());
        let page = api.page(&artist, None, None).unwrap();
        let last = api.page(&artist, page.next.as_deref(), None).unwrap();
        assert!(last.next.is_none());
        let requests = worker.join().unwrap();
        assert!(
            requests[0]
                .0
                .contains("include_groups=album,single&limit=10 ")
        );
        assert!(requests[1].0.contains("offset=10&limit=10 "));
    }

    #[test]
    fn empty_connect_commands_declare_zero_length_and_keep_the_target() {
        let (mut api, worker) = script(vec![("204 No Content", ""); 4]);
        let state = Playback {
            backend: crate::player::Backend::Connect,
            device_id: Some("headphones".into()),
            ..Default::default()
        };
        for action in [Control::Next, Control::Previous, Control::Toggle] {
            api.control(&action, &state).unwrap();
        }
        api.edit(&Edit::Enqueue {
            track: track(),
            device_id: "headphones".into(),
        })
        .unwrap();
        let sent = worker.join().unwrap();
        for ((path, body), (method, destination)) in sent.iter().zip([
            ("POST", "next"),
            ("POST", "previous"),
            ("PUT", "play"),
            ("POST", "queue"),
        ]) {
            assert!(path.starts_with(&format!(
                "{method} /v1/me/player/{destination}?device_id=headphones"
            )));
            assert!(body.is_empty());
        }
    }

    #[test]
    fn previous_restarts_only_when_skipping_is_blocked_but_seeking_is_allowed() {
        let mut data = json!({
            "device":{"id":"laptop","type":"Computer"},
            "item":{"uri":"spotify:track:0123456789012345678901","name":"First","duration_ms":120000},
            "actions":{"disallows":{"skipping_prev":true}}
        });
        let state = parse::playback(&data).unwrap();
        assert_eq!(state.device_type, "Computer");
        let (mut api, worker) = script(vec![("200 OK", &data.to_string()), ("204 No Content", "")]);
        assert!(!state.permits(&Control::Previous));
        assert!(state.accepts_input(&Control::Previous));
        api.control(&Control::Previous, &state).unwrap();
        let sent = worker.join().unwrap();
        assert!(sent[0].0.starts_with("GET /v1/me/player "));
        assert!(
            sent[1]
                .0
                .starts_with("PUT /v1/me/player/seek?position_ms=1&device_id=laptop ")
        );
        assert!(sent[1].1.is_empty());

        let previous = |data: &Value| {
            parse::playback(data)
                .unwrap()
                .accepts_input(&Control::Previous)
        };
        data["actions"]["disallows"]["seeking"] = json!(true);
        assert!(!previous(&data));
        data["actions"]["disallows"]["skipping_prev"] = json!(false);
        assert!(previous(&data));
        data["device"]["is_restricted"] = json!(true);
        assert!(!previous(&data));
        data["device"]["is_restricted"] = json!(false);
        data["actions"]["disallows"] = json!({"skipping_prev":true});
        data["item"] = Value::Null;
        assert!(!previous(&data));
    }

    #[test]
    fn restart_does_not_seek_after_a_change_of_track_device_or_permission() {
        let original = json!({
            "device":{"id":"laptop"},
            "item":{"uri":"spotify:track:0123456789012345678901","name":"First","duration_ms":120000},
            "actions":{"disallows":{"skipping_prev":true,"seeking":false}}
        });
        let displayed = parse::playback(&original).unwrap();
        for (key, replacement) in [
            ("/device/id", json!("phone")),
            ("/item/uri", json!("spotify:track:0123456789012345678902")),
            ("/actions/disallows/skipping_prev", json!(false)),
            ("/actions/disallows/seeking", json!(true)),
            ("/item", Value::Null),
            ("", Value::Null),
        ] {
            let mut fresh = original.clone();
            *fresh.pointer_mut(key).unwrap() = replacement;
            let (mut api, worker) = fixture("200 OK", &fresh.to_string());
            let result = api.control(&Control::Previous, &displayed);
            assert!(
                result.unwrap_err().to_string().contains("Playback changed"),
                "{key}"
            );
            let sent = worker.join().unwrap();
            assert_eq!(sent.len(), 1);
            assert!(sent[0].0.starts_with("GET /v1/me/player "));
        }
    }

    #[test]
    fn expired_restart_waits_for_fresh_playback_instead_of_replaying_the_seek() {
        let mut data = json!({
            "device":{"id":"laptop"},
            "item":{"uri":"spotify:track:0123456789012345678901","name":"First","duration_ms":120000},
            "actions":{"disallows":{"skipping_prev":true}}
        });
        let displayed = parse::playback(&data).unwrap();
        let before = data.to_string();
        data["item"]["uri"] = json!("spotify:track:0123456789012345678902");
        data["actions"]["disallows"]["skipping_prev"] = json!(false);
        let (mut api, worker) = script(vec![
            ("200 OK", &before),
            ("401 Unauthorized", ""),
            ("200 OK", &data.to_string()),
        ]);
        let error = api.control(&Control::Previous, &displayed).unwrap_err();
        assert!(error.to_string().contains("Try Previous again"));
        // The UI polls on a failed command. Supply a renewed fixture token
        // for that poll without contacting the real token service.
        api.auth = Auth::fixture();
        let fresh = api.playback().unwrap().unwrap();
        assert!(!fresh.same(displayed.item.as_ref().unwrap()));
        assert!(fresh.permits(&Control::Previous));
        let requests = worker.join().unwrap();
        assert!(requests[0].0.starts_with("GET /v1/me/player "));
        assert!(
            requests[1]
                .0
                .starts_with("PUT /v1/me/player/seek?position_ms=1&device_id=laptop ")
        );
        assert!(requests[2].0.starts_with("GET /v1/me/player "));
    }

    #[test]
    fn player_writes_target_the_observed_device_without_injecting_query_parameters() {
        let (mut api, worker) = script(vec![("204 No Content", ""); 3]);
        let state = Playback {
            device_id: Some("speaker&foo=bar".into()),
            playing: true,
            ..Default::default()
        };
        api.control(&Control::Toggle, &state).unwrap();
        api.control(&Control::Seek(4000), &state).unwrap();
        api.edit(&Edit::Enqueue {
            track: track(),
            device_id: state.device_id.unwrap(),
        })
        .unwrap();
        let requests = worker.join().unwrap();
        assert!(
            requests[0]
                .0
                .starts_with("PUT /v1/me/player/pause?device_id=speaker%26foo%3Dbar ")
        );
        assert!(
            requests[1]
                .0
                .contains("seek?position_ms=4000&device_id=speaker%26foo%3Dbar ")
        );
        assert!(
            requests[2]
                .0
                .contains("queue?device_id=speaker%26foo%3Dbar&uri=spotify%3Atrack%3A")
        );
        assert!(
            api.control(&Control::Next, &Playback::default())
                .unwrap_err()
                .to_string()
                .contains("device")
        );
        assert!(
            api.edit(&Edit::Enqueue {
                track: track(),
                device_id: String::new()
            })
            .unwrap_err()
            .to_string()
            .contains("device")
        );
    }

    #[test]
    fn inactive_device_starts_the_selection_directly_without_a_transfer() {
        let (mut api, requests) = script(vec![("204 No Content", "")]);
        let device = Device {
            id: "desk&other".into(),
            name: "Desk".into(),
            active: false,
            restricted: false,
        };
        let request = Control::Play(track());
        let target = device.start_target(&request).unwrap();
        api.control(&request, &target).unwrap();
        let requests = requests.join().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .0
                .starts_with("PUT /v1/me/player/play?device_id=desk%26other ")
        );
        assert_eq!(json_body(&requests[0]), json!({"uris":[track().uri]}));
    }

    #[test]
    fn play_context_and_custom_queue_use_distinct_playback_requests() {
        let (mut api, worker) = script(vec![("204 No Content", ""), ("204 No Content", "")]);
        let state = Playback {
            device_id: Some("speaker".into()),
            ..Default::default()
        };
        api.control(
            &Control::Context(playlist().uri.clone(), Some(track())),
            &state,
        )
        .unwrap();
        api.control(&Control::Sequence(vec![track(), track()]), &state)
            .unwrap();
        let requests = worker.join().unwrap();
        assert!(
            requests
                .iter()
                .all(|(path, _)| path.starts_with("PUT /v1/me/player/play?device_id=speaker "))
        );
        assert_eq!(
            json_body(&requests[0]),
            json!({"context_uri":playlist().uri,"offset":{"uri":track().uri}})
        );
        assert_eq!(
            json_body(&requests[1]),
            json!({"uris":[track().uri,track().uri]})
        );
    }
}
