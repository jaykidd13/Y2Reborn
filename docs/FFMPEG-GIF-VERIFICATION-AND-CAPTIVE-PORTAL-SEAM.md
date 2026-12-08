# FFmpeg GIF target check and captive-portal implementation seam

**Scope:** source-level verification and next-slice design. No firmware, device, Buildroot, dependency, or playback changes.

## 1. FFmpeg / GIF verification

### Verified in the connected Y2Linux main source snapshot

- Y2Reborn branch `work/podcast-gif-feature-integration` pins `FFMPEG_VERSION` to `9.0.2`.
- Y2Linux `main`'s `buildroot/configs/y2_production_defconfig` enables FFmpeg and `libswscale`.
- Its configured decoder list contains audio decoders, MJPEG/PNG/WebP artwork decoders, film decoders (H.264, MPEG-4, H.263/MSMPEG4v3, VP8/VP9), and subtitle decoders. It does **not** contain `gif`.
- Its configured demuxer list contains FLAC/MP3/MOV/OGG/WAV/AAC/AIFF/APE/WV/Matroska/AVI and subtitle demuxers. It does **not** contain `gif`.
- FFmpeg CLI, ffprobe, encoders, muxers, network protocols and libavdevice are intentionally disabled. The configured protocol list is `file` only.
- `tools/production/verify-ffmpeg.py` verifies the generated FFmpeg component header and target library boundary. GIF is not in its required demuxer or decoder sets, so the existing release verifier does not currently enforce GIF availability.
- Reborn's `crates/reborn-media/native/video.c` already uses the FFmpeg video decoder and libswscale frame conversion path. That does not help until the GIF demuxer and decoder are compiled into the target FFmpeg libraries.

### Release identity caveat

The GitHub connector can fetch the Y2Linux `main` snapshot, whose `docs/CURRENT_PLATFORM_STATE.md` identifies Beta 9.3.24 / Baseline 235, not the user's installed Beta 9.3.58 / Baseline 311. GitHub commit search identifies the 9.3.58 release commit as `e9a1fc8fee2a1d50c5845059b04b3b9412786d2d` and the subsequent report commit as `9e9dc290b574b3184a4ee691956fcb998f0f2d1be`, but the GitHub file/commit API returned “no commit found” for those refs during this pass. Search indexing surfaced the production defconfig at the latter commit with the same explicit FFmpeg decoder/demuxer lists and no GIF entry; however, I could not fetch the complete file by that ref to independently verify every line.

**Conclusion:** GIF is absent from the fetched production configuration and absent from the indexed Beta 9.3.58 production-list excerpt. This is strong source evidence that GIF is not enabled, but not a runtime inspection of the installed player's actual libraries. Do not claim device-level verification.

### Correct GIF implementation consequence

1. Add `gif` to the FFmpeg demuxer and decoder allowlists only after confirming FFmpeg 9.0.2 recognizes the exact component names and the Buildroot package emits both `CONFIG_GIF_DEMUXER` and `CONFIG_GIF_DECODER`.
2. Extend `tools/production/verify-ffmpeg.py` to require both components in generated `config_components.h` and runtime component inventory.
3. Keep GIF out of the audio Track / `MediaFile::open` path; the audio inspection path requires an audio stream.
4. Add a visual-only library record and Videos route, plus an independent monotonic animation clock. Reuse the existing frame conversion path only after the target build proves the decoder exists.
5. Gate the change on host fixture tests, generated-config verification, ARM cross-build/QEMU, then bounded on-device memory/CPU/playback tests.

Do not add GIF to artwork decoders as a substitute: artwork is a still-image path and does not establish animated playback support.

## 2. Next useful engineering slice: captive-portal detection contract

This is the next bounded slice because the platform already owns network readiness and publishes a versioned `/run/y2/network.json` record, while Reborn already maps readiness into user-facing Wi-Fi problems. It can be implemented independently of the browser choice.

### Existing seams verified in source

- Y2Linux `platform/crates/y2-platform/src/commands/connectivity/wifi/dns.rs` probes `pool.ntp.org` with libc `getaddrinfo`, bounds the wait, and validates that the lease/association did not change during the probe.
- `platform/crates/y2-platform/src/commands/observation/snapshot/wifi.rs` declares `Online` when association, address, default route, and fresh DNS probe all succeed. DNS success alone cannot establish unrestricted HTTP access.
- `platform/crates/y2-platform/src/commands/service/daemon.rs` runs the DNS schedule and atomically publishes `/run/y2/network.json` each service pass.
- Y2Reborn `crates/y2p-contract/src/network.rs` deserializes the published network record leniently. Additive unknown JSON fields are ignored by this struct today.
- Y2Reborn `crates/reborn-platform/src/wifi.rs` validates record boot ID, monotonic freshness, live association, and IP before accepting readiness. Its `problem()` maps current readiness failures to user-facing `WifiProblem` variants.
- `WifiProblem` currently has no captive-portal variant.

### Recommended first slice (no browser)

Add a bounded HTTP canary to Y2Linux's existing connectivity readiness worker, alongside DNS, and publish an explicit portal state. The canary must be a plain HTTP endpoint with a documented expected response (for example, a dedicated 204 endpoint); redirects, unexpected status, or a changed response body are evidence of interception, not a successful unrestricted connection.

Suggested additive record fields (final names/schema to be agreed by both repositories before implementation):

- `http_probe_state`: `unknown | clear | redirected | unexpected | failed`
- `portal_detected`: boolean, true only when an HTTP response demonstrably differs from the expected canary response in a way consistent with interception
- `portal_url`: optional redirect URL, strictly bounded and treated as untrusted input
- `http_probe_monotonic_s`: timestamp
- association/lease identity matching the DNS probe (boot ID, epoch, BSSID, IP)

Do not make DNS success equivalent to Internet access. Do not downgrade Wi-Fi association or discard the lease merely because the canary is redirected. Preserve an explicit distinction between:
- Wi-Fi associated and has an IP;
- DNS available;
- HTTP canary clear;
- captive portal suspected;
- probe unavailable/unknown.

Reborn should surface a dedicated **Sign in to Wi-Fi** action only for a fresh portal observation that matches the current association and IP. A failed/unavailable HTTP probe must not automatically be labeled a captive portal. Keep a manual entry in Wi-Fi Settings because canaries cannot detect every portal.

### Safety and reliability constraints

- Use a fixed, owner-controlled HTTP canary URL; do not fetch an arbitrary URL supplied by a portal.
- No credentials, cookies, or portal form data are collected by the detection probe.
- Bound connection time, response bytes, redirects, and retry cadence; do not follow redirects during detection.
- Bind results to the same boot/association/lease identity and monotonic freshness model as DNS.
- Treat the redirect URL as untrusted; validate allowed schemes and length before a future browser handoff.
- Do not require TLS to be valid for the canary. The platform starts time synchronization only after Online today, so using HTTPS to diagnose a portal can create a clock/certificate bootstrap failure.
- Avoid a high-frequency probe that burns Wi-Fi airtime or delays the existing service loop.

### Browser remains a separate follow-up

Do not bundle a browser engine into the detection change. NetSurf framebuffer feasibility remains unproven on the target. First ship and validate the detection/status seam, then prototype a restricted browser as a separate disposable child process with measured RAM/CPU and a clear return-to-Wi-Fi-settings path. QR/phone handoff is only a fallback: it may authorize the phone's MAC rather than the Y2's.

## 3. Recommended execution order

1. **Now:** implement and test the platform HTTP-canary/status contract in the Y2Linux repository (requires an authorized write path there), plus additive Reborn parsing and a user-facing problem/action.
2. **In parallel:** prepare the GIF FFmpeg 9.0.2 config-verifier delta, but do not ship it until the exact Beta 9.3.58 generated/runtime configuration is confirmed.
3. Port the podcast UI from the same-architecture `samanz/Y2Reborn` `up/podcasts` branch after checking its license and source ancestry.
4. Only then prototype NetSurf/framebuffer or another browser surface.

## Sources inspected

- Y2Reborn: `FFMPEG_VERSION`, `crates/reborn-media/native/media.c`, `crates/reborn-media/native/video.c`, `crates/reborn-core/src/platform.rs`, `crates/y2p-contract/src/network.rs`, `crates/reborn-platform/src/wifi.rs`.
- Y2Linux: `buildroot/configs/y2_production_defconfig`, `tools/production/verify-ffmpeg.py`, `platform/crates/y2-platform/src/commands/connectivity/wifi/dns.rs`, `platform/crates/y2-platform/src/commands/observation/snapshot/wifi.rs`, `platform/crates/y2-platform/src/commands/service/daemon.rs`, `docs/CURRENT_PLATFORM_STATE.md`.
