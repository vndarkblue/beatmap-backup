use serde::{Deserialize, Serialize};
use specta::Type;

/// Identifiers for the supported community beatmap mirrors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum MirrorId {
    #[serde(rename = "osu-direct")]
    OsuDirect,
    Nerinyan,
    Catboy,
    Nekoha,
    Beatconnect,
    Sayobot,
}

impl MirrorId {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OsuDirect => "osu-direct",
            Self::Nerinyan => "nerinyan",
            Self::Catboy => "catboy",
            Self::Nekoha => "nekoha",
            Self::Beatconnect => "beatconnect",
            Self::Sayobot => "sayobot",
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::OsuDirect => "osu.direct",
            Self::Nerinyan => "NeriNyan",
            Self::Catboy => "catboy.best (Mino)",
            Self::Nekoha => "Nekoha",
            Self::Beatconnect => "BeatConnect",
            Self::Sayobot => "Sayobot",
        }
    }

    /// Hardcoded, immutable concurrency limits per mirror.
    #[must_use]
    pub const fn max_concurrency(self, has_auth_token: bool) -> usize {
        match self {
            Self::Catboy => 2,
            Self::Beatconnect => {
                if has_auth_token {
                    5
                } else {
                    2
                }
            }
            Self::OsuDirect | Self::Nerinyan | Self::Nekoha | Self::Sayobot => 3,
        }
    }

    /// Hardcoded, immutable dispatch intervals (ms) per mirror.
    #[must_use]
    pub const fn min_interval_ms(self, has_auth_token: bool) -> u64 {
        match self {
            Self::Catboy => 600,
            Self::Beatconnect => {
                if has_auth_token {
                    150
                } else {
                    800
                }
            }
            Self::OsuDirect | Self::Nerinyan | Self::Nekoha | Self::Sayobot => 0,
        }
    }
}

/// Download queue item status state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Queued,
    Downloading,
    Completed,
    Failed,
    Paused,
    Cancelled,
}

impl DownloadStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Downloading => "downloading",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Paused => "paused",
            Self::Cancelled => "cancelled",
        }
    }
}

/// Active queue item representing a pending or downloading beatmapset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub beatmapset_id: i64,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub status: DownloadStatus,
    pub progress: f64, // 0.0 .. 100.0
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub current_mirror: Option<MirrorId>,
    pub retries: usize,
    pub error_message: Option<String>,
    pub queued_at: i64,
    #[serde(default)]
    pub file_name: Option<String>,
    #[serde(default)]
    pub file_path: Option<String>,
    #[serde(default)]
    pub last_used_mirror: Option<MirrorId>,
}

/// Optional runtime overrides passed when enqueuing downloads.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueOptions {
    pub download_path: Option<String>,
    pub max_parallel_downloads: Option<usize>,
    pub no_video: Option<bool>,
    pub wait_for_downloads_on_pause: Option<bool>,
    pub remove_from_stable: Option<bool>,
    pub remove_from_lazer: Option<bool>,
    pub sources: Option<Vec<MirrorId>>,
}

/// Runtime state of the active download queue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueRuntimeStateDto {
    pub has_queue: bool,
    pub is_paused: bool,
    pub task_count: usize,
    pub waiting_count: usize,
    pub downloading_count: usize,
}

/// Recovery state for a persisted queue snapshot from a prior session.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStateDto {
    pub can_resume: bool,
    pub queue_id: Option<String>,
    pub task_count: usize,
    pub waiting_count: usize,
    pub downloading_count: usize,
    pub snapshot_updated_at: Option<i64>,
}

/// Combined runtime and recovery state of the download engine.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadEngineStateDto {
    pub runtime: QueueRuntimeStateDto,
    pub recovery: RecoveryStateDto,
}

/// Summary payload emitted when the entire download queue finishes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct QueueCompletedSummaryDto {
    pub total: usize,
    pub success: usize,
    pub failed: usize,
    pub download_path: Option<String>,
    pub duration_ms: u64,
}

/// Request to enqueue a beatmapset for download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub beatmapset_id: i64,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub creator: Option<String>,
}

/// Result returned from `enqueue_downloads`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueResult {
    pub enqueued_count: usize,
    pub skipped_existing_count: usize,
    pub skipped_already_queued: usize,
}

/// Per-mirror user settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MirrorConfig {
    pub id: MirrorId,
    pub enabled: bool,
    pub priority: usize,
}

/// Real-time mirror operational statistics.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MirrorStats {
    pub id: MirrorId,
    pub active_connections: usize,
    pub total_downloaded_bytes: u64,
    pub is_cooling_down: bool,
    pub cooldown_remaining_sec: u64,
}

/// Download progress payload emitted across IPC event channel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressPayload {
    pub beatmapset_id: i64,
    pub bytes_downloaded: u64,
    pub total_bytes: u64,
    pub speed_bytes_per_sec: u64,
    pub progress: f64,
}

/// Live connectivity and health status for a beatmap mirror.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MirrorHealthStatus {
    pub id: MirrorId,
    pub name: String,
    pub is_online: bool,
    pub last_checked: i64,
    pub response_time_ms: Option<u64>,
    pub error: Option<String>,
    pub is_warp_blocked: bool,
    pub is_cooling_down: bool,
}
