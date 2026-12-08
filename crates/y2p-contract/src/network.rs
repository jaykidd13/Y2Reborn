//! `/run/y2/network.json`, the Wi-Fi observation the service daemon publishes every pass, as its
//! readers see it: the service daemon itself (the count), the connectivity supervisor (F53),
//! `status wifi` (the fresh signal reading), the update check and download (Online) and Reborn (stale
//! after 15 s, an Online record after 45 s).
// SPDX-License-Identifier: MIT
use crate::lenient::{self, BootId};
use serde::Deserialize;

/// The fields readers of a published record use, read leniently (an odd field reads as absent).
#[derive(Deserialize, Default, Debug)]
#[serde(default)]
pub struct Published {
    #[serde(deserialize_with = "lenient::integer")]
    pub schema: Option<i64>,
    pub boot_id: BootId,
    #[serde(deserialize_with = "lenient::number")]
    pub monotonic_s: Option<f64>,
    #[serde(deserialize_with = "lenient::text")]
    pub state: Option<String>,
    #[serde(deserialize_with = "lenient::text")]
    pub reason: Option<String>,
    #[serde(deserialize_with = "lenient::text")]
    pub association: Option<String>,
    /// The peer the record's addresses belong to.
    #[serde(deserialize_with = "lenient::text")]
    pub association_id: Option<String>,
    /// Its texts (other items left out).
    #[serde(deserialize_with = "lenient::some_texts")]
    pub ip_addresses: Option<Vec<String>>,
    /// The saved network whose password failed (wpa_supplicant's id).
    #[serde(deserialize_with = "lenient::count")]
    pub failed_network_id: Option<u64>,
    /// Additive HTTP-canary observation; absent on older platform releases.
    #[serde(deserialize_with = "lenient::text")]
    pub http_probe_state: Option<String>,
    #[serde(deserialize_with = "lenient::is_true")]
    pub portal_detected: bool,
    #[serde(deserialize_with = "lenient::text")]
    pub portal_url: Option<String>,
    #[serde(deserialize_with = "lenient::number")]
    pub http_probe_monotonic_s: Option<f64>,
    #[serde(deserialize_with = "lenient::text")]
    pub http_probe_association_id: Option<String>,
    #[serde(deserialize_with = "lenient::text")]
    pub http_probe_ip: Option<String>,
    #[serde(deserialize_with = "lenient::is_true")]
    pub radio_present: bool,
    #[serde(deserialize_with = "lenient::count")]
    pub status_query_failures: Option<u64>,
}


/// Minimal URL validation before a future restricted browser is allowed to
/// receive an untrusted redirect. This deliberately avoids userinfo, invalid
/// authorities, backslashes and non-HTTP schemes without adding a dependency.
fn safe_portal_url(url: &str) -> bool {
    if url.len() > 2048 || url.chars().any(char::is_control) || url.contains('\\') {
        return false;
    }
    let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://"));
    let Some(rest) = rest else { return false; };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(ipv6) = authority.strip_prefix('[') {
        let Some((address, suffix)) = ipv6.split_once(']') else { return false; };
        if address.parse::<std::net::Ipv6Addr>().is_err() {
            return false;
        }
        return suffix.is_empty() || suffix.strip_prefix(':').is_some_and(valid_port);
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
    {
        return false;
    }
    port.is_none_or(valid_port)
}

fn valid_port(port: &str) -> bool {
    port.parse::<u16>().is_ok_and(|port| port != 0)
}

impl Published {
    /// Whether the record was written this boot.
    pub fn is_this_boot(&self, boot: Option<&str>) -> bool {
        self.boot_id.is(boot)
    }

    /// How old the record is at `now` (CLOCK_MONOTONIC seconds); none without a time.
    pub fn age(&self, now: f64) -> Option<f64> {
        self.monotonic_s.map(|t| now - t)
    }

    /// Whether the record was renewed less than `seconds` before `now` (`0 <= now - monotonic_s <
    /// seconds`).
    pub fn fresh(&self, now: f64, seconds: f64) -> bool {
        self.age(now)
            .is_some_and(|age| (0.0..seconds).contains(&age))
    }

    /// Whether the record says Online.
    pub fn online(&self) -> bool {
        self.state.as_deref() == Some("Online")
    }

    /// Whether the record names `address` among its addresses.
    pub fn has_address(&self, address: &str) -> bool {
        self.ip_addresses
            .as_ref()
            .is_some_and(|addresses| addresses.iter().any(|a| a == address))
    }

    /// A portal result is actionable only when the canary is recent and tied to
    /// the live association and address. Failed/unknown probes are never portals.
    pub fn portal_url_for(&self, now: f64, association_id: &str, ip: &str) -> Option<&str> {
        let age = now - self.http_probe_monotonic_s?;
        if !(0.0..15.0).contains(&age)
            || self.http_probe_state.as_deref() != Some("redirected")
            || !self.portal_detected
            || self.http_probe_association_id.as_deref() != Some(association_id)
            || self.http_probe_ip.as_deref() != Some(ip)
        {
            return None;
        }
        let url = self.portal_url.as_deref()?;
        if !safe_portal_url(url) {
            return None;
        }
        Some(url)
    }
}


#[cfg(test)]
mod portal_tests {
    use super::Published;

    #[test]
    fn portal_requires_fresh_redirect_for_current_association_and_ip() {
        let record: Published = serde_json::from_value(serde_json::json!({
            "http_probe_state": "redirected", "portal_detected": true,
            "portal_url": "http://login.example/", "http_probe_monotonic_s": 100.0,
            "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
        })).unwrap();
        assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), Some("http://login.example/"));
        assert_eq!(record.portal_url_for(101.0, "peer-b", "192.0.2.10"), None);
        assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.11"), None);
        assert_eq!(record.portal_url_for(116.0, "peer-a", "192.0.2.10"), None);
    }

    #[test]
    fn portal_accepts_local_ipv6_authority_with_valid_port() {
        let record: Published = serde_json::from_value(serde_json::json!({
            "http_probe_state": "redirected", "portal_detected": true,
            "portal_url": "http://[::1]:8080/login", "http_probe_monotonic_s": 100.0,
            "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
        })).unwrap();
        assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), Some("http://[::1]:8080/login"));
    }

    #[test]
    fn portal_rejects_non_redirects_and_untrusted_urls() {
        for state in ["unknown", "failed", "clear", "unexpected"] {
            let record: Published = serde_json::from_value(serde_json::json!({
                "http_probe_state": state, "portal_detected": true,
                "portal_url": "http://login.example/", "http_probe_monotonic_s": 100.0,
                "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
            })).unwrap();
            assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), None);
        }
        for url in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "http://bad\n.example/",
            "http://",
            "http:///missing-host",
            "http://user@host.example/",
            "http://host.example:bad/",
            "http://host.example\\\\path",
        ] {
            let record: Published = serde_json::from_value(serde_json::json!({
                "http_probe_state": "redirected", "portal_detected": true,
                "portal_url": url, "http_probe_monotonic_s": 100.0,
                "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
            })).unwrap();
            assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), None);
        }
    }

    #[test]
    fn portal_rejects_oversized_urls_and_invalid_authorities() {
        let mut urls = vec![
            "http://login.example:65536/".to_owned(),
            "http://[not-ipv6]/".to_owned(),
            "http://example.com:/".to_owned(),
            "http://example.com\\t.evil/".to_owned(),
        ];
        urls.push(format!("http://login.example/{}", "x".repeat(2049)));

        for url in urls {
            let record: Published = serde_json::from_value(serde_json::json!({
                "http_probe_state": "redirected", "portal_detected": true,
                "portal_url": url, "http_probe_monotonic_s": 100.0,
                "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
            })).unwrap();
            assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), None);
        }
    }

    #[test]
    fn old_platform_records_remain_valid_without_portal_fields() {
        let record: Published = serde_json::from_value(serde_json::json!({
            "schema": 1, "boot_id": "boot-a", "monotonic_s": 100.0,
            "state": "Online", "association_id": "peer-a",
            "ip_addresses": ["192.0.2.10"]
        })).unwrap();
        assert!(record.online());
        assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), None);
    }
}
