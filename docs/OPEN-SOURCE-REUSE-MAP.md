# Open-source reuse map for Y2Reborn

**Purpose:** shorten implementation time by reusing compatible projects and proven components instead of rebuilding subsystems.

**Scope:** source-level research for the Innioasis Y2 / Y2Linux Beta 9.3.58 Reborn codebase. This document does not authorize device installation, firmware flashing, upstream writes, or copying code from projects without a clear license.

## Executive decisions

1. **Podcast:** continue from the existing MIT-licensed Y2Reborn podcast port. Use OpenPod as an Apache-2.0 workflow reference; AntennaPod is GPL-3.0 and Android-specific, so do not import its code into the MIT project without an explicit licensing decision.
2. **GIF:** the current Y2Linux production defconfig omits both the FFmpeg GIF demuxer and decoder. Adding GIF to the audio scanner is incorrect. Evaluate a standalone Rust decoder, with `oxideav-gif` now the strongest candidate because it has a lazy compositing iterator and MIT licensing.
3. **Captive portal browser:** investigate NetSurf's framebuffer frontend before considering a full WebKit browser. NetSurf has a dedicated single-surface embedded frontend, but current libnsfb has no Linux framebuffer provider. A repaired fbdev+evdev surface or SDL fbcon path is required before it can run directly on the Y2.
4. **Y2-specific reference:** `ryan-specter/y2linux-vpod` is valuable hardware research, but GitHub reports no repository license. Treat its original code as reference-only until permission/license is established. Its documentation confirms a NetSurf desktop launcher and optional Firefox, but its desktop is a separate Xorg/chroot environment, not a drop-in Reborn webview.
5. **No device changes:** all work described here is source research only.

## Candidate matrix

| Area | Candidate | License | Reuse value | Decision |
|---|---|---|---|---|
| Podcast | Existing `samanz/Y2Reborn` podcast implementation | MIT (previously reviewed) | Closest architecture; already selectively ported | Continue; audit against current runtime |
| Podcast UI | [OpenPod](https://github.com/schreck/openpod) | Apache-2.0 | Recent, subscriptions, downloads, history, queue, mini-player, OPML and resume flows | Behavior/reference source; Kotlin/Compose is not directly portable |
| Podcast behavior | [AntennaPod](https://github.com/AntennaPod/AntennaPod) | GPL-3.0 | Mature RSS/Atom, OPML, playback, download and queue semantics | Reference only unless copyleft adoption is intentional |
| GIF | [oxideav-gif](https://github.com/OxideAV/oxideav-gif) | MIT in Cargo.toml and LICENSE; README currently says Apache-2.0 | Pure Rust; no required framework dependency with `default-features = false`; compositing, transparency, disposal, timing, looping; lazy `Playback::frames` iterator | **Preferred proof-of-concept candidate; resolve upstream license discrepancy before shipping** |
| GIF | [fabric_gif](https://docs.rs/fabric_gif/latest/fabric_gif/) | MIT OR Apache-2.0 | No dependencies; composited frames, disposal, transparency, loop metadata, explicit limit API | Strong fallback; `decode_frames` returns all frames and must use strict limits |
| GIF | [gif-dispose](https://github.com/kornelski/image-gif-dispose) + [gif](https://github.com/image-rs/image-gif) | MIT OR Apache-2.0 | Streaming decoder plus disposal compositor; frame-by-frame canvas, per-frame memory limit, Rust 1.90+ | Strong license-clean fallback; adds small Rust dependencies (`weezl`, `imgref`, `rgb`) |
| GIF | [gif](https://docs.rs/gif/latest/gif/) | MIT OR Apache-2.0 | Small, streaming frame decoder | Lower-level fallback; Reborn must own composition/disposal/timing |
| GIF | [zengif](https://github.com/imazen/zengif) | Mixed by feature | Bounded, cancellable streaming design | Do not enable defaults: default features include AGPL-3.0-or-later code |
| Captive portal | [NetSurf](https://github.com/netsurf-browser/netsurf) framebuffer frontend | GPL-2.0-only | Dedicated kiosk/embedded frontend; `TARGET=framebuffer`; current libnsfb supports RAM/SDL/XCB/VNC/Wayland but not Linux fbdev; Duktape JavaScript is optional | Best renderer candidate, but needs a repaired fbdev+evdev provider or SDL fbcon proof |
| Framebuffer | [libnsfb](https://www.netsurf-browser.org/projects/libnsfb/) | MIT | Framebuffer abstraction supporting Linux fb, X, SDL, VNC and mapped linear memory | Reusable independently if a custom native portal surface is needed |
| Captive portal | [eBrowser](https://github.com/embeddedos-org/eBrowser) | MIT | C11, LVGL, mbedTLS, custom HTML/CSS/DOM engine, optional JS | Not a WebKit/Chromium replacement; LVGL is not Reborn's current renderer; secondary candidate |
| Embedded browser | [EvaPanel](https://github.com/eva-ics/evapanel) | Check repository license before use | WebKit kiosk browser | Likely too heavy and graphics-stack dependent for a short portal flow |
| Y2 hardware reference | [y2linux-vpod](https://github.com/ryan-specter/y2linux-vpod) | No license declared on GitHub | Same hardware family; documents framebuffer UI, Wi-Fi controls, NetSurf and Firefox use | Reference only; request license/permission before copying original code |

## GIF: target facts and implementation shape

### Verified source facts

- The current public Y2Linux `buildroot/configs/y2_production_defconfig` explicitly lists FFmpeg demuxers and decoders. Neither `gif` demuxer nor `gif` decoder is enabled.
- Reborn's low-level `crates/reborn-media/native/video.c` already opens a video stream and converts decoded pictures to RGBA. Its Rust `Video` wrapper and current screen player are tied to the audio-backed film path.
- The library's current `supported()` list admits audio and audio-backed film formats; GIF is absent. Adding GIF to that list would send a silent animation into an API that requires audio.
- The current Y2Linux production config is source evidence, not proof of the exact libraries installed on an individual player's current image. Confirm the installed runtime manifest before making device-specific claims.

### Preferred decoder proof

`oxideav-gif` 0.0.16 is pure Rust, and its standalone API can be used with `default-features = false` to avoid `oxideav-core`. Its Cargo.toml and LICENSE say MIT, but the README currently says Apache-2.0; obtain upstream clarification before distributing the dependency. Its `Playback::frames` iterator lazily composites one frame at a time, including GIF disposal behavior, and `looping_frames` respects the NETSCAPE loop count. This avoids the eager all-frame memory cost of a basic `decode_all` path.

Important caveats:
- Its `DecodeOptions` defaults allow 1 GiB of decoded buffers and no dimension/pixel/frame cap. Those defaults are unacceptable for the Y2.
- Set explicit maximum file bytes, width, height, pixels, frame count and decoded bytes before decoding. Never use `unlimited()`.
- The parser consumes a byte slice, so the source file itself must also be bounded before parsing.
- Benchmark CPU time and peak memory on representative animations on an ARMv7/Cortex-A7 target or an equivalent cross-built test environment.
- Keep the existing FFmpeg film decoder and player untouched. GIFs need a visual-only catalogue item and independent monotonic animation clock.

### GIF acceptance gates

- GIFs appear in Videos only, never Songs, Podcasts, playlists, music queue, history or scrobbling.
- A bounded decoder handles transparency, local/global palettes, interlace, frame delays, disposal methods and loop metadata.
- Pause/resume and screen navigation stop/restart the animation without changing audio state.
- Corrupt, truncated, oversized and excessive-frame files fail safely.
- MP4/MKV and other existing video playback remains unchanged.

## Captive portal: browser reuse path

### NetSurf is more promising than a full browser shell

The NetSurf repository has a dedicated framebuffer target (`make TARGET=framebuffer`). The frontend links `libnsfb`. However, the current `netsurf-browser/libnsfb` source tree only builds RAM, SDL, XCB, VNC and Wayland surfaces. Its `src/surface/Makefile` has no Linux provider. The NetSurf `frontends/framebuffer/Makefile.defaults` comment still lists `linux`, but the default is SDL and the corresponding provider was removed upstream in commit `b2bb565402143c2b63d00ac8c89e3197ffe5354f` (2018-07-29) with message “remove broken surface handlers for ABLE and linux framebuffer interface”. The removed MIT-licensed `linux.c` also had a no-op input callback and unsafe mmap/munmap handling, so it cannot simply be restored. A repaired provider must validate fbdev geometry/stride/pixel format and implement evdev input; alternatively test SDL's fbcon backend, which would require adding SDL to the Y2 Buildroot image. Neither path is currently verified. NetSurf's framebuffer frontend itself remains a useful base, but a working output+input provider is the key blocker.

### Integration risks

- NetSurf is GPL-2.0-only. Keep it as a separate process if adopting it; review distribution obligations before packaging.
- Y2Linux currently has curl, OpenSSL, CA certificates, DRM/Mesa and a custom Reborn GLES display path, but no NetSurf/libnsfb or SDL package in the production defconfig.
- Confirm whether the target image exposes a usable `/dev/fb0` and input path while Reborn owns the display. The Y2Linux display path may be DRM/KMS rather than a directly usable fbdev surface.
- Buildroot packaging and NetSurf's dependencies (libnsfb, parser/CSS/DOM libraries, Duktape, image libraries and fonts) need a size/runtime audit.
- Captive portal pages vary: test redirect, form submission, cookies, TLS/time errors, JavaScript-dependent portals, and return-to-Reborn behavior.
- Do not install the Iridium desktop just to get a browser. Its documented desktop is a separate Xorg/chroot environment and consumes substantial internal storage; optional Firefox is documented as roughly 300 MB.

### Browser proof-of-concept acceptance

1. Repair the historical MIT fbdev surface and add evdev input, or build SDL with fbcon support and use the maintained SDL surface.
2. Cross-build NetSurf and the selected surface provider for the Y2 ARMv7 ABI.
3. Prove rendering and wheel/button input with a local test process before wiring it into Reborn.
4. Integrate the separate-process display handoff and recovery lifecycle.
5. Verify a local captive portal test page with a form, cookies and JavaScript.
6. Measure binary/dependency footprint, startup time, idle/peak RAM and CPU before deciding whether to package it.

If a repaired fbdev provider proves unreliable, investigate a libnsfb RAM surface with a shared-memory/IPC bridge into Reborn's renderer, or a small DRM/GBM provider. Both are additional engineering; do not assume either exists.

## Y2-specific repository findings

`ryan-specter/y2linux-vpod` describes Iridium, a separate Y2 distribution built on Y2Linux. It documents:
- a 480x360 framebuffer UI and click-wheel/button input;
- a separate Alpine/Xorg desktop in a chroot;
- NetSurf as the lightweight Web launcher;
- optional Firefox ESR installation;
- a documented desktop footprint of about 340 MB internal storage and Firefox of about 300 MB on the SD card.

This is strong evidence that the hardware family can run a lightweight browser in a separate desktop environment. It is not evidence that the current Reborn firmware already includes the browser or Xorg stack. The repository has no declared license, so do not copy its original implementation without permission.

## Parallel engineering queue

| Priority | Thread | Deliverable | Depends on |
|---|---|---|---|
| P0 | Podcast feed response cap | Bounded curl stdout, over-limit tests, cancellation/reap behavior | PR #3 podcast branch |
| P1 | GIF decoder bake-off | Compare oxideav-gif lazy iterator, fabric_gif limits and gif streaming API; produce ARM benchmark fixture set | No firmware change |
| P1 | GIF visual-only proof | Add isolated decoder prototype and resource limits without changing audio Track semantics | Decoder selection and compile/test environment |
| P1 | NetSurf framebuffer proof | Cross-build minimal browser with Linux surface provider; prove framebuffer/input compatibility | Y2Linux build host and framebuffer evidence |
| P1 | Captive portal canary | Implement bounded HTTP probe producer on a user-owned Y2Linux fork; preserve PR #2 status contract | User-owned fork / upstream permission |
| P2 | Podcast UX polish | Artwork, episode detail, queue management and OPML edge-case review | Existing podcast UI |
| P2 | Video compatibility matrix | Map target FFmpeg demuxer/decoder configuration to supported containers/codecs | Exact target runtime manifest |

## Licensing and reuse rules

- Preserve upstream license files and copyright notices for any copied or vendored code.
- Record exact upstream repository, commit/tag, files copied, modifications, license and required notices.
- Prefer MIT/Apache-2.0 components for the MIT Reborn codebase where functionality is comparable.
- GPL components can be used as separate executables where appropriate, but distribution obligations still need review.
- A repository with no declared license is not permission to copy its code. Use it as a technical reference only until permission is obtained.
- Never copy firmware blobs, proprietary assets or code of uncertain provenance into Reborn.
