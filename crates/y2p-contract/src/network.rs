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
        if url.len() > 2048
            || url.chars().any(char::is_control)
            || !(url.starts_with("http://") || url.starts_with("https://"))
        {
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
    fn portal_rejects_non_redirects_and_untrusted_urls() {
        for state in ["unknown", "failed", "clear", "unexpected"] {
            let record: Published = serde_json::from_value(serde_json::json!({
                "http_probe_state": state, "portal_detected": true,
                "portal_url": "http://login.example/", "http_probe_monotonic_s": 100.0,
                "http_probe_association_id": "peer-a", "http_probe_ip": "192.0.2.10"
            })).unwrap();
            assert_eq!(record.portal_url_for(101.0, "peer-a", "192.0.2.10"), None);
        }
        for url in ["javascript:alert(1)", "file:///etc/passwd", "http://bad\\n.example/"] {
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
