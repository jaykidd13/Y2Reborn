# NetSurf captive-portal process design

**Status:** source-backed feasibility design; not a build or device validation.

## Decision

Prototype NetSurf's existing framebuffer frontend as a separate process, not as a library embedded in Reborn. **Do not assume its current tree has a working Linux framebuffer backend.** The checked-in NetSurf Makefile defaults still mention `linux`, but current libnsfb has no Linux provider; the old provider was removed in 2018 because it was broken. The current libnsfb supports RAM, SDL, XCB, VNC and Wayland surfaces. NetSurf remains a useful rendering engine, but we must first supply a working output/input provider. The preferred proof is either a repaired fbdev+evdev libnsfb provider or SDL fbcon if Buildroot can support it.

NetSurf is GPL-2.0 with an OpenSSL linking exception in its current COPYING file. Keep it a separately packaged executable and preserve its license/source obligations. This is not legal advice; distribution review is required before shipping.

## NetSurf backend compatibility finding

The current `netsurf-browser/libnsfb` source tree's `src/surface/Makefile` includes only `surface.c`, `ram.c`, and optional SDL, XCB, VNC and Wayland providers. It does not compile `linux.c`. GitHub history identifies commit `b2bb565402143c2b63d00ac8c89e3197ffe5354f` (2018-07-29), which removed the old Linux and ABLE providers as broken. The historical MIT-licensed Linux provider is not a drop-in: it checks `mmap()` failure against NULL instead of `MAP_FAILED`, calls `munmap()` with length zero, and its input callback is a stub returning false. It also does not implement the Y2 wheel/button input path. A repair would need to validate `fb_fix_screeninfo`/`fb_var_screeninfo`, line length, offsets, pixel format and mapped size, handle `MAP_FAILED`, unmap the exact length, and translate Y2 evdev events into NetSurf/libnsfb events. Alternatively, add SDL with fbcon support and use libnsfb's maintained SDL provider; the current Y2 production defconfig does not select SDL. Neither backend is yet proven.

## Y2 display evidence

- The Y2 production kernel configuration enables `CONFIG_FB`, `CONFIG_DRM`, `CONFIG_DRM_FBDEV_EMULATION`, and `CONFIG_INPUT_EVDEV`.
- The production display init script checks `/sys/class/graphics/fb0/blank` and unblanks it when no Reborn splash executable is present. This is source evidence that the fbdev node is expected in the normal platform design; exact runtime availability must still be checked on the target image.
- Reborn's splash service opens the MediaTek DRM device, calls `drmSetMaster`, allocates a dumb buffer, and drives scanout. On its READY handshake it calls `drmDropMaster`, responds `RELEASED 1`, then waits for Reborn's `PRESENTED 1` before closing its retained framebuffer objects.
- Reborn already has a bounded Unix-socket splash handoff protocol in `crates/reborn-graphics/native/splash-handoff.h`. That protocol is specifically for splash-to-Reborn startup and must not be misused as a generic browser handoff.

## Separate-process lifecycle

1. Reborn detects a fresh, validated captive-portal URL from the existing Wi-Fi status contract. Never accept an arbitrary URL from UI state or a stale probe.
2. User explicitly chooses **Open sign-in page**. Do not launch a browser automatically on every connection or redirect.
3. Reborn snapshots its UI/player state and suspends visual rendering. Audio may continue if the platform's audio policy allows it; no music/podcast queue changes.
4. Reborn relinquishes DRM master using the existing graphics ownership boundary. The exact safe API is not yet exposed as a reusable suspend/resume pair; add one rather than reaching into raw FDs from the UI.
5. Reborn spawns `netsurf-fb` as a child process with a fixed, validated start URL, private writable profile/cache directories, a bounded environment, and no shell interpolation. The process uses Linux fbdev and evdev input.
6. Browser exit, timeout, child crash, or user cancel all return through one cleanup path. Reborn reacquires DRM master, recreates/revalidates scanout, redraws the saved screen, and restores the previous input focus.
7. Only after Reborn has presented its first frame should it signal any splash/display helper that the new owner is visible. Do not close the old scanout buffer before the replacement is active.

## Security boundaries

- Accept only validated HTTP(S) portal URLs from the platform producer. Reject credentials, control characters, invalid ports, non-HTTP schemes, and oversized URLs.
- Do not pass URL through a shell. Use `Command::new` with a single URL argument.
- Run under the existing unprivileged Reborn user; no root browser.
- Give NetSurf a dedicated profile directory with bounded storage. Cookies and portal state should be cleared or retained according to an explicit privacy policy.
- Do not share Reborn's private config, token files, or environment secrets with the browser.
- Keep TLS verification enabled. Never globally disable certificate checks to make a portal login work.
- A captive portal's TLS interception may produce a certificate error. Show that error and let the user decide; do not silently downgrade HTTPS.
- Bound browser runtime, child process lifetime, profile size, and output logs. Ensure cancellation kills and reaps the child.
- The portal URL may be local/private network; this is expected, but redirects must remain HTTP(S) and the user must see the destination.

## Input and UX

NetSurf's framebuffer frontend includes its own framebuffer toolkit and on-screen keyboard assets. This is promising for a 480×360 player without a touch screen. It still needs an explicit Y2 input map:
- wheel detents: focus/scroll;
- wheel press: activate;
- back: browser back, then close confirmation;
- menu: focus address/toolbar or open compact menu;
- long press: cancel/return to Reborn.

Verify these against the actual event devices and Reborn input map; do not assume NetSurf's default mouse bindings match the wheel.

## Build and footprint plan

1. Choose one provider experiment: repair the historical MIT fbdev provider and add evdev input, or cross-build SDL with fbcon and use the maintained SDL provider.
2. Cross-build NetSurf and libnsfb using the exact Y2 Buildroot toolchain and ARMv7 ABI.
3. Disable X11/VNC/Wayland and optional printing/PDF support; explicitly select the provider that was actually built.
4. Keep NetSurf resources, messages, and fonts on the SD card if the browser can operate with removable storage; define a safe no-card fallback.
5. Inventory actual dependencies and dynamic links; do not assume the desktop frontend's dependencies are the same as framebuffer.
6. Record executable size, total installed resources, peak RSS, idle RSS, startup time, and CPU on a test image.
7. Test a local portal fixture: redirect, simple HTML form, cookies, keyboard entry, JavaScript-dependent page, logout, timeout, browser crash, and return to Reborn.
8. Only then decide whether it belongs in the production image or as an optional SD-card component.

## Hard blockers / go-no-go gates

- **No Y2Linux fork is currently available in the user's GitHub account.** Do not write to upstream `SchulzCode/Y2Linux`. A Buildroot package cannot be landed safely until the user-owned fork or explicit upstream permission exists.
- The current libnsfb tree has no Linux fbdev provider; the stale Makefile comment is not proof of support. A repaired fbdev+evdev provider or SDL fbcon must be implemented and built first.
- Kernel config alone does not prove the running image exposes a working `/dev/fb0` with correct 480×360 geometry while Reborn is suspended.
- The existing splash handoff is one-way startup ownership transfer, not a generic multi-client display manager. A separate Reborn graphics suspend/resume API and child-process lifecycle must be implemented and tested.
- No browser process should be started on the user's player until the process lifecycle, display ownership, and recovery path are proven on a disposable test image.

## Reuse and license notes

- Reuse NetSurf's own framebuffer frontend and libnsfb rather than writing an HTML/CSS/JS renderer.
- Do not copy code from the unlicensed `y2linux-vpod` repository. Its NetSurf launcher is a reference only.
- Keep NetSurf as a separate executable. Review GPL-2.0 distribution/source obligations and the OpenSSL exception before packaging.
- This design adds no dependencies and makes no firmware or device changes.
