use super::*;
use crate::{catalog::Item, desktop::Spotify, player::Control};
use std::{
    process::{self, Command},
    sync::atomic::{AtomicBool, AtomicI64, Ordering},
    time::Instant,
};

struct FakeSpotify {
    playing: AtomicBool,
    position: AtomicI64,
}
#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl FakeSpotify {
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        if self.playing.load(Ordering::Acquire) {
            "Playing"
        } else {
            "Paused"
        }
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<&'static str, Value<'static>> {
        HashMap::from([
            (
                "mpris:trackid",
                Value::from("/com/spotify/track/0123456789012345678901"),
            ),
            ("xesam:title", Value::from("Sample title")),
            ("xesam:album", Value::from("Sample album")),
            ("xesam:artist", Value::from(vec!["Sample artist"])),
            ("mpris:length", Value::from(127_000_000u64)),
        ])
    }
    #[zbus(property)]
    fn position(&self) -> i64 {
        self.position.load(Ordering::Acquire)
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        0.56
    }
    fn play_pause(&self) {
        self.playing.fetch_xor(true, Ordering::AcqRel);
    }
    fn set_position(&self, _id: zbus::zvariant::ObjectPath<'_>, micros: i64) {
        self.position.store(micros, Ordering::Release);
    }
}
fn wait_for(mut test: impl FnMut() -> bool) {
    let start = Instant::now();
    while !test() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "D-Bus operation timed out"
        );
        thread::sleep(Duration::from_millis(15));
    }
}

// Never issue a command against a live user session during cargo test.
#[test]
fn isolated_desktop() {
    if std::env::var_os("SPOTIFY_GPUI_TEST_PRIVATE_BUS").is_none() {
        let result = Command::new("dbus-run-session")
            .arg("--")
            .arg(std::env::current_exe().unwrap())
            .args(["--exact", "shell::tests::isolated_desktop", "--nocapture"])
            .env("SPOTIFY_GPUI_TEST_PRIVATE_BUS", "1")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .output()
            .expect("Install dbus-run-session for Linux integration tests");
        assert!(
            result.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }
    let observer = crate::desktop::Observer::listen().unwrap();
    let bus = Builder::session()
        .unwrap()
        .name("org.mpris.MediaPlayer2.spotify")
        .unwrap()
        .serve_at(
            PLAYER_PATH,
            FakeSpotify {
                playing: AtomicBool::new(false),
                position: AtomicI64::new(0),
            },
        )
        .unwrap()
        .build()
        .unwrap();
    let wait_signal = |expected| {
        wait_for(|| observer.next(Duration::from_millis(100)).unwrap().as_ref() == Some(&expected));
    };
    wait_signal(crate::desktop::Update::Owner);
    bus.emit_signal(
        None::<&str>,
        PLAYER_PATH,
        "org.mpris.MediaPlayer2.Player",
        "Seeked",
        &(1234_i64,),
    )
    .unwrap();
    wait_signal(crate::desktop::Update::Player);
    media::changed(&bus, &Playback::default()).unwrap();
    wait_signal(crate::desktop::Update::Player);
    let spotify = Spotify::attach().unwrap();
    assert_eq!(spotify.pid, process::id());
    let state = spotify.playback().unwrap();
    assert_eq!(state.volume, Some(56));
    assert!(state.permits(&Control::Seek(0)));
    assert!(!state.permits(&Control::Next));
    assert!(!state.permits(&Control::Shuffle));
    assert!(!state.permits(&Control::Repeat));
    assert_eq!(state.item.unwrap().artist, "Sample artist");
    spotify.command(&Control::Toggle).unwrap();
    spotify.command(&Control::Seek(14050)).unwrap();
    let after = spotify.playback().unwrap();
    assert!(after.playing);
    assert_eq!(after.progress, 14050);
    let different = Item {
        uri: "spotify:track:0123456789012345678902".into(),
        ..Default::default()
    }
    .into();
    assert!(spotify.restart(&different).is_err());
    assert_eq!(spotify.playback().unwrap().progress, 14050);
    spotify
        .restart(after.restart_target(&Control::Previous).unwrap())
        .unwrap();
    assert_eq!(spotify.playback().unwrap().progress, 0);

    let Launch::Primary(shell, actions) = Shell::launch() else {
        panic!("primary application not acquired")
    };
    assert!(matches!(Shell::launch(), Launch::Existing));
    wait_for(|| matches!(actions.try_recv(), Ok(Action::Raise)));
    wait_for(|| {
        bus.call_method(
            Some(NAME),
            "/Menu",
            Some("com.canonical.dbusmenu"),
            "GetLayout",
            &(0_i32, -1_i32, Vec::<String>::new()),
        )
        .is_ok()
    });
    bus.call_method(
        Some(NAME),
        "/Menu",
        Some("com.canonical.dbusmenu"),
        "Event",
        &(3_i32, "clicked", Value::from(0_i32), 1_u32),
    )
    .unwrap();
    wait_for(|| matches!(actions.try_recv(), Ok(Action::Toggle)));
    let name_owned = || {
        bus.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "NameHasOwner",
            &(MPRIS,),
        )
        .unwrap()
        .body()
        .deserialize::<bool>()
        .unwrap()
    };
    let source = Playback {
        backend: Backend::Connect,
        device_id: Some("speaker".into()),
        disallowed: vec!["skipping_prev".into()],
        item: Some(
            Item {
                uri: "spotify:track:0123456789012345678901".into(),
                title: "Fixture".into(),
                duration: 75000,
                ..Default::default()
            }
            .into(),
        ),
        ..Default::default()
    };
    assert!(!name_owned());
    shell.update(&source, false, false);
    wait_for(name_owned);
    bus.call_method(
        Some(MPRIS),
        PLAYER_PATH,
        Some("org.mpris.MediaPlayer2.Player"),
        "Next",
        &(),
    )
    .unwrap();
    wait_for(|| matches!(actions.try_recv(), Ok(Action::Next)));
    let meta = bus
        .call_method(
            Some(MPRIS),
            PLAYER_PATH,
            Some("org.freedesktop.DBus.Properties"),
            "GetAll",
            &("org.mpris.MediaPlayer2.Player",),
        )
        .unwrap();
    let props = meta
        .body()
        .deserialize::<HashMap<String, zbus::zvariant::OwnedValue>>()
        .unwrap();
    assert!(props.contains_key("Metadata"));
    assert!(!bool::try_from(&props["CanGoPrevious"]).unwrap());
    assert!(bool::try_from(&props["CanGoNext"]).unwrap());
    bus.call_method(
        Some(MPRIS),
        PLAYER_PATH,
        Some("org.mpris.MediaPlayer2.Player"),
        "Previous",
        &(),
    )
    .unwrap();
    assert!(actions.try_recv().is_err());
    shell.update(&source, true, false);
    wait_for(|| !name_owned());
}
