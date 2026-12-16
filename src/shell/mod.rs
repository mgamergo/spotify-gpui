//! A single session-bus name owns window activation and the optional tray.
//! The remote media session is advertised only without a local Spotify owner.
mod media;
pub mod niri;
mod tray;

use crate::player::{Backend, Playback};
use async_channel::{Receiver, Sender};
use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    thread,
    time::Duration,
};
use zbus::{
    blocking::{Connection, connection::Builder},
    interface,
    zvariant::Value,
};

const NAME: &str = "io.github.spotify_gpui.Controller";
const APP: &str = "/io/github/spotify_gpui/Controller";
const MPRIS: &str = "org.mpris.MediaPlayer2.spotify_gpui";
const PLAYER_PATH: &str = "/org/mpris/MediaPlayer2";

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Raise,
    Toggle,
    Play,
    Pause,
    Next,
    Previous,
    Mini,
    Quit,
}
#[derive(Clone)]
struct Actions(Sender<Action>);
impl Actions {
    fn emit(&self, action: Action) {
        let _ = self.0.try_send(action);
    }
}
#[interface(name = "io.github.spotify_gpui.Controller")]
impl Actions {
    fn raise(&self) {
        self.emit(Action::Raise);
    }
}

pub enum Launch {
    Primary(Shell, Receiver<Action>),
    Existing,
    Unavailable,
}
pub struct Shell(Sender<State>);
struct State {
    player: Playback,
    show_media: bool,
    notify: bool,
}

impl Shell {
    pub fn launch() -> Launch {
        let (tx, rx) = async_channel::unbounded();
        let actions = Actions(tx);
        let bus = match Builder::session()
            .and_then(|b| {
                b.method_timeout(Duration::from_secs(2))
                    .serve_at(APP, actions.clone())
            })
            .and_then(|b| b.build())
        {
            Ok(bus) => bus,
            Err(_) => return Launch::Unavailable,
        };
        match bus.request_name_with_flags(NAME, zbus::fdo::RequestNameFlags::DoNotQueue.into()) {
            Ok(_) => {}
            Err(zbus::Error::NameTaken) => {
                if bus
                    .call_method(Some(NAME), APP, Some(NAME), "Raise", &())
                    .is_ok()
                {
                    return Launch::Existing;
                }
                return Launch::Unavailable;
            }
            Err(_) => return Launch::Unavailable,
        }
        let (update, states) = async_channel::unbounded();
        thread::spawn(move || worker(bus, actions, states));
        Launch::Primary(Self(update), rx)
    }
    pub fn update(&self, player: &Playback, local: bool, notify: bool) {
        let _ = self.0.try_send(State {
            player: player.clone(),
            show_media: player.backend == Backend::Connect
                && !player.restricted
                && !local
                && player.item.is_some(),
            notify,
        });
    }
}

fn worker(bus: Connection, actions: Actions, states: Receiver<State>) {
    let state = Arc::new(RwLock::new(Playback::default()));
    let registered = media::serve(&bus, actions.clone(), state.clone()).is_ok();
    let _ = tray::serve(&bus, actions);
    let mut advertised = false;
    while let Ok(update) = states.recv_blocking() {
        if update.notify
            && let Some(song) = &update.player.item
        {
            let _ = notify(&bus, &song.title, &song.artist);
        }
        *state.write().unwrap() = update.player;
        if update.show_media && registered {
            if !advertised {
                advertised = bus
                    .request_name_with_flags(MPRIS, zbus::fdo::RequestNameFlags::DoNotQueue.into())
                    .is_ok();
            }
            if advertised {
                let _ = media::changed(&bus, &state.read().unwrap());
            }
        } else if advertised {
            let _ = bus.release_name(MPRIS);
            advertised = false;
        }
    }
}
fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn notify(bus: &Connection, title: &str, artist: &str) -> zbus::Result<()> {
    let actions: Vec<String> = vec![];
    let hints: HashMap<&str, Value> = HashMap::from([
        ("desktop-entry", Value::from("spotify-gpui")),
        ("transient", Value::from(true)),
    ]);
    bus.call_method(
        Some("org.freedesktop.Notifications"),
        "/org/freedesktop/Notifications",
        Some("org.freedesktop.Notifications"),
        "Notify",
        &(
            "spotify-gpui",
            0u32,
            "spotify-gpui",
            escape(title),
            escape(artist),
            actions,
            hints,
            4000i32,
        ),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
