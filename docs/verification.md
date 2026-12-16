# Linux release verification

This is a personal Linux controller build. The [Phase 0 investigation](phase-0.md) verified full-track timeline progress using Spotify desktop. Verification covers both a real signed-in Spotify session and fictional data on private test services. Only the live checks can confirm what the service and official player actually do with a request.

## Results by milestone

| Phase | Evidence | Remaining constraint |
| --- | --- | --- |
| 0 · Playback | The official desktop session advanced through a full track and into the next one. Transport commands changed the expected state. | No approved standalone audio source or verified lossless path. |
| 1 · GPUI | Native rendering, list virtualization and release benchmarks on a 165 Hz Wayland session. | No measurement of physical display scanout. |
| 2 · Accounts and caching | The fixture verified PKCE, sign-in, renewal, keyring rotation and deletion. Automated tests covered callback cancellation, pagination, membership checks, cache expiry and writer shutdown. | The live test reused an approved account in the desktop keyring. The fresh browser consent and sign-out paths used the fixture. |
| 3 · Playback controls | The native window sent play/pause, seek, volume, next, previous, shuffle, repeat and track URI commands to an isolated player. A stub launcher received the validated URI with the player closed. | Quality, output, playback continuity, autoplay and audio effects remain under the external player's control. |
| 4 · Navigation | Search replaced an earlier query with Ctrl+K. The palette opened settings tabs. The list and shortcut tests covered Unicode, alternative keys, conflict handling and cached views. | Catalog content varies with account and app access. |
| 5 · Playlists and queues | Local demo edits and fixtures checked private creation, ordered chunks, duplicate tracks, reordering with a snapshot ID, removal, reinsertion, explicit transfer and custom play order. | The live run excluded playlist mutations, cover upload and transfers to a second physical player. |
| 6 · Linux integration | Private session-bus tests verified single-instance activation, tray commands, media changes and conditional MPRIS registration. Closing the window left the fake player running. | The compositor decides whether to focus or float a window. Window tests used Xwayland and a private X11 display. A separate GNOME session remains untested. |
| 7 · Secondary features | Niri mini-player entry, return to the previous tile width, timed demo lyrics and lyric position tests. | Spotify lyrics are accessed in the official player. There is no external synchronized feed. |
| 8 · Appearance | Grove, Iris, Ember and Paper rendered in native windows, including narrow layouts. A nested compositor exercised fractional scaling. | The nested test does not substitute for a mixed-monitor session. |
| 9 · Packaging | Staged install under a path with spaces, desktop entry validation, actual launcher activation, duplicate launch, restored navigation and automatic recovery after an incompatible graphics selection. | User-local native packaging only. |

## Signed-in playback check

The installed Linux build used an empty temporary cache, an isolated X11 display and the existing desktop keyring. The account, Spotify Web API and official desktop player were real. The main desktop window and library database stayed separate. The test launcher passed a private display and audio environment to the official player.

- With Spotify desktop closed, the app loaded Recently Played, Liked Songs, albums, artists and playlists. Selecting a recent track opened **Where to play**. Opening Spotify desktop refreshed the available devices. The track started after selecting **Play here** for the test computer.
- Keyboard navigation opened a saved album, a followed artist and an owned playlist. The API returned their contents. Discover loaded and search found the selected song.
- A desktop URI request switched songs with shuffle enabled. A single-song Web API request left no next track. A URI list could start on a different song. A [collection with a track offset](https://developer.spotify.com/personal/documentation/web-api/reference/start-a-users-playback) kept the requested song and let Next and Previous move through the album.
- Verification compared the requested song with the official player's reported track ID, title, artist and duration. The playback position advanced, stopped on pause and advanced again after resume. Both ten-second seeks worked. Next changed the track ID and Previous returned to the original track. A separate run used a temporary custom shortcut to play a one-song local queue. Spotify denied skipping back and allowed seeking. Ctrl+Left restarted the same track after more than nine seconds. Both runs ended paused.
- An early check observed a live stream on the selected Bluetooth headphones. Subsequent checks used a private PipeWire server with silent outputs so the real player could run without affecting system audio. **Use Linux default** moved the real Spotify stream between those test outputs. The controller and PipeWire agreed on its new route. This confirms the software route. It cannot establish what a listener heard or the source quality.
- The live check did not write library data, change playlists, transfer playback to another physical device or sign the account out. Playing a song can update Recently Played.

## Isolated account test

A temporary release build used loopback addresses in place of the Spotify authorization, token and Web API hosts. It used a fresh home directory, private D-Bus session, disposable GNOME Keyring and isolated Xwayland display. A test launcher followed the authorization redirect. The local service checked the PKCE challenge against the token request. The production binary uses Spotify HTTPS endpoints.

The native Settings window connected a fictional account. The test observed one initial playback read and no implicit transfer or playback command. It exercised play, pause, like, undo, playlist reordering, removal of one entry, reinsertion and search. A second launch used the saved refresh credential, accepted a replacement and restored navigation. Sign-out removed both the keyring entry and cached account data. A third launch made no account request. The test checked the temporary SQLite file for the generated credentials and found none.

The forced Vulkan driver could not create a surface on the Xwayland test display. The process restored automatic graphics selection, retried once and opened the window. The Wayland tests used the selected Vulkan driver directly.

## Transport and Linux output checks

- The isolated native window checked delayed desktop discovery, cancelling or replacing a selection, a competing player becoming active, restricted devices and explicit starts on an inactive player. An old player reporting the same song triggered one more read. The next pause went to the chosen device. A delayed transfer acknowledgment left a newer selection and a reopened player list intact.
- A loopback HTTP server reproduced the missing length header on Next. With the fix, empty Connect writes sent exactly one zero length and retained the displayed device ID. The native window sent one request each for Next, Previous, restart, resume and pause. Disallowing both previous and seek prevented a write.
- The test server replaced the item, changed the player and changed each permission between the last poll and a restart. Each case stopped before the seek. A separate run rejected the seek with HTTP 401 and advanced playback during token renewal. The window fetched the new state and waited for another action. The next press sent a real Previous command to the fixture.
- The desktop fixture accepted a restart at position zero only for the expected track. With the previous-track capability disabled, an external MPRIS Previous call left playback alone.
- An isolated PipeWire server had two virtual outputs and two silent streams. Both streams started on speakers with headphones selected as the default. The installed controller moved the Spotify desktop fixture to headphones and left the browser fixture on speakers. Changing the stream or default before clicking invalidated the action. Changing `PULSE_SERVER` did not override the local socket.

These isolated checks cover request formatting, unavailable operations and races that would be disruptive to force on a personal session.

With the compiler stopped, the updated installed binary ran on a private 1280 × 820 headless Wayland display using hardware Vulkan and a simulated MPRIS player. Across separate 30-second samples, the controller averaged 0.033% of one CPU core paused and 0.400% during simulated playback. The corresponding PSS readings were 63.23 and 63.43 MB. The compositor logged a DRM file descriptor warning during the run, but the captured frame showed playback progress advancing. This sample excludes the external player, audio decoding and library synchronization.

## Performance sample

The installed `dist` binary ran with one integrated Vulkan driver on a 165 Hz display. The launch tests used a temporary profile without a session bus or keyring. The scrolling and search workload used generated music. None of the benchmark runs accessed a Spotify account. Numbers can vary with power policy, GPU selection, window size and other workloads.

| Metric | Result | Target |
| --- | ---: | ---: |
| First launch with fresh application and shader caches | 107.93 ms | < 300 ms |
| Warm launch, empty profile, median of 9 | 58.42 ms | < 100 ms |
| Warm launch with 32,000 cached tracks, median / slowest of 9 | 70.78 / 97.85 ms | < 100 ms |
| Cached page change through next frame callback, median / p95 | 6.08 / 12.20 ms | < 16 ms |
| Search across 100,000 tracks, median / p95 | 5.12 / 11.04 ms | < 20 ms |
| Scrolling, 300 frames | 158.3 FPS | ≥ 144 FPS |
| Scrolling callback interval, median / p95 | 6.07 / 8.17 ms | 6.94 ms per frame at 144 Hz |
| Idle controller PSS, empty / 32,000 cached tracks | 70.42 / 94.58 MB | < 100 MB |
| Idle CPU over 30 seconds, empty / populated | 0.033% / < 0.033% of one core | < 0.5% |
| Controller PSS after scrolling 100,000 rows | 135.81 MB | < 200 MB |
| Driver-reported graphics allocations | 217.0 MB | Tracked separately |

The operating system's file cache was left intact. First launch measures an empty profile, without rebooting. Launch spans process creation through the first GPUI frame callback. The populated test restored Liked Songs and built the index before the first frame. Its two cache entries held 9,696,002 serialized bytes with no artwork downloads. The CPU counter recorded zero ticks during the populated idle interval. One tick over this interval represents approximately 0.033% of a core.

Navigation spans the state change through the following frame callback for 60 switches among albums, recent music and the synthetic library. The benchmark times five repetitions of seven exact, fuzzy, numeric and missing searches. It scrolls three rows per frame. The average exceeded the 144 FPS goal, though individual frame intervals exceeded the 6.94 ms budget. The fractional-scale run reported a 1.10 scale factor and 164.7 FPS in a nested compositor. Neither run measures key-to-photon latency.

A separate run with the installed controller and a simulated MPRIS player used a temporary profile and a private session bus. Over two 30-second intervals, the controller used 72.98 MB PSS and 0.033% CPU while paused, then 73.42 MB and 0.667% with the playback indicator and progress updates running. These values cover the GPUI process alone. The fixture did not decode audio.

PSS divides shared memory among processes and uses decimal MB. The Diagnostics tab shows current and peak RSS, which count shared pages differently. GPU memory uses DRM counters where available. Allocations may include shared system memory and should be interpreted separately from PSS.

**The complete local listening setup misses the memory budgets.** The [official desktop player measurement](phase-0.md#measured-resource-cost) alone was about 1,084 MB paused and 1,180 MB playing. That experiment used an earlier CLI build. The runs are separate, so their PSS figures are not a simultaneous measurement. A remote Connect device can play the music elsewhere. The controller owns no audio process to measure after closing its window.

## Repeat the tests

```sh
cargo fmt --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --release
cargo build --locked --profile dist
scripts/benchmark.py --runs 9 --idle-seconds 30 --cached-tracks 32000
```

Add `--vulkan-icd /absolute/path/to/driver.json` to apply the single-driver profile. The optional `--cached-tracks` workload writes fictional metadata into a temporary database, then repeats the warm launches and idle sample. It accepts up to 40,000 generated tracks within the cache budget. Run `target/dist/spotify-gpui --benchmark` for just the synthetic UI, search, navigation and scrolling workload. Keep the window visible and leave it untouched until it closes. Use **Settings → Diagnostics** to sample a running controller for two seconds.

## Live acceptance checks

Use an already approved Spotify account or follow the [account setup instructions](../README.md#connect-your-library). Run the installed binary after fully closing older copies. Check the output before playing anything. Keep tests that change library data on a separate disposable account or fixture.

Start with the official player closed and no active Connect session. Confirm that `audio-status` reports that state, choose a recent song, open Spotify desktop from the playback chooser and select the computer. Check the actual track, position and audio output. Repeat with shuffle enabled and confirm that Next and Previous change the track as expected. An HTTP success status alone does not verify playback.

For broader coverage, start with a known, paused session and a disposable private playlist.

1. Confirm the selected player, current track and progress appear without a transfer. Reopen the controller to verify keyring restoration.
2. Compare saved music, search and the next page of an owned playlist with Spotify. Disconnect the network and confirm cached browsing and disabled edits.
3. Test playback controls on a chosen device. Transfer to a second device explicitly and check for duplicate desktop media sessions.
4. Verify a like and undo, a duplicate warning, a reorder, removal and restoration of a unique track, and optional JPEG cover upload in the disposable playlist.
5. Close the controller during playback. Confirm the external player continues. Sign out and check that cached personal pages disappear after restarting.

Review Spotify's [current personal app restrictions](https://developer.spotify.com/personal/documentation/web-api/references/changes/december-2026) if the service denies an operation. Never put a password, client secret, authorization code or refresh token in a bug report.
