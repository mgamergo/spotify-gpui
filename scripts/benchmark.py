#!/usr/bin/env python3
"""Profile a locally built client on the current display without an account or a player."""

import argparse
import os
from pathlib import Path
import select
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
    args = parser.parse_args()
    if args.runs < 1 or args.idle_seconds < 0:
        parser.error("Use at least one warm launch and a non-negative idle interval")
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
        env.pop("SPOTIFY_GPUI_TIMING")
        subprocess.run([*command, "--benchmark"], env=env, check=True, timeout=45)


if __name__ == "__main__":
    main()
