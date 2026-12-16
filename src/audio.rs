//! Inspect local playback only on demand. Spotify Connect devices and Linux
//! sound outputs are separate, even when their display names happen to match.
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::{env, ffi::OsString, path::PathBuf, thread, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Route {
    stream: u32,
    current: u32,
    default: u32,
}

pub struct Output {
    pub default: String,
    pub spotify: Option<String>,
    route: Option<Route>,
}

impl Output {
    pub fn mismatch(&self) -> Option<Route> {
        self.route.filter(|r| r.current != r.default)
    }
}

#[derive(Deserialize)]
struct Inventory {
    sinks: Vec<Sink>,
    sink_inputs: Vec<Input>,
    #[serde(default)]
    clients: Vec<Client>,
}

#[derive(Deserialize)]
struct Sink {
    index: u32,
    name: String,
    description: String,
}

#[derive(Deserialize)]
struct Input {
    index: u32,
    sink: u32,
    #[serde(default)]
    client: serde_json::Value,
    properties: Identity,
}

#[derive(Deserialize)]
struct Client {
    index: u32,
    properties: Identity,
}

#[derive(Deserialize)]
struct Identity {
    #[serde(rename = "application.process.binary")]
    binary: Option<String>,
    #[serde(rename = "application.id")]
    app_id: Option<String>,
}

impl Identity {
    fn spotify(&self) -> Option<bool> {
        self.binary
            .as_deref()
            .map(|binary| binary.eq_ignore_ascii_case("spotify"))
            .or_else(|| self.app_id.as_deref().map(|id| id == "com.spotify.Client"))
    }
}

impl Input {
    fn spotify(&self, clients: &[Client]) -> bool {
        // PipeWire can put the executable on the owning client only. Display
        // names and media titles can also come from a Spotify tab in a browser.
        let index = self
            .client
            .as_u64()
            .or_else(|| self.client.as_str()?.parse().ok());
        let owner = index
            .and_then(|id| clients.iter().find(|client| u64::from(client.index) == id))
            .and_then(|client| client.properties.spotify());
        let stream = self.properties.spotify();
        matches!(
            (stream, owner),
            (Some(true), None | Some(true)) | (None, Some(true))
        )
    }
}

const CHANGED: &str = "Audio devices changed. Refresh and try again.";
const UNAVAILABLE: &str =
    "Check your output in Linux sound settings. The pactl audio tool is unavailable.";

fn pactl(args: &[&str]) -> Result<Vec<u8>> {
    // The user's default PulseAudio server can be on another computer.
    let runtime = env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .context("Local audio unavailable. Check Linux sound settings.")?;
    let mut server = OsString::from("unix:");
    server.push(runtime.join("pulse/native"));
    let result = crate::launch::external("timeout")
        .args(["-k", "1", "2", "pactl", "--server"])
        .arg(server)
        .args(args)
        .output()
        .context(UNAVAILABLE)?;
    ensure!(
        result.status.success(),
        "Linux audio control failed. Check your sound settings."
    );
    Ok(result.stdout)
}

pub fn inspect() -> Result<Output> {
    let default = String::from_utf8(pactl(&["get-default-sink"])?).context(UNAVAILABLE)?;
    let data = pactl(&["-f", "json", "list"])?;
    let inventory = serde_json::from_slice(&data).context("Could not read Linux audio devices.")?;
    resolve(inventory, default.trim())
}

fn resolve(inventory: Inventory, name: &str) -> Result<Output> {
    let default = inventory
        .sinks
        .iter()
        .find(|s| s.name == name)
        .context(CHANGED)?;
    let mut streams = inventory
        .sink_inputs
        .iter()
        .filter(|s| s.spotify(&inventory.clients));
    let mut output = Output {
        default: default.description.clone(),
        spotify: None,
        route: None,
    };
    if let Some(stream) = streams.next() {
        ensure!(
            streams.next().is_none(),
            "Multiple Spotify streams. Choose an output in Linux sound settings."
        );
        let current = inventory
            .sinks
            .iter()
            .find(|s| s.index == stream.sink)
            .context(CHANGED)?;
        output.spotify = Some(current.description.clone());
        output.route = Some(Route {
            stream: stream.index,
            current: stream.sink,
            default: default.index,
        });
    }
    Ok(output)
}

pub fn use_default(expected: Route) -> Result<Output> {
    // Validate the stream and both output indices again at click time. A
    // transfer, reconnect or manual move invalidates the displayed choice.
    ensure!(inspect()?.mismatch() == Some(expected), CHANGED);
    pactl(&[
        "move-sink-input",
        &expected.stream.to_string(),
        &expected.default.to_string(),
    ])?;
    for _ in 0..4 {
        thread::sleep(Duration::from_millis(60));
        let output = inspect()?;
        let route = output.route.context(CHANGED)?;
        ensure!(
            route.stream == expected.stream && route.default == expected.default,
            CHANGED
        );
        if route.current == route.default {
            return Ok(output);
        }
    }
    bail!("Could not confirm Spotify's output. Refresh or check Linux sound settings.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use serde_json::json;

    fn snapshot(inputs: Value, default: &str) -> Result<Output> {
        let inventory = serde_json::from_value(json!({
            "sinks":[
                {"index":3,"name":"builtin","description":"Speakers"},
                {"index":7,"name":"bluetooth","description":"Headphones"}
            ],
            "sink_inputs":inputs
        }))
        .unwrap();
        resolve(inventory, default)
    }

    #[test]
    fn desktop_stream_is_distinct_from_music_in_a_browser() {
        let browser = json!({"index":12,"sink":3,"properties":{
            "application.name":"Spotify", "application.process.binary":"firefox",
            "media.role":"Music", "media.name":"Spotify"
        }});
        let desktop =
            json!({"index":23,"sink":3,"properties":{"application.process.binary":"spotify"}});
        let absent = snapshot(json!([browser]), "bluetooth").unwrap();
        assert_eq!(absent.default, "Headphones");
        assert_eq!(absent.spotify, None);
        assert_eq!(absent.mismatch(), None);
        let mixed = snapshot(json!([browser, desktop]), "bluetooth").unwrap();
        assert_eq!(mixed.spotify.as_deref(), Some("Speakers"));
        assert_eq!(
            mixed.mismatch(),
            Some(Route {
                stream: 23,
                current: 3,
                default: 7
            })
        );
        let matched = snapshot(json!([desktop]), "builtin").unwrap();
        assert_eq!(matched.mismatch(), None);
    }

    #[test]
    fn pipewire_stream_uses_only_its_own_client_identity() {
        for client in [json!(87), json!("87")] {
            let inventory = serde_json::from_value(json!({
                "sinks":[{"index":7,"name":"bt","description":"Headphones"}],
                "clients":[
                    {"index":10,"properties":{"application.process.binary":"firefox"}},
                    {"index":87,"properties":{"application.process.binary":"spotify"}}
                ],
                "sink_inputs":[
                    {"index":21,"sink":7,"client":client,"properties":{"application.name":"Spotify","node.name":"spotify"}},
                    {"index":22,"sink":7,"client":10,"properties":{"application.name":"Spotify","application.id":"com.spotify.Client"}},
                    {"index":23,"sink":7,"client":33,"properties":{"application.name":"Spotify"}},
                    {"index":24,"sink":7,"client":null,"properties":{"media.role":"Music"}}
                ]
            })).unwrap();
            let output = resolve(inventory, "bt").unwrap();
            assert_eq!(output.route.unwrap().stream, 21);
            assert_eq!(output.spotify.as_deref(), Some("Headphones"));
        }
    }

    #[test]
    fn ambiguous_or_stale_routes_cannot_be_selected() {
        let desktop =
            json!({"index":23,"sink":3,"properties":{"application.id":"com.spotify.Client"}});
        let other =
            json!({"index":25,"sink":3,"properties":{"application.process.binary":"spotify"}});
        assert!(snapshot(json!([desktop, other]), "bluetooth").is_err());
        assert!(snapshot(json!([desktop]), "removed").is_err());
        let before = snapshot(json!([desktop]), "bluetooth").unwrap().mismatch();
        assert!(before.is_some());
        assert_ne!(
            before,
            snapshot(json!([other]), "bluetooth").unwrap().mismatch()
        );
        assert_ne!(
            before,
            snapshot(json!([desktop]), "builtin").unwrap().mismatch()
        );
    }
}
