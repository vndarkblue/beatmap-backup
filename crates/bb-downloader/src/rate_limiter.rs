use crate::mirrors::{
    BASE_RATE_LIMIT_COOLDOWN_MS, BASE_TRANSIENT_COOLDOWN_MS, BEATCONNECT_AUTH_MAX_CONCURRENCY,
    BEATCONNECT_MIN_DISPATCH_INTERVAL_MS, BEATCONNECT_UNAUTH_MAX_CONCURRENCY,
    BEATCONNECT_UNAUTH_MIN_DISPATCH_INTERVAL_MS, DEFAULT_MIRROR_MAX_CONCURRENCY,
    MAX_RATE_LIMIT_COOLDOWN_MS, MAX_TRANSIENT_COOLDOWN_MS, MINO_MAX_CONCURRENCY,
    MINO_MAX_DISPATCHES_PER_MINUTE, MINO_MIN_DISPATCH_INTERVAL_MS,
};
use bb_core::models::download::MirrorId;
use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio::time::Instant;

/// Operational runtime state and rate limiting enforcement for a mirror.
#[derive(Debug)]
pub struct MirrorRateLimiter {
    pub mirror: MirrorId,
    pub max_concurrency: usize,
    pub min_interval: Duration,
    pub semaphore: Arc<Semaphore>,
    pub last_dispatch: Option<Instant>,
    pub dispatch_history: VecDeque<Instant>,
    pub cooldown_until: Option<Instant>,
    pub consecutive_429: u32,
    pub consecutive_failures: u32,
    pub consecutive_successes: u32,
}

impl MirrorRateLimiter {
    /// Creates a rate limiter initialized with immutable mirror limits.
    #[must_use]
    pub fn new(mirror: MirrorId, has_token: bool) -> Self {
        let (max_concurrency, min_interval_ms) = match mirror {
            MirrorId::Catboy => (MINO_MAX_CONCURRENCY, MINO_MIN_DISPATCH_INTERVAL_MS),
            MirrorId::Beatconnect => {
                if has_token {
                    (
                        BEATCONNECT_AUTH_MAX_CONCURRENCY,
                        BEATCONNECT_MIN_DISPATCH_INTERVAL_MS,
                    )
                } else {
                    (
                        BEATCONNECT_UNAUTH_MAX_CONCURRENCY,
                        BEATCONNECT_UNAUTH_MIN_DISPATCH_INTERVAL_MS,
                    )
                }
            }
            MirrorId::OsuDirect | MirrorId::Nerinyan | MirrorId::Nekoha | MirrorId::Sayobot => {
                (DEFAULT_MIRROR_MAX_CONCURRENCY, 0)
            }
        };

        Self {
            mirror,
            max_concurrency,
            min_interval: Duration::from_millis(min_interval_ms),
            semaphore: Arc::new(Semaphore::new(max_concurrency)),
            last_dispatch: None,
            dispatch_history: VecDeque::new(),
            cooldown_until: None,
            consecutive_429: 0,
            consecutive_failures: 0,
            consecutive_successes: 0,
        }
    }

    /// Dynamically updates `BeatConnect` limits when authentication token is added or revoked.
    pub fn update_auth_token(&mut self, has_token: bool) {
        if self.mirror == MirrorId::Beatconnect {
            let (new_cap, new_interval_ms) = if has_token {
                (
                    BEATCONNECT_AUTH_MAX_CONCURRENCY,
                    BEATCONNECT_MIN_DISPATCH_INTERVAL_MS,
                )
            } else {
                (
                    BEATCONNECT_UNAUTH_MAX_CONCURRENCY,
                    BEATCONNECT_UNAUTH_MIN_DISPATCH_INTERVAL_MS,
                )
            };

            if self.max_concurrency != new_cap {
                self.max_concurrency = new_cap;
                self.min_interval = Duration::from_millis(new_interval_ms);
                self.semaphore = Arc::new(Semaphore::new(new_cap));
            }
        }
    }

    /// Checks if the mirror is currently in a cooldown period.
    #[must_use]
    pub fn is_cooling_down(&self, now: Instant) -> bool {
        if let Some(until) = self.cooldown_until {
            now < until
        } else {
            false
        }
    }

    /// Returns the remaining cooldown duration in seconds.
    #[must_use]
    pub fn cooldown_remaining_sec(&self, now: Instant) -> u64 {
        if let Some(until) = self.cooldown_until {
            if until > now {
                return (until - now).as_secs();
            }
        }
        0
    }

    /// Cleans entries older than 60 seconds from dispatch history.
    fn prune_dispatch_history(&mut self, now: Instant) {
        let cutoff = now.checked_sub(Duration::from_secs(60)).unwrap_or(now);
        while let Some(&front) = self.dispatch_history.front() {
            if front < cutoff {
                self.dispatch_history.pop_front();
            } else {
                break;
            }
        }
    }

    /// Returns `true` if this mirror can immediately dispatch a request.
    #[must_use]
    pub fn can_dispatch_now(&mut self, now: Instant) -> bool {
        if self.is_cooling_down(now) {
            return false;
        }

        // Check dispatch interval
        if let Some(last) = self.last_dispatch {
            if now < last + self.min_interval {
                return false;
            }
        }

        // Check Mino 60 req/60s sliding window limit
        if self.mirror == MirrorId::Catboy {
            self.prune_dispatch_history(now);
            if self.dispatch_history.len() >= MINO_MAX_DISPATCHES_PER_MINUTE {
                return false;
            }
        }

        self.semaphore.available_permits() > 0
    }

    /// Calculates duration to wait until mirror is ready to dispatch.
    #[must_use]
    pub fn duration_until_ready(&mut self, now: Instant) -> Duration {
        if let Some(until) = self.cooldown_until {
            if until > now {
                return until - now;
            }
        }

        let mut delay = Duration::ZERO;

        if let Some(last) = self.last_dispatch {
            let next_allowed = last + self.min_interval;
            if next_allowed > now {
                delay = delay.max(next_allowed - now);
            }
        }

        if self.mirror == MirrorId::Catboy {
            self.prune_dispatch_history(now);
            if self.dispatch_history.len() >= MINO_MAX_DISPATCHES_PER_MINUTE {
                if let Some(&oldest) = self.dispatch_history.front() {
                    let window_end = oldest + Duration::from_secs(60);
                    if window_end > now {
                        delay = delay.max(window_end - now);
                    }
                }
            }
        }

        delay
    }

    /// Records a new dispatch timestamp for rate limiting and sliding window history.
    pub fn record_dispatch(&mut self, now: Instant) {
        self.last_dispatch = Some(now);
        self.dispatch_history.push_back(now);
    }

    /// Waits for required delay and acquires concurrency permit from semaphore.
    ///
    /// # Errors
    /// Returns error if semaphore is closed.
    pub async fn acquire_permit(
        &mut self,
    ) -> Result<OwnedSemaphorePermit, crate::error::DownloadError> {
        let now = Instant::now();
        let wait_dur = self.duration_until_ready(now);
        if !wait_dur.is_zero() {
            tokio::time::sleep(wait_dur).await;
        }

        let permit = self
            .semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| crate::error::DownloadError::Internal(e.to_string()))?;

        let dispatch_time = Instant::now();
        self.last_dispatch = Some(dispatch_time);
        self.dispatch_history.push_back(dispatch_time);

        Ok(permit)
    }

    /// Records HTTP 429 rate limit response and applies cooldown.
    pub fn apply_rate_limit_cooldown(&mut self, retry_after_ms: Option<u64>) {
        self.consecutive_429 += 1;
        self.consecutive_successes = 0;

        let delay_ms = if let Some(ms) = retry_after_ms {
            ms
        } else {
            let shift = (self.consecutive_429.saturating_sub(1)).min(6);
            let multiplier = 1_u64 << shift;
            (BASE_RATE_LIMIT_COOLDOWN_MS * multiplier).min(MAX_RATE_LIMIT_COOLDOWN_MS)
        };

        self.cooldown_until = Some(Instant::now() + Duration::from_millis(delay_ms));
    }

    /// Records transient failure (5xx, network error, fake HTML) and applies cooldown.
    pub fn apply_transient_cooldown(&mut self) {
        self.consecutive_failures += 1;
        self.consecutive_successes = 0;

        let shift = (self.consecutive_failures.saturating_sub(1)).min(6);
        let multiplier = 1_u64 << shift;
        let delay_ms = (BASE_TRANSIENT_COOLDOWN_MS * multiplier).min(MAX_TRANSIENT_COOLDOWN_MS);

        self.cooldown_until = Some(Instant::now() + Duration::from_millis(delay_ms));
    }

    /// Records successful download completion and resets consecutive failure counters.
    pub fn record_success(&mut self) {
        self.consecutive_429 = 0;
        self.consecutive_failures = 0;
        self.consecutive_successes += 1;
        self.cooldown_until = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_initial_limits() {
        let catboy = MirrorRateLimiter::new(MirrorId::Catboy, false);
        assert_eq!(catboy.max_concurrency, 2);
        assert_eq!(catboy.min_interval, Duration::from_millis(600));

        let bc_unauth = MirrorRateLimiter::new(MirrorId::Beatconnect, false);
        assert_eq!(bc_unauth.max_concurrency, 2);
        assert_eq!(bc_unauth.min_interval, Duration::from_millis(800));

        let bc_auth = MirrorRateLimiter::new(MirrorId::Beatconnect, true);
        assert_eq!(bc_auth.max_concurrency, 5);
        assert_eq!(bc_auth.min_interval, Duration::from_millis(150));

        let osu_direct = MirrorRateLimiter::new(MirrorId::OsuDirect, false);
        assert_eq!(osu_direct.max_concurrency, 3);
        assert_eq!(osu_direct.min_interval, Duration::ZERO);
    }

    #[test]
    fn test_auth_token_downgrade() {
        let mut bc = MirrorRateLimiter::new(MirrorId::Beatconnect, true);
        assert_eq!(bc.max_concurrency, 5);

        bc.update_auth_token(false);
        assert_eq!(bc.max_concurrency, 2);
        assert_eq!(bc.min_interval, Duration::from_millis(800));
    }

    #[test]
    fn test_exponential_rate_limit_cooldown() {
        let mut limiter = MirrorRateLimiter::new(MirrorId::Nerinyan, false);
        let now = Instant::now();

        limiter.apply_rate_limit_cooldown(None);
        assert_eq!(limiter.consecutive_429, 1);
        assert!(limiter.is_cooling_down(now));
        assert!(limiter.cooldown_until.unwrap() >= now + Duration::from_millis(5000));

        limiter.apply_rate_limit_cooldown(None);
        assert_eq!(limiter.consecutive_429, 2);
        assert!(limiter.cooldown_until.unwrap() >= now + Duration::from_millis(10000));

        // Test explicit Retry-After override
        limiter.apply_rate_limit_cooldown(Some(25_000));
        assert!(limiter.cooldown_until.unwrap() >= now + Duration::from_secs(25));

        // Success resets counter
        limiter.record_success();
        assert_eq!(limiter.consecutive_429, 0);
        assert!(!limiter.is_cooling_down(Instant::now()));
    }
}
