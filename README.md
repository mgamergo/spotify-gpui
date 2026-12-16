# spotify-gpui

A personal, keyboard-first Spotify controller for Linux, written in Rust with GPUI. The app renders natively on Wayland and X11. See [measured startup, search speed and memory use](docs/verification.md#performance-sample). It needs a Spotify player to produce audio. The desktop and Connect integrations leave the active device in charge of sound quality and playback when the window closes.

## Start listening

| What you want | How to start |
| --- | --- |
| Control music on this computer | Open spotify-gpui and choose **Open Spotify desktop**. Sign in through the official player if needed. The controller detects it on the session bus. |
| Open a song, album or playlist | Press **Ctrl+K**, paste an `open.spotify.com` link or `spotify:` URI, and press **Enter**. When signed out, the controller can pass the link to Spotify desktop. |
| Browse saved music, search the catalog, edit playlists or control another device | Connect a personal Spotify app in **Settings → Account**. See the [setup steps](#connect-your-library). |
| Try the interface without an account | Run `spotify-gpui --demo` or use the launcher's **Open offline demo** action. The library is fictional. Playback is silent and edits disappear on close. |

**Signed in with no active player?** Select a track. **Where to play** keeps the selection while you choose **Open Spotify desktop**. When your computer appears under Spotify Connect, click **Play here** on that row. You can also pick an available speaker or phone. Press **Esc** to cancel. Click **Choose device** in the top bar or press **Ctrl+D** to browse players without starting a track.

The client ID lets the app access your account and control a Spotify player. Local sound still comes from the official player. Your Linux headphones or speakers are outputs for that player.

Closing or quitting this controller leaves the external player alone. Launching it again focuses its existing window when the desktop allows it. No background updater or permanent service is installed.

## Build and install

Use a current stable Rust toolchain with Cargo, a C compiler, pkg-config, the D-Bus, XCB and xkbcommon development libraries, a Linux graphical session and a working graphics driver. The tested Debian-family build uses `libdbus-1-dev`, `libxcb1-dev`, `libxkbcommon-dev` and `libxkbcommon-x11-dev`. Browser authorization uses `xdg-open`. Saving access between sessions needs a running Secret Service keyring.

```sh
cargo run --locked --release -- --demo
scripts/install.sh
```

The installer builds the optimized `dist` profile and writes three user-owned files. It needs no root privileges.

- `~/.local/bin/spotify-gpui`
- `$XDG_DATA_HOME/applications/spotify-gpui.desktop`
- `$XDG_DATA_HOME/icons/hicolor/scalable/apps/spotify-gpui.svg`

The default data directory is `~/.local/share`. Re-run the installer after updating the source. To uninstall, sign out in Settings and remove those three files. Preferences and cached data live separately in `$XDG_DATA_HOME/spotify-gpui` and `$XDG_CACHE_HOME/spotify-gpui`. The default cache directory is `~/.cache`.

GPU selection is automatic by default. On hybrid machines, `scripts/install.sh --vulkan-icd /absolute/path/to/driver.json` opts the desktop launcher into one Vulkan driver, skips EGL discovery and tunes glibc allocations. Use a trusted, working system driver manifest. If the selected driver cannot open the window, the app retries once with automatic selection. To skip the selected driver, choose **Use automatic GPU selection** in the launcher or run the binary directly. Reinstall without the flag to restore the default launcher.

## Connect your library

1. Create a personal Web API app in the [Spotify developer dashboard](https://developer.spotify.com/dashboard). Add `http://127.0.0.1:43821/callback` as an exact redirect URI. Save the app.
2. Open **Settings → Account**. Paste the app's public client ID, choose **Connect Spotify** and approve access in your browser. Keep the client secret and password out of the controller. An optional `SPOTIFY_CLIENT_ID` environment variable can prefill the field.
3. Start a Spotify player on the computer, phone or speaker you want to hear. **Ctrl+D** lists available devices. **Transfer here** moves the existing session. With a track selected, **Play here** starts that selection on the chosen player.

The app uses [browser authorization with PKCE](https://developer.spotify.com/personal/documentation/web-api/concepts/authorization-code-pkce-flow). The short-lived receiver listens only on IPv4 loopback. The browser step times out after three minutes. The requested permissions cover your profile, saved music, followed artists, recents, playlists, cover uploads and playback controls. Spotify app access, device restrictions and Premium eligibility apply. The controller stores a refresh credential in the desktop keyring. If it cannot save the credential, the current session can still work.

**Sign out** removes the saved credential and clears cached library, artwork and navigation. If the keyring is locked, unlock it and use **Forget sign-in** to retry removal. **Clear cached music and history** also resets pins and the local queue. No audio is downloaded. No analytics or application telemetry is sent.

## Check where music is playing

Press **Ctrl+D** to see the Linux default output and the active Spotify Connect player. Use **Refresh devices** after connecting headphones or changing players.

- If Spotify desktop is using the laptop speakers while Linux has selected headphones, choose **Use Linux default**. This moves the identified Spotify desktop stream and checks the new output. It leaves the default device and other apps alone.
- If there is no local Spotify stream, check the active player. For a browser, use its audio controls or the desktop sound mixer. For a phone or speaker, use **Transfer here** on the computer's entry to listen locally.
- Local output inspection needs `pactl` with JSON support, `timeout` and a local PulseAudio or PipeWire Pulse server. When the stream is ambiguous or the tools are missing, use Linux sound settings.

`spotify-gpui audio-status` prints the default output, detected Spotify desktop route and available Connect controls. It can use your saved keyring session to check playback. It never starts, skips or transfers music. Device names can be personal, so review the output before sharing it.

In signed-in playback, opening a track in a playlist or album uses that collection. For a single selection from Recently Played, Liked Songs or search, the app starts at the chosen track in its source album when available. This gives **Next** a playback context while preserving Spotify's shuffle setting. Tracks without an album may have no following song. An explicit custom queue or filtered list plays only its requested entries.

**Previous** requests a previous track when the player allows it. When a skip back is unavailable but the current track is seekable, the in-app control changes to **Restart track**. If the item, device or permissions changed since the last update, check the current player and try again.

## Use the keyboard

Press **Ctrl+Shift+P** and type part of a command, such as `themes`, `shortcuts` or `diagnostics`. Open **Settings → Shortcuts** to replace a binding, add an alternate key, remove a binding or restore defaults. Conflicts are reported before changes are saved. Only the desktop's media keys for play/pause, previous and next are intended to be global.

| Default | Action |
| --- | --- |
| Ctrl+K | Search locally, then on Spotify. Use `@artist`, `#playlist`, `liked: query` or `>command`. |
| Space · Ctrl+← or → · ← or → | Play or pause · previous or next · seek ten seconds |
| Ctrl+↑ or ↓ · M · Ctrl+L | Adjust volume · mute · toggle like |
| Alt+← or → · Alt+1 through 7 | Navigate history · Home, Liked Songs, albums, playlists, recent, artists, Discover |
| J or K · Enter · / | Navigate rows · play or open · filter the current list |
| Ctrl+Q · Alt+Q | Show the queue panel · edit the local queue |
| Shift+Enter · Ctrl+Enter | Append to the local queue · put first in the local queue |
| Ctrl+N · Ctrl+Shift+A | Create a playlist · add selected tracks to a playlist |
| Ctrl+A · Alt+↑ or ↓ · Delete · Ctrl+Z | Select all · reorder · remove · undo when supported |
| Shift+F10 · F5 · Ctrl+End | Selection actions · refresh · load more |
| Ctrl+B · Ctrl+M · Ctrl+Y · Ctrl+D | Toggle the library · mini player · lyrics panel · playback devices |
| Ctrl+, · Esc · Ctrl+W | Settings · dismiss or go back · close window |

Click to select a track, double-click to play, and use Ctrl-click or Shift-click for multiple tracks. Drag a track onto your playlist in the sidebar. Drag rows to reorder within a complete, unfiltered playlist you own or in the local queue. Sorting changes only the view. Spotify removes all copies of a selected track. The app warns about additional copies and checks the playlist again before submitting a removal. If another app changed it, press **F5** and review the selection again. New playlists start private. Removing a playlist from your library requires confirmation. This does not guarantee deletion from Spotify.

**Local queue** is a play order you can edit, undo, shuffle once or save as a playlist. Playing a custom order replaces the current playback context on a controllable Connect device. It accepts up to 100 tracks. **Spotify queue** shows upcoming music reported by the player. A track menu can append to Spotify's queue on the displayed device. If Spotify does not supply a device ID, refresh playback and choose a controllable device. Editing the local queue never clears the device queue. See the [playback glossary](GLOSSARY.md).

The four themes are Grove, Iris, Ember and Paper. Try `spotify-gpui --demo paper` to preview a theme in isolation. The demo song **Low Water** includes original timed lyrics. For real songs, the panel links to Spotify and can open your own plain UTF-8 text up to 64 KiB. It does not fetch or synchronize third-party lyrics.

## Optional Connect check

```sh
SPOTIFY_CLIENT_ID=your_public_client_id spotify-gpui connect
```

This separate one-shot CLI probe requests only playback-state read access, reports device counts and discards tokens on exit. It cannot transfer playback.

For Spotify desktop, `spotify-gpui status` and `spotify-gpui watch 30` are passive. Watch samples once per second for 1–3600 seconds and reports timeline progress and process usage. The CLI commands `play`, `pause`, `next`, `previous` and `seek 30` affect the real session. CLI seek uses absolute seconds. State confirmation measures what the desktop player reports. See the [playback feasibility report](docs/phase-0.md).

## Verify

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --profile dist
scripts/benchmark.py --cached-tracks 32000
```

Tests use loopback HTTP fixtures and a private `dbus-run-session`. The Python benchmark opens temporary native windows on the current display and runs without a Spotify account. See [measurements and test limits](docs/verification.md), [architecture](docs/engineering.md) and [product goals](docs/product.md).

This is a personal project. Review [Spotify’s developer policy](https://developer.spotify.com/personal/documentation/policy), app access and licensing before public distribution. The text input adapts the GPUI example released under [Apache 2.0](licenses/GPUI-APACHE-2.0.txt). The [fictional artwork notes](assets/demo/README.md) document the demo assets.
