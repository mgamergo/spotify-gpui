#!/usr/bin/env python3
"""Profile a locally built client on the current display without an account or a player."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import select
import sqlite3
import statistics
import subprocess
import tempfile
import time


def usage(pid):
    proc = Path("/proc") / str(pid)
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    ticks = int(fields[11]) + int(fields[12])
    maps = (proc / "smaps_rollup").read_text().splitlines()
    pss = next(int(line.split()[1]) for line in maps if line.startswith("Pss:"))
    return ticks, pss * 1024 / 1e6


def populate(root, tracks):
    """Seed only the disposable profile created by the first launch."""
    path = (Path(root) / "data/spotify-gpui/client.sqlite3").resolve(strict=True)
    if not path.is_relative_to(Path(root).resolve()):
        raise RuntimeError("Database must be inside the temporary benchmark profile")

    def encode(value):
        return json.dumps(value, separators=(",", ":")).encode()

    def song(n):
        return dict(uri=f"spotify:track:{n:022d}", kind="track", title=f"Northern Lights {n:05d}",
                    artist=f"Ensemble {n % 789:03d}", album=f"Session {n // 12:05d}",
                    artist_uri=f"spotify:artist:{n % 789:022d}", album_uri=f"spotify:album:{n // 12:022d}",
                    image="", duration=159000 + (n % 124) * 1000, owner="", description="")

    now = int(time.time())
    size = 0
    with closing(sqlite3.connect(path.as_uri() + "?mode=rw", uri=True)) as db, db:
        for start in range(0, tracks, 18000):
            page = "Liked" if not start else {"Open": f"spotify:playlist:{start:022d}"}
            data = encode([song(i) for i in range(start, min(start + 18000, tracks))])
            size += len(data)
            db.execute("INSERT INTO cache(key,updated,data) VALUES (?,?,?)",
                       (json.dumps(page), now, data))
        db.execute("INSERT OR REPLACE INTO cache(key,updated,data) VALUES ('session',?,?)",
                   (now, encode({"page": "Liked"})))
    print(f"cached_tracks={tracks} serialized_page_bytes={size}", flush=True)


def launch(command, env, idle):
    start = time.perf_counter()
    with subprocess.Popen([*command, "ui"], stdout=subprocess.PIPE, env=env) as app:
        try:
            if not select.select([app.stdout], [], [], 15)[0]:
                raise TimeoutError("No frame received within 15 seconds")
            line = app.stdout.readline().decode().strip()
            wall = (time.perf_counter() - start) * 1000
            key, _, value = line.partition("=")
            if key != "first_frame_callback_us" or not value.isdecimal():
                raise RuntimeError(f"Expected first frame timing, received {line!r}")
            print(f"launch_ms={wall:.2f} app_callback_ms={int(value)/1000:.2f}", flush=True)
            if idle:
                time.sleep(1.5)
                before, _ = usage(app.pid)
                start = time.perf_counter()
                time.sleep(idle)
                after, mb = usage(app.pid)
                dt = time.perf_counter() - start
                cpu = (after - before) * 100 / os.sysconf("SC_CLK_TCK") / dt
                print(f"idle_pss_mb={mb:.2f} idle_cpu_pct={cpu:.3f} idle_seconds={dt:.1f}", flush=True)
            return wall
        finally:
            app.terminate()
            try:
                app.wait(timeout=3)
            except subprocess.TimeoutExpired:
                app.kill()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=Path, default=Path("target/dist/spotify-gpui"))
    parser.add_argument("--vulkan-icd", type=Path)
    parser.add_argument("--runs", type=int, default=5, help="Warm launches after the first run")
    parser.add_argument("--idle-seconds", type=int, default=30)
    parser.add_argument("--cached-tracks", type=int, default=0,
                        help="Repeat warm launches with 1 to 40000 generated tracks in SQLite")
    args = parser.parse_args()
    if args.runs < 1 or args.idle_seconds < 0:
        parser.error("Use at least one warm launch and a non-negative idle interval")
    if not 0 <= args.cached_tracks <= 40000:
        parser.error("Use 0 to 40000 generated tracks to stay inside the metadata cache budget")
    command = [str(args.binary.resolve(strict=True))]
    if args.vulkan_icd:
        command.extend(["--vulkan-icd", str(args.vulkan_icd.resolve(strict=True))])
    with tempfile.TemporaryDirectory(prefix="spotify-gpui-benchmark-") as root:
        # First run has fresh data and shader caches. Keep both for warm launches.
        env = dict(os.environ, XDG_DATA_HOME=root + "/data", XDG_CACHE_HOME=root + "/cache",
                   DBUS_SESSION_BUS_ADDRESS="unix:path=/dev/null", SPOTIFY_GPUI_TIMING="1")
        env.pop("SPOTIFY_CLIENT_ID", None)
        first = launch(command, env, 0)
        warm = [launch(command, env, args.idle_seconds if i == args.runs - 1 else 0)
                for i in range(args.runs)]
        print(f"first_launch_ms={first:.2f} warm_launch_median_ms={statistics.median(warm):.2f}", flush=True)
        if args.cached_tracks:
            populate(root, args.cached_tracks)
            cached = [launch(command, env, args.idle_seconds if i == args.runs - 1 else 0)
                      for i in range(args.runs)]
            print(f"cached_launch_median_ms={statistics.median(cached):.2f} "
                  f"cached_launch_max_ms={max(cached):.2f}", flush=True)
        env.pop("SPOTIFY_GPUI_TIMING")
        subprocess.run([*command, "--benchmark"], env=env, check=True, timeout=45)


if __name__ == "__main__":
    main()
