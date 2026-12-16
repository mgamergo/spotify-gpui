use crate::catalog::{Kind, Media};
use std::time::Instant;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Backend {
    #[default]
    Offline,
    Desktop,
    Connect,
    Demo,
}

#[derive(Clone, Debug)]
pub struct Playback {
    pub backend: Backend,
    pub item: Option<Media>,
    pub playing: bool,
    pub progress: u64,
    pub observed: Instant,
    pub volume: Option<u8>,
    pub shuffle: bool,
    pub repeat: String,
    pub device: String,
    pub device_type: String,
    pub device_id: Option<String>,
    pub restricted: bool,
    pub disallowed: Vec<String>,
}
impl Default for Playback {
    fn default() -> Self {
        Self {
            backend: Backend::Offline,
            item: None,
            playing: false,
            progress: 0,
            observed: Instant::now(),
            volume: None,
            shuffle: false,
            repeat: "off".into(),
            device: String::new(),
            device_type: String::new(),
            device_id: None,
            restricted: false,
            disallowed: vec![],
        }
    }
}
impl Playback {
    pub fn allows(&self, action: &str) -> bool {
        !self.restricted && !self.disallowed.iter().any(|key| key == action)
    }

    pub fn permits(&self, action: &Control) -> bool {
        let required = match action {
            Control::Toggle if self.playing => "pausing",
            Control::Toggle => "resuming",
            Control::Seek(_) => "seeking",
            Control::Volume(_) => return !self.restricted && self.volume.is_some(),
            Control::Next => "skipping_next",
            Control::Previous => "skipping_prev",
            Control::Shuffle => "toggling_shuffle",
            Control::Repeat if self.next_repeat() == "track" => "toggling_repeat_track",
            Control::Repeat => "toggling_repeat_context",
            _ => return !self.restricted,
        };
        self.allows(required)
    }

    /// Keep the displayed track attached to a possible restart. The worker
    /// rechecks its identity and permissions before it can turn Previous into a seek.
    pub fn restart_target(&self, action: &Control) -> Option<&Media> {
        if !matches!(action, Control::Previous)
            || self.permits(action)
            || !self.permits(&Control::Seek(0))
        {
            return None;
        }
        self.item.as_ref().filter(|item| item.duration > 1)
    }

    pub fn accepts_input(&self, action: &Control) -> bool {
        self.permits(action) || self.restart_target(action).is_some()
    }
    pub fn next_repeat(&self) -> &'static str {
        match self.repeat.as_str() {
            "off" => "context",
            "context" => "track",
            _ => "off",
        }
    }
    pub fn position(&self) -> u64 {
        let elapsed = if self.playing {
            self.observed.elapsed().as_millis() as u64
        } else {
            0
        };
        self.progress.saturating_add(elapsed).min(self.duration())
    }
    pub fn duration(&self) -> u64 {
        self.item.as_ref().map_or(0, |i| i.duration)
    }
    pub fn same(&self, item: &Media) -> bool {
        self.item.as_ref().is_some_and(|i| i.uri == item.uri)
    }
}

#[derive(Debug, Clone)]
pub enum Control {
    Play(Media),
    Context(String, Option<Media>),
    Sequence(Vec<Media>),
    Toggle,
    Next,
    Previous,
    Seek(u64),
    Volume(u8),
    Shuffle,
    Repeat,
}

impl Control {
    pub fn selection(&self) -> Option<&Media> {
        match self {
            Self::Play(item) | Self::Context(_, Some(item)) => Some(item),
            Self::Sequence(items) => items.first(),
            _ => None,
        }
    }

    pub fn track(item: Media, collection: Option<&str>) -> Self {
        // A single URI leaves Next without a queue. A URI list can start on
        // a different song under shuffle. An offset identifies the selected
        // track within its album or the collection the user is viewing.
        if let Some(uri) = collection {
            Self::Context(uri.to_owned(), Some(item))
        } else if Kind::from_uri(&item.album_uri) == Some(Kind::Album) {
            Self::Context(item.album_uri.clone(), Some(item))
        } else {
            Self::Play(item)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub active: bool,
    pub restricted: bool,
}

impl Device {
    pub fn start_target(&self, request: &Control) -> Option<Playback> {
        if self.restricted || self.id.is_empty() || request.selection().is_none() {
            return None;
        }
        Some(Playback {
            backend: Backend::Connect,
            device: self.name.clone(),
            device_id: Some(self.id.clone()),
            ..Playback::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_keeps_its_collection_or_uses_a_valid_source_album() {
        let mut item = crate::catalog::synthetic(1).pop().unwrap();
        assert!(matches!(
            Control::track(item.clone(), None),
            Control::Play(_)
        ));
        let album = "spotify:album:0123456789012345678901";
        std::sync::Arc::make_mut(&mut item).album_uri = album.into();
        let playlist = "spotify:playlist:1123456789012345678901";
        for parent in [Some(playlist), Some(album), None] {
            let action = Control::track(item.clone(), parent);
            assert_eq!(action.selection(), Some(&item));
            assert!(
                matches!(action, Control::Context(ref uri, Some(_)) if uri == parent.unwrap_or(album))
            );
        }
    }

    #[test]
    fn a_device_choice_only_starts_explicit_selections_on_controllable_players() {
        let mut device = Device {
            id: "speaker".into(),
            name: "Speaker".into(),
            restricted: false,
            active: false,
        };
        for action in [
            Control::Toggle,
            Control::Next,
            Control::Seek(1),
            Control::Sequence(vec![]),
        ] {
            assert!(device.start_target(&action).is_none());
        }
        let order = Control::Sequence(crate::catalog::synthetic(2));
        assert_eq!(
            device.start_target(&order).unwrap().device_id.as_deref(),
            Some("speaker")
        );
        device.restricted = true;
        assert!(device.start_target(&order).is_none());
        device.restricted = false;
        device.id.clear();
        assert!(device.start_target(&order).is_none());
    }
}
