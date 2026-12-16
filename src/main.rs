mod api;
mod audio;
mod catalog;
mod connect;
mod demo;
mod desktop;
mod launch;
mod metrics;
mod player;
mod runtime;
mod shell;
mod storage;
mod storage_writer;
mod ui;

use anyhow::{Result, bail, ensure};
use desktop::{Operation, Spotify};
use std::{
    env, thread,
    time::{Duration, Instant},
};

const USAGE: &str = "spotify-gpui [--vulkan-icd PATH] [ui | --demo [grove|iris|ember|paper] | --benchmark]
spotify-gpui [status | audio-status | watch SECONDS | play | pause | next | previous | seek SECONDS | connect | --version]
  ui (default) opens the native client. status and watch are passive. Controls target the running Spotify desktop app.
  audio-status checks Linux outputs, Spotify desktop and saved Connect playback without starting or transferring music.
  --demo and --benchmark use a fictional offline library. --vulkan-icd selects one Vulkan driver for this window.
  seek uses absolute whole seconds. connect opens Spotify authorization for a read-only check.";

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    let (driver, args) = match args.as_slice() {
        [option, path, rest @ ..] if option == "--vulkan-icd" => (Some(path), rest),
        rest => (None, rest),
    };
    let command = args.first().map(String::as_str).unwrap_or("ui");
    let mode = match command {
        "ui" if args.len() <= 1 => Some(ui::Mode::Normal),
        "--benchmark" if args.len() == 1 => Some(ui::Mode::Benchmark),
        "--demo" if args.len() <= 2 => {
            let theme = match args.get(1).map(String::as_str) {
                None | Some("grove") => ui::Theme::Grove,
                Some("iris") => ui::Theme::Iris,
                Some("ember") => ui::Theme::Ember,
                Some("paper") => ui::Theme::Paper,
                _ => bail!("{USAGE}"),
            };
            Some(ui::Mode::Demo(theme))
        }
        _ => None,
    };
    if let Some(mode) = mode {
        if let Some(path) = driver {
            launch::with_driver(path, args)?;
        }
        ui::run(mode);
        return Ok(());
    }
    ensure!(driver.is_none(), "{USAGE}");
    if matches!(command, "-V" | "--version") && args.len() == 1 {
        println!("spotify-gpui {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if matches!(command, "-h" | "--help") {
        println!("{USAGE}");
        return Ok(());
    }
    if command == "connect" && args.len() == 1 {
        return connect::probe();
    }
    if command == "audio-status" && args.len() == 1 {
        return audio_status();
    }
    let seconds = match command {
        "watch" | "seek" if args.len() == 2 => args[1].parse::<u64>()?,
        "watch" | "seek" => bail!("{USAGE}"),
        _ if args.len() > 1 => bail!("{USAGE}"),
        _ => 0,
    };
    let operation = match command {
        "status" => None,
        "watch" => {
            ensure!(
                (1..=3600).contains(&seconds),
                "watch accepts 1 to 3600 seconds"
            );
            None
        }
        "play" => Some(Operation::Play),
        "pause" => Some(Operation::Pause),
        "previous" => Some(Operation::Previous),
        "next" => Some(Operation::Next),
        "seek" => Some(Operation::Seek(seconds)),
        _ => bail!("{USAGE}"),
    };
    let player = Spotify::attach()?;
    println!("backend=desktop-mpris standalone=false source_quality=unknown");
    let state = player.snapshot()?;
    state.report();
    if let Some(op) = operation {
        let started = Instant::now();
        let (after, effect) = player.execute(op, &state)?;
        println!(
            "effect={effect} state_confirmed_ms={}",
            started.elapsed().as_millis()
        );
        after.report();
    } else if command == "watch" {
        let baseline = metrics::Sample::capture(player.pid)?;
        let mut observation = desktop::Observation::new(state);
        let started = Instant::now();
        for second in 1..=seconds {
            thread::sleep(Duration::from_secs(second).saturating_sub(started.elapsed()));
            observation.record(player.snapshot()?, started.elapsed());
        }
        observation.report();
        metrics::Sample::capture(player.pid)?.report(&baseline)?;
    } else {
        metrics::Sample::capture(player.pid)?.memory();
    }
    Ok(())
}

fn audio_status() -> Result<()> {
    use player::Control;
    match audio::inspect() {
        Ok(output) => {
            println!("linux_default={:?}", output.default);
            if let Some(current) = &output.spotify {
                println!(
                    "spotify_desktop_output={current:?} matches_default={}",
                    output.mismatch().is_none()
                );
            } else {
                println!("spotify_desktop_output=no_stream");
            }
        }
        Err(error) => println!("linux_output_unavailable={error}"),
    }
    println!("spotify_desktop={}", Spotify::attach().is_ok());
    let mut api = match api::SpotifyApi::restore() {
        Ok(Some(api)) => api,
        Ok(None) => {
            println!("connect=no_saved_session");
            return Ok(());
        }
        Err(_) => {
            println!("connect=saved_session_unavailable");
            return Ok(());
        }
    };
    if let Some(state) = api.playback()? {
        println!("connect_player={:?}", state.device);
        println!(
            "connect_type={:?} playing={} restricted={} next={} previous={} seek={}",
            state.device_type,
            state.playing,
            state.restricted,
            state.permits(&Control::Next),
            state.permits(&Control::Previous),
            state.permits(&Control::Seek(0)),
        );
    } else {
        println!("connect=no_active_session");
    }
    Ok(())
}
