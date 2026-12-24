use super::DownloadQueueManager;
use crate::error::DownloadError;
use crate::http_client::{download_beatmapset, download_beatmapset_from_url, DownloadedBeatmapset};
use bb_core::models::download::{DownloadStatus, MirrorId, QueueCompletedSummaryDto};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;
use tracing::{debug, error, info, warn};

impl DownloadQueueManager {
    /// Spawns the concurrent coordinator loop if not already running.
    ///
    /// Runs up to `max_parallel_downloads` (`1..=10`) tasks concurrently via a single `JoinSet`
    /// loop, eliminating duplicate-worker race conditions.
    pub fn start_workers(self: &Arc<Self>) {
        if self.is_paused.load(Ordering::Relaxed) || self.queued_count() == 0 {
            return;
        }
        if self
            .worker_running
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            self.worker_notify.notify_one();
            return;
        }

        if tokio::runtime::Handle::try_current().is_err() {
            self.worker_running.store(false, Ordering::SeqCst);
            warn!("start_workers called outside Tokio runtime");
            return;
        }

        let downloader = Arc::clone(self);
        tokio::spawn(async move {
            info!("Download coordinator worker started");
            let mut join_set = tokio::task::JoinSet::new();

            loop {
                let max_concurrent = downloader
                    .max_parallel_downloads
                    .load(Ordering::Relaxed)
                    .clamp(1, 10);

                while !downloader.is_paused.load(Ordering::Relaxed)
                    && join_set.len() < max_concurrent
                {
                    let Some((id, title, artist)) = downloader.claim_next_task() else {
                        break;
                    };
                    let dl = Arc::clone(&downloader);
                    join_set.spawn(async move { dl.execute_claimed_task(id, title, artist).await });
                }

                if join_set.is_empty() {
                    downloader.check_and_emit_queue_completed();
                    downloader.worker_running.store(false, Ordering::SeqCst);

                    if !downloader.is_paused.load(Ordering::Relaxed)
                        && downloader.queued_count() > 0
                        && downloader
                            .worker_running
                            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                            .is_ok()
                    {
                        continue;
                    }
                    break;
                }

                tokio::select! {
                    _ = join_set.join_next() => {}
                    () = downloader.worker_notify.notified() => {}
                }
            }

            info!("Download coordinator worker finished");
        });
    }

    fn check_and_emit_queue_completed(&self) {
        if self.is_paused.load(Ordering::Relaxed) {
            return;
        }

        let (total, success, failed, has_pending) = {
            let items = self.items.read();
            let has_pending = items.iter().any(|i| {
                matches!(
                    i.status,
                    DownloadStatus::Queued | DownloadStatus::Downloading | DownloadStatus::Paused
                )
            });
            let total = items.len();
            let success = items
                .iter()
                .filter(|i| i.status == DownloadStatus::Completed)
                .count();
            let failed = items
                .iter()
                .filter(|i| i.status == DownloadStatus::Failed)
                .count();
            (total, success, failed, has_pending)
        };

        if has_pending || total == 0 {
            return;
        }

        let duration_ms = self.queue_start_time.write().take().map_or(0, |start| {
            u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX)
        });

        let dl_path = self.dest_dir.read().to_string_lossy().to_string();
        let summary = QueueCompletedSummaryDto {
            total,
            success,
            failed,
            download_path: Some(dl_path),
            duration_ms,
        };

        if let Some(ref cb) = *self.on_queue_completed.read() {
            cb(summary);
        }

        if failed == 0 {
            if let Some(ref path) = self.snapshot_path {
                let _ = std::fs::remove_file(path);
            }
        }
    }

    /// Orders candidate mirrors by load-balancing priority:
    /// non-cooling first -> fewest active in-flight connections -> fewest consecutive failures -> configured order.
    fn ordered_mirrors(&self) -> Vec<MirrorId> {
        let mut mirrors = self.mirrors.read().clone();
        if self.warp_blocked.load(Ordering::Relaxed) {
            mirrors.retain(|&m| m != MirrorId::Catboy);
        }

        let now = Instant::now();
        let limiters = self.limiters.read();
        let mut ranked: Vec<(bool, usize, u32, usize, MirrorId)> = mirrors
            .into_iter()
            .enumerate()
            .map(|(idx, m)| {
                let (is_cooling, active, failures) = limiters.get(&m).map_or((false, 0, 0), |l| {
                    let cooling = l.is_cooling_down(now);
                    let active = l
                        .max_concurrency
                        .saturating_sub(l.semaphore.available_permits());
                    (cooling, active, l.consecutive_failures)
                });
                (is_cooling, active, failures, idx, m)
            })
            .collect();

        ranked.sort_by_key(|&(cooling, active, failures, idx, _)| (cooling, active, failures, idx));
        ranked.into_iter().map(|(_, _, _, _, m)| m).collect()
    }

    fn resolve_override_url(&self, mirror: MirrorId, beatmapset_id: i64) -> Option<String> {
        let overrides = self.mirror_url_overrides.read();
        overrides.get(&mirror).map(|tmpl| {
            if tmpl.contains("{id}") {
                tmpl.replace("{id}", &beatmapset_id.to_string())
            } else {
                format!("{}/{beatmapset_id}", tmpl.trim_end_matches('/'))
            }
        })
    }

    /// Atomically claims the next `Queued` item and marks it `Downloading`.
    fn claim_next_task(&self) -> Option<(i64, String, String)> {
        if self.is_paused.load(Ordering::Relaxed) {
            return None;
        }
        let mut items = self.items.write();
        items
            .iter_mut()
            .find(|i| i.status == DownloadStatus::Queued)
            .map(|item| {
                item.status = DownloadStatus::Downloading;
                (item.beatmapset_id, item.title.clone(), item.artist.clone())
            })
    }

    /// Claims and executes the next queued download across enabled mirrors.
    ///
    /// Implements atomic task claiming, mirror load balancing, `BeatConnect` `401` Guest retry,
    /// `429` cooldown, transient network/ZIP failover, and `wait_for_downloads_on_pause` handling.
    pub async fn process_next_task(&self) -> bool {
        let Some((beatmapset_id, initial_title, initial_artist)) = self.claim_next_task() else {
            debug!("process_next_task: no queued items remaining or queue is paused");
            return false;
        };
        self.execute_claimed_task(beatmapset_id, initial_title, initial_artist)
            .await
    }

    #[allow(clippy::too_many_lines)]
    async fn execute_claimed_task(
        &self,
        beatmapset_id: i64,
        initial_title: String,
        initial_artist: String,
    ) -> bool {
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.active_cancels
            .write()
            .insert(beatmapset_id, cancel_token.clone());

        let candidate_mirrors = self.ordered_mirrors();
        if candidate_mirrors.is_empty() {
            warn!("process_next_task: no enabled mirrors configured");
            self.active_cancels.write().remove(&beatmapset_id);
            let mut items = self.items.write();
            if let Some(item) = items.iter_mut().find(|i| i.beatmapset_id == beatmapset_id) {
                item.status = DownloadStatus::Failed;
                item.speed_bytes_per_sec = 0;
                item.error_message = Some("No enabled mirrors available".to_string());
                let cloned = item.clone();
                drop(items);
                if let Some(ref cb) = *self.on_item_changed.read() {
                    cb(cloned);
                }
                self.persist_snapshot();
            }
            return false;
        }

        info!(
            beatmapset_id,
            mirrors_count = candidate_mirrors.len(),
            "Starting download for beatmapset"
        );

        let mut tried_mirrors = Vec::new();
        let mut success_result: Option<(DownloadedBeatmapset, MirrorId)> = None;
        let mut final_error: Option<String> = None;

        for _cooldown_round in 0..2 {
            let mut any_cooling = false;
            let ordered_round = self.ordered_mirrors();

            'mirror_loop: for mirror in ordered_round {
                if cancel_token.load(Ordering::Relaxed) {
                    break;
                }

                let mut allow_guest_retry =
                    mirror == MirrorId::Beatconnect && self.has_beatconnect_token();
                loop {
                    if cancel_token.load(Ordering::Relaxed) {
                        break 'mirror_loop;
                    }

                    // Check cooldown and dispatch interval
                    let (is_cooling, wait_dur, semaphore) = {
                        let mut limiters = self.limiters.write();
                        if let Some(limiter) = limiters.get_mut(&mirror) {
                            let now = Instant::now();
                            (
                                limiter.is_cooling_down(now),
                                limiter.duration_until_ready(now),
                                limiter.semaphore.clone(),
                            )
                        } else {
                            break;
                        }
                    };

                    if is_cooling {
                        any_cooling = true;
                        debug!(
                            "Mirror {:?} is cooling down, skipping for set {}",
                            mirror, beatmapset_id
                        );
                        break;
                    }

                    if !wait_dur.is_zero() {
                        tokio::time::sleep(wait_dur).await;
                    }

                    if cancel_token.load(Ordering::Relaxed) {
                        break 'mirror_loop;
                    }

                    let _permit = match semaphore.acquire_owned().await {
                        Ok(p) => p,
                        Err(e) => {
                            warn!("Failed to acquire permit for {:?}: {}", mirror, e);
                            break;
                        }
                    };

                    {
                        let mut limiters = self.limiters.write();
                        if let Some(limiter) = limiters.get_mut(&mirror) {
                            limiter.record_dispatch(Instant::now());
                        }
                    }

                    if !tried_mirrors.contains(&mirror) {
                        tried_mirrors.push(mirror);
                    }

                    // Emit Downloading state with current mirror
                    {
                        let mut items = self.items.write();
                        if let Some(item) =
                            items.iter_mut().find(|i| i.beatmapset_id == beatmapset_id)
                        {
                            item.status = DownloadStatus::Downloading;
                            item.current_mirror = Some(mirror);
                            item.last_used_mirror = Some(mirror);
                            let cloned = item.clone();
                            drop(items);
                            if let Some(ref cb) = *self.on_item_changed.read() {
                                cb(cloned);
                            }
                        }
                    }

                    let dest = self.dest_dir.read().clone();
                    let no_vid = self.no_video.load(Ordering::Relaxed);
                    let token = if mirror == MirrorId::Beatconnect {
                        self.beatconnect_token.read().clone()
                    } else {
                        None
                    };
                    let had_token_this_attempt =
                        token.as_ref().is_some_and(|t| !t.trim().is_empty());
                    let progress_cb = self.on_progress.read().clone();
                    let title_opt = (!initial_title.is_empty()).then_some(initial_title.as_str());
                    let artist_opt =
                        (!initial_artist.is_empty()).then_some(initial_artist.as_str());

                    let dl_res = if let Some(override_url) =
                        self.resolve_override_url(mirror, beatmapset_id)
                    {
                        download_beatmapset_from_url(
                            &self.client,
                            mirror,
                            beatmapset_id,
                            &override_url,
                            token.as_deref(),
                            &dest,
                            title_opt,
                            artist_opt,
                            Some(cancel_token.clone()),
                            progress_cb,
                        )
                        .await
                    } else {
                        download_beatmapset(
                            &self.client,
                            mirror,
                            beatmapset_id,
                            no_vid,
                            token.as_deref(),
                            &dest,
                            title_opt,
                            artist_opt,
                            Some(cancel_token.clone()),
                            progress_cb,
                        )
                        .await
                    };

                    match dl_res {
                        Ok(res) => {
                            let mut limiters = self.limiters.write();
                            if let Some(limiter) = limiters.get_mut(&mirror) {
                                limiter.record_success();
                            }
                            success_result = Some((res, mirror));
                            break 'mirror_loop;
                        }
                        Err(DownloadError::AuthInvalid { .. }) => {
                            warn!("BeatConnect authentication invalid, downgrading to guest mode");
                            *self.beatconnect_token.write() = None;
                            let mut limiters = self.limiters.write();
                            if let Some(limiter) = limiters.get_mut(&MirrorId::Beatconnect) {
                                limiter.update_auth_token(false);
                            }
                            drop(limiters);
                            if had_token_this_attempt && allow_guest_retry {
                                allow_guest_retry = false;
                                continue;
                            }
                            break;
                        }
                        Err(DownloadError::RateLimited { retry_after_ms, .. }) => {
                            warn!(
                                "Mirror {:?} returned 429 for set {}, cooling down for {}ms",
                                mirror, beatmapset_id, retry_after_ms
                            );
                            let mut limiters = self.limiters.write();
                            if let Some(limiter) = limiters.get_mut(&mirror) {
                                limiter.apply_rate_limit_cooldown(Some(retry_after_ms));
                            }
                            break;
                        }
                        Err(DownloadError::NotFoundOnMirror { .. }) => {
                            debug!("Beatmapset {} not found on {:?}", beatmapset_id, mirror);
                            break;
                        }
                        Err(
                            DownloadError::FakeHtmlPage { .. }
                            | DownloadError::HttpStatus { .. }
                            | DownloadError::Http(_)
                            | DownloadError::Fs(_)
                            | DownloadError::IncompleteDownload { .. }
                            | DownloadError::AllMirrorsExhausted { .. },
                        ) => {
                            warn!(
                                "Transient error on mirror {:?} for set {}, failing over",
                                mirror, beatmapset_id
                            );
                            let mut limiters = self.limiters.write();
                            if let Some(limiter) = limiters.get_mut(&mirror) {
                                limiter.apply_transient_cooldown();
                            }
                            break;
                        }
                        Err(DownloadError::Cancelled) => {
                            debug!("Download of set {} cancelled", beatmapset_id);
                            break 'mirror_loop;
                        }
                        Err(
                            ref e @ (DownloadError::Io(_)
                            | DownloadError::Internal(_)
                            | DownloadError::Serialization(_)),
                        ) => {
                            error!(
                                "Unrecoverable download error on set {}: {}",
                                beatmapset_id, e
                            );
                            final_error = Some(e.to_string());
                            break 'mirror_loop;
                        }
                    }
                }
            }

            if success_result.is_some()
                || cancel_token.load(Ordering::Relaxed)
                || final_error.is_some()
                || !tried_mirrors.is_empty()
                || !any_cooling
            {
                break;
            }

            // All mirrors were cooling down before even a single mirror could be attempted.
            let min_wait = {
                let now = Instant::now();
                let limiters = self.limiters.read();
                candidate_mirrors
                    .iter()
                    .filter_map(|m| limiters.get(m))
                    .filter_map(|l| l.cooldown_until.map(|u| u.saturating_duration_since(now)))
                    .min()
                    .unwrap_or(Duration::from_millis(500))
            };
            let sleep_dur = min_wait.min(Duration::from_secs(10));
            let deadline = Instant::now() + sleep_dur;
            while Instant::now() < deadline {
                if cancel_token.load(Ordering::Relaxed) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }

        self.finalize_claimed_task(
            beatmapset_id,
            &cancel_token,
            success_result,
            final_error,
            tried_mirrors.len(),
        );

        true
    }

    fn finalize_claimed_task(
        &self,
        beatmapset_id: i64,
        cancel_token: &AtomicBool,
        success_result: Option<(DownloadedBeatmapset, MirrorId)>,
        final_error: Option<String>,
        tried_mirrors_count: usize,
    ) {
        self.active_cancels.write().remove(&beatmapset_id);

        let mut items = self.items.write();
        if let Some(item) = items.iter_mut().find(|i| i.beatmapset_id == beatmapset_id) {
            if let Some((res, used_mirror)) = success_result {
                item.status = DownloadStatus::Completed;
                item.progress = 100.0;
                item.speed_bytes_per_sec = 0;
                item.bytes_downloaded = res.bytes_written;
                item.total_bytes = res.bytes_written;
                item.file_name = Some(res.filename);
                item.file_path = Some(res.final_path.to_string_lossy().to_string());
                item.last_used_mirror = Some(used_mirror);
                if item.title.is_empty() {
                    item.title = res.title;
                }
                if item.artist.is_empty() {
                    item.artist = res.artist;
                }
                if item.creator.is_empty() {
                    item.creator = res.creator;
                }
            } else if cancel_token.load(Ordering::Relaxed) {
                if item.status != DownloadStatus::Paused {
                    item.status = if self.is_paused.load(Ordering::Relaxed) {
                        DownloadStatus::Paused
                    } else {
                        DownloadStatus::Cancelled
                    };
                }
                item.speed_bytes_per_sec = 0;
            } else {
                item.status = DownloadStatus::Failed;
                item.speed_bytes_per_sec = 0;
                item.error_message = Some(final_error.unwrap_or_else(|| {
                    format!(
                        "Beatmapset not found on any enabled mirror (tried {tried_mirrors_count})"
                    )
                }));
            }

            let cloned = item.clone();
            drop(items);
            if let Some(ref cb) = *self.on_item_changed.read() {
                cb(cloned);
            }
            self.persist_snapshot();
        }
    }
}
