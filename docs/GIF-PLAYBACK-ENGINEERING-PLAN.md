# Animated GIF playback engineering plan

<!-- knowledge-base-scope: engineering-plan -->

## Existing integration surface

Y2Reborn already has a picture-only worker in `app/reborn/src/video.rs`, a `reborn_media::Video` wrapper in `crates/reborn-media/src/video.rs`, and an RGBA texture path in the renderer. Reuse these rather than introducing a second graphics subsystem.

The existing reader is designed for video files whose audio is played by the normal audio track. A GIF has no audio stream, so the library/player must also support a silent visual-only item. Do not merely add `.gif` to an extension list and assume the audio pipeline can open it.

## Production platform dependency

Y2Linux pins FFmpeg 9.0.2. Its production Buildroot configuration currently enables a small local-media allow-list:
- Demuxers include MOV, Matroska, AVI and audio/subtitle formats, but not GIF.
- Decoders include H.264, MPEG-4, H.263, VP8/VP9 and artwork formats, but not GIF.
- `tools/production/verify-ffmpeg.py` independently checks the generated component manifest and rejects unexpected/missing components.

A production GIF port therefore needs coordinated changes in the separate Y2Linux repository:
1. Enable the GIF demuxer and GIF decoder in the production component allow-list.
2. Update the generated-component verifier and runtime manifest expectations.
3. Keep network protocols, FFmpeg CLI tools, encoders and unrelated codecs disabled.
4. Rebuild the target media library and run its component verification and ARM QEMU/runtime checks.

Reference: [Y2Linux FFmpeg build contract](https://github.com/SchulzCode/Y2Linux/blob/main/docs/architecture/reborn-ffmpeg9-build.md).

## Decoder reuse candidates

- FFmpeg 9 GIF demuxer/decoder: best fit with the existing C media membrane and picture reader; requires platform repo change.
- Rust `gif` crate: streaming frame API and per-frame memory limit; caller must cap total frames, duration, bytes and dimensions.
- `fabric_gif`: no dependencies, MIT/Apache-2.0 and explicit whole-animation pixel budgets; full-animation buffering makes the budget especially important.
- `zengif`: streaming, bounded and cancellation-aware; default features include AGPL-3.0-or-later, so only a reviewed permissive feature configuration could be considered.

## Required Reborn changes

1. Add a visual-only media classification for GIF; it must not enter the audio decoder.
2. Reuse the existing video worker/renderer path where possible.
3. Preserve frame timing, transparency, disposal modes, interlacing and NETSCAPE loop count.
4. Define stop, pause, resume, screen-off and end-of-animation behavior.
5. Bound source file size, canvas dimensions, per-frame allocation, total decoded bytes, frame count, frame delay and total animation time.
6. Cancel decoding immediately when the item changes or the display is no longer visible.
7. Retain existing MP4/MKV/WebM/AVI audio-video behavior.

## Test corpus and acceptance

Fixtures should include static GIF, variable frame delays, local/global palettes, transparency, interlaced frames, disposal methods 0–3, partial-canvas frames, finite/infinite loops, truncated data, invalid LZW streams, huge dimensions and many tiny frames.

Acceptance requires:
- Correct animation and loop behavior on the 480×360 display.
- No audio stream required.
- Bounded peak RSS on ARMv7.
- Decoder cancellation on navigation/screen-off.
- Existing video regression suite unchanged and passing.
- Actual-device CPU/RAM measurement before enabling by default.

## Blocker

The Y2Linux repository is separate from this repository. Reborn-side work can prepare the API and fixtures, but the production FFmpeg path cannot work until the platform allow-list, verifier and target image are updated.
