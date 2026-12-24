use super::DownloadQueueManager;
use crate::persistence::save_queue_snapshot;
use bb_core::models::download::{
    DownloadEngineStateDto, DownloadRequest, DownloadStatus, EnqueueResult, QueueItem,
    QueueRuntimeStateDto, RecoveryStateDto,
};
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::time::Instant;

impl DownloadQueueManager {
    /// Returns combined runtime and recovery state for the download engine.
    #[must_use]
    pub fn get_engine_state(&self) -> DownloadEngineStateDto {
        let items = self.items.read();
        if self.recovery_pending.load(Ordering::Relaxed) {
            let waiting_count = items
                .iter()
                .filter(|i| matches!(i.status, DownloadStatus::Queued | DownloadStatus::Paused))
                .count();
            let failed_count = items
                .iter()
                .filter(|i| i.status == DownloadStatus::Failed)
                .count();
            let updated_at = self.snapshot_updated_at.load(Ordering::Relaxed);
            return DownloadEngineStateDto {
                runtime: QueueRuntimeStateDto::default(),
                recovery: RecoveryStateDto {
                    can_resume: waiting_count + failed_count > 0,
                    queue_id: Some("main".to_string()),
                    task_count: items.len(),
                    waiting_count,
                    downloading_count: 0,
                    snapshot_updated_at: (updated_at > 0).then_some(updated_at),
                },
            };
        }

        let downloading_count = items
            .iter()
            .filter(|i| i.status == DownloadStatus::Downloading)
            .count();
        let waiting_count = items
            .iter()
            .filter(|i| matches!(i.status, DownloadStatus::Queued | DownloadStatus::Paused))
            .count();
        let is_paused = self.is_paused.load(Ordering::Relaxed)
            || items.iter().any(|i| i.status == DownloadStatus::Paused);

        DownloadEngineStateDto {
            runtime: QueueRuntimeStateDto {
                has_queue: !items.is_empty(),
                is_paused,
                task_count: items.len(),
                waiting_count,
                downloading_count,
            },
            recovery: RecoveryStateDto::default(),
        }
    }

    /// Resolves a pending queue recovery prompt by either resuming or discarding the snapshot.
    pub fn resolve_recovery(&self, resume: bool) -> bool {
        self.recovery_pending.store(false, Ordering::Relaxed);
        if resume {
            self.resume_all();
        } else {
            self.clear_all();
        }
        true
    }

    /// Persists current queue snapshot to disk if snapshot path is configured.
    pub fn persist_snapshot(&self) {
        if let Some(ref path) = self.snapshot_path {
            let items = self.items.read();
            let _ = save_queue_snapshot(path, &items);
        }
    }

    /// Enqueues download requests, skipping sets already installed or in active queue.
    #[must_use]
    pub fn enqueue_downloads(
        &self,
        requests: Vec<DownloadRequest>,
        installed_set_ids: &[i64],
    ) -> EnqueueResult {
        self.recovery_pending.store(false, Ordering::Relaxed);
        self.is_paused.store(false, Ordering::Relaxed);
        if self.queue_start_time.read().is_none() {
            *self.queue_start_time.write() = Some(Instant::now());
        }

        let mut items = self.items.write();
        let installed: HashSet<i64> = installed_set_ids.iter().copied().collect();
        let mut queued: HashSet<i64> = items.iter().map(|i| i.beatmapset_id).collect();

        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0));

        let mut enqueued_count = 0;
        let mut skipped_existing_count = 0;
        let mut skipped_already_queued = 0;

        for req in requests {
            if installed.contains(&req.beatmapset_id) {
                skipped_existing_count += 1;
                continue;
            }
            if !queued.insert(req.beatmapset_id) {
                skipped_already_queued += 1;
                continue;
            }

            let new_item = QueueItem {
                beatmapset_id: req.beatmapset_id,
                title: req.title.unwrap_or_default(),
                artist: req.artist.unwrap_or_default(),
                creator: req.creator.unwrap_or_default(),
                status: DownloadStatus::Queued,
                progress: 0.0,
                bytes_downloaded: 0,
                total_bytes: 0,
                speed_bytes_per_sec: 0,
                current_mirror: None,
                retries: 0,
                error_message: None,
                queued_at: now,
                file_name: None,
                file_path: None,
                last_used_mirror: None,
            };

            items.push(new_item.clone());
            enqueued_count += 1;

            if let Some(ref cb) = *self.on_item_changed.read() {
                cb(new_item);
            }
        }

        drop(items);
        self.persist_snapshot();

        EnqueueResult {
            enqueued_count,
            skipped_existing_count,
            skipped_already_queued,
        }
    }

    /// Pauses an active or queued download.
    pub fn pause_download(&self, beatmapset_id: i64) {
        if let Some(cancel) = self.active_cancels.write().remove(&beatmapset_id) {
            cancel.store(true, Ordering::Relaxed);
        }

        let mut items = self.items.write();
        if let Some(item) = items.iter_mut().find(|i| i.beatmapset_id == beatmapset_id) {
            if item.status == DownloadStatus::Downloading || item.status == DownloadStatus::Queued {
                item.status = DownloadStatus::Paused;
                item.speed_bytes_per_sec = 0;
                let cloned = item.clone();
                drop(items);
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(cloned);
                }
                self.persist_snapshot();
            }
        }
    }

    /// Resumes a paused or failed download.
    pub fn resume_download(&self, beatmapset_id: i64) {
        self.recovery_pending.store(false, Ordering::Relaxed);
        self.is_paused.store(false, Ordering::Relaxed);

        let mut items = self.items.write();
        if let Some(item) = items.iter_mut().find(|i| i.beatmapset_id == beatmapset_id) {
            if item.status == DownloadStatus::Paused || item.status == DownloadStatus::Failed {
                item.status = DownloadStatus::Queued;
                item.error_message = None;
                let cloned = item.clone();
                drop(items);
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(cloned);
                }
                self.persist_snapshot();
            }
        }
    }

    /// Cancels and removes a download from the active queue.
    pub fn cancel_download(&self, beatmapset_id: i64) {
        if let Some(cancel) = self.active_cancels.write().remove(&beatmapset_id) {
            cancel.store(true, Ordering::Relaxed);
        }

        let mut items = self.items.write();
        if let Some(pos) = items.iter().position(|i| i.beatmapset_id == beatmapset_id) {
            let mut item = items.remove(pos);
            item.status = DownloadStatus::Cancelled;
            drop(items);
            if let Some(ref cb) = *self.on_item_changed.read() {
                cb(item);
            }
            self.persist_snapshot();
        }

        let dest = self.dest_dir.read().clone();
        let part_file = dest.join(format!("{beatmapset_id}.osz.part"));
        let _ = std::fs::remove_file(part_file);
    }

    /// Pauses all downloads in the queue, respecting `wait_for_downloads_on_pause`.
    pub fn pause_all(&self) {
        self.is_paused.store(true, Ordering::Relaxed);
        let wait_for_active = self.wait_for_downloads_on_pause.load(Ordering::Relaxed);

        if !wait_for_active {
            let active_map = self.active_cancels.write();
            for cancel in active_map.values() {
                cancel.store(true, Ordering::Relaxed);
            }
            drop(active_map);
        }

        let mut items = self.items.write();
        for item in items.iter_mut() {
            let should_pause = item.status == DownloadStatus::Queued
                || (!wait_for_active && item.status == DownloadStatus::Downloading);
            if should_pause {
                item.status = DownloadStatus::Paused;
                item.speed_bytes_per_sec = 0;
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(item.clone());
                }
            }
        }
        drop(items);
        self.persist_snapshot();
    }

    /// Resumes all paused downloads in the queue.
    pub fn resume_all(&self) {
        self.recovery_pending.store(false, Ordering::Relaxed);
        self.is_paused.store(false, Ordering::Relaxed);
        if self.queue_start_time.read().is_none() {
            *self.queue_start_time.write() = Some(Instant::now());
        }

        let mut items = self.items.write();
        for item in items.iter_mut() {
            if item.status == DownloadStatus::Paused {
                item.status = DownloadStatus::Queued;
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(item.clone());
                }
            }
        }
        drop(items);
        self.persist_snapshot();
    }

    /// Re-queues all failed downloads for another retry cycle and returns the count retried.
    #[must_use]
    pub fn retry_failed(&self) -> usize {
        self.recovery_pending.store(false, Ordering::Relaxed);
        self.is_paused.store(false, Ordering::Relaxed);
        *self.queue_start_time.write() = Some(Instant::now());

        let mut retried = 0;
        let mut items = self.items.write();
        for item in items.iter_mut() {
            if item.status == DownloadStatus::Failed {
                item.status = DownloadStatus::Queued;
                item.progress = 0.0;
                item.bytes_downloaded = 0;
                item.speed_bytes_per_sec = 0;
                item.error_message = None;
                item.retries = 0;
                retried += 1;
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(item.clone());
                }
            }
        }
        drop(items);
        if retried > 0 {
            self.persist_snapshot();
        }
        retried
    }

    /// Removes all completed, failed, or cancelled downloads from the queue.
    #[must_use]
    pub fn clear_finished(&self) -> usize {
        let mut items = self.items.write();
        let initial_len = items.len();
        items.retain(|i| {
            i.status != DownloadStatus::Completed
                && i.status != DownloadStatus::Cancelled
                && i.status != DownloadStatus::Failed
        });
        let removed = initial_len - items.len();
        drop(items);
        self.persist_snapshot();
        removed
    }

    /// Cancels all active downloads, clears the entire queue, and deletes the queue snapshot file.
    pub fn clear_all(&self) {
        self.is_paused.store(false, Ordering::Relaxed);
        self.recovery_pending.store(false, Ordering::Relaxed);
        *self.queue_start_time.write() = None;

        let active_map = self.active_cancels.write();
        for cancel in active_map.values() {
            cancel.store(true, Ordering::Relaxed);
        }
        drop(active_map);

        self.items.write().clear();

        if let Some(ref path) = self.snapshot_path {
            let _ = std::fs::remove_file(path);
        }
    }

    /// Returns the number of items currently waiting in `Queued` status.
    #[must_use]
    pub fn queued_count(&self) -> usize {
        self.items
            .read()
            .iter()
            .filter(|i| i.status == DownloadStatus::Queued)
            .count()
    }
}
