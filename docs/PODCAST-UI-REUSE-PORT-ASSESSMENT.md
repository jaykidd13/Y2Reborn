# Reuse-first podcast UI port assessment

**Candidate:** `samanz/Y2Reborn`, branch `up/podcasts`  
**Candidate commit:** `4674f25987ae06bfb99dc2af393f16504f0f4e67`  
**License:** MIT (candidate repository `LICENSE`, copyright 2026 Reborn contributors).  
**Assessment:** reuse/adapt the UI layer; do not merge the branch wholesale.

## What is actually present

The candidate commit adds the following concrete implementation:

| File | Size in candidate diff | Reuse assessment |
|---|---:|---|
| `crates/reborn-ui/src/podcasts.rs` | +641 | Best UI state/navigation/action candidate |
| `crates/reborn-ui/src/views_podcasts.rs` | +367 | Best rendering candidate for the 480×360 wheel UI |
| `app/reborn/src/podcast_play.rs` | +402 | Runtime glue reference; adapt to current runtime, do not copy wholesale |
| `app/reborn/src/podcasts.rs` | +584 | Worker and SD-card feed/download implementation |
| `crates/reborn-core/src/podcasts.rs` | +525 | Pure feed/show/episode/state model |
| `crates/reborn-core/src/feed.rs` | +640 | RSS/OPML parser |
| `crates/reborn-core/src/podcast_text.rs` | +295 | Description cleanup |
| `crates/reborn-platform/src/podcast_fetch.rs` | +98 | curl wrapper and network restrictions |

The commit message documents RSS 2.0/iTunes feed parsing, OPML import, SD-card storage, a marker to keep episodes out of Songs, one-at-a-time downloads, HTTPS-first behavior, normal-player playback, and per-episode resume. Those are source-level claims from the candidate commit, not device test results.

## Compatibility against this Y2Reborn feature branch

The current `work/podcast-gif-feature-integration` branch already contains the core podcast model/parser and app worker:

- `crates/reborn-core/src/podcasts.rs`
- `crates/reborn-core/src/feed.rs`
- `app/reborn/src/podcasts.rs`

It does **not** yet contain the candidate's UI modules:

- `crates/reborn-ui/src/podcasts.rs`
- `crates/reborn-ui/src/views_podcasts.rs`

It also does not yet contain the candidate's `podcast_play.rs` runtime integration. The current UI `lib.rs` and `pages.rs` contain no Podcast screen or view state, and current `reborn-core/src/lib.rs` contains no Podcast screen/effect variants. The worker exists, but the end-to-end wheel navigation and runtime loop are not connected.

## Why not cherry-pick the candidate branch

The candidate branch is **206 commits behind** its `main` branch and only one commit ahead of its merge base. The commit is therefore a useful source snapshot, not a safe merge base for the current feature branch. A wholesale merge would drag in an old tree and risk reverting newer Y2Reborn work.

Recommended port boundary:

1. Port/adapt `crates/reborn-ui/src/podcasts.rs` and `views_podcasts.rs` first. Reconcile its imports and model/effect names against the current `reborn-core` and UI APIs.
2. Add only the required Podcast screens, effects, and navigation wiring to current core/UI. Preserve current screen IDs, focus behavior, confirmation patterns, and action dispatch.
3. Adapt `podcast_play.rs` into the current `app/reborn/src/main.rs` runtime. Keep the current worker implementation unless a line-by-line comparison proves the candidate worker has a needed fix.
4. Retain current podcast-specific playback-speed/resume/queue work already present in this branch; do not replace it with the older candidate state model without proving parity.
5. Port the candidate preview cases only after the screen and actions compile, then add host tests around the actual current app model.

## Important product differences to preserve

- Podcasts must remain separate from Songs and the general music queue.
- Playback should still use the existing player/decoder, but episode identity and resume state must remain podcast-specific.
- Downloads must be serialized and bounded; Wi-Fi and automatic sleep must remain held only while work is active.
- Feed and enclosure URLs are untrusted. Preserve HTTPS-first behavior, explicit plain-HTTP fallback only for feeds originally supplied as HTTP, redirect protocol restrictions, byte limits, and atomic `.part` rename.
- User-requested 0.5×–2.0× podcast speed in 0.05 increments, default 1.5×, pitch-preserving, persistent per podcast context must be verified against current code before reusing any older player glue.

## Provenance

- Candidate repository: https://github.com/samanz/Y2Reborn
- Candidate commit: https://github.com/samanz/Y2Reborn/commit/4674f25987ae06bfb99dc2af393f16504f0f4e67
- Candidate license: https://github.com/samanz/Y2Reborn/blob/up/podcasts/LICENSE
- Relevant source files are listed above. The candidate commit itself is MIT-licensed; retain the license notice and attribution if substantial portions are copied.

## Recommendation

**Adapt the two UI modules first.** This is the highest-value reuse slice: the current branch already has much of the backend, while the candidate provides the missing wheel-oriented UI and rendering. Do not wholesale merge the 206-commits-behind branch. Before porting, compare the candidate's `PodcastState`, `Effect`, `Screen`, and `AppModel` expectations with the current branch and map only the UI/runtime glue that is still missing.
