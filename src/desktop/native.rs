use super::*;
use crate::{
    catalog::{Item, Kind, Media, parse_link},
    player::{Backend, Control, Playback},
};
use dbus::arg::prop_cast;

fn metadata(data: &PropMap) -> Option<Media> {
    let text = |key: &str| data.get(key).and_then(|v| v.0.as_str()).unwrap_or_default();
    let title = text("xesam:title");
    if title.is_empty() {
        return None;
    }
    let artists = data
        .get("xesam:artist")
        .and_then(|v| v.0.as_iter())
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect::<Vec<_>>()
        .join(", ");
    let duration = data
        .get("mpris:length")
        .and_then(|v| v.0.as_u64().or_else(|| v.0.as_i64()?.try_into().ok()))
        .unwrap_or(0)
        / 1000;
    let uri = parse_link(text("xesam:url"))
        .or_else(|| {
            let id = text("mpris:trackid").rsplit('/').next()?;
            parse_link(&format!("spotify:track:{id}"))
        })
        .unwrap_or_else(|| format!("desktop:{}:{title}", text("mpris:trackid")));
    Some(
        Item {
            uri,
            title: title.into(),
            artist: artists,
            album: text("xesam:album").into(),
            image: text("mpris:artUrl").into(),
            duration,
            ..Default::default()
        }
        .into(),
    )
}

impl Spotify {
    pub fn playback(&self) -> Result<Playback> {
        self.read_player().map(|(player, _)| player)
    }

    fn read_player(&self) -> Result<(Playback, PropMap)> {
        let proxy = self.proxy();
        let props = proxy.get_all(PLAYER).unwrap_or_default();
        let status = match prop_cast::<String>(&props, "PlaybackStatus") {
            Some(status) => status.clone(),
            None => proxy.get(PLAYER, "PlaybackStatus")?,
        };
        let meta: PropMap = proxy.get(PLAYER, "Metadata")?;
        let position: i64 = proxy.get(PLAYER, "Position").unwrap_or_default();
        let observed = Instant::now();
        let volume = prop_cast::<f64>(&props, "Volume")
            .copied()
            .or_else(|| proxy.get::<f64>(PLAYER, "Volume").ok())
            .filter(|v| v.is_finite())
            .map(|v| (v.clamp(0., 1.) * 100.).round() as u8);
        let shuffle = prop_cast::<bool>(&props, "Shuffle")
            .copied()
            .or_else(|| proxy.get(PLAYER, "Shuffle").ok());
        let repeat = prop_cast::<String>(&props, "LoopStatus")
            .cloned()
            .or_else(|| proxy.get(PLAYER, "LoopStatus").ok());
        let mut disallowed = Vec::new();
        let can_seek = prop_cast::<bool>(&props, "CanSeek")
            .copied()
            .or_else(|| proxy.get(PLAYER, "CanSeek").ok());
        if can_seek != Some(true) {
            disallowed.push("seeking".into());
        }
        for (key, action) in [
            ("CanPause", "pausing"),
            ("CanPlay", "resuming"),
            ("CanGoNext", "skipping_next"),
            ("CanGoPrevious", "skipping_prev"),
        ] {
            if prop_cast::<bool>(&props, key) == Some(&false) {
                disallowed.push(action.into());
            }
        }
        if shuffle.is_none() {
            disallowed.push("toggling_shuffle".into());
        }
        if repeat.is_none() {
            disallowed.extend([
                "toggling_repeat_context".into(),
                "toggling_repeat_track".into(),
            ]);
        }
        let repeat = match repeat.as_deref() {
            Some("Playlist") => "context",
            Some("Track") => "track",
            _ => "off",
        };
        let player = Playback {
            backend: Backend::Desktop,
            device: "Spotify desktop".into(),
            device_type: "Computer".into(),
            device_id: None,
            playing: status == "Playing",
            item: metadata(&meta),
            progress: position.max(0) as u64 / 1000,
            observed,
            volume,
            shuffle: shuffle.unwrap_or(false),
            repeat: repeat.into(),
            restricted: prop_cast::<bool>(&props, "CanControl") == Some(&false),
            disallowed,
        };
        Ok((player, meta))
    }

    pub fn restart(&self, expected: &Media) -> Result<()> {
        let (player, meta) = self.read_player()?;
        ensure!(
            player.same(expected) && player.restart_target(&Control::Previous).is_some(),
            "Playback changed. Try Previous again."
        );
        // MPRIS ignores a position request if this exact track has ended.
        let id = meta
            .get("mpris:trackid")
            .and_then(|id| id.0.as_str())
            .context("No current track")?;
        self.set_position(id, 0)
    }

    fn set_position(&self, id: &str, micros: u64) -> Result<()> {
        let path = Path::new(id)
            .map_err(|_| anyhow::anyhow!("Spotify did not supply a seekable track"))?;
        self.proxy().method_call::<(), _, _, _>(
            PLAYER,
            "SetPosition",
            (path, i64::try_from(micros)?),
        )?;
        Ok(())
    }

    pub fn command(&self, action: &Control) -> Result<()> {
        let proxy = self.proxy();
        match action {
            Control::Toggle | Control::Next | Control::Previous => {
                let method = match action {
                    Control::Next => "Next",
                    Control::Previous => "Previous",
                    _ => "PlayPause",
                };
                proxy.method_call::<(), _, _, _>(PLAYER, method, ())?;
            }
            Control::Seek(ms) => {
                ensure!(
                    proxy.get::<bool>(PLAYER, "CanSeek")?,
                    "This player does not allow seeking"
                );
                let before = self.snapshot()?;
                let micros = ms.checked_mul(1000).context("Invalid playback position")?;
                ensure!(
                    before.length.is_none_or(|n| micros < n),
                    "Choose a position within this track"
                );
                let id = before.track.as_deref().context("No current track")?;
                self.set_position(id, micros)?;
            }
            Control::Volume(n) => proxy.set(PLAYER, "Volume", f64::from(*n) / 100.)?,
            Control::Shuffle => {
                proxy.set(PLAYER, "Shuffle", !proxy.get::<bool>(PLAYER, "Shuffle")?)?
            }
            Control::Repeat => {
                let next = match proxy.get::<String>(PLAYER, "LoopStatus")?.as_str() {
                    "None" => "Playlist",
                    "Playlist" => "Track",
                    _ => "None",
                };
                proxy.set(PLAYER, "LoopStatus", next)?;
            }
            Control::Play(item) => {
                ensure!(
                    Kind::from_uri(&item.uri).is_some(),
                    "Use a valid Spotify link"
                );
                proxy.method_call::<(), _, _, _>(PLAYER, "OpenUri", (item.uri.as_str(),))?;
            }
            Control::Sequence(_) | Control::Context(_, _) => {
                bail!("Connect your account to play a sequence")
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dbus::arg::{RefArg, Variant};
    #[test]
    fn desktop_metadata_uses_uri_title_and_microseconds() {
        let mut data = PropMap::new();
        let mut add = |name: &str, value: Box<dyn RefArg>| {
            data.insert(name.into(), Variant(value));
        };
        add("xesam:title", Box::new("Music".to_string()));
        add(
            "xesam:artist",
            Box::new(vec!["A".to_string(), "B".to_string()]),
        );
        add("mpris:length", Box::new(145_000_000u64));
        add(
            "mpris:trackid",
            Box::new("/com/spotify/track/0123456789012345678901".to_string()),
        );
        let item = metadata(&data).unwrap();
        assert_eq!(item.uri, "spotify:track:0123456789012345678901");
        assert_eq!(item.duration, 145_000);
        assert_eq!(item.artist, "A, B");
        assert!(metadata(&PropMap::new()).is_none());
    }
}
