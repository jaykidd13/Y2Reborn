# Captive portal and temporary Wi-Fi sign-in engineering plan

<!-- knowledge-base-scope: engineering-plan -->

## Existing network ownership

Y2Linux already uses wpa_supplicant for saved-network association/reconnect and udhcpc for DHCP. The platform network contract explicitly states that its DNS probe proves resolver reachability only; it does not prove unrestricted Internet access or captive-portal absence. Lease epochs invalidate stale callbacks after network changes.

Do not add a second Wi-Fi manager or DHCP client in Reborn.

## Reuse-first browser candidates

### WPE WebKit + WPEPlatform
Best candidate for a modern portal surface. WPE targets embedded Linux, and current WPEPlatform offers DRM/KMS integration. This still needs ARMv7 build, graphics-backend, RAM and startup measurements.

### Cog
MIT-licensed small launcher/web-app container for WPE. Cog is not the browser engine. Older Cog deployments require WPE WebKit and WPEBackend-fdo; current WPEPlatform releases have evolved beyond the legacy launcher stack.

### NetSurf
Potentially smaller, but JavaScript-heavy hotel/airport login portals may fail. Evaluate compatibility against a real portal corpus before selecting it.

### Chrome-based captive-browser projects
Useful as a reference for isolating portal sessions from normal browsing, but a full Chrome instance is not a realistic device dependency.

## Required platform contract

1. Keep wpa_supplicant and udhcpc as the only association/DHCP owners.
2. Add a bounded HTTP connectivity canary with strict timeout, redirect, response-size and TLS behavior.
3. Return a typed network state: disconnected, associating, obtaining-lease, captive-portal, internet-limited, online or failed.
4. Bind every probe result to the current peer, address and lease epoch; discard stale results.
5. Return the portal URL only after a confirmed captive redirect/interception result.
6. Keep portal cookies/session state separate from saved Wi-Fi credentials.
7. Never log passwords, form contents, cookies or authorization headers.
8. Stop the temporary browser on success, network loss, timeout or explicit exit.

## Reborn UI contract

- Display a clear "Sign in to Wi-Fi" action only when the platform reports captive-portal state.
- Launch a temporary isolated browser surface.
- Provide Back/Exit and a visible network status.
- Close the browser and recheck connectivity after login.
- Do not expose raw credentials or session tokens in diagnostics.

## Acceptance

Test redirects, 200/204 canary success, DNS-only reachability, captive interception, HTTPS certificate failures, timeouts, oversized responses, stale lease epochs, network changes during login, and browser teardown. Manually qualify common hotel, airport and guest portals. Benchmark browser cold start and peak RSS on the actual Y2.

## Blocker

The probe producer and browser packages belong in the separate Y2Linux platform repository. The Reborn repository can consume a typed contract and implement the sign-in UI, but the platform-side producer needs separate repository write access.
