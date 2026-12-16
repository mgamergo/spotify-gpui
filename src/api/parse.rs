use crate::{
    catalog::{Item, Kind, Media},
    player::{Backend, Device, Playback},
};
use serde_json::Value;
use std::time::Instant;

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().into()
}

fn image(value: &Value) -> String {
    value["images"]
        .as_array()
        .and_then(|images| {
            images
                .iter()
                .filter(|im| im["url"].is_string())
                .min_by_key(|im| im["width"].as_u64().unwrap_or(300).abs_diff(300))
        })
        .map(|im| text(im, "url"))
        .unwrap_or_default()
}

pub fn item(value: &Value) -> Option<Media> {
    if value["is_playable"] == false || value["is_local"] == true {
        return None;
    }
    let uri = text(value, "uri");
    let kind = Kind::from_uri(&uri)?;
    let album = &value["album"];
    let artists = value["artists"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let mut item = Item {
        uri,
        kind,
        title: text(value, "name"),
        duration: value["duration_ms"].as_u64().unwrap_or(0),
        artist_uri: artists.first().map(|v| text(v, "uri")).unwrap_or_default(),
        artist: artists
            .iter()
            .filter_map(|a| a["name"].as_str())
            .collect::<Vec<_>>()
            .join(", "),
        album: text(album, "name"),
        album_uri: text(album, "uri"),
        image: image(if kind == Kind::Track { album } else { value }),
        description: text(value, "description"),
        owner: text(&value["owner"], "id"),
    };
    if kind == Kind::Playlist {
        item.artist = text(&value["owner"], "display_name");
    }
    if item.title.is_empty() {
        return None;
    }
    Some(item.into())
}

pub fn page(value: &Value, album: Option<&Media>) -> Vec<Media> {
    value["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let media = if entry["uri"].is_string() {
                entry
            } else if entry["item"].is_object() {
                &entry["item"]
            } else if entry["track"].is_object() {
                &entry["track"]
            } else {
                &entry["album"]
            };
            let mut parsed = item(media)?;
            if let Some(record) = album
                && parsed.kind == Kind::Track
            {
                let track = std::sync::Arc::make_mut(&mut parsed);
                track.image.clone_from(&record.image);
                track.album_uri.clone_from(&record.uri);
                track.album.clone_from(&record.title);
            }
            Some(parsed)
        })
        .collect()
}

pub fn playback(value: &Value) -> Option<Playback> {
    let device = &value["device"];
    if !device.is_object() {
        return None;
    }
    let device_id = device["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned);
    Some(Playback {
        backend: Backend::Connect,
        restricted: device["is_restricted"] == true || device_id.is_none(),
        device_id,
        disallowed: value["actions"]["disallows"]
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(_, v)| **v == true)
            .map(|(k, _)| k.clone())
            .collect(),
        playing: value["is_playing"].as_bool().unwrap_or(false),
        item: item(&value["item"]),
        device: text(device, "name"),
        device_type: text(device, "type"),
        progress: value["progress_ms"].as_u64().unwrap_or_default(),
        observed: Instant::now(),
        volume: device["volume_percent"]
            .as_u64()
            .filter(|n| *n <= 100 && device["supports_volume"] != false)
            .map(|n| n as u8),
        shuffle: value["shuffle_state"].as_bool().unwrap_or(false),
        repeat: text(value, "repeat_state"),
    })
}
pub fn devices(value: &Value) -> Vec<Device> {
    value["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| Device {
            id: text(v, "id"),
            name: text(v, "name"),
            active: v["is_active"] == true,
            restricted: v["is_restricted"] == true || v["id"].as_str().is_none_or(str::is_empty),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn page_skips_absent_and_handles_old_and_new_shapes() {
        let song = json!({"uri":"spotify:track:0123456789012345678901","name":"Colour","artists":[{"name":"Blue"},{"name":"Gold"}],"album":{"name":"Palette","images":[{"url":"large","width":640},{"url":"small","width":300}]}});
        let songs = page(
            &json!({"items":[{"item":null},{"item":song},{"track":song},song]}),
            None,
        );
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[0].artist, "Blue, Gold");
        assert_eq!(songs[1].image, "small");
        assert_eq!(songs[2].album, "Palette");
    }
    #[test]
    fn missing_and_restricted_devices() {
        assert!(playback(&Value::Null).is_none());
        let d = devices(
            &json!({"devices":[{"name":"one","id":null},{"name":"two","id":"id","is_restricted":true}]}),
        );
        assert!(d.iter().all(|d| d.restricted));
        use crate::player::Control;
        let state = playback(&json!({"device":{"is_restricted":true}})).unwrap();
        assert!(!state.permits(&Control::Toggle));
        let no_id = playback(&json!({"device":{"name":"Phone","id":null}})).unwrap();
        assert!(!no_id.permits(&Control::Toggle));
        assert!(no_id.device_id.is_none());
        let state=playback(&json!({"device":{"id":"speaker","supports_volume":false,"volume_percent":30},"actions":{"disallows":{"seeking":true,"skipping_next":false}}})).unwrap();
        assert!(!state.permits(&Control::Seek(2000)));
        assert!(!state.permits(&Control::Volume(50)));
        assert!(state.permits(&Control::Next));
        assert!(item(&json!({"is_playable":false,"uri":"spotify:track:0123456789012345678901","name":"Unavailable"})).is_none());
    }
}
