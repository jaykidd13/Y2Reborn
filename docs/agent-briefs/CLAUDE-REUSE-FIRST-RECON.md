# Claude assignment: reuse-first compatibility and captive-portal reconnaissance

**Repository:** `jaykidd13/Y2Reborn`  
**Working branch:** `work/podcast-gif-feature-integration`  
**Priority:** produce an evidence-backed implementation plan, not speculative new code.

## Mission

The project owner has explicitly changed the engineering approach:

> Prefer borrowing and adapting proven code from compatible devices and mature open-source projects. Do not invent a new implementation when a close-enough implementation already exists. Write new code only for device-specific glue or genuine gaps.

Investigate the closest compatible devices, firmware projects, and open-source applications for the features below. Identify the best upstream implementation(s), compare them against this repository and Y2Linux, and recommend the smallest safe porting path.

## Target environment (known facts; verify current tree before relying on them)

- Innioasis Y2 running Y2Linux + Y2Reborn, not a normal Android phone.
- Y2Reborn is Rust, FFmpeg, OpenGL ES, SQLite; target build is supplied by Y2Linux Buildroot cross-compilation.
- Device UI is 480x360 with a physical click wheel/buttons; constrained memory/CPU.
- User has Y2Reborn 1.0 Beta 9.3.58 installed.
- Existing video library/player must be extended, not replaced.
- GIF playback belongs in **Videos**, never Podcasts or Songs/music queue.
- Podcasts need a simplified Podcast Addict-like experience, not a full clone.
- User wants a temporary Wi-Fi captive-portal login window, not a general-purpose browser.
- No firmware flashing, device installation, or changes to personal device data are authorized.

## Workstream A — closest compatible-device implementations

Search first for implementations on:
1. Other Innioasis/Timmkoo players and firmware families, especially Y1/Y2/Y2Player/Rockbox/community firmware where hardware/software overlap is real.
2. Y2Linux and Y2Reborn upstream history, branches, forks, and sibling projects.
3. Other embedded Linux media players with similar ARM/Buildroot/FFmpeg constraints and small physical-button displays.
4. Mature open-source podcast players and video/GIF players only where their architecture/dependencies can realistically be adapted.

Do not rank a project highly merely because it has the desired feature. Compare CPU architecture, OS/runtime, UI toolkit, media backend, target memory, screen/input model, dependency footprint, license, maintenance, and build integration.

## Workstream B — Wi-Fi captive portal mini-browser (high priority)

Find the best existing implementation to adapt for Y2Linux. Inspect:
- Y2Linux Wi-Fi/network stack and current connection UI.
- Whether NetworkManager, ConnMan, wpa_supplicant, systemd-networkd, or custom scripts are actually present. Do not assume.
- Whether the device already has a usable browser engine, WebKit/GTK, Qt WebEngine, Chromium, WebView, or any HTML renderer. Do not assume.
- Existing captive-portal detection mechanisms and how they expose the redirect/login URL.
- AOSP CaptivePortalLogin as a behavioral reference only unless an Android runtime is actually present.
- Lightweight Linux captive-portal projects and embedded browser/webview options.

**Verified starting evidence from Y2Linux source (Claude must re-check the current branch):** the Y2Linux network contract says `wpa_supplicant` owns saved-network association/reconnect and the platform owns a single `udhcpc` DHCP lifecycle. Its “Online” determination includes a successful DNS query to `pool.ntp.org`, but the same document explicitly says that this is only a resolver check and is **not proof of unrestricted Internet access or absence of a captive portal**. Relevant source: `SchulzCode/Y2Linux/docs/architecture/platform-network-time-v1.md`, observed at commit `9e9dc290b574b3184aee691956fcb998f0f2d1be`. This is a concrete gap to investigate, not proof that no other detection exists.

Desired owner experience:
1. User connects to a Wi-Fi network.
2. If internet access is blocked by a captive portal, show a clear “Sign in to Wi-Fi” action or automatically open a small dedicated login surface.
3. Render the portal page with cookies, redirects, JavaScript and form submission sufficient for common hotel/airport/guest Wi-Fi portals.
4. Let the user navigate back/refresh and submit credentials using the wheel/buttons and on-screen keyboard if needed.
5. Detect successful portal clearance and close the window, returning to the player.
6. Provide a manual “Sign in to Wi-Fi” entry in Wi-Fi settings even when automatic detection misses.
7. Close/cancel safely; never persist portal credentials beyond what the network's normal session cookies require; never expose a general browser or unrestricted browsing mode.
8. Handle no network, DNS failure, HTTPS/certificate errors, redirect loops, lost Wi-Fi, and portals that cannot be rendered on-device with a clear fallback (e.g. show URL/QR for phone sign-in).

Determine whether a lightweight browser surface can be reused from the existing system or whether a separate browser engine is too costly. Consider a phone-assisted fallback if on-device rendering is infeasible.

## Workstream C — media and podcast reuse

- GIF: find a compatible existing video/image animation decoder and UI flow. GIF must appear in Videos as a silent animated media item, with pause/resume/restart/loop behavior appropriate to the wheel. Preserve existing video playback and media-library behavior. Assess GIF, animated WebP and APNG separately; do not assume all are feasible.
- Podcasts: look for a close Rust implementation that can be adapted to the existing Y2Reborn architecture and UI. Existing backend foundation in this branch includes feed parsing/fetching, podcast-only speed state, independent queue state and OPML export. Avoid duplicating those pieces. Find reusable UI/player implementations and identify the exact code/dependencies that fit.
- Video compatibility: identify reusable FFmpeg configuration/codec/container changes for the actual Buildroot target. Do not infer target support from host FFmpeg.

## Required research process

1. Inspect this repository and its current branch first. Confirm exact files, current runtime, Wi-Fi stack, media APIs, UI toolkit, Cargo features/lockfile, Buildroot package versions and target configuration.
2. Search upstream repositories and compatible-device firmware. Prefer source code and build manifests over feature descriptions.
3. For every candidate, capture exact repository URL, commit/tag, license, relevant file paths/symbols, dependencies, architecture assumptions, and evidence of target support.
4. Build a compatibility matrix: **direct port / adapt with moderate work / reference only / reject**.
5. Check license compatibility and attribution obligations. Flag GPL/AGPL/copyleft implications before recommending any dependency or copied code. Do not copy code into this branch.
6. Where possible, inspect target Buildroot config and package availability. No device testing is possible during this assignment.

## Deliverables

Create `docs/REUSE-FIRST-RECONNAISSANCE.md` containing:

- Executive recommendation: top 1–2 candidates per feature and why.
- Compatible-device/project matrix with evidence and confidence.
- Captive-portal architecture recommendation, including concrete existing code to adapt, dependencies, UX flow, fallback, and security/privacy concerns.
- Podcast UI/player candidate and a component-by-component port map to current Y2Reborn.
- GIF/video candidate and exact integration seam into existing Videos UI/media backend.
- Rejected candidates and why (especially heavyweight or incompatible browser stacks).
- License/provenance table.
- Smallest implementation slices, ordered by value and risk.
- Explicit unknowns/blockers and commands/files that would resolve them.

## Boundaries

- This is a reconnaissance and architecture task. Do not implement features, add dependencies, change Cargo files, modify Buildroot, or alter existing code.
- Do not flash/install anything or touch device data.
- Do not present unverified assumptions as facts.
- Cite source URLs and exact paths/line references wherever possible.
- Finish with a concise handoff: recommended first port, expected files changed, risks, test plan, and a separate list of questions that genuinely require owner input.

## Acceptance criteria

- The result identifies real source code to reuse, not just product names or generic libraries.
- Captive portal is treated as a first-class feature and its current status in this codebase is verified.
- The recommendations account for the actual Y2 target rather than desktop/Linux generally.
- No new implementation is proposed where a compatible implementation can be adapted.
- No source files or dependencies are changed by this task.
