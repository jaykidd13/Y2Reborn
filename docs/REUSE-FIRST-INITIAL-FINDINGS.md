# Reuse-first engineering: initial verified findings

**Status:** preliminary source inspection, not a completed compatibility audit.  
**Target:** Innioasis Y2 / Y2Linux 1.0 Beta 9.3.58 / Y2Reborn.  
**Branch:** `work/podcast-gif-feature-integration`.

This note records evidence gathered independently while the deeper reconnaissance assignment in `docs/agent-briefs/CLAUDE-REUSE-FIRST-RECON.md` is pending. Claude should extend or correct it, not repeat it blindly.

## 1. Captive portal mini-browser

### Verified existing network baseline

Y2Linux's platform network contract states:
- `wpa_supplicant` owns saved Wi-Fi association and reconnect.
- The platform owns a single `udhcpc` DHCP lifecycle.
- The current Online decision includes authenticated link, global address, default route and a recent libc DNS query to `pool.ntp.org`.
- The contract explicitly warns that the DNS query is only a resolver check, **not proof of unrestricted Internet or absence of a captive portal**.

Source: [Y2Linux network/time contract](https://github.com/SchulzCode/Y2Linux/blob/9e9dc290b574b3184aee691956fcb998f0f2d1be/docs/architecture/platform-network-time-v1.md), source commit `9e9dc290b574b3184aee691956fcb998f0f2d1be`.

The Y2 production Buildroot defconfig currently includes `wpa_supplicant`, D-Bus, libcurl, CA certificates, OpenSSL, libdrm, Mesa Lima, EGL/GLES and GBM. It does **not** list WPE WebKit, Cog, WebKitGTK, Qt WebEngine or Chromium packages. The Y2Linux build inputs pin Buildroot **2026.08** and a Bootlin ARMv7 hard-float toolchain (GCC 15.3.0, glibc 2.44). The package list is therefore not a general desktop Linux browser environment.

Sources:
- [Y2 production defconfig](https://github.com/SchulzCode/Y2Linux/blob/main/buildroot/configs/y2_production_defconfig), blob `5bbe8281f763b004292d1d74c788e791319f65d9`.
- [Pinned Buildroot inputs](https://github.com/SchulzCode/Y2Linux/blob/main/buildroot/inputs.lock.json), blob `1533978ca50c407c4e9a0f256f27c739727036eb`.

These are current repository files, not proof that every installed release image has identical contents.

### Best browser candidate to investigate

**WPE WebKit / WPEPlatform** is the strongest embedded-browser candidate found so far. It is an embedded-focused WebKit port. Current WPE documentation says WPEPlatform can drive DRM/KMS, Wayland and headless output; the legacy Cog launcher is not required for new WPEPlatform integrations. Cog is a small single-window launcher with no browser chrome, intended as an embedded web-app container.

Sources:
- [WPE WebKit overview and FAQ](https://wpewebkit.org/about/faq.html)
- [WPE build and platform documentation](https://wpewebkit.org/about/get-wpe.html)
- [Cog Debian package description](https://packages.debian.org/en/trixie/web/cog)

**Fit assessment: adapt/investigate, not approved for integration.** Y2 already has DRM/GBM/EGL/GLES and Lima, which makes the display path worth testing. However, WPE is a substantial browser engine, is not present in the current production defconfig, and must be evaluated for RAM/CPU, Buildroot integration, Mali-400/Lima support, JavaScript performance and TLS/certificate behavior. A small 480×360 screen does not make the browser engine itself small. Do not add it without a target cross-build and measured memory/runtime test. The exact WPE package/version available in the pinned Buildroot 2026.08 source has not yet been confirmed.

The AOSP CaptivePortalLogin source is a useful **behavioral reference**, not a port candidate: it demonstrates a dedicated WebView, JavaScript, cookies, back navigation, captive-portal URL acquisition and automatic dismissal when the network validates. It depends on Android framework APIs and WebView.

Sources:
- [AOSP CaptivePortalLoginActivity](https://android.googlesource.com/platform/packages/modules/CaptivePortalLogin/+/90e894486700d4d1b61e8cf326e81a94467a1f40/src/com/android/captiveportallogin/CaptivePortalLoginActivity.java)
- [AOSP NetworkMonitor](https://android.googlesource.com/platform/packages/modules/NetworkStack/+/refs/heads/main/src/com/android/server/connectivity/NetworkMonitor.java)
- [Android network stack architecture](https://source.android.com/docs/core/ota/modular-system/networking)

### Detection recommendation

Reuse the existing connectivity supervisor and Wi-Fi state reporting. Add a bounded HTTP canary request to a controlled endpoint with a known exact response, distinguish a normal response from redirects/interception, and retain the redirect/login URL only for the current network/lease generation. DNS-only status is insufficient. Consider RFC 8908 Captive Portal API / RFC 8910 DHCP or RA signalling when available, but do not assume access points provide it.

Source: [RFC 8952 Captive Portal Architecture](https://www.rfc-editor.org/rfc/rfc8952.pdf).

For the UI, prefer a dedicated, temporary WPE surface with a strict navigation policy and a manual Wi-Fi Settings entry. Never silently turn it into unrestricted browsing. If WPE fails target cost/compatibility tests, use a phone-assisted sign-in fallback (show a QR code or URL while the phone joins the same network); a text-only browser is unlikely to handle common JavaScript-heavy portals.

**Open questions:** exact WPE package/version availability in the Y2Linux Buildroot tree; whether WPEPlatform's DRM backend can use the Lima/GBM path; measured peak memory on MT6582; how to provide a usable on-screen keyboard and physical-wheel focus model.

## 2. GIF in Videos

### Verified existing integration seams

Y2Reborn already has a separate Videos list and a separate video reader:
- UI: `crates/reborn-ui/src/views_videos.rs`.
- Reader and playback timing: `app/reborn/src/video.rs`.
- Native FFmpeg video reader: `crates/reborn-media/native/video.c`.
- The existing video reader calls `Video::open(...)`, repeatedly obtains `next_picture()`, converts to RGBA, and uploads a frame to the Videos/Now Playing UI.

Sources:
- [Videos UI](https://github.com/jaykidd13/Y2Reborn/blob/main/crates/reborn-ui/src/views_videos.rs)
- [App video reader](https://github.com/jaykidd13/Y2Reborn/blob/main/app/reborn/src/video.rs)
- [Native video decoder](https://github.com/jaykidd13/Y2Reborn/blob/main/crates/reborn-media/native/video.c)

The current native video codec allow-list contains H.264, MPEG-4, H.263, MSMPEG4V3, VP8 and VP9. The production FFmpeg config explicitly lists allowed decoders and demuxers; its decoder list does **not** include GIF, and its demuxer list does **not** include GIF. The media audio admission path rejects a file with a picture stream and no audio. The existing video reader is synchronized to an audio clock.

Source: [Y2 production defconfig, FFmpeg section](https://github.com/SchulzCode/Y2Linux/blob/main/buildroot/configs/y2_production_defconfig), blob `5bbe8281f763b004292d1d74c788e791319f65d9`.

### Reuse recommendation

**First candidate: extend the existing FFmpeg-backed video reader, not introduce a new GIF library.** GIF demuxing/decoding is a natural FFmpeg capability, but this target's explicit Buildroot allow-lists omit it today. A narrow proof should verify the exact FFmpeg version and enablement options, add GIF demuxer/decoder in a disposable build, and test representative files.

Do not just add GIF to `rb_video_codec`: GIF is silent and the existing reader is synchronized to a song/audio clock. The media library currently rejects video-only files. The adaptation therefore needs a silent animation clock and a video-library classification path, while retaining the current decoder, frame conversion, rendering and Videos UI where possible. Bound dimensions, frame count, decoded memory, frame delay and total decode time. Decode incrementally; do not pre-decode every full-resolution frame.

Animated WebP and APNG are separate follow-up decisions. Although the FFmpeg decoder allow-list includes `webp`, the demuxer allow-list does not include WebP or APNG, and that alone is not proof of animated-container support. Defer them until GIF is proven on target.

## 3. Podcast UI/player reuse

The branch already contains a backend foundation: feed parsing/fetching, podcast-only speed state, queue state and OPML export. The remaining work is runtime playback integration and UI. Do not replace that foundation without a concrete defect.

Candidate sources:
- [podcast-tui](https://github.com/lqdev/podcast-tui): MIT-licensed Rust podcast application. Its current `Cargo.toml` uses Ratatui 0.29, Crossterm, Tokio, Reqwest, Rodio, Feed-RS, Quick-XML, Image and ID3. It offers a lot of workflow reference but its terminal UI and Rodio playback stack are not a direct fit for the Y2 renderer and existing media engine. Selectively inspect state/workflow code; do not import its full dependency graph.
- [OpenPod](https://github.com/schreck/openpod): Apache-2.0 Android application with an unusually close screen map (Recent, History, Downloads, Podcasts, episode list, mini-player/full player), OPML and per-episode resume. Its Kotlin/Compose/Android Media3, Room, Hilt and Coil stack is **reference only**, but its screen breakdown is a strong product/interaction reference.
- [pdcst](https://heider.cc/pdcst/): Rust terminal player with a queue, resume state and pitch-corrected speed. Useful to investigate for isolated playback-state ideas; its keyboard-first terminal interface is not a direct fit for the Y2 wheel UI.

Sources:
- [podcast-tui Cargo manifest](https://github.com/lqdev/podcast-tui/blob/main/Cargo.toml), blob `b91f0a47388d1b211424cfd303929bfab714503b`.
- [OpenPod architecture and screens](https://github.com/schreck/openpod).
- [pdcst project](https://heider.cc/pdcst/).

Recommendation: reuse the existing Y2Reborn screen/navigation/player components and selectively adapt small, license-compatible state/workflow code from a Rust candidate. Do not port an entire Ratatui or Android UI stack into the renderer.

## 4. Reuse-first implementation order

1. **Captive portal detection + architecture proof:** trace current connectivity events and add no code until the existing endpoint/status flow is mapped; prototype WPE only in a disposable Buildroot branch and measure it.
2. **GIF decoder proof:** use the existing FFmpeg stack and a representative fixture set; prove silent timing and Videos classification before UI work.
3. **Podcast UI/player port map:** choose reusable state/workflow components after comparing source, license and dependency graph; then wire existing podcast state to the current runtime.
4. **WebP/APNG and broader codec support:** only after the first GIF proof and exact target FFmpeg configuration are verified.

## 5. Confidence and limitations

- **High confidence:** current Y2 production defconfig has no listed WPE/Cog/browser package; its FFmpeg decoder/demuxer allow-lists omit GIF; current network contract's DNS check is explicitly not captive-portal detection; current Reborn video reader is audio-clock synchronized.
- **Medium confidence:** WPE is the best on-device browser candidate to prototype, subject to significant resource and graphics validation.
- **Medium confidence:** existing FFmpeg is the best first GIF decoder to reuse, subject to confirming the exact target build and animation semantics.
- **Not established:** installed image package inventory for the user's exact player; WPE target build viability; portal detection behavior against real hotel/airport networks; GIF performance on the physical player; any device-side behavior.
- No source code, dependencies, Buildroot configuration, firmware or device data were changed by this research note.
