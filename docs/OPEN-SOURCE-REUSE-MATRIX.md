# Open-source reuse matrix

<!-- knowledge-base-scope: engineering-plan -->

The goal is to port the smallest useful, compatible pieces rather than recreate mature subsystems or import entire applications.

## Candidate matrix

| Project | Reuse target | License / constraint | Recommendation |
|---|---|---|---|
| [Studio Pocket](https://github.com/MYO-Studio/studio-pocket) | Innioasis Y2 hardware, recovery and installation knowledge | GPL-3.0-only; do not copy code into the MIT tree without explicit license approval | Hardware reference first |
| [AntennaPod](https://github.com/AntennaPod/AntennaPod) | Feed parsing, episode identity, queue, download lifecycle, playback semantics | Android app; port domain logic only after per-file license and dependency review | High-value podcast reference |
| [PinePods](https://github.com/madeofpendletonwool/PinePods) | Rust podcast data model, OPML, history, queue and variable-speed behavior | GPL-3.0; server architecture is not suitable for direct port | Reference behavior, avoid wholesale copy |
| [Symphonia](https://github.com/SymphoniaAudio/Symphonia) | Pure-Rust audio demux/decode for any future decoder gaps | MPL-2.0; compare ARM performance and binary size against current FFmpeg membrane | Evaluate only for a demonstrated format gap |
| [gif](https://github.com/image-rs/image/tree/main/gif) | Streaming GIF frames and per-frame decoder memory limits | MIT/Apache-2.0; caller must impose total frame/time/byte limits | Strong lightweight candidate |
| [fabric_gif](https://docs.rs/fabric_gif/latest/fabric_gif/) | Dependency-free GIF decode, composited animation and explicit whole-animation limits | MIT/Apache-2.0; decodes the full animation, so keep strict total pixel budget | Good bounded fixture/prototype candidate |
| [zengif](https://github.com/imazen/zengif) | Streaming decode, memory accounting, cancellation and disposal handling | Default features include AGPL-3.0-or-later; permissive-only feature configuration required | Strong technical reference; license-gated |
| [WPE WebKit](https://wpewebkit.org/) | Modern HTML/CSS/JavaScript for captive portal login | Large platform integration and runtime footprint; benchmark on ARMv7 | Browser engine candidate |
| [Cog](https://github.com/Igalia/cog) | Minimal WPE application launcher | MIT; legacy Cog depends on WPE WebKit and WPEBackend-fdo; not a browser engine itself | Evaluate with WPE, not alone |
| [NetSurf](https://www.netsurf-browser.org/) | Smaller browser implementation | Modern portal JavaScript compatibility uncertain | Fallback feasibility test |
| [captive-browser](https://github.com/FiloSottile/captive-browser) | Isolated captive-session design | Chrome-based; too heavy as a direct device dependency | Architecture reference only |

## Reuse rules

1. Prefer the Y2-specific upstream implementation or compatible-device implementation first.
2. Port algorithms and isolated modules, not whole applications.
3. Record exact upstream commit/tag, source path, license, attribution and dependency tree.
4. Do not import GPL/AGPL code into this MIT project without an explicit owner decision.
5. Measure ARMv7 buildability, binary-size delta, peak RSS, CPU use and startup latency.
6. Preserve the existing FFmpeg media membrane and hardware decoder path.
7. Every untrusted media parser must have input, dimensions, decoded-memory, frame-count and cancellation limits.

## Current findings

- Y2Reborn already has a separate picture-only FFmpeg worker synchronized to the audio clock and an RGBA renderer path.
- The Y2Linux production profile pins FFmpeg 9.0.2 and deliberately limits enabled components. GIF is currently absent from the production demuxer/decoder allow-list and its verifier.
- The podcast implementation is already being integrated into Y2Reborn; AntennaPod and PinePods are reference implementations for targeted behavior review, not a reason to replace the existing work.
- Studio Pocket is especially useful as a device-specific compatibility reference, but its GPL-3.0-only license is incompatible with casual code copying into the MIT tree.
