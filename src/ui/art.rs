use super::style::*;
use crate::storage::{directory, timestamp};
use anyhow::{Result, ensure};
use async_channel::{Receiver, Sender};
use gpui::{prelude::*, *};
use reqwest::{Url, blocking::Client, redirect::Policy};
use sha2::{Digest, Sha256};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

const MAX_IMAGES: usize = 88;
const MAX_FILE: u64 = 4 * 1024 * 1024;
const DISK_BUDGET: u64 = 48 * 1024 * 1024;
const TTL: u64 = 6 * 3600;
type Texture = Arc<RenderImage>;

#[derive(Default)]
pub struct Artwork {
    images: HashMap<String, (Texture, Cell<u64>)>,
    requests: Option<Sender<Request>>,
    pending: RefCell<HashSet<String>>,
    failed: HashMap<String, u64>,
    clock: Cell<u64>,
    generation: u64,
    disk: Arc<Mutex<DiskCache>>,
}

struct Request {
    key: String,
    generation: u64,
}
pub struct Ready {
    request: Request,
    image: Option<Texture>,
}

#[derive(Default)]
struct DiskCache {
    path: Option<PathBuf>,
    generation: u64,
}
impl DiskCache {
    fn file(&self, key: &str) -> Option<PathBuf> {
        Some(
            self.path
                .as_ref()?
                .join(format!("{:x}.cover", Sha256::digest(key))),
        )
    }
    fn read(&self, key: &str) -> Option<Vec<u8>> {
        let path = self.file(key)?;
        let meta = fs::symlink_metadata(&path).ok()?;
        if !meta.is_file()
            || meta.len() > MAX_FILE
            || meta.modified().ok()?.elapsed().ok()?.as_secs() >= TTL
        {
            return None;
        }
        fs::read(path).ok()
    }
    fn store(&self, key: &str, bytes: &[u8]) {
        if let Some(path) = self.file(key)
            && fs::write(path, bytes).is_ok()
        {
            self.prune(DISK_BUDGET);
        }
    }
    fn prune(&self, mut budget: u64) {
        let Some(dir) = &self.path else { return };
        let Ok(files) = fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = files
            .flatten()
            .filter_map(|f| {
                let path = f.path();
                if !is_cover(&path) {
                    return None;
                }
                let meta = f.metadata().ok()?;
                Some((meta.modified().ok()?, meta.len(), path))
            })
            .collect();
        entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.0));
        for (time, len, path) in entries {
            if len > budget
                || budget == 0
                || time.elapsed().map_or(true, |age| age.as_secs() >= TTL)
            {
                let _ = fs::remove_file(path);
            } else {
                budget -= len;
            }
        }
    }
}

fn is_cover(path: &Path) -> bool {
    path.extension().is_some_and(|v| v == "cover")
        && path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|name| name.len() == 64 && name.bytes().all(|v| v.is_ascii_hexdigit()))
}

fn source_url(key: &str) -> Result<Url> {
    let url = Url::parse(key)?;
    let host = url.host_str().unwrap_or_default();
    ensure!(
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && (host.ends_with(".scdn.co")
                || host.ends_with(".spotifycdn.com")
                || host.ends_with(".spotifycdn.net")),
        "Unsupported artwork source"
    );
    Ok(url)
}

fn decode(bytes: &[u8]) -> Result<Texture> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(2048);
    limits.max_image_height = Some(2048);
    limits.max_alloc = Some(24 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?;
    let image = if image.width().max(image.height()) > 256 {
        image.thumbnail(256, 256)
    } else {
        image
    };
    Ok(render_image(image.to_rgba8()))
}

fn fetch(key: &str, client: &Client, disk: &Mutex<DiskCache>, generation: u64) -> Result<Texture> {
    let url = source_url(key)?;
    let cached = disk.lock().unwrap().read(key);
    if let Some(bytes) = cached
        && let Ok(texture) = decode(&bytes)
    {
        return Ok(texture);
    }
    let mut bytes = Vec::new();
    client
        .get(url)
        .send()?
        .error_for_status()?
        .take(MAX_FILE + 1)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX_FILE, "Artwork is too large");
    let texture = decode(&bytes)?;
    let cache = disk.lock().unwrap();
    if generation == cache.generation {
        cache.store(key, &bytes);
    }
    Ok(texture)
}

pub fn render_image(mut pixels: image::RgbaImage) -> Texture {
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    Arc::new(RenderImage::new([image::Frame::new(pixels)]))
}

impl Artwork {
    pub fn online() -> (Self, Receiver<Ready>) {
        let (tx, rx) = async_channel::bounded::<Request>(48);
        let (done, ready) = async_channel::unbounded();
        let disk = Arc::new(Mutex::new(DiskCache::default()));
        for _ in 0..3 {
            let (rx, done, disk) = (rx.clone(), done.clone(), disk.clone());
            thread::spawn(move || {
                {
                    let mut cache = disk.lock().unwrap();
                    if cache.path.is_none() {
                        cache.path = directory("XDG_CACHE_HOME", ".cache").ok();
                        cache.prune(DISK_BUDGET);
                    }
                }
                let Ok(client) = Client::builder()
                    .redirect(Policy::none())
                    .timeout(Duration::from_secs(8))
                    .build()
                else {
                    return;
                };
                while let Ok(request) = rx.recv_blocking() {
                    if request.generation != disk.lock().unwrap().generation {
                        continue;
                    }
                    let image = fetch(&request.key, &client, &disk, request.generation).ok();
                    if done.send_blocking(Ready { request, image }).is_err() {
                        break;
                    }
                }
            });
        }
        (
            Self {
                requests: Some(tx),
                disk,
                ..Default::default()
            },
            ready,
        )
    }
    pub fn accept(&mut self, ready: Ready, cx: &mut App) -> bool {
        if ready.request.generation != self.generation {
            return false;
        }
        let key = ready.request.key;
        self.pending.borrow_mut().remove(&key);
        if let Some(image) = ready.image {
            if self.images.len() >= MAX_IMAGES
                && let Some(old) = self
                    .images
                    .iter()
                    .min_by_key(|(_, (_, n))| n.get())
                    .map(|(k, _)| k.clone())
                && let Some((texture, _)) = self.images.remove(&old)
            {
                cx.drop_image(texture, None);
            }
            self.images.insert(key, (image, Cell::new(self.tick())));
            true
        } else {
            if self.failed.len() > 512 {
                self.failed.clear();
            }
            self.failed.insert(key, timestamp() + 120);
            false
        }
    }

    pub fn clear(&mut self, cx: &mut App) {
        self.generation += 1;
        self.pending.borrow_mut().clear();
        self.failed.clear();
        for (_, (texture, _)) in self.images.drain() {
            cx.drop_image(texture, None);
        }
        let mut cache = self.disk.lock().unwrap();
        cache.generation = self.generation;
        cache.prune(0);
    }
    fn tick(&self) -> u64 {
        self.clock.set(self.clock.get() + 1);
        self.clock.get()
    }
    pub fn count(&self) -> usize {
        self.images.len()
    }
    pub fn demo() -> Self {
        let sheet = image::load_from_memory(include_bytes!("../../assets/demo/records.webp"))
            .expect("built-in demo artwork");
        let side = sheet.width() / 3;
        let images = (0..9)
            .map(|i| {
                let square = sheet.crop_imm(i % 3 * side, i / 3 * side, side, side);
                (
                    format!("demo:{i}"),
                    (render_image(square.to_rgba8()), Cell::new(0)),
                )
            })
            .collect();
        Self {
            images,
            ..Default::default()
        }
    }
    pub fn view(&self, key: &str, side: f32, p: Palette) -> Div {
        let radius = px((side * 0.085).min(9.));
        let cover = center()
            .size(px(side))
            .overflow_hidden()
            .flex_shrink_0()
            .rounded(radius)
            .bg(p.raised);
        if let Some((image, used)) = self.images.get(key) {
            used.set(self.tick());
            return cover.child(
                img(image.clone())
                    .size_full()
                    .rounded(radius)
                    .object_fit(ObjectFit::Contain),
            );
        }
        if !key.is_empty()
            && let Some(tx) = &self.requests
            && !self.pending.borrow().contains(key)
            && self
                .failed
                .get(key)
                .is_none_or(|until| *until <= timestamp())
            && tx
                .try_send(Request {
                    key: key.into(),
                    generation: self.generation,
                })
                .is_ok()
        {
            self.pending.borrow_mut().insert(key.into());
        }
        cover.child(icon("music", (side * 0.5).min(46.), p.faint))
    }
}

#[cfg(test)]
mod tests {
    use super::{Path, decode, is_cover, source_url};
    #[test]
    fn artwork_has_strict_sources_and_housekeeping_paths() {
        for url in [
            "file:///etc/passwd",
            "https://example.org/a",
            "https://scdn.co.bad.com/a",
            "http://i.scdn.co/a",
            "https://a@i.scdn.co/a",
            "https://i.scdn.co:1234/a",
        ] {
            assert!(source_url(url).is_err());
        }
        assert!(source_url("https://i.scdn.co/image/test").is_ok());
        assert!(source_url("https://image-cdn-ak.spotifycdn.com/image/test").is_ok());
        assert!(!is_cover(Path::new("photos.cover")));
        assert!(is_cover(Path::new(&format!("{}.cover", "e".repeat(64)))));
        assert!(decode(b"junk").is_err());
    }
}
