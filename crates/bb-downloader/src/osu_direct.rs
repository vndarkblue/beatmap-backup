//! `osu.direct` MD5 hash resolution client with HTTP 429 backoff protection.

use crate::error::DownloadError;
use crate::mirrors::{parse_retry_after, USER_AGENT_STRING};
use bb_core::models::download::MirrorId;
use parking_lot::RwLock;
use reqwest::header::{ACCEPT, USER_AGENT};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

/// Default public endpoint for osu.direct MD5 resolution.
pub const DEFAULT_OSU_DIRECT_MD5_URL: &str = "https://osu.direct/api/md5";

/// Minimum rate limit backoff duration (60 seconds) per specification.
pub const MIN_RATE_LIMIT_COOLDOWN_MS: u64 = 60_000;

/// Maximum rate limit backoff duration (24 hours = 86,400,000 ms).
pub const MAX_RATE_LIMIT_COOLDOWN_MS: u64 = 86_400_000;

/// Resolved beatmap and set ID information for a given MD5 hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedMd5Info {
    pub beatmap_id: Option<i64>,
    pub beatmap_set_id: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
struct OsuDirectMd5Response {
    #[serde(
        alias = "ParentSetID",
        alias = "parentSetId",
        alias = "parent_set_id",
        alias = "beatmapset_id"
    )]
    parent_set_id: Option<i64>,
    #[serde(alias = "BeatmapID", alias = "beatmapId", alias = "beatmap_id")]
    beatmap_id: Option<i64>,
}

/// Client for querying osu.direct `/api/md5/{md5}` to resolve beatmap and set IDs.
#[derive(Clone)]
pub struct OsuDirectClient {
    client: Client,
    base_url: String,
    rate_limit_until: Arc<RwLock<Option<Instant>>>,
}

impl Default for OsuDirectClient {
    fn default() -> Self {
        Self::new()
    }
}

impl OsuDirectClient {
    /// Creates a new `OsuDirectClient` with default client and standard production URL.
    #[must_use]
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_OSU_DIRECT_MD5_URL)
    }

    /// Creates a new `OsuDirectClient` with a custom base URL (useful for testing).
    #[must_use]
    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| Client::new());
        Self::with_client(client, base_url)
    }

    /// Creates a new `OsuDirectClient` with an explicit `reqwest::Client` and base URL.
    #[must_use]
    pub fn with_client(client: Client, base_url: impl Into<String>) -> Self {
        Self {
            client,
            base_url: base_url.into(),
            rate_limit_until: Arc::new(RwLock::new(None)),
        }
    }

    /// Returns remaining cooldown in milliseconds if currently rate limited, or `None`.
    #[must_use]
    pub fn is_rate_limited(&self) -> Option<u64> {
        let guard = self.rate_limit_until.read();
        if let Some(until) = *guard {
            let now = Instant::now();
            if until > now {
                let ms = (until - now).as_millis();
                return Some(u64::try_from(ms).unwrap_or(u64::MAX).max(1));
            }
        }
        None
    }

    /// Clears any active rate limit cooldown (primarily for testing).
    pub fn reset_rate_limit(&self) {
        let mut guard = self.rate_limit_until.write();
        *guard = None;
    }

    /// Queries osu.direct for the beatmap and beatmapset ID corresponding to an MD5 hash.
    ///
    /// # Errors
    /// - Returns `DownloadError::RateLimited` if HTTP 429 was returned or cooldown is active.
    /// - Returns `DownloadError::HttpStatus` on non-200 / non-404 / non-429 responses.
    /// - Returns `DownloadError::Http` on network transport errors.
    pub async fn resolve_md5(&self, md5: &str) -> Result<Option<ResolvedMd5Info>, DownloadError> {
        let trimmed_md5 = md5.trim();
        if trimmed_md5.len() != 32 || !trimmed_md5.chars().all(|c| c.is_ascii_hexdigit()) {
            return Ok(None);
        }

        // Fast-path: Check if client is currently in rate-limit backoff
        if let Some(remaining_ms) = self.is_rate_limited() {
            return Err(DownloadError::RateLimited {
                mirror: MirrorId::OsuDirect,
                retry_after_ms: remaining_ms,
            });
        }

        let url = format!("{}/{}", self.base_url.trim_end_matches('/'), trimmed_md5);
        let request = self
            .client
            .get(&url)
            .header(USER_AGENT, USER_AGENT_STRING)
            .header(ACCEPT, "application/json");

        let response = request.send().await?;
        let status = response.status();

        if status.is_success() {
            let payload = response.json::<OsuDirectMd5Response>().await?;

            let parent_set_id = payload.parent_set_id.filter(|&id| id > 0);
            let beatmap_id = payload.beatmap_id.filter(|&id| id > 0);

            if parent_set_id.is_none() && beatmap_id.is_none() {
                return Ok(None);
            }

            return Ok(Some(ResolvedMd5Info {
                beatmap_id,
                beatmap_set_id: parent_set_id,
            }));
        }

        if status.as_u16() == 404 {
            return Ok(None);
        }

        if status.as_u16() == 429 {
            let retry_after_header = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|h| h.to_str().ok());

            let parsed_ms = retry_after_header.and_then(parse_retry_after);
            let retry_after_ms = parsed_ms
                .unwrap_or(MIN_RATE_LIMIT_COOLDOWN_MS)
                .clamp(MIN_RATE_LIMIT_COOLDOWN_MS, MAX_RATE_LIMIT_COOLDOWN_MS);

            let now = Instant::now();
            let until = now + Duration::from_millis(retry_after_ms);
            {
                let mut guard = self.rate_limit_until.write();
                *guard = Some(until);
            }

            return Err(DownloadError::RateLimited {
                mirror: MirrorId::OsuDirect,
                retry_after_ms,
            });
        }

        let status_code = status.as_u16();
        let message = response.text().await.unwrap_or_default();
        Err(DownloadError::HttpStatus {
            status: status_code,
            message,
            retry_after_ms: None,
        })
    }
}
