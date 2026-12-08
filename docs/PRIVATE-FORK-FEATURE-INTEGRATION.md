# Personal Y2Reborn feature integration plan

Status: working plan for the jaykidd13 fork. This is not a device-install authorization.

## Baseline verified from this fork

- Base branch: `main`, fork of `SchulzCode/Y2Reborn`; workspace package version `1.0.0-beta.9.3.58`.
- Native video playback already exists: `app/reborn/src/video.rs`, `crates/reborn-media/native/video.c`, and `crates/reborn-ui/src/views_videos.rs`.
- Video decoder currently accepts H.264, MPEG-4, H.263, MSMPEG4V3, VP8 and VP9. It explicitly identifies HEVC, AV1, VVC and several older codecs as unplayable. Do not describe the video library as missing; improve tested compatibility and UX.
- Audiobook state/playback is implemented in `app/reborn/src/books.rs` and `crates/reborn-core/src/books.rs`. The media DSP ABI already carries a `speed` field (`crates/reborn-media/src/native.rs`), so podcast speed should reuse the existing time-stretch path, not add another decoder or DSP.
- `app/reborn/src/main.rs` currently declares `books` and `video` modules but no podcast module.
- `crates/reborn-media/src/lib.rs` exports static image decoding; GIF animation needs a separate frame/timing lifecycle, not just a static image decoder call.
- Build/test guidance in README: Rust 1.99, offline vendored dependencies; host tests and previews do not prove physical Y2 behavior.

## Feature work order

### 1. Podcasts (first implementation target)
Port the MIT-licensed podcast implementation from `samanz/Y2Reborn` branch `up/podcasts`, selectively and against this fork's current APIs:
- RSS/OPML subscriptions, show/episode metadata and feed refresh.
- Bounded background fetch/download workers; HTTPS-first behavior, redirect/protocol restrictions and download size checks.
- Partial download files followed by atomic rename; failures clean up partials.
- Dedicated podcast storage/marker so episodes do not pollute Songs.
- Per-episode resume, played state, refresh/download state and SD-card offline playback.
- Podcast-specific speed default 1.5x, selectable 0.5x–2.0x in 0.05x increments, persisted independently from audiobook/music speed. Reuse the existing DSP time-stretch mechanism; confirm pitch preservation and live speed changes with tests.
- Preserve feed parsing, URL validation and storage invariants. Never trust feed metadata as filesystem paths.

Acceptance: parser and URL tests; worker/failure/partial-download tests; resume and speed persistence tests; no cross-contamination of music or audiobook state; offline playback; resource bounds documented.

### 2. Animated GIF / animated image viewing
- Audit the pinned FFmpeg and image libraries already in the Buildroot sysroot before adding dependencies.
- Implement bounded frame decode with frame delays, loop handling, pause/stop, cancellation and memory limits suitable for 992 MB RAM and 480x360 display.
- Keep static image decode path intact; avoid decoding full-resolution frame sequences into RAM.
- Verify GIF disposal/transparency behavior and malformed/oversized input handling.

Acceptance: fixtures for multi-frame, transparency, disposal, variable delay, loop, corrupt/truncated and oversized GIFs; bounded peak memory; UI frame timing tests.

### 3. Video compatibility and experience
- Existing Videos screen and synchronized picture reader are retained.
- Build a codec/container test matrix around actual target FFmpeg configuration and hardware decoder support. Prioritize reliable common MP4/H.264 profiles and graceful unsupported-format explanations.
- Evaluate subtitles, seeking, resume, rotation/aspect, frame pacing and low-memory behavior on the actual Y2.
- Do not claim codec support based on host FFmpeg alone.

### 4. Audio quality
- First map current DSP, output routing, EQ, ReplayGain, limiter and Bluetooth codec negotiation.
- Preserve the existing Y2 wired output constraints and per-output settings. Make changes only with measured before/after evidence and device qualification.

### 5. Captive portal
- Inspect current Wi-Fi state machine and browser/UI capabilities.
- Prefer a small local login surface with explicit user navigation, TLS/certificate warnings, bounded redirects and no credential logging.
- Do not weaken normal HTTPS verification to make portal detection work.

## Source and license ledger

| Source | Planned use | License / handling |
|---|---|---|
| SchulzCode/Y2Reborn | Base firmware application | MIT; retain notices |
| montyanderson/y2k | Compare Reborn improvements and selectively cherry-pick | MIT; retain notices |
| samanz/Y2Reborn `up/podcasts` | Podcast core/feed/fetch/UI port | MIT; retain notices and provenance |
| SchulzCode/Y2Player | Historical playback/audio architecture reference; reuse only after file-level license and API review | MIT |
| SPYCEMAGIC/Y2-Rockbox | Device behavior and implementation reference; selective code reuse only after GPL-2.0 obligations are assessed | GPL-2.0; keep derivative boundaries and notices |
| ClassyPlayer/Classy | Feature/UI reference; no code copied into this MIT project unless permission/license compatibility is separately established | Custom non-commercial license; personal-use terms are not a basis for public redistribution |
| y1-community/Innioasis-Updater | Hardware/build/recovery documentation and packaging checks | Check per-file license; never copy proprietary stock radio firmware |

## Integration rules

- All changes land on feature branches, never directly on `main`.
- Record source repository, exact branch/commit, file paths, license, modifications and notices for every borrowed code unit.
- Prefer small, independently testable ports over wholesale merges across different architectures or stale baselines.
- Do not import device-specific proprietary firmware, keys, Bluetooth bonds, user data, or secrets.
- Do not install, flash, wipe, or modify the physical player without separate explicit approval for that exact operation.
- Host tests, CI and successful builds are not physical-device qualification.
- Keep upstream synchronization possible; avoid unnecessary divergence from the Reborn base.

## First branch

`work/podcast-gif-feature-integration`

First implementation target: podcast core and feed parsing, followed by worker/storage integration, then playback and speed persistence. GIF work follows once the podcast integration is in a testable state.

## Ported podcast-core provenance

First source slice added to this branch (all from `samanz/Y2Reborn`, ref `up/podcasts`, MIT):
- `crates/reborn-core/src/podcasts.rs` — source blob `61d4509584d4d0aed257e1a86bbfbfd2457827db`; ported unchanged.
- `crates/reborn-core/src/feed.rs` — source blob `025bc91b206b00f8dd18f3329d7dd0897e1d8738`; ported unchanged.
- `crates/reborn-core/src/podcast_text.rs` — source blob `4aaca72667b56d26227ed801a7d8ad3b93ff0a68`; ported unchanged.
- `crates/reborn-core/src/lib.rs` — local integration adds `feed`, `podcasts` and private `podcast_text` module declarations.

The copied pure modules include their upstream unit tests. Their execution is pending CI; the fork currently has no observed workflow run for this pull request. No test pass is claimed.

## DSP finding (verified in source)

- `crates/reborn-media/native/media.c` applies FFmpeg `atempo` when the DSP speed is in 0.5–2.0 and not 1.0; the source comments identify this as speed change without pitch change.
- `crates/reborn-core/src/books.rs` already defines 50–200 percent bounds and 5-percent increments.
- `app/reborn/src/books.rs` persists audiobook speed per book in the shelf.
- Next design step: separate podcast speed state, defaulting to 1.50, while reusing the same DSP configuration and ensuring playback reload/live-update semantics are correct.

- `crates/reborn-platform/src/podcast_fetch.rs` — source blob `964977ab01c7eb2e40be729bae924cb27380d9b0`; ported unchanged and registered in platform `lib.rs`. It uses system curl with HTTPS-only defaults, explicit opt-in for plain HTTP, at most 10 redirects, connection/overall timeouts and 8 MiB feed / 1 GiB episode limits. Runtime and target behavior remain unverified.

## Image decoder finding (verified in source)

`crates/reborn-media/native/media.c::rb_media_image_file` reads one image packet and returns one decoded RGBA frame. It does not expose frame timestamps, animation loop state or a frame iterator. The decoder's current artwork codec listing includes WebP and WebP animation codec names, but that alone does not provide a GIF/animated-image viewing experience. GIF work therefore needs a proper multi-frame demux/decode API and a bounded frame scheduler; do not simply call the static image decoder repeatedly.

- `app/reborn/src/podcasts.rs` — source blob `dceeb9552ffaa736369a617689506de385d2b354`; ported unchanged. This contains the card scanner, feed refresh/download worker, partial-file lifecycle, state persistence helpers and embedded tests. It is registered as `pub mod podcasts` in the app entry point so the compiler can type-check it, but it is not yet connected to the UI/runtime lifecycle.
- `crates/reborn-platform/src/podcast_fetch.rs` — source blob `964977ab01c7eb2e40be729bae924cb27380d9b0`; registered in platform `lib.rs`.
