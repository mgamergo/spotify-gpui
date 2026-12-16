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
    sync::atomic::AtomicBool,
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
    },
    Move {
        playlist: Media,
        from: usize,
        to: usize,
    },
    Enqueue(Media),
    Transfer(String),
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
            }
            let response = request
                .send()
                .context("Spotify is unreachable. Check your connection.")?;
            match response.status() {
                StatusCode::UNAUTHORIZED if attempt == 0 => {
                    self.auth.invalidate();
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
                        "artists/{}/albums?include_groups=album,single&limit=50",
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

    pub fn control(&mut self, action: &Control, previous: &Playback) -> Result<()> {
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
            Control::Seek(ms) => (Method::PUT, format!("seek?position_ms={ms}"), None),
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
        self.send(method, &format!("me/player/{path}"), body)?;
        Ok(())
    }
    pub fn edit(&mut self, edit: &Edit) -> Result<()> {
        match edit {
            Edit::Like(item, save) => {
                id(&item.uri, Kind::Track)?;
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
            Edit::Enqueue(item) => {
                id(&item.uri, Kind::Track)?;
                self.send(
                    Method::POST,
                    &format!("me/player/queue?uri={}", item.uri),
                    None,
                )?;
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
            Edit::Remove { playlist, tracks } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                ensure!(tracks.len() <= 100, "Remove up to 100 tracks at once");
                let items: Vec<_> = track_uris(tracks)?
                    .iter()
                    .map(|uri| json!({"uri":uri}))
                    .collect();
                self.send(
                    Method::DELETE,
                    &format!("playlists/{id}/items"),
                    Some(json!({"items":items})),
                )?;
            }
            Edit::Move { playlist, from, to } => {
                let id = id(&playlist.uri, Kind::Playlist)?;
                let before = if to > from { to + 1 } else { *to };
                self.send(
                    Method::PUT,
                    &format!("playlists/{id}/items"),
                    Some(json!({"range_start":from,"insert_before":before,"range_length":1})),
                )?;
            }
        }
        Ok(())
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

    fn fixture(
        status: &'static str,
        body: &'static str,
    ) -> (SpotifyApi, thread::JoinHandle<(String, String)>) {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/v1/", server.local_addr().unwrap());
        let worker = thread::spawn(move || {
            let (mut stream, _) = server.accept().unwrap();
            let mut reader = BufReader::new(&stream);
            let mut path = String::new();
            reader.read_line(&mut path).unwrap();
            let mut length = 0;
            let mut auth = false;
            for line in reader.by_ref().lines() {
                let line = line.unwrap().to_lowercase();
                if line.is_empty() {
                    break;
                }
                if let Some(s) = line.strip_prefix("content-length: ") {
                    length = s.parse().unwrap();
                }
                if line == "authorization: bearer fixture" {
                    auth = true;
                }
            }
            assert!(auth);
            let mut content = vec![0; length];
            reader.read_exact(&mut content).unwrap();
            write!(stream,"HTTP/1.1 {status}\r\nConnection: close\r\nRetry-After: 13\r\nContent-Length: {}\r\n\r\n{body}",body.len()).unwrap();
            (path, String::from_utf8(content).unwrap())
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
        let (method, body) = worker.join().unwrap();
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
        let path = worker.join().unwrap().0;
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
            worker
                .join()
                .unwrap()
                .0
                .starts_with("GET /v1/me/tracks?limit=50 ")
        );
    }
}
