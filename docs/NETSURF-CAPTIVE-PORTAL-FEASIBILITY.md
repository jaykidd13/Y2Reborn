# NetSurf captive-portal browser feasibility note

**Status:** source/documentation reconnaissance only. No code, dependency, Buildroot, firmware, or device changes.

## Executive finding

NetSurf is a more concrete lightweight-browser prototype candidate than an unspecified browser shell because upstream maintains a dedicated framebuffer frontend and a modular C rendering stack. It is **not yet a viable drop-in captive-portal solution** for Y2.

The most relevant reuse target is the NetSurf framebuffer frontend (`TARGET=framebuffer`) plus its `libnsfb` display abstraction, launched as a separate, short-lived process. Upstream documents Linux framebuffer support and a framebuffer build target. This gives us a plausible route to a temporary login window without embedding browser state into the Reborn process.

However, the Y2 display path currently uses DRM/GBM/EGL/GLES/Lima rather than an established Linux fbdev application path in the material inspected so far. We have not verified that the installed image exposes a usable `/dev/fb0`, that libnsfb's DRM provider exists, or that NetSurf's framebuffer frontend can use the device's input and keyboard stack. The published framebuffer guide is old (2014), so a current cross-build is essential.

## Candidate evidence

- [NetSurf framebuffer build instructions](https://github.com/netsurf-browser/netsurf/blob/master/docs/building-Framebuffer.md): describes `make TARGET=framebuffer`, the `nsfb` executable, Linux framebuffer support and optional SDL frontend.
- [NetSurf quick-start](https://github.com/netsurf-browser/netsurf/blob/master/docs/quick-start.md): documents framebuffer build and cross-compilation workflow.
- [libnsfb project](https://www.netsurf-browser.org/projects/libnsfb/): C framebuffer abstraction; documented providers include Linux framebuffer, X, SDL, VNC and ABLE framebuffer.
- [NetSurf internal library build manifest](https://github.com/netsurf-browser/netsurf/blob/master/docs/env.sh): identifies core dependencies including libwapcaplet, libparserutils, libhubbub, libdom, libcss, libnsgif, libnsbmp, libnsutils, libnspsl and libnslog; generic Unix builds may additionally pull libsvgtiny, libnsfb, librosprite and nsgenbind.
- [NetSurf license](https://www.netsurf-browser.org/about/licence): browser source is GPL-2.0 with a stated OpenSSL linking exception; artwork is MIT.
- [libnsfb license](https://www.netsurf-browser.org/projects/libnsfb/): MIT.
- [libnsgif license](https://www.netsurf-browser.org/projects/libnsgif/): MIT.

The browser and the framebuffer library must be treated as separate licensing decisions. Reusing only MIT libnsfb or libnsgif does not require adopting the browser's GPL-2.0 code. Importing or distributing NetSurf itself does raise GPL-2.0 source and distribution obligations; legal review is warranted before choosing that route.

## Fit against Y2

| Requirement | Evidence / current assessment |
|---|---|
| Separate process | Feasible architecture in principle; not yet wired or measured |
| Linux framebuffer output | Supported upstream; Y2 fbdev availability unverified |
| Current Y2 DRM/GBM/Lima output | No verified NetSurf provider for this exact path |
| 480×360 wheel navigation | Requires custom frontend/input integration or external input bridge |
| JavaScript-heavy portals | Not yet demonstrated on the selected framebuffer build |
| Cookies, redirects, TLS and form behavior | Must be tested against representative portals; no compatibility claim |
| Memory/CPU on MT6582, ~1 GB RAM | Unknown; must measure peak RSS and responsiveness |
| License | Browser GPL-2.0 + OpenSSL exception; libnsfb MIT |

A separate process improves fault containment and lets the player suspend/terminate the login surface cleanly. It does not by itself sandbox network access, constrain memory, or guarantee a low memory footprint. A process boundary should be paired with explicit navigation policy, bounded lifetime, resource limits where supported, and a narrow IPC contract.

## Comparison with WPE

- **NetSurf framebuffer:** potentially smaller and simpler to launch as an external process, with a documented fbdev frontend. The trade-off is uncertain modern portal compatibility and a GPL-2.0 browser license.
- **WPE WebKit:** more credible modern web compatibility and a dedicated embedded engine, but much heavier integration and runtime cost; no WPE/Cog package was found in the inspected Y2 production defconfig.
- **AOSP CaptivePortalLogin:** behavior reference only. It relies on Android WebView/framework APIs and is not a Linux port candidate for this runtime.

Neither browser is approved for integration. Do not add either to Buildroot until a disposable cross-build and device-resource test prove the path.

## Recommended proof sequence

1. Inspect the exact Beta 9.3.58 root filesystem/build artifacts for `/dev/fb0`, fbdev kernel support, input devices, font resources, available TLS/certificate libraries and memory headroom. Do not infer this from a newer or older source snapshot.
2. Build NetSurf framebuffer for the pinned ARMv7 hard-float toolchain in a disposable host workspace, without changing the production Buildroot configuration.
3. Confirm which frontend providers are actually compiled. If it requires fbdev, verify that the Y2 image exposes a working framebuffer and that opening it does not conflict with the compositor/player display ownership.
4. Test a small representative portal corpus: plain HTML form, redirect chain, cookie-backed session, JavaScript form, HTTPS page with valid certificate, invalid certificate, and a portal that requires a modern unsupported feature. Record failures rather than weakening TLS checks.
5. Measure idle and peak RSS, CPU, first paint, input latency and return-to-player time on the target. Terminate the browser and verify the player recovers its display/input state.
6. Only if NetSurf fails portal compatibility should WPE receive a comparable isolated prototype; compare measured results rather than assumptions.

## Security and UX constraints

- Launch only after explicit user action or a high-confidence portal signal; retain a manual Wi-Fi Settings entry.
- Open only the current portal URL and same-origin redirects by default; provide a clear back/cancel/refresh action.
- Do not silently accept invalid TLS certificates or persist credentials outside the portal's normal session storage.
- Treat portal URLs and redirect targets as untrusted. Bound URL length, navigation count, response size, request time and browser lifetime.
- Do not expose address-bar/general browsing functionality.
- On unsupported portals, offer a clear phone-assisted/manual fallback. A QR/phone fallback may fail on MAC-address-authorized networks, so explain that limitation.

## Next engineering slice

Before any browser implementation, finish the platform's independent HTTP-canary status contract described in [FFMPEG-GIF-VERIFICATION-AND-CAPTIVE-PORTAL-SEAM.md](FFMPEG-GIF-VERIFICATION-AND-CAPTIVE-PORTAL-SEAM.md). Then run a **read-only target inventory** for fbdev and input support and prepare a disposable NetSurf cross-build. The browser prototype should remain separate from the detection/status change.

**Confidence:** high that upstream has a framebuffer frontend and that the browser is GPL-2.0; medium that it is worth a prototype; low/unknown for Y2 display integration, JavaScript portal compatibility, resource cost and physical-device behavior.
