# GIF / animated-image integration: source-level engineering slice

**Status:** source-traced; design recommendation only. No implementation, dependency, Buildroot, firmware, or device changes.

**Repository ref inspected:** `jaykidd13/Y2Reborn`, branch `work/podcast-gif-feature-integration` (Beta 9.3.58 source tree).

## Decision

Do not add `.gif` to the existing audio library allowlist as a standalone fix. GIF is a video-only visual asset, while the current library's admission, metadata, and player orchestration are audio-track centric.

The smallest sound architecture is:

1. Discover GIF files as a separate visual-media item type.
2. Surface those items only in **Videos**.
3. Reuse the existing FFmpeg picture decode and RGBA conversion machinery if the exact Y2Linux target build contains the GIF demuxer and decoder.
4. Give animated images an independent monotonic playback clock (frame PTS/delay), pause/resume, and loop policy. Do not create an audio queue item or advance the Songs queue.
5. Keep GIF duration/resume semantics separate from film resume unless product behavior explicitly calls for per-GIF resume.

This is a design boundary, not a claim that GIF works on the installed device.

## Verified source observations

### 1. The current scanner is audio-library admission

- `crates/reborn-library/src/files.rs`, `supported(path)`: the extension allowlist includes audio types and the film containers MP4/M4V/MOV/MKV/WEBM/AVI. It does not include GIF.
- `crates/reborn-library/src/lib.rs`, `scan_sources...`: regular files are queued only after `supported(&path)` returns true; the scanner then calls `MediaFile::open` to read metadata.
- The scanner's current format tests explicitly assert that MP4 and MKV are supported, but do not test GIF or a video-only visual item.

### 2. The media inspection API explicitly requires audio

In `crates/reborn-media/native/media.c`:

- `open_input()` sets an FFmpeg `format_whitelist` of `flac,mp3,mov,ogg,wav,aac,aiff,ape,wv,matroska,avi`. GIF is not in this whitelist.
- `admit_streams()` rejects a non-attached video stream when the container has no audio stream (`if (!audio) return AVERROR_INVALIDDATA`).
- `rb_media_inspect()` searches for an audio stream and fails with `AVERROR_STREAM_NOT_FOUND` if none exists.
- `extract_metadata()` stores a film's two codecs as `picture/audio`; this is how the Rust library currently recognizes films.

Therefore, adding GIF to `supported()` alone would route GIF into an API that rejects it. Widening the audio API's format whitelist or weakening its no-audio rejection would be the wrong abstraction and risks admitting visual-only assets into the music library.

### 3. The Track model represents audio-backed films, not standalone animation

In `crates/reborn-core/src/lib.rs`:

- `Track::is_video()` returns true only when `codec` contains `/`.
- `Track::is_music()` excludes books and those audio-backed video tracks.
- The video codec and playability are derived from the two-codec string.
- Track fields include audio metadata (sample rate, channels, bitrate, duration, audio codec); there is no distinct visual-only media type.

The Videos UI in `crates/reborn-ui/src/views_videos.rs` builds its list from `Track` values for which `t.online && t.is_video()`. Its rows are library-track indices. This is not a generic image/animation browser.

### 4. Existing video decoding is reusable, but the player clock is not

- `crates/reborn-media/native/video.c` opens a file, finds a video stream, decodes pictures, and converts frames to RGBA. Its `rb_video_open()` path does not itself require an audio stream.
- `app/reborn/src/video.rs` wraps that decoder in a reader synchronized to the audio player's reported position. It starts from the current audio-backed Track, uses audio seek/pause/play reports, and stores film resume positions in `state/videos.json`.
- The renderer and Videos screen already provide a 480x360 picture surface.

So the low-level decoder/converter is the promising reuse seam; the audio-synchronized reader/player is not a drop-in GIF player.

## Recommended implementation boundary

### A. Discovery and model

Introduce a separate visual-media record/catalog rather than manufacturing an audio Track for a GIF. Minimum fields:

- stable source/path identity and file revision (size + mtime, following existing library freshness conventions);
- display name;
- visual format;
- dimensions and, where safely available, frame count/duration;
- online/available state.

Keep the record out of audio track queries, playlists, Songs, queue, playback history, scrobbling, and podcast subscriptions.

### B. Videos UI

Extend Videos to show two kinds of visual entries (film and animation) while retaining current film behavior. Selecting a GIF opens the visual player; it must not enqueue a silent song or change the audio queue. A future unified visual catalog can share rows and navigation without conflating playback models.

### C. Animation reader

Use a monotonic wall clock and each decoded frame's presentation timestamp/delay. Handle missing, zero, or pathological frame delays with a documented clamp/default; handle looping metadata; keep only bounded frame buffers; stop decoding when the visual screen is hidden; pause/resume without audio state.

Do not decode the entire GIF into RAM. The Y2's memory budget makes streaming frame decode and a bounded RGBA buffer essential. Test disposal/blending, transparency, interlacing, frame delays, loop count, malformed files, oversized dimensions, and cancellation.

### D. Target build gate

Before implementing against FFmpeg, inspect the exact Buildroot configuration and runtime component manifest for the installed Y2Linux 1.0 Beta 9.3.58 baseline:

- GIF demuxer enabled;
- GIF decoder enabled;
- decoder symbols actually present in the shipped libavcodec;
- no unexpected dependency or network protocol expansion.

The source tree's current `rb_media_components()` reports runtime demuxers and decoder lists, but its current `artwork_decoders` list is only MJPEG/PNG/WebP; GIF should be reported/verified through the video decoder and demuxer inventories, not inferred from artwork support.

If GIF demux/decode is absent, first determine whether the existing FFmpeg package can enable it without unacceptable image-size or memory costs. Do not add a second media stack until that check is complete.

## First implementation slice and acceptance criteria

Recommended first coding PR (after target-build confirmation):

- add a visual-only catalog record and discovery path for GIF, without routing it through `MediaFile::open`;
- add a Videos row for the visual item;
- add a separate GIF reader/player clock that reuses the existing frame conversion path where possible;
- do not alter audio Track semantics, audio queue behavior, podcast behavior, or film synchronization.

Acceptance criteria:

1. A valid animated GIF appears under Videos and nowhere in Songs, Podcasts, playlists, or the audio queue.
2. Selecting it displays animation; pause/resume works; leaving Videos stops its reader cleanly.
3. A normal MP4/MKV film still follows the existing audio-synchronized player path unchanged.
4. GIF frame timing, transparency/disposal, looping, and malformed-input behavior have bounded, tested outcomes.
5. Large dimensions/frame counts cannot cause unbounded memory growth or a full-file decode into RAM.
6. Scanner rebuild/incremental behavior, SD-card source identity, cancellation, and removed-file handling remain correct.
7. Host tests run and pass; target cross-build and on-device tests are separately reported, never implied by host tests.

## Evidence and source links

- [Scanner file allowlist](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-library/src/files.rs)
- [Library scanner and MediaFile inspection call](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-library/src/lib.rs)
- [Track model and is_video semantics](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-core/src/lib.rs)
- [FFmpeg audio admission and metadata](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-media/native/media.c)
- [FFmpeg video decoder/converter](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-media/native/video.c)
- [Audio-synchronized video reader](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/app/reborn/src/video.rs)
- [Videos UI](https://github.com/jaykidd13/Y2Reborn/blob/work/podcast-gif-feature-integration/crates/reborn-ui/src/views_videos.rs)

## Open blockers

- Exact GIF demuxer/decoder availability in the installed 9.3.58 image is not yet verified.
- The full visual-only catalog lifecycle (DB/schema, source removal, cache identity) needs implementation-level design against the current scanner and UI state flow.
- No host tests, cross-build, or device playback test were run as part of this research slice.
