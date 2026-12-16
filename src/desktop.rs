mod native;
use anyhow::{Context, Result, bail, ensure};
use dbus::{
    Path,
    arg::PropMap,
    blocking::{Connection, Proxy, stdintf::org_freedesktop_dbus::Properties},
};
use std::{
    thread,
    time::{Duration, Instant},
};

const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const TIMEOUT: Duration = Duration::from_secs(3);
const SECOND: u64 = 1_000_000;

pub struct Spotify {
    bus: Connection,
    owner: String,
    pub pid: u32,
}

pub struct Snapshot {
    status: String,
    track: Option<String>,
    position: u64,
    sampled_at: Instant,
    length: Option<u64>,
}

#[derive(Clone, Copy)]
pub enum Operation {
    Play,
    Pause,
    Previous,
    Next,
    Seek(u64),
}

impl Spotify {
    pub fn attach() -> Result<Self> {
        let bus = Connection::new_session().context("No desktop session bus")?;
        let dbus = bus.with_proxy("org.freedesktop.DBus", "/org/freedesktop/DBus", TIMEOUT);
        // Resolve first to avoid D-Bus auto-starting a player or switching owners mid-test.
        let (owner,): (String,) = dbus
            .method_call(
                "org.freedesktop.DBus",
                "GetNameOwner",
                ("org.mpris.MediaPlayer2.spotify",),
            )
            .context("Start the official Spotify desktop app first")?;
        let (pid,): (u32,) = dbus.method_call(
            "org.freedesktop.DBus",
            "GetConnectionUnixProcessID",
            (&owner,),
        )?;
        Ok(Self { bus, owner, pid })
    }

    fn proxy(&self) -> Proxy<'_, &Connection> {
        self.bus
            .with_proxy(self.owner.as_str(), "/org/mpris/MediaPlayer2", TIMEOUT)
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let proxy = self.proxy();
        let meta: PropMap = proxy.get(PLAYER, "Metadata")?;
        // Spotify can return an unsigned length and a string ID instead of the MPRIS types.
        let length = meta
            .get("mpris:length")
            .and_then(|v| v.0.as_u64().or_else(|| v.0.as_i64()?.try_into().ok()))
            .filter(|n| *n > 0);
        let track = meta
            .get("mpris:trackid")
            .and_then(|v| v.0.as_str())
            .filter(|id| !id.is_empty() && *id != "/org/mpris/MediaPlayer2/TrackList/NoTrack")
            .map(String::from);
        let position: i64 = proxy.get(PLAYER, "Position")?;
        let sampled_at = Instant::now();
        let status = proxy.get(PLAYER, "PlaybackStatus")?;
        Ok(Snapshot {
            status,
            track,
            position: position.try_into()?,
            sampled_at,
            length,
        })
    }

    pub fn execute(&self, op: Operation, before: &Snapshot) -> Result<(Snapshot, &'static str)> {
        let proxy = self.proxy();
        let (method, permission) = match op {
            Operation::Play => ("Play", "CanPlay"),
            Operation::Pause => ("Pause", "CanPause"),
            Operation::Previous => ("Previous", "CanGoPrevious"),
            Operation::Next => ("Next", "CanGoNext"),
            Operation::Seek(_) => ("SetPosition", "CanSeek"),
        };
        ensure!(
            proxy.get::<bool>(PLAYER, permission)?,
            "Player disallows {method}"
        );
        if let Operation::Seek(seconds) = op {
            let target = seek_target(seconds, before.length)?;
            let id = before.track.as_deref().context("No current track")?;
            if before.position.abs_diff(target as u64) < SECOND {
                println!("seek_target_already_nearby=true");
            }
            let path = Path::new(id).map_err(|_| anyhow::anyhow!("Invalid MPRIS track path"))?;
            proxy.method_call::<(), _, _, _>(PLAYER, method, (path, target))?;
        } else {
            proxy.method_call::<(), _, _, _>(PLAYER, method, ())?;
        }
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let now = self.snapshot()?;
            if let Some(effect) = before.effect(op, &now) {
                return Ok((now, effect));
            }
            if Instant::now() >= deadline {
                bail!("{method} sent but requested state was not observed");
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

fn seek_target(seconds: u64, length: Option<u64>) -> Result<i64> {
    let target = seconds
        .checked_mul(SECOND)
        .context("Seek offset too large")?;
    ensure!(
        length.is_none_or(|n| target < n),
        "Seek must be within the track"
    );
    Ok(target.try_into()?)
}

impl Snapshot {
    pub fn report(&self) {
        println!(
            "state={} track_loaded={} position_ms={} duration_ms={}",
            self.status,
            self.track.is_some(),
            self.position / 1000,
            self.length
                .map_or_else(|| "unknown".into(), |n| (n / 1000).to_string())
        );
    }

    fn effect(&self, op: Operation, now: &Self) -> Option<&'static str> {
        match op {
            Operation::Play if now.status == "Playing" => Some("playing"),
            Operation::Pause if now.status == "Paused" => Some("paused"),
            Operation::Next | Operation::Previous
                if self.status != "Stopped" && now.status == "Stopped" =>
            {
                Some("stopped")
            }
            Operation::Next | Operation::Previous
                if now.track.is_some() && now.track != self.track =>
            {
                Some("track_changed")
            }
            Operation::Previous
                if self.track.is_some()
                    && self.track == now.track
                    && self.position > 2 * SECOND
                    && now.position < SECOND =>
            {
                Some("restarted")
            }
            Operation::Seek(s) if self.track == now.track => {
                // Natural progress into the target window isn't evidence of a seek.
                let drift = if self.status == "Playing" {
                    now.sampled_at.duration_since(self.sampled_at).as_micros() as u64
                } else {
                    0
                };
                let expected = self.position.saturating_add(drift);
                let target = s * SECOND;
                if now.position.abs_diff(expected) > 250_000
                    && now.position.abs_diff(self.position) > 250_000
                    && (now.position.abs_diff(target) < 250_000
                        || now.position.abs_diff(target.saturating_add(drift)) < 250_000)
                {
                    Some("seek_observed")
                } else {
                    None
                }
            }
            _ => None,
        }
    }
}

// A continuous timeline is evidence about the transport, not about decoded audio.
pub struct Observation {
    last: Snapshot,
    elapsed: Duration,
    candidate: bool,
    transitions: u32,
    complete: u32,
    moving: u32,
}

impl Observation {
    pub fn new(first: Snapshot) -> Self {
        Self {
            candidate: first.track.is_some()
                && first.position < SECOND
                && first.status == "Playing",
            last: first,
            elapsed: Duration::ZERO,
            transitions: 0,
            complete: 0,
            moving: 0,
        }
    }

    pub fn record(&mut self, now: Snapshot, elapsed: Duration) {
        let last = &self.last;
        let gap = (elapsed - self.elapsed).as_micros() as u64;
        let starts = now.status == "Playing" && now.track.is_some() && now.position < 2 * SECOND;
        if last.track != now.track || now.status == "Stopped" {
            let changed = last.track.is_some() && now.track.is_some() && last.track != now.track;
            if changed {
                self.transitions += 1;
            }
            if self.candidate
                && gap <= 2 * SECOND
                && (starts || now.status == "Stopped")
                && last
                    .length
                    .is_some_and(|n| last.position.abs_diff(n) < 2 * SECOND)
            {
                self.complete += 1;
            }
            self.candidate = starts;
        } else {
            let advancing = now.status == "Playing"
                && last.status == "Playing"
                && now.position > last.position
                && gap <= 2 * SECOND
                && (now.position - last.position).abs_diff(gap) < SECOND;
            self.moving += u32::from(advancing);
            self.candidate &= advancing;
        }
        self.last = now;
        self.elapsed = elapsed;
    }

    pub fn report(&self) {
        println!(
            "samples_advancing={} track_changes={} apparent_full_tracks={}",
            self.moving, self.transitions, self.complete
        );
        self.last.report();
    }
}

/// Listen on a separate bus connection so blocking for signals cannot delay a keypress.
pub struct Observer(Connection);

#[derive(Debug, PartialEq, Eq)]
pub enum Update {
    Owner,
    Player,
}

impl Observer {
    pub fn listen() -> Result<Self> {
        let bus = Connection::new_session()?;
        for rule in [
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.mpris.MediaPlayer2.spotify'",
            "type='signal',sender='org.mpris.MediaPlayer2.spotify',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',arg0='org.mpris.MediaPlayer2.Player'",
            "type='signal',sender='org.mpris.MediaPlayer2.spotify',interface='org.mpris.MediaPlayer2.Player',member='Seeked'",
        ] {
            bus.add_match_no_cb(rule)?;
        }
        Ok(Self(bus))
    }

    pub fn next(&self, timeout: Duration) -> Result<Option<Update>> {
        let Some(message) = self.0.channel().blocking_pop_message(timeout)? else {
            return Ok(None);
        };
        Ok(match message.member().as_deref() {
            Some("NameOwnerChanged") => Some(Update::Owner),
            Some("PropertiesChanged" | "Seeked") => Some(Update::Player),
            _ => None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: &str, second: u64) -> Snapshot {
        Snapshot {
            status: "Playing".into(),
            track: Some(id.into()),
            position: second * SECOND,
            sampled_at: Instant::now(),
            length: Some(5 * SECOND),
        }
    }

    #[test]
    fn seek_rejects_end_and_overflow() {
        assert_eq!(seek_target(3, Some(4 * SECOND)).unwrap(), 3_000_000);
        assert!(seek_target(4, Some(4 * SECOND)).is_err());
        assert!(seek_target(u64::MAX, None).is_err());
        assert!(seek_target(i64::MAX as u64 / SECOND + 1, None).is_err());
    }

    #[test]
    fn confirm_state_instead_of_assuming_dbus_success() {
        let before = at("a", 4);
        let effect = |op, now| before.effect(op, &now);
        assert_eq!(effect(Operation::Next, at("b", 0)), Some("track_changed"));
        assert_eq!(effect(Operation::Next, at("a", 0)), None);
        assert_eq!(effect(Operation::Previous, at("a", 0)), Some("restarted"));
        assert_eq!(
            effect(Operation::Previous, at("b", 0)),
            Some("track_changed")
        );
        let mut stopped = at("a", 4);
        stopped.status = "Stopped".into();
        assert_eq!(effect(Operation::Next, stopped), Some("stopped"));
        assert_eq!(effect(Operation::Pause, at("a", 4)), None);
        assert_eq!(
            effect(Operation::Seek(2), at("a", 2)),
            Some("seek_observed")
        );
        assert_eq!(effect(Operation::Seek(2), at("b", 2)), None);
    }

    #[test]
    fn natural_progress_into_seek_target_is_inconclusive() {
        let mut before = at("a", 9);
        before.position += 500_000;
        let mut now = at("a", 10);
        now.sampled_at = before.sampled_at + Duration::from_millis(500);
        assert_eq!(before.effect(Operation::Seek(10), &before), None);
        assert_eq!(before.effect(Operation::Seek(10), &now), None);
        now.sampled_at = before.sampled_at + Duration::from_millis(50);
        assert_eq!(
            before.effect(Operation::Seek(10), &now),
            Some("seek_observed")
        );
    }

    #[test]
    fn two_continuous_tracks() {
        let mut obs = Observation::new(at("a", 0));
        for second in 1..=10 {
            let id = if second < 5 {
                "a"
            } else if second < 10 {
                "b"
            } else {
                "c"
            };
            obs.record(at(id, second % 5), Duration::from_secs(second));
        }
        assert_eq!((obs.complete, obs.transitions, obs.moving), (2, 2, 8));
    }

    #[test]
    fn partial_track_seek_and_stall_do_not_count_as_complete() {
        for seconds in [[2, 3, 4], [0, 1, 4], [0, 0, 4]] {
            let mut obs = Observation::new(at("a", seconds[0]));
            obs.record(at("a", seconds[1]), Duration::from_secs(1));
            obs.record(at("a", seconds[2]), Duration::from_secs(2));
            obs.record(at("b", 0), Duration::from_secs(3));
            assert_eq!(obs.complete, 0);
        }
    }
}
