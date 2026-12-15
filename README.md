# spotify-gpui

Phase 0 of a keyboard-first Linux music client. The current executable is a terminal probe for playback feasibility. GPUI rendering comes in Phase 1.

Read the [feasibility report](docs/phase-0.md), [product goals](docs/product.md) and [engineering plan](docs/engineering.md).

## Build

Use Rust with Cargo, pkg-config and the libdbus-1 development headers. The desktop probe needs an existing Spotify session on the user's D-Bus. Measurements use Linux procfs and `getconf`.

```sh
cargo build --locked --release
./target/release/spotify-gpui status
./target/release/spotify-gpui watch 30
```

Both commands are passive. Watch samples the player once per second for 1 to 3600 seconds. It counts apparent full tracks from near-start progress through a transition or stop near the end. Seeking, pauses, stalls and slow responses can interrupt the count. This is a transport check. It cannot identify the stream codec or verify audible output.

Use one of `play`, `pause`, `next`, `previous` or `seek 30` in place of `status` to change the running player's real session. Seek uses absolute seconds. These actions can change the queue position and listening history. State confirmation measures when the requested state was observed. A restart of the current track and a stop at a queue boundary are reported separately from track changes. A seek that is indistinguishable from ordinary progress may be inconclusive.

## Optional Connect check

Register a personal Web API app in the [Spotify developer dashboard](https://developer.spotify.com/dashboard) with redirect URI `http://127.0.0.1:43821/callback`. Supply its public client ID for this invocation.

```sh
SPOTIFY_CLIENT_ID=your_public_client_id ./target/release/spotify-gpui connect
```

The command opens the default browser through `xdg-open` for authorization. It requests only `user-read-playback-state`, counts devices and reports playback status. It does not transfer playback. The loopback receiver waits up to three minutes. No client secret is required. This one-shot probe discards tokens on exit.

## Verification

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
```

Automated tests run without a Spotify account. They use local HTTP fixtures and avoid sending commands to a real desktop player.
