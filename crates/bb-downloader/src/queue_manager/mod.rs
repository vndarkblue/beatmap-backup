pub mod health;
pub mod operations;
pub mod worker;

pub use health::parse_warp_trace;

use crate::error::DownloadError;
use crate::http_client::create_http_client;
use crate::persistence::{cleanup_leftover_part_files, load_queue_snapshot_full};
use crate::rate_limiter::MirrorRateLimiter;
use bb_core::models::download::{
    DownloadProgressPayload, DownloadStatus, MirrorId, QueueCompletedSummaryDto, QueueItem,
};
use parking_lot::RwLock;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::sync::Notify;
use tokio::time::Instant;

pub type ItemChangeCallback = Arc<dyn Fn(QueueItem) + Send + Sync>;
pub type ProgressCallback = Arc<dyn Fn(DownloadProgressPayload) + Send + Sync>;
pub type QueueCompletedCallback = Arc<dyn Fn(QueueCompletedSummaryDto) + Send + Sync>;

/// Complete download queue and multi-mirror failover scheduler.
pub struct DownloadQueueManager {
    pub(super) items: Arc<RwLock<Vec<QueueItem>>>,
    pub(super) active_cancels: Arc<RwLock<HashMap<i64, Arc<AtomicBool>>>>,
    pub(super) mirrors: Arc<RwLock<Vec<MirrorId>>>,
    pub(super) limiters: Arc<RwLock<HashMap<MirrorId, MirrorRateLimiter>>>,
    pub(super) mirror_url_overrides: RwLock<HashMap<MirrorId, String>>,
    pub(super) beatconnect_token: Arc<RwLock<Option<String>>>,
    pub(super) dest_dir: Arc<RwLock<PathBuf>>,
    pub(super) snapshot_path: Option<PathBuf>,
    pub(super) is_paused: Arc<AtomicBool>,
    pub(super) no_video: Arc<AtomicBool>,
    pub(super) max_parallel_downloads: AtomicUsize,
    pub(super) wait_for_downloads_on_pause: AtomicBool,
    pub(super) warp_blocked: AtomicBool,
    pub(super) recovery_pending: AtomicBool,
    pub(super) snapshot_updated_at: AtomicI64,
    pub(super) worker_running: AtomicBool,
    pub(super) worker_notify: Notify,
    pub(super) queue_start_time: RwLock<Option<Instant>>,
    pub(super) client: reqwest::Client,
    pub(super) on_item_changed: RwLock<Option<ItemChangeCallback>>,
    pub(super) on_progress: RwLock<Option<ProgressCallback>>,
    pub(super) on_queue_completed: RwLock<Option<QueueCompletedCallback>>,
}

impl DownloadQueueManager {
    /// Creates a new `DownloadQueueManager`.
    ///
    /// # Errors
    /// Returns `DownloadError` if the HTTP client fails to build.
    pub fn new(
        dest_dir: PathBuf,
        snapshot_path: Option<PathBuf>,
        enabled_mirrors: &[MirrorId],
        no_video: bool,
    ) -> Result<Self, DownloadError> {
        let client = create_http_client()?;
        let mut limiters = HashMap::new();

        let mirrors_to_init = if enabled_mirrors.is_empty() {
            vec![
                MirrorId::OsuDirect,
                MirrorId::Nerinyan,
                MirrorId::Catboy,
                MirrorId::Nekoha,
                MirrorId::Beatconnect,
                MirrorId::Sayobot,
            ]
        } else {
            enabled_mirrors.to_vec()
        };

        for &m in &mirrors_to_init {
            limiters.insert(m, MirrorRateLimiter::new(m, false));
        }

        let loaded_snapshot = snapshot_path
            .as_ref()
            .and_then(|path| load_queue_snapshot_full(path).ok().flatten());

        let (initial_items, snapshot_updated_at) = match loaded_snapshot {
            Some(snap) => (snap.items, snap.updated_at),
            None => (Vec::new(), 0),
        };

        let has_recoverable = initial_items
            .iter()
            .any(|i| matches!(i.status, DownloadStatus::Queued | DownloadStatus::Paused));

        let dest_dir_for_cleanup = dest_dir.clone();
        std::thread::Builder::new()
            .name("part-cleanup".into())
            .spawn(move || {
                let _ = cleanup_leftover_part_files(&dest_dir_for_cleanup);
            })
            .ok();

        Ok(Self {
            items: Arc::new(RwLock::new(initial_items)),
            active_cancels: Arc::new(RwLock::new(HashMap::new())),
            mirrors: Arc::new(RwLock::new(mirrors_to_init)),
            limiters: Arc::new(RwLock::new(limiters)),
            mirror_url_overrides: RwLock::new(HashMap::new()),
            beatconnect_token: Arc::new(RwLock::new(None)),
            dest_dir: Arc::new(RwLock::new(dest_dir)),
            snapshot_path,
            is_paused: Arc::new(AtomicBool::new(false)),
            no_video: Arc::new(AtomicBool::new(no_video)),
            max_parallel_downloads: AtomicUsize::new(3),
            wait_for_downloads_on_pause: AtomicBool::new(true),
            warp_blocked: AtomicBool::new(false),
            recovery_pending: AtomicBool::new(has_recoverable),
            snapshot_updated_at: AtomicI64::new(snapshot_updated_at),
            worker_running: AtomicBool::new(false),
            worker_notify: Notify::new(),
            queue_start_time: RwLock::new(None),
            client,
            on_item_changed: RwLock::new(None),
            on_progress: RwLock::new(None),
            on_queue_completed: RwLock::new(None),
        })
    }

    /// Sets callbacks for item status changes and download progress.
    pub fn set_callbacks(
        &self,
        on_item_changed: Option<ItemChangeCallback>,
        on_progress: Option<ProgressCallback>,
    ) {
        *self.on_item_changed.write() = on_item_changed;
        *self.on_progress.write() = on_progress;
    }

    /// Sets the callback invoked when the entire download queue finishes.
    pub fn set_on_queue_completed(&self, cb: Option<QueueCompletedCallback>) {
        *self.on_queue_completed.write() = cb;
    }

    /// Updates the maximum number of concurrent download tasks (`1..=10`).
    pub fn set_max_parallel_downloads(&self, count: usize) {
        self.max_parallel_downloads
            .store(count.clamp(1, 10), Ordering::Relaxed);
    }

    /// Updates whether pausing waits for active file downloads to finish.
    pub fn set_wait_for_downloads_on_pause(&self, wait: bool) {
        self.wait_for_downloads_on_pause
            .store(wait, Ordering::Relaxed);
    }

    /// Sets Cloudflare WARP block state for `catboy.best` (primarily for health sync and tests).
    pub fn set_warp_blocked(&self, blocked: bool) {
        self.warp_blocked.store(blocked, Ordering::Relaxed);
    }

    /// Overrides the download URL template for a mirror (for local mock integration tests).
    /// Template may include `{id}` placeholder or serve as a base path `{template}/{id}`.
    pub fn set_mirror_url_override(&self, mirror: MirrorId, url_template: impl Into<String>) {
        self.mirror_url_overrides
            .write()
            .insert(mirror, url_template.into());
    }

    /// Updates the default `no_video` download preference.
    pub fn set_no_video(&self, no_video: bool) {
        self.no_video.store(no_video, Ordering::Relaxed);
    }

    /// Updates the configured `BeatConnect` API token.
    pub fn set_beatconnect_token(&self, token: Option<String>) {
        let has_token = token.as_ref().is_some_and(|t| !t.trim().is_empty());

        *self.beatconnect_token.write() = token;

        let mut limiters = self.limiters.write();
        if let Some(bc_limiter) = limiters.get_mut(&MirrorId::Beatconnect) {
            bc_limiter.update_auth_token(has_token);
        }
    }

    /// Checks whether a valid `BeatConnect` API token is currently configured in memory.
    #[must_use]
    pub fn has_beatconnect_token(&self) -> bool {
        self.beatconnect_token
            .read()
            .as_ref()
            .is_some_and(|t| !t.trim().is_empty())
    }

    /// Updates the target download destination directory.
    pub fn set_dest_dir(&self, new_dir: PathBuf) {
        *self.dest_dir.write() = new_dir;
    }

    /// Returns the currently configured download destination directory.
    #[must_use]
    pub fn get_dest_dir(&self) -> PathBuf {
        self.dest_dir.read().clone()
    }

    /// Updates the mirror preference order and enabled mirrors.
    pub fn set_mirrors(&self, mirrors: Vec<MirrorId>) {
        let mut limiters = self.limiters.write();
        let has_token = self.has_beatconnect_token();
        for &m in &mirrors {
            limiters
                .entry(m)
                .or_insert_with(|| MirrorRateLimiter::new(m, has_token));
        }
        *self.mirrors.write() = mirrors;
    }

    /// Returns a snapshot of all items currently in the queue.
    #[must_use]
    pub fn get_queue(&self) -> Vec<QueueItem> {
        self.items.read().clone()
    }

    /// Returns active queue items for UI rendering (returns empty while recovery confirmation is pending).
    #[must_use]
    pub fn get_active_queue(&self) -> Vec<QueueItem> {
        if self.recovery_pending.load(Ordering::Relaxed) {
            return Vec::new();
        }
        self.items.read().clone()
    }
}
