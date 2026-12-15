# Engineering plan for spotify-gpui

The [product goals](product.md) define the acceptance targets. Phase 0 is approved. See the [feasibility report](phase-0.md) for evidence and open constraints.

## Process and playback

Ship one Rust executable with a native GPUI interface. Keep the window lifecycle separate from playback so closing the window can release graphics resources while music continues. Avoid a permanent daemon and local application server to minimize startup and idle costs.

Keep playback, library, search, Spotify integration, local storage and desktop integration separate inside the process. GPUI reads application state and submits actions. A small playback interface reports current state and available operations so the UI can distinguish standalone playback from remote control. A player that can control another device has not demonstrated standalone playback.

Evaluate native audio and Spotify Connect control independently. Record account compatibility, permitted uses, reliability, playback quality and cost for each candidate. Reject significant account risks. Do not assume access to a standalone stream from Web API authorization. A browser component remains a last resort subject to the full resource budget.

## Sign-in and privacy

Use Spotify's [authorization code flow with PKCE](https://developer.spotify.com/personal/documentation/web-api/concepts/authorization-code-pkce-flow) through the default browser. Store persistent credentials in the desktop keyring. Keep tokens out of SQLite, logs and configuration. Do not bundle a client secret. Evaluate any separate playback authentication independently.

No analytics, application advertising, mandatory telemetry, external crash reporting or application-owned cloud backend. Contact only services needed for requested features. Bound diagnostic logs locally and redact sensitive information.

## Storage and responsiveness

Use SQLite for preferences, keybindings, navigation state and permitted queue state. A single store avoids synchronizing duplicate preferences between a file and Settings. Temporary metadata and its search index must expire together. Store artwork separately in a bounded disk cache. Respect the [Spotify Developer Terms](https://developer.spotify.com/terms) on caching and deletion. Do not build a permanent mirror of the library.

Keep network calls off the UI thread. Deduplicate identical reads, prioritize the current view and cancel obsolete work when possible. Discard late results that would replace a newer view. Respect quotas and server retry guidance. Preserve intentional repeated actions such as queuing the same track twice.

## Memory experiments

These allocations divide the 120 MB active stretch goal. Replace estimates with release-build measurements as each component arrives. Track GPU allocations separately and count required helpers in the full application budget.

| Component | Initial estimate |
| --- | ---: |
| GPUI and rendering | 35 MB |
| Playback and audio buffers | 20 MB |
| Metadata and application state | 15 MB |
| Search | 10 MB |
| Decoded artwork | 25 MB |
| Runtime and other overhead | 15 MB |
| Total | 120 MB |

Virtualize long lists, decode images near their display size and bound memory caches. Check that navigating through many pages and closing the main window release unused resources.

## Milestones

Measure performance and run regression checks at each phase. Initially distribute a native release binary with an icon, desktop entry and launcher integration. Leave AppImage and Flatpak for later. Avoid a background updater.

| Phase | Outcome |
| --- | --- |
| 0 | Establish playback feasibility, account compatibility, permissions and audio quality. |
| 1 | Benchmark GPUI rendering, startup and resource use. |
| 2 | Implement sign-in, library access and temporary caching. |
| 3 | Deliver a functional player and playback controls. |
| 4 | Add search, navigation and customizable keyboard shortcuts. |
| 5 | Add playlists, queue management and Spotify Connect where supported. |
| 6 | Integrate Linux media controls and background playback. |
| 7 | Add the mini player, lyrics where available and secondary features. |
| 8 | Explore themes and refine the interface. |
| 9 | Profile the complete application and package it. |
