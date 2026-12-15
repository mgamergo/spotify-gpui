# Phase 0 playback feasibility

**Decision.** Use the existing desktop player's MPRIS interface for early integration work. It gives the UI real playback state and transport controls, but requires the external player. The combined process cost misses both memory budgets. Keep the playback boundary replaceable and continue with official Connect control where available. Standalone Spotify playback and lossless source quality remain unverified.

## Findings

| Acceptance check | Evidence | Result |
| --- | --- | --- |
| Authenticate through an acceptable integration | Existing signed-in official desktop session controlled over the local session bus. The prototype did not handle account credentials. | Desktop worked. Fresh Web API sign-in remains untested. |
| Play a complete track | A 262-second observation started at 424 ms of a 255,413 ms track. The monitor counted 261 advancing intervals and one natural track change. | One apparent full track, based on the player timeline. |
| Play consecutive tracks | The second track progressed to 6,549 ms at the end of the observation. | One natural transition confirmed. Longer reliability and gapless playback are unproven. |
| Pause, resume, seek, next and previous | Each was confirmed against desktop state. Responses appeared in about 101–107 ms with 100 ms polling. | Passed for the tested session. Timing reflects polling, not time to audible sound. |
| Source quality | The local stream reported stereo float PCM at 44.1 kHz. Audio was routed to a muted virtual sink for testing. | No assertion about source codec, bitrate, losslessness or audible quality. |
| Standalone music | Official desktop playback requires another process. The other candidate integrations have the constraints below. | No acceptable standalone path established. |
| Spotify Connect | Implemented browser PKCE, token exchange, device counts and playback-state inspection. Tested on loopback with fixtures, including no active session. | No registered client ID was configured. Live user consent, device discovery and transfer remain unverified. The probe requests read access only. |
| CPU and memory | Release executable plus the dedicated desktop player process group. | See measurements below. |
| Risk | Reviewed the SDK, Web API, native library and platform policy. | No personal credentials or account session were given to an unofficial library. |

The live test used the official app's authenticated session. The test restored the original track to within one millisecond of its prior paused position. Spotify may still retain playback history. The test measured timeline progress and observed an active local output stream. It did not record audio.

## Measured resource cost

| Sample | Probe PSS | Desktop PSS | Combined PSS | Probe CPU | Desktop CPU |
| --- | ---: | ---: | ---: | ---: | ---: |
| Playing, 30 seconds | 1.76 MB | 1,179.81 MB | 1,181.58 MB | 0.10% | 33.80% |
| Paused, 20 seconds | 1.85 MB | 1,083.73 MB | 1,085.58 MB | 0.15% | 25.06% |

These are individual test windows with the desktop client open. PSS is proportional set size from Linux procfs, measured at the end of each window in decimal MB. Shared pages are divided among processes. Each sample includes ten desktop processes in the dedicated application scope. Totals use unrounded inputs. GPU allocations are outside this measurement. CPU is the change in process ticks over the window, with one logical CPU at 100%. The longer playback window had process churn, so its CPU figure was discarded.

The 200 MB active budget and 100 MB idle budget cover the whole local player. The desktop fallback exceeded both. The probe's small footprint does not predict a full GPUI application's footprint. Measure that independently in Phase 1.

## Playback options

- **Linux MPRIS.** The [player interface](https://specifications.freedesktop.org/mpris/latest/Player_Interface.html) provides transport controls. Our probe attaches to the running desktop player and never starts it implicitly. An external player owns playback. A UI using this backend should avoid registering a duplicate global media session.
- **Official Web API.** [Playback control](https://developer.spotify.com/personal/documentation/web-api/reference/start-a-users-playback) targets an existing playback device. The [device list](https://developer.spotify.com/personal/documentation/web-api/reference/get-a-users-available-devices) and [current playback](https://developer.spotify.com/personal/documentation/web-api/reference/get-information-about-the-users-current-playback) provide a separate read-only feasibility check. See [setup](../README.md#optional-connect-check). A phone or speaker can offload playback but would not provide standalone laptop audio.
- **Web Playback SDK.** Spotify's [browser SDK](https://developer.spotify.com/personal/documentation/web-playback-sdk) creates a browser-based Connect device. We deferred this path given the preference for native playback and the need to account for browser costs. It was not benchmarked.
- **Embedded SDK.** Spotify's [hardware integration program](https://developer.spotify.com/partner/documentation/commercial-hardware) targets certified hardware partners and accepts applications from organizations. It does not establish a route for an individual Linux desktop project.
- **librespot.** The [upstream README](https://github.com/librespot-org/librespot) reports account-dependent playback failures and warns of terms risks. The [bitrate configuration](https://github.com/librespot-org/librespot/blob/dev/playback/src/config.rs) tops out at 320 kbps and the [player's format selection](https://github.com/librespot-org/librespot/blob/dev/playback/src/player.rs) does not establish a lossless path. Source review cannot determine whether a specific account will work. No live sign-in was attempted.

[Spotify's developer policy](https://developer.spotify.com/personal/documentation/policy) restricts replication of its core experience without prior written permission. A personal project still needs to respect platform terms. Keep further integrations focused on independent functionality and review permissions before building or distributing a replacement client.

## Verification boundary

The live session preceded the final refinements to command confirmation. Automated tests cover seek offsets, timing, duplicate and unrelated OAuth callbacks, PKCE, browser failure, device summaries, command-line validation and simulated queue boundaries. An isolated D-Bus exercise also checked play, pause, seek, skip, restart and stop responses without accessing the live account. These tests do not replace a live OAuth session.
