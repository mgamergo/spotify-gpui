# spotify-gpui

Keep this working name through prototyping. See the [engineering plan](engineering.md) for the architecture, privacy requirements and development sequence.

Build a personal daily driver for one Premium listener on Linux. Windows, Spotify Free and multi-account support are outside the current scope. Consider open-sourcing the project if it succeeds. Public distribution depends on Spotify access and permissions. No monetization is planned.

The main frustrations are high memory use, slow navigation, inflexible shortcuts and clutter from recommendations. When priorities conflict, favor reliable listening, instant interaction, standalone native playback, low resource use, audio quality, feature coverage and visual polish, in that order.

## Listening

Prefer standalone native playback. Target lossless audio wherever supported. Reliable native playback at 320 kbps is acceptable while lossless is investigated. Distinguish the source stream from what reaches the listening device. A separate official player is an acceptable fallback.

The first engineering milestone after design approval is a minimal Rust playback prototype. Verify full-track playback, reliability, controls, quality, startup latency and resource use. Review integration permissions and risks before using the account. Exclude approaches that present significant suspension risk. Consider a browser component only if the complete application meets the performance targets. No playback backend has been chosen.

The first release focuses on music. Desired features include playback, search, albums, artists, playlists, Liked Songs, queue management, Spotify Connect, lyrics and system media controls. Availability depends on the playback and data integrations.

Defer podcasts, audiobooks, videos, social activity, Jam, Canvas, AI DJ, Wrapped and offline audio downloads.

### Session and queue

On launch, show the active Spotify Connect device, track, position and available queue without disrupting playback. Require an explicit action to transfer playback. A newer Spotify session takes precedence over local state. Otherwise restore the previous track, position and queue paused where possible.

Aim for Play Next, add to queue, multi-select, drag to reorder, removal, clearing manually queued tracks, undo, saving a queue as a playlist and playback history. Enable each action only where the player supports it. Preserve the distinction between manually queued tracks and upcoming tracks from the playback context.

Where order is controllable, offer a shuffle mode that plays through the whole list before repeating. Keep standard Spotify shuffle available separately. Stop at the end of the listening context by default. Recommendation-based autoplay is opt-in where controllable.

### Sound

Request the highest supported quality, including lossless when available. Prefer gapless playback. Leave normalization, crossfade and equalization off by default. Follow the system output, remember application volume and pause local playback when headphones disconnect. Expose only controls the integration supports and permits.

### Playlists and lyrics

Support playlist creation, renaming, deletion, duplication, description and artwork edits, adding multiple tracks, dragging between playlists, reordering and duplicate detection where possible. Search, sort and filter within large playlists without rewriting their saved order.

Lyrics are secondary to playback and depend on a permitted source. Aim for synchronized scrolling, click-to-seek, fullscreen and sidebar views, adjustable type and a fallback to plain lyrics.

## Interaction

Keep navigation and playback controls familiar to Spotify desktop users. Use a compact layout with restrained motion and no promotional clutter. Support keyboard-first use, a command palette and full mouse interaction. Build the functional interface first. Explore themes and alternative visual designs at the end.

Place navigation and search at the top, library on the left, the main view in the center and playback controls at the bottom. The right sidebar holds Now Playing, Queue and Lyrics and starts hidden. Allow both sidebars to be resized and collapsed independently.

Home is personal. Show pinned playlists, recently played music, recent additions, favorite albums, Liked Songs and Continue Listening. Keep recommendations and new releases on a separate Discover page where supported.

Restore the previous page, scroll position, selection, search query and queue where possible. Retain lightweight navigation state while releasing inactive views, artwork and GPU textures under memory pressure. Show available cached library information immediately and refresh in the background. Limit temporary metadata and artwork caching to what is necessary for performance under [Spotify's Developer Terms](https://developer.spotify.com/terms). The search target describes a workload, not a requirement to retain a permanent copy of the library.

### Keyboard and search

Make in-app actions rebindable from Settings. Allow adding, removing and resetting bindings. Detect conflicts and respect text input focus. All customization should be possible without editing files. Defer manual configuration files and file watching.

| Default | Action |
| --- | --- |
| Ctrl+K / Ctrl+Shift+P | Universal search / command palette |
| Space | Play or pause |
| Ctrl+Right / Ctrl+Left | Next / previous |
| Right / Left | Seek forward / backward |
| Ctrl+Up / Ctrl+Down | Raise / lower volume |
| Ctrl+L | Toggle like on the current track |
| Ctrl+Q / Ctrl+B | Toggle queue / library sidebar |
| Alt+Left / Alt+Right | Navigate back / forward |
| Ctrl+, | Settings |
| Esc | Dismiss overlay |
| / | Search current list |
| J / K | Next / previous row |
| Enter / Shift+Enter | Play / enqueue selection |

Universal search supports fuzzy matching and keyboard navigation. Show local results immediately and add catalog results asynchronously. Support plain queries, `@artist`, `#playlist`, `>command` and `liked: query`.

### Desktop and background playback

Limit global shortcuts to play/pause, next and previous through the desktop's MPRIS integration. Respect the desktop’s active player when multiple players are open. Keep all other bindings inside the app. Support notifications, tray controls where available and tiling window layouts.

Offer an optional resizable mini player with artwork, track title, artist, playback controls, progress and a like button. Support floating placement where the desktop permits it.

Closing the main window during playback should release the main view and unnecessary GPU resources while music and media controls continue. Reopening restores the previous page. Explicit Quit exits the app.

## Performance targets

Use release builds. Test high refresh rates and fractional display scaling. Include all required helper processes in resource totals. Lower latency and resource use are welcome. The measurement protocol remains open.

| Metric | Acceptance target | Stretch goal |
| --- | --- | --- |
| Cold launch to usable cached UI | Under 300 ms | 150 ms |
| Warm launch | Under 100 ms | 50 ms |
| Cached page navigation | Under 16 ms | 6 ms |
| Local search across 100,000 tracks | Under 20 ms | 5 ms |
| Idle RAM | Under 100 MB | 60 MB |
| Active RAM | Under 200 MB | 120 MB |
| Background playback RAM | — | 50 MB |
| Idle CPU | Under 0.5% | 0.1% |
| Scrolling on capable hardware | 144 FPS | 165 FPS |
| Input feedback | Within one frame | — |
| UI blocking on network requests | None | — |
