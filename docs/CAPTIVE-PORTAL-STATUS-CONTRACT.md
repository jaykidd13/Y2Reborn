# Captive portal observation contract (Reborn consumer)

**Status:** consumer-side implementation slice; producer and UI action remain pending.  
**Branch:** `feat/captive-portal-contract`

## Wire fields

The Y2Linux producer may add these fields to `/run/y2/network.json` without changing schema version 1:

| Field | Type | Meaning |
|---|---|---|
| `http_probe_state` | string | `unknown`, `clear`, `redirected`, `unexpected`, or `failed` |
| `portal_detected` | boolean | Explicit positive portal decision; must be true only for a validated redirect/interception |
| `portal_url` | string or null | Redirect destination, treated as untrusted |
| `http_probe_monotonic_s` | number | CLOCK_MONOTONIC timestamp for this probe |
| `http_probe_association_id` | string | Association identity the probe belongs to |
| `http_probe_ip` | string | Client IP/lease identity the probe belongs to |

These are additive optional fields. Older platform records continue to deserialize with no portal observation.

## Reborn acceptance rules

Reborn exposes a portal URL only when all of the following hold:

1. `http_probe_state == "redirected"` and `portal_detected == true`.
2. Probe age is in the half-open interval [0, 15) seconds.
3. The probe's association ID equals the currently live supplicant association ID.
4. The probe IP equals the current live IP.
5. The URL is at most 2048 bytes, has no control characters, and begins with `http://` or `https://`.

A failed, unknown, clear, or unexpected probe is not automatically a captive portal. A stale result, future timestamp, changed association, or changed IP is discarded. The consumer does not follow the URL or submit credentials.

## Implemented in this slice

- `y2p-contract::network::Published` parses the optional fields leniently.
- `Published::portal_url_for` enforces state, explicit positive flag, monotonic freshness, association/IP binding, URL scheme, length, and control-character checks.
- `reborn-platform::wifi::Status` carries an optional `portal_url` populated only after matching the current live association/IP.
- Tests cover valid redirect, stale/mismatched observations, non-redirect states, unsafe URL schemes/control characters, and old platform records.

## Still required before user-visible behavior

- Y2Linux must implement the bounded fixed-owner HTTP canary and publish exactly these fields, using the same monotonic clock and association/IP identity.
- Add a dedicated `WifiProblem::CaptivePortal` or equivalent UI action and a manual “Sign in to Wi-Fi” entry in Wi-Fi settings.
- Add producer/consumer integration fixtures and test against the exact Beta 9.3.58 platform branch.
- Implement the restricted browser as a separate follow-up; this contract intentionally does not open URLs or add browser dependencies.

## Security boundary

The canary must not follow redirects. The redirect URL is untrusted input, not a command. This consumer validates only the minimal handoff shape; a future browser must independently enforce scheme, redirect, navigation, resource, timeout, and process-memory limits.
