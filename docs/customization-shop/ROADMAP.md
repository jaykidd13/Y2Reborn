# Y2 Customization Shop roadmap

## Product goal

A one-stop, compatibility-aware customization hub for the Innioasis Y2: browse, preview, create, validate, package and safely install skins and related customization assets.

The first deliverable is the Reborn/Y2Linux skin collection. The longer-term hub should support other Y2 firmware families through separate adapters rather than pretending their theme formats are interchangeable.

## Reuse-first foundations

| Source | Reuse | Constraint |
| --- | --- | --- |
| [Y2Reborn](https://github.com/SchulzCode/Y2Reborn) | MIT skin renderer, format 1, shipped examples, host preview renderer and validation | Primary target; validate against the exact fork revision |
| [Innioasis Themes Gallery](https://themes.innioasis.app/) | Existing community catalog, theme previews and Theme Studio | Integrate or link where practical; avoid duplicating community infrastructure |
| [Classy](https://github.com/ClassyPlayer/Classy) | Same-device feature and interaction reference: click-wheel UI, Cover Flow, podcasts, audiobooks, video and wireless transfer | Current repository has a custom non-commercial license; no redistributed code/assets without permission or a separate license |
| [Innioasis Updater community tooling](https://github.com/y1-community/Innioasis-Updater) | Format-specific authoring references and compatibility knowledge | Preserve each firmware's distinct schema and installation contract |

## Compatibility matrix

| Firmware / platform | Theme format | Install convention | Adapter status |
| --- | --- | --- | --- |
| Reborn / Y2Linux | `skin.json`, format 1 | `Skins/<Name>/` on internal storage or SD | First-class target |
| Original Software / Better-Y / Solar / Koensayr | `config.json` plus image assets | `Y1_Themes/<Name>/` | Separate future adapter |
| Rockbox | WPS/SBS/CFG files | Merge into `.rockbox/` | Separate future adapter |
| Y2Player Android | `skin.json`, format 2 | `Y2Player/Skins/<Name>/` | Separate future adapter |
| Classy / InniClassic | Project-specific theme/settings system | Project-specific | Reference only until format and license are cleared |

Never copy a skin from one row into another row without a real converter and validation against the destination renderer.

## Feature roadmap

### Phase A — Reborn skin collection
- Original palette and layout packs.
- Metadata, screenshots, tags, author and asset provenance.
- Contrast, schema, image-size, font-size and texture-budget validation.
- Renderer-generated preview for all supported screens.
- SD-card and internal-storage install checks on real Y2 hardware.

### Phase B — Catalog
- Search, categories, tags, favorites and version history.
- Compatibility badges and explicit firmware/version requirements.
- Downloadable folders/ZIPs with checksums and manifests.
- Community submissions with moderation and license/provenance review.

### Phase C — Theme Studio
- Palette editor with live contrast feedback.
- Screen/layout editor for Home, lists, Now Playing, Cover Flow and status bar.
- Image, icon and font import with dimension, format and license checks.
- Animated sprite-sheet editor with frame-rate and texture-budget checks.
- Live preview using the actual Reborn renderer.
- Export valid format-1 skin folders and packages.

### Phase D — Other customization packs
- Fonts and icon sets.
- Wallpapers and background artwork.
- Now Playing layouts, visualizers and cover treatments.
- Language packs and accessibility presets.
- UI/notification sounds and button/haptic profiles only where the target firmware exposes safe supported mechanisms.
- Boot/shutdown artwork only where supported without firmware replacement.

### Phase E — Multi-firmware shop
- Independent adapters, validators and package exporters for each supported format.
- No silent cross-format conversion.
- Clear rollback/default instructions.
- Optional offline catalog mirror for microSD-first use.

## Safety and quality rules

- Routine customization must not require firmware flashing.
- Never overwrite user media or unrelated settings.
- Keep the built-in Reborn appearance available as a recovery choice.
- Validate paths and reject traversal, symlinks and oversized/untrusted assets.
- Do not redistribute artwork, fonts, sounds or source code without the required rights.
- Show compatibility and verification status honestly: schema-validated, previewed, device-tested or unverified.
- Preserve the user's existing Y2Reborn feature branch and local work; skin work stays isolated.

## Initial skin pack

See [../skin-catalog/README.md](../skin-catalog/README.md). The initial five skins are palette-only and intentionally use built-in layouts, with no external artwork or fonts.
