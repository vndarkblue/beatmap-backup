use super::DownloadQueueManager;
use crate::mirrors::{build_mirror_headers, get_mirror_config_name, get_mirror_health_url};
use bb_core::models::download::{MirrorHealthStatus, MirrorId};
use std::sync::atomic::Ordering;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

impl DownloadQueueManager {
    /// Checks if Cloudflare WARP is actively enabled on the client machine by inspecting Cloudflare trace.
    pub async fn is_cloudflare_warp_active(&self) -> bool {
        let check_trace = |url: &'static str| {
            let client = self.client.clone();
            async move {
                if let Ok(resp) = client
                    .get(url)
                    .timeout(Duration::from_millis(2500))
                    .send()
                    .await
                {
                    if resp.status().is_success() {
                        if let Ok(text) = resp.text().await {
                            return Some(parse_warp_trace(&text));
                        }
                    }
                }
                None
            }
        };

        if let Some(active) = check_trace("https://www.cloudflare.com/cdn-cgi/trace").await {
            return active;
        }
        if let Some(active) = check_trace("https://1.1.1.1/cdn-cgi/trace").await {
            return active;
        }
        false
    }

    /// Probes a single mirror health endpoint and measures response latency.
    async fn probe_single_mirror(&self, mirror: MirrorId) -> MirrorHealthStatus {
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(0));

        let token = self.beatconnect_token.read().clone();
        let has_token = token.as_ref().is_some_and(|t| !t.trim().is_empty());
        let is_cooling_down = self
            .limiters
            .read()
            .get(&mirror)
            .is_some_and(|l| l.is_cooling_down(Instant::now()));

        let url = get_mirror_health_url(mirror, has_token);
        let headers = build_mirror_headers(mirror, token.as_deref());
        let start = Instant::now();

        let resp_res = self
            .client
            .get(url)
            .headers(headers)
            .timeout(Duration::from_secs(5))
            .send()
            .await;

        let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);

        match resp_res {
            Ok(resp) => {
                let status = resp.status();
                let code = status.as_u16();
                let is_online = status.is_success() || status.is_redirection();
                let error = if is_online {
                    None
                } else {
                    Some(format!("HTTP {code}"))
                };

                MirrorHealthStatus {
                    id: mirror,
                    name: get_mirror_config_name(mirror).to_string(),
                    is_online,
                    last_checked: now_ms,
                    response_time_ms: Some(elapsed_ms),
                    error,
                    is_warp_blocked: false,
                    is_cooling_down: is_cooling_down || code == 429,
                }
            }
            Err(e) => MirrorHealthStatus {
                id: mirror,
                name: get_mirror_config_name(mirror).to_string(),
                is_online: false,
                last_checked: now_ms,
                response_time_ms: None,
                error: Some(e.to_string()),
                is_warp_blocked: false,
                is_cooling_down,
            },
        }
    }

    /// Concurrently checks connectivity and latency across all supported community beatmap mirrors,
    /// also verifying whether Cloudflare WARP is actively enabled on the client machine.
    pub async fn check_mirrors_health(&self) -> Vec<MirrorHealthStatus> {
        let (is_warp, osu_direct, nerinyan, mut catboy, nekoha, beatconnect, sayobot) = tokio::join!(
            self.is_cloudflare_warp_active(),
            self.probe_single_mirror(MirrorId::OsuDirect),
            self.probe_single_mirror(MirrorId::Nerinyan),
            self.probe_single_mirror(MirrorId::Catboy),
            self.probe_single_mirror(MirrorId::Nekoha),
            self.probe_single_mirror(MirrorId::Beatconnect),
            self.probe_single_mirror(MirrorId::Sayobot),
        );

        self.warp_blocked.store(is_warp, Ordering::Relaxed);

        if is_warp {
            catboy.is_online = false;
            catboy.is_warp_blocked = true;
            catboy.error = Some("Cloudflare WARP detected (banned by Mino)".to_string());
        }

        vec![osu_direct, nerinyan, catboy, nekoha, beatconnect, sayobot]
    }
}

/// Parses the output of `/cdn-cgi/trace` to determine if Cloudflare WARP is active (`warp=on` or `warp=plus`).
#[must_use]
pub fn parse_warp_trace(text: &str) -> bool {
    for line in text.lines() {
        if let Some(val) = line.strip_prefix("warp=") {
            let trimmed = val.trim();
            return trimmed.eq_ignore_ascii_case("on") || trimmed.eq_ignore_ascii_case("plus");
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_warp_trace_off() {
        let trace = "fl=582f196\nh=www.cloudflare.com\nip=1.2.3.4\nwarp=off\ngateway=off";
        assert!(!parse_warp_trace(trace));
    }

    #[test]
    fn test_parse_warp_trace_on() {
        let trace = "fl=582f196\nh=www.cloudflare.com\nip=1.2.3.4\nwarp=on\ngateway=off";
        assert!(parse_warp_trace(trace));
    }

    #[test]
    fn test_parse_warp_trace_plus() {
        let trace = "fl=582f196\nh=www.cloudflare.com\nip=1.2.3.4\nwarp=plus\ngateway=off";
        assert!(parse_warp_trace(trace));
    }

    #[test]
    fn test_parse_warp_trace_case_insensitive() {
        assert!(parse_warp_trace("warp=ON"));
        assert!(parse_warp_trace("warp=PLUS"));
        assert!(!parse_warp_trace("warp=OFF"));
    }

    #[test]
    fn test_parse_warp_trace_missing_or_empty() {
        assert!(!parse_warp_trace(""));
        assert!(!parse_warp_trace("some random text without warp keyword"));
        assert!(!parse_warp_trace("warpx=on"));
    }
}
