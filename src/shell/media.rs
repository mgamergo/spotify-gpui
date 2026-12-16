use super::*;
use zbus::zvariant::ObjectPath;
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
struct Root(Actions);
#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        self.0.emit(Action::Raise)
    }
    fn quit(&self) {
        self.0.emit(Action::Quit)
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "spotify-gpui"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        "spotify-gpui"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}
fn status(state: &Playback) -> &'static str {
    if state.playing {
        "Playing"
    } else if state.item.is_some() {
        "Paused"
    } else {
        "Stopped"
    }
}
fn metadata(state: &Playback) -> HashMap<&'static str, Value<'static>> {
    let Some(song) = &state.item else {
        return HashMap::new();
    };
    let id = song.uri.rsplit(':').next().unwrap_or_default();
    let path =
        ObjectPath::try_from(format!("/io/github/spotify_gpui/track/{id}")).unwrap_or_else(|_| {
            ObjectPath::from_static_str_unchecked("/io/github/spotify_gpui/track/current")
        });
    let mut meta = HashMap::from([
        ("mpris:trackid", Value::from(path)),
        (
            "mpris:length",
            Value::from(song.duration.saturating_mul(1000) as i64),
        ),
        ("xesam:title", Value::from(song.title.clone())),
        ("xesam:artist", Value::from(vec![song.artist.clone()])),
        ("xesam:album", Value::from(song.album.clone())),
    ]);
    if !song.image.is_empty() {
        meta.insert("mpris:artUrl", Value::from(song.image.clone()));
    }
    if let Some(link) = song.link() {
        meta.insert("xesam:url", Value::from(link));
    }
    meta
}
struct Player {
    actions: Actions,
    state: Arc<RwLock<Playback>>,
}
#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play_pause(&self) {
        self.actions.emit(Action::Toggle)
    }
    fn play(&self) {
        self.actions.emit(Action::Play)
    }
    fn pause(&self) {
        self.actions.emit(Action::Pause)
    }
    fn next(&self) {
        self.actions.emit(Action::Next)
    }
    fn previous(&self) {
        if self.can_go_previous() {
            self.actions.emit(Action::Previous)
        }
    }
    fn stop(&self) {
        self.actions.emit(Action::Pause)
    }
    #[zbus(property)]
    fn playback_status(&self) -> String {
        status(&self.state.read().unwrap()).into()
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
        metadata(&self.state.read().unwrap())
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        (self.state.read().unwrap().position() * 1000) as i64
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.state.read().unwrap().allows("resuming")
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.state.read().unwrap().allows("pausing")
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.state.read().unwrap().allows("skipping_prev")
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.state.read().unwrap().allows("skipping_next")
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.
    }
}

pub(super) fn serve(
    bus: &Connection,
    actions: Actions,
    state: Arc<RwLock<Playback>>,
) -> zbus::Result<()> {
    bus.object_server().at(PLAYER_PATH, Root(actions.clone()))?;
    bus.object_server()
        .at(PLAYER_PATH, Player { actions, state })?;
    Ok(())
}
pub(super) fn changed(bus: &Connection, state: &Playback) -> zbus::Result<()> {
    let properties = HashMap::from([
        ("PlaybackStatus", Value::from(status(state))),
        ("Metadata", Value::from(metadata(state))),
        ("CanPause", Value::from(state.allows("pausing"))),
        ("CanPlay", Value::from(state.allows("resuming"))),
        ("CanGoNext", Value::from(state.allows("skipping_next"))),
        ("CanGoPrevious", Value::from(state.allows("skipping_prev"))),
    ]);
    bus.emit_signal(
        None::<&str>,
        PLAYER_PATH,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        &(PLAYER, properties, Vec::<String>::new()),
    )
}
