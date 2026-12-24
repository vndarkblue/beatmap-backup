use bb_core::models::download::MirrorId;
use reqwest::header::{HeaderMap, HeaderValue, USER_AGENT};
use reqwest::StatusCode;

pub const USER_AGENT_STRING: &str = "osu-beatmap-sync/1.0";

// Inviolable mirror concurrency and rate limits
pub const MINO_MAX_CONCURRENCY: usize = 2;
pub const MINO_MIN_DISPATCH_INTERVAL_MS: u64 = 600;
pub const MINO_MAX_DISPATCHES_PER_MINUTE: usize = 60;

pub const BEATCONNECT_MIN_DISPATCH_INTERVAL_MS: u64 = 150;
pub const BEATCONNECT_UNAUTH_MIN_DISPATCH_INTERVAL_MS: u64 = 800;
pub const BEATCONNECT_AUTH_MAX_CONCURRENCY: usize = 5;
pub const BEATCONNECT_UNAUTH_MAX_CONCURRENCY: usize = 2;

pub const DEFAULT_MIRROR_MAX_CONCURRENCY: usize = 3;

// Base retry and cooldown durations
pub const BASE_RATE_LIMIT_COOLDOWN_MS: u64 = 5_000;
pub const MAX_RATE_LIMIT_COOLDOWN_MS: u64 = 60_000;
pub const BASE_TRANSIENT_COOLDOWN_MS: u64 = 2_000;
pub const MAX_TRANSIENT_COOLDOWN_MS: u64 = 60_000;

/// Returns the formatted download URL for a given mirror and beatmapset ID.
#[must_use]
pub fn get_download_url(mirror: MirrorId, beatmapset_id: i64, no_video: bool) -> String {
    match mirror {
        MirrorId::OsuDirect => {
            let suffix = if no_video { "?noVideo" } else { "" };
            format!("https://osu.direct/api/d/{beatmapset_id}{suffix}")
        }
        MirrorId::Nerinyan => {
            let suffix = if no_video { "?noVideo=true" } else { "" };
            format!("https://api.nerinyan.moe/d/{beatmapset_id}{suffix}")
        }
        MirrorId::Catboy => {
            let suffix = if no_video { "n" } else { "" };
            format!("https://catboy.best/d/{beatmapset_id}{suffix}")
        }
        MirrorId::Nekoha => {
            let suffix = if no_video { "?noVideo=1" } else { "" };
            format!("https://mirror.nekoha.moe/api/download/{beatmapset_id}{suffix}")
        }
        MirrorId::Beatconnect => {
            let suffix = if no_video { "?novideo=1" } else { "" };
            format!("https://beatconnect.io/b/{beatmapset_id}{suffix}")
        }
        MirrorId::Sayobot => {
            let variant = if no_video { "novideo" } else { "full" };
            format!("https://dl.sayobot.cn/beatmaps/download/{variant}/{beatmapset_id}")
        }
    }
}

/// Returns the canonical UI configuration name for a mirror matching `DefaultBeatmapMirrors`.
#[must_use]
pub const fn get_mirror_config_name(mirror: MirrorId) -> &'static str {
    match mirror {
        MirrorId::OsuDirect => "osu.direct",
        MirrorId::Nerinyan => "NeriNyan",
        MirrorId::Catboy => "catboy.best",
        MirrorId::Nekoha => "Nekoha",
        MirrorId::Beatconnect => "BeatConnect",
        MirrorId::Sayobot => "Sayobot",
    }
}

/// Returns the health-check probe URL for a given mirror.
#[must_use]
pub const fn get_mirror_health_url(mirror: MirrorId, has_beatconnect_token: bool) -> &'static str {
    match mirror {
        MirrorId::OsuDirect => "https://osu.direct/api/status/",
        MirrorId::Nerinyan => "https://nerinyan.moe/",
        MirrorId::Catboy => "https://catboy.best/docs",
        MirrorId::Nekoha => "https://mirror.nekoha.moe/",
        MirrorId::Beatconnect => {
            if has_beatconnect_token {
                "https://beatconnect.io/api/genres/"
            } else {
                "https://beatconnect.io/api/docs/"
            }
        }
        MirrorId::Sayobot => "https://sayobot.cn/",
    }
}

/// Builds standard request headers for a given mirror, including `User-Agent` and optional `Token`.
#[must_use]
pub fn build_mirror_headers(mirror: MirrorId, beatconnect_token: Option<&str>) -> HeaderMap {
    let mut headers = HeaderMap::new();

    if let Ok(ua_val) = HeaderValue::from_str(USER_AGENT_STRING) {
        headers.insert(USER_AGENT, ua_val);
    }

    if mirror == MirrorId::Beatconnect {
        if let Some(token) = beatconnect_token {
            let trimmed = token.trim();
            if !trimmed.is_empty() {
                if let Ok(token_val) = HeaderValue::from_str(trimmed) {
                    headers.insert(reqwest::header::HeaderName::from_static("token"), token_val);
                }
            }
        }
    }

    headers
}

/// Classification of mirror request failures to guide queue scheduling and cooldowns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MirrorFailureKind {
    RateLimit,
    AuthInvalid,
    NotFound,
    Transient,
    Permanent,
    Cancelled,
}

/// Classifies an HTTP status code into a failure kind.
#[must_use]
pub fn classify_http_status(status: StatusCode) -> MirrorFailureKind {
    match status.as_u16() {
        401 => MirrorFailureKind::AuthInvalid,
        429 => MirrorFailureKind::RateLimit,
        400 | 404 | 410 | 451 => MirrorFailureKind::NotFound,
        _ => MirrorFailureKind::Transient,
    }
}

/// Parses the standard HTTP `Retry-After` header value (seconds or delta).
#[must_use]
pub fn parse_retry_after(raw_val: &str) -> Option<u64> {
    let trimmed = raw_val.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Try parsing as integer seconds (saturating multiplication prevents overflow: s.checked_mul(1000).unwrap_or(u64::MAX))
    if let Ok(secs) = trimmed.parse::<u64>() {
        return Some(secs.saturating_mul(1000));
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_download_url_generation() {
        assert_eq!(
            get_download_url(MirrorId::OsuDirect, 12345, false),
            "https://osu.direct/api/d/12345"
        );
        assert_eq!(
            get_download_url(MirrorId::OsuDirect, 12345, true),
            "https://osu.direct/api/d/12345?noVideo"
        );
        assert_eq!(
            get_download_url(MirrorId::Nerinyan, 12345, true),
            "https://api.nerinyan.moe/d/12345?noVideo=true"
        );
        assert_eq!(
            get_download_url(MirrorId::Catboy, 12345, true),
            "https://catboy.best/d/12345n"
        );
        assert_eq!(
            get_download_url(MirrorId::Catboy, 12345, false),
            "https://catboy.best/d/12345"
        );
        assert_eq!(
            get_download_url(MirrorId::Nekoha, 12345, true),
            "https://mirror.nekoha.moe/api/download/12345?noVideo=1"
        );
        assert_eq!(
            get_download_url(MirrorId::Beatconnect, 12345, true),
            "https://beatconnect.io/b/12345?novideo=1"
        );
        assert_eq!(
            get_download_url(MirrorId::Sayobot, 12345, true),
            "https://dl.sayobot.cn/beatmaps/download/novideo/12345"
        );
        assert_eq!(
            get_download_url(MirrorId::Sayobot, 12345, false),
            "https://dl.sayobot.cn/beatmaps/download/full/12345"
        );
    }

    #[test]
    fn test_classify_http_status() {
        assert_eq!(
            classify_http_status(StatusCode::UNAUTHORIZED),
            MirrorFailureKind::AuthInvalid
        );
        assert_eq!(
            classify_http_status(StatusCode::TOO_MANY_REQUESTS),
            MirrorFailureKind::RateLimit
        );
        assert_eq!(
            classify_http_status(StatusCode::NOT_FOUND),
            MirrorFailureKind::NotFound
        );
        assert_eq!(
            classify_http_status(StatusCode::GONE),
            MirrorFailureKind::NotFound
        );
        assert_eq!(
            classify_http_status(StatusCode::UNAVAILABLE_FOR_LEGAL_REASONS),
            MirrorFailureKind::NotFound
        );
        assert_eq!(
            classify_http_status(StatusCode::BAD_REQUEST),
            MirrorFailureKind::NotFound
        );
        assert_eq!(
            classify_http_status(StatusCode::FORBIDDEN),
            MirrorFailureKind::Transient
        );
        assert_eq!(
            classify_http_status(StatusCode::INTERNAL_SERVER_ERROR),
            MirrorFailureKind::Transient
        );
        assert_eq!(
            classify_http_status(StatusCode::BAD_GATEWAY),
            MirrorFailureKind::Transient
        );
    }

    #[test]
    fn test_parse_retry_after() {
        assert_eq!(parse_retry_after("15"), Some(15_000));
        assert_eq!(parse_retry_after("0"), Some(0));
        assert_eq!(parse_retry_after(""), None);
        assert_eq!(parse_retry_after("invalid"), None);
        assert_eq!(parse_retry_after("18446744073709551615"), Some(u64::MAX));
        assert_eq!(parse_retry_after("18446744073709552"), Some(u64::MAX));
    }

    #[test]
    fn test_user_agent_does_not_contain_blocked_keywords() {
        let ua = USER_AGENT_STRING.to_lowercase();
        assert!(
            !ua.contains("backup"),
            "Mino blocks user agents containing 'backup'"
        );
        assert!(
            !ua.contains("downloader"),
            "Mino blocks user agents containing 'downloader'"
        );
        assert!(
            !ua.contains("scraper"),
            "Mino blocks user agents containing 'scraper'"
        );
    }
}
