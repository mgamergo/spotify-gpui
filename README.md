# spotify-gpui

A fast, keyboard-first Spotify controller for Linux, written in Rust with [GPUI](https://www.gpui.rs/).

It renders natively on Wayland and X11, launches in under 100 ms, and idles at almost no CPU. You can browse your library, search the catalog, edit playlists and control playback without leaving the keyboard.

> **Note:** spotify-gpui is a controller, not a standalone player. Audio comes from the official Spotify desktop app or another Spotify Connect device, such as a phone or speaker.

## Features

- **Fast native UI.** GPU-rendered with GPUI and a local SQLite cache of your library.
- **Keyboard first.** A command palette, rebindable shortcuts, vim-style row navigation and global media keys.
- **Your library.** Liked Songs, albums, artists, playlists, Recently Played and Discover.
- **Instant search.** Searches your cached library locally, then Spotify. Supports `@artist`, `#playlist`, `liked:` and `>command` prefixes.
- **Playlist editing.** Create playlists, add tracks, reorder by drag or keyboard, remove tracks and undo.
- **Queues.** An editable local queue that you can shuffle or save as a playlist, plus Spotify's own queue.
- **Device control.** Choose a Spotify Connect device, transfer playback and send Spotify desktop's audio to the Linux default output.
- **Desktop integration.** MPRIS, a tray icon, single-instance focus, a mini player and Niri support.
- **Themes.** Grove, Iris, Ember and Paper.
- **Offline demo.** Try the full interface with a fictional library and no account.

## Performance

These figures come from the optimized `dist` build on a 165 Hz display, using generated music data.

| Metric | Result | Target |
| --- | ---: | ---: |
| First launch, cold caches | 107.93 ms | < 300 ms |
| Warm launch, empty profile (median of 9) | 58.42 ms | < 100 ms |
| Warm launch, 32,000 cached tracks (median / slowest) | 70.78 / 97.85 ms | < 100 ms |
| Page change to next frame (median / p95) | 6.08 / 12.20 ms | < 16 ms |
| Search across 100,000 tracks (median / p95) | 5.12 / 11.04 ms | < 20 ms |
| Scrolling, 300 frames | 158.3 FPS | ≥ 144 FPS |
| Idle memory (PSS), empty / 32,000 tracks | 70.42 / 94.58 MB | < 100 MB |
| Memory after scrolling 100,000 rows | 135.81 MB | < 200 MB |
| Idle CPU over 30 s | 0.033% of one core | < 0.5% |
| CPU during playback updates | 0.67% of one core | — |

Memory is the controller process alone. The official Spotify desktop player uses about 1.1 GB on its own.

Run the benchmark yourself:

```sh
cargo build --locked --profile dist
scripts/benchmark.py --runs 9 --idle-seconds 30 --cached-tracks 32000
```

## Install

You need a stable Rust toolchain, a C compiler, `pkg-config`, and the D-Bus, XCB and xkbcommon development libraries. On Debian or Ubuntu:

```sh
sudo apt install build-essential pkg-config libdbus-1-dev libxcb1-dev libxkbcommon-dev libxkbcommon-x11-dev
```

Try the demo, then install:

```sh
cargo run --locked --release -- --demo
scripts/install.sh
```

The installer builds an optimized binary and adds three files to your home directory. It doesn't need root:

- `~/.local/bin/spotify-gpui`
- `~/.local/share/applications/spotify-gpui.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/spotify-gpui.svg`

To uninstall, sign out in **Settings**, then delete those files.

On hybrid-GPU machines, `scripts/install.sh --vulkan-icd /path/to/driver.json` pins the launcher to one Vulkan driver.

## Connect your Spotify account

1. Create an app in the [Spotify developer dashboard](https://developer.spotify.com/dashboard). Add `http://127.0.0.1:43821/callback` as a redirect URI.
2. In spotify-gpui, open **Settings → Account**, paste the app's client ID and choose **Connect Spotify**.
3. Start a Spotify player. Press **Ctrl+D** to pick a device, or choose **Open Spotify desktop** to play on this computer.

Sign-in uses PKCE, so no client secret is needed. The refresh token is stored in your desktop keyring. The app sends no analytics.

Playback control requires Spotify Premium.

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| Ctrl+K | Search |
| Ctrl+Shift+P | Command palette |
| Space | Play or pause |
| Ctrl+← / → | Previous or next track |
| ← / → | Seek 10 seconds |
| Ctrl+↑ / ↓ · M | Volume · mute |
| Ctrl+L | Like or unlike |
| Alt+1 … 7 | Home, Liked Songs, albums, playlists, recent, artists, Discover |
| J / K · Enter | Move through rows · play or open |
| / | Filter the current list |
| Ctrl+Q · Alt+Q | Queue panel · edit the local queue |
| Ctrl+N | New playlist |
| Ctrl+D | Playback devices |
| Ctrl+B · Ctrl+M · Ctrl+Y | Library sidebar · mini player · lyrics |
| Ctrl+, | Settings |

You can change any binding in **Settings → Shortcuts**.

## Command line

```sh
spotify-gpui --demo [theme]   # offline demo with fictional data
spotify-gpui status           # current Spotify desktop playback
spotify-gpui watch 30         # sample playback and process use for 30 s
spotify-gpui play | pause | next | previous | seek 30
spotify-gpui audio-status     # Linux output and Spotify Connect state
```

## Project layout

| Path | Contents |
| --- | --- |
| `src/api` | Spotify Web API client, PKCE sign-in and response parsing |
| `src/ui` | GPUI views, keyboard handling, playlists and queue editing |
| `src/connect.rs`, `src/player.rs` | Spotify Connect and MPRIS playback control |
| `src/audio.rs` | PipeWire and PulseAudio output routing |
| `src/storage.rs` | SQLite library cache |
| `src/shell` | Tray, media keys and Niri integration |
| `docs/` | Product goals and architecture notes |

## License notes

This is a personal project and isn't affiliated with Spotify. Read [Spotify's developer policy](https://developer.spotify.com/personal/documentation/policy) before you distribute it. The text input is adapted from a GPUI example under [Apache 2.0](licenses/GPUI-APACHE-2.0.txt).
