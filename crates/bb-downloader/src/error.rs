use bb_core::models::download::MirrorId;
use thiserror::Error;

/// Downloader errors for mirror interactions, streaming, rate limits, and persistence.
#[derive(Debug, Error)]
pub enum DownloadError {
    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("HTTP status {status}: {message}")]
    HttpStatus {
        status: u16,
        message: String,
        retry_after_ms: Option<u64>,
    },

    #[error("Mirror {mirror:?} rate limited (cooldown: {retry_after_ms}ms)")]
    RateLimited {
        mirror: MirrorId,
        retry_after_ms: u64,
    },

    #[error("Mirror {mirror:?} authentication invalid or expired")]
    AuthInvalid { mirror: MirrorId },

    #[error("Beatmapset {beatmapset_id} not found on mirror {mirror:?}")]
    NotFoundOnMirror {
        mirror: MirrorId,
        beatmapset_id: i64,
    },

    #[error("Beatmapset {beatmapset_id} not found on any enabled mirror")]
    AllMirrorsExhausted { beatmapset_id: i64 },

    #[error("Mirror {mirror:?} returned HTML maintenance/error page instead of .osz archive")]
    FakeHtmlPage { mirror: MirrorId },

    #[error("Download incomplete: expected {expected} bytes, received {actual} bytes")]
    IncompleteDownload { expected: u64, actual: u64 },

    #[error("Filesystem error: {0}")]
    Fs(#[from] bb_fs::FsError),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Download cancelled by user")]
    Cancelled,

    #[error("Internal downloader error: {0}")]
    Internal(String),
}
