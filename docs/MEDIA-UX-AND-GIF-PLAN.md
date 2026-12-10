# Y2 media feature UX and integration plan

Status: approved product direction for the personal fork. This document does not authorize installation or firmware changes.

## Product decisions

- Podcasts are a first-class destination with a simplified Podcast Addict-style workflow.
- GIF playback belongs under Videos, never Podcasts.
- Existing video playback remains in Videos. GIFs use a silent animation path and must not be sent through the audio-track decoder.
- Reuse open-source code selectively. Keep license provenance and compatibility checks with every port.
- Target the Y2's 480×360 display, rotary wheel, physical buttons and memory budget. Avoid dense phone UI patterns.

## Podcast MVP experience

Top-level Podcasts destination with four compact views:

1. **Recent** — newest episodes across all subscriptions; default landing page.
2. **Subscriptions** — show artwork/title/unplayed count; selecting a show opens its episode list.
3. **Downloads** — active, completed and failed downloads; show storage usage and delete actions.
4. **History** — recently played episodes with resume position.

Show detail:
- Newest-first episode list, with All and Unplayed filters.
- Each row: episode title, published date/duration, played state, compact progress, download state.
- Actions: Play/Resume, Download/Delete, Mark Played/Unplayed, Queue Next.

Player:
- Persistent mini-player while a podcast is active.
- Full player: show artwork, episode and show title, seek bar, elapsed/remaining time, skip back/forward, play/pause, queue, and speed.
- Podcast speed: 1.50× default, 0.50×–2.00× in 0.05× steps, pitch-preserving, immediately adjustable and persisted independently from music/audiobooks.
- Every episode has its own resume position. Playback completion marks played; manual mark played/unplayed is available.

Settings:
- Refresh on open / manual refresh.
- Download policy and storage cleanup.
- OPML import/export.
- Podcast-only playback speed.

Explicitly defer PodcastIndex discovery/API keys, social features, extensive tagging, cloud sync, and complex automation until the basic player is reliable.

## GIF and video MVP

GIFs appear in Videos alongside conventional video files. They are animated media, not audio tracks.

Implementation shape:
- Add file classification for GIF without making GIF appear in Songs or the podcast library.
- Add a silent animation reader/scheduler, separate from audio playback and the existing synchronized film reader.
- Decode off the UI thread. Scale to display bounds before retaining frames when possible.
- Honor frame delay, transparency, disposal, finite/infinite loop count, pause/resume, and cancellation on navigation/screen-off.
- Support GIF87a/GIF89a first. Evaluate animated WebP and APNG after confirming the target FFmpeg/decoder configuration.
- Preserve existing H.264/MPEG-4/H.263/MSMPEG4V3/VP8/VP9 film behavior and expand video codecs only after target-hardware testing.

Resource/security limits are mandatory:
- Maximum file bytes, canvas dimensions, frame count, total decoded pixels, decode time and retained frame memory.
- Clamp pathological frame delays to a sensible playback floor/ceiling.
- No unbounded full-resolution animation predecode.
- Corrupt/truncated files fail gracefully and do not crash the UI.
- Stop worker and release buffers promptly when leaving Videos or powering the screen off.

## Open-source candidates reviewed

| Project | License | Fit and use |
|---|---|---|
| samanz/Y2Reborn, up/podcasts | MIT | Closest backend fit; already selectively ported. Continue adapting to current Reborn runtime. |
| lqdev/podcast-tui | MIT (Cargo.toml) | Strong Rust workflow reference: subscriptions, OPML, downloads, history, queue and playback. Ratatui/Tokio/Rodio stack is not a direct fit for Y2's UI/audio architecture. |
| schreck/openpod | Apache-2.0 | Useful screen/workflow reference: Recent, Podcasts, Downloads, History, mini-player, episode progress, OPML. Kotlin/Compose/Media3 is not directly portable. |
| fabric_gif 0.1.56 | MIT OR Apache-2.0 | Strong GIF decoder candidate: no dependencies; composited RGBA frames, delay, transparency, disposal and loop metadata. Its all-frames API must be used with a strict total-pixel budget and benchmarked on Y2. |
| gif 0.14.2 | MIT OR Apache-2.0 | Streaming decoder API; smaller dependency choice, but frame composition/disposal and loop scheduling would be our responsibility. |
| zengif 0.7 | Mixed feature licensing | Do not enable default features blindly: defaults include AGPL-3.0-or-later code. Only reconsider after a no-default-features dependency/license audit. |

References:
- https://github.com/lqdev/podcast-tui
- https://github.com/schreck/openpod
- https://docs.rs/fabric_gif/latest/fabric_gif/
- https://docs.rs/gif/latest/gif/
- https://github.com/imazen/zengif

## Next engineering slices and acceptance gates

### Slice A — podcast runtime playback
- Add a podcast playback session distinct from music queue and audiobook session.
- Resolve downloaded episodes to local files; stream only through the bounded fetch/network path where supported.
- Route podcast speed into the existing DspConfig.speed / FFmpeg atempo path.
- Live speed changes reload/reconfigure without losing current episode position.
- Save resume position periodically and on pause/stop; keep episode IDs isolated from music history.
- Test local playback, seek, pause/resume, next episode, per-episode resume, 1.50× default, 0.50×/2.00× bounds, 0.05× steps, pitch preservation and no audiobook/music setting changes.

### Slice B — podcast UI and navigation
- Add Podcasts to the top-level navigation and a small four-view UI.
- Connect worker replies, feed refresh, download progress and error states.
- Add mini-player and full player.
- Test wheel focus, back navigation, screen-off cancellation and 480×360 rendering.

### Slice C — GIF decode proof
- Benchmark fabric_gif against gif streaming decode on representative small, large, transparent and long-loop fixtures.
- Set strict Y2-specific budgets before selecting the implementation.
- Implement animation scheduler and unit tests before UI integration.

### Slice D — GIF entries in Videos
- Classify GIF media independently from audio/video tracks.
- Add GIF rows and a silent viewer path under Videos.
- Verify no audio decoder invocation and no entry in Songs, queue or podcast views.

### Slice E — video compatibility
- Generate a target codec/container matrix from the pinned Y2Linux FFmpeg configuration.
- Qualify codec/container combinations on target hardware, not only host FFmpeg.
- Improve unsupported-format explanations and subtitle/seek/resume handling.

## Activation strategy

- GitHub Actions: fix/enable PR CI and make its results a merge gate. The workflow already exists on main; the fork currently reports no runs.
- WSL2/Linux build host: run rustfmt, clippy, workspace tests and the platform gate locally once the PC is available.
- Parallel agents: Claude for bounded implementation tasks, DeepSeek for independent architecture/security/test review, ChatGPT for integration and evidence verification. Each receives exact branch/commit, file scope, acceptance tests and a prohibition on unrelated rewrites.
- Open-source harvesting: compare exact files/commits and license before porting; never merge an entire stale fork.
- Automated test fixtures: feed parser corpus, network failure/redirect cases, audio playback fixtures, GIF disposal/timing fixtures, and video codec matrix.
- Keep separate branches/PRs for podcast runtime/UI and GIF/video work so a failure in one cannot block the other.
- No physical player installation, firmware flash or user-data changes without separate explicit approval.

## Current implementation truth

Podcast model/feed/fetch/worker code is present on work/podcast-gif-feature-integration. Podcast speed, current episode, independent upcoming queue, backward-compatible state loading, and atomic persistence are implemented in the core/app state layer with tests added. OPML export now emits escaped, de-duplicated portable subscription lists. These are data-layer capabilities only: the speed is not yet routed into the runtime playback request; no claim of working podcast playback/UI is made. Tests have not been executed because no CI run has been observed. Existing video playback is verified in source; GIF playback is not implemented yet.
