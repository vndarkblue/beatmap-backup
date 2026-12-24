//! `bb-downloader`: Multi-mirror beatmap download engine with strict rate limits,
//! failover state machine, streaming `.part` downloads, and ZIP integrity verification.

pub mod error;
pub mod http_client;
pub mod mirrors;
pub mod osu_direct;
pub mod persistence;
pub mod queue_manager;
pub mod rate_limiter;
pub mod speed_tracker;

pub use error::DownloadError;
pub use http_client::{
    check_github_release, create_http_client, download_beatmapset, download_beatmapset_from_url,
    is_newer_version, DownloadedBeatmapset,
};
pub use mirrors::{
    build_mirror_headers, classify_http_status, get_download_url, parse_retry_after,
    MirrorFailureKind, BASE_RATE_LIMIT_COOLDOWN_MS, BASE_TRANSIENT_COOLDOWN_MS,
    BEATCONNECT_AUTH_MAX_CONCURRENCY, BEATCONNECT_MIN_DISPATCH_INTERVAL_MS,
    BEATCONNECT_UNAUTH_MAX_CONCURRENCY, BEATCONNECT_UNAUTH_MIN_DISPATCH_INTERVAL_MS,
    DEFAULT_MIRROR_MAX_CONCURRENCY, MAX_RATE_LIMIT_COOLDOWN_MS, MAX_TRANSIENT_COOLDOWN_MS,
    MINO_MAX_CONCURRENCY, MINO_MAX_DISPATCHES_PER_MINUTE, MINO_MIN_DISPATCH_INTERVAL_MS,
    USER_AGENT_STRING,
};
pub use osu_direct::{
    OsuDirectClient, ResolvedMd5Info, DEFAULT_OSU_DIRECT_MD5_URL, MIN_RATE_LIMIT_COOLDOWN_MS,
};
pub use persistence::{
    cleanup_leftover_part_files, load_queue_snapshot, load_queue_snapshot_full,
    save_queue_snapshot, QueueSnapshot, SNAPSHOT_VERSION,
};
pub use queue_manager::{DownloadQueueManager, QueueCompletedCallback};
pub use rate_limiter::MirrorRateLimiter;
pub use speed_tracker::{SpeedStats, SpeedTracker};
