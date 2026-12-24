use crate::commands::backup::append_source_where_clause;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::download::{
    DownloadEngineStateDto, DownloadRequest, EnqueueOptions, EnqueueResult, MirrorHealthStatus,
    QueueItem,
};
use std::path::PathBuf;
use tauri::State;
use tracing::info;

#[tauri::command]
#[specta::specta]
pub async fn enqueue_downloads(
    state: State<'_, AppState>,
    items: Vec<DownloadRequest>,
    skip_installed_check: Option<bool>,
    options: Option<EnqueueOptions>,
) -> Result<EnqueueResult, IpcError> {
    let req_count = items.len();
    let skip_installed = skip_installed_check.unwrap_or(false);

    if let Some(ref opts) = options {
        if let Some(ref dl_path) = opts.download_path {
            if !dl_path.trim().is_empty() {
                state.downloader.set_dest_dir(PathBuf::from(dl_path.trim()));
            }
        }
        if let Some(threads) = opts.max_parallel_downloads {
            state.downloader.set_max_parallel_downloads(threads);
        }
        if let Some(no_vid) = opts.no_video {
            state.downloader.set_no_video(no_vid);
        }
        if let Some(wait) = opts.wait_for_downloads_on_pause {
            state.downloader.set_wait_for_downloads_on_pause(wait);
        }
        if let Some(ref sources) = opts.sources {
            if !sources.is_empty() {
                state.downloader.set_mirrors(sources.clone());
            }
        }
    }

    let remove_stable = options.as_ref().and_then(|o| o.remove_from_stable);
    let remove_lazer = options.as_ref().and_then(|o| o.remove_from_lazer);
    let explicit_skip_both = remove_stable == Some(false) && remove_lazer == Some(false);

    let installed_ids: Vec<i64> = if skip_installed || explicit_skip_both {
        Vec::new()
    } else {
        let db_conn = state.db_conn.clone();
        tokio::task::spawn_blocking(move || {
            let conn = db_conn.lock();
            let mut where_clauses = Vec::new();
            let should_query =
                append_source_where_clause(remove_stable, remove_lazer, &mut where_clauses);
            if !should_query {
                return Ok::<Vec<i64>, IpcError>(Vec::new());
            }
            let sql = if where_clauses.is_empty() {
                "SELECT s.id FROM beatmapsets s".to_string()
            } else {
                format!(
                    "SELECT s.id FROM beatmapsets s WHERE {}",
                    where_clauses.join(" AND ")
                )
            };
            let mut stmt = conn
                .prepare(&sql)
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            let ids = stmt
                .query_map([], |r| r.get(0))
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?
                .filter_map(Result::ok)
                .collect();
            Ok::<Vec<i64>, IpcError>(ids)
        })
        .await
        .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))??
    };

    let res = state.downloader.enqueue_downloads(items, &installed_ids);
    info!(
        requested = req_count,
        skip_installed,
        installed_db_count = installed_ids.len(),
        enqueued = res.enqueued_count,
        skipped_existing = res.skipped_existing_count,
        skipped_already_queued = res.skipped_already_queued,
        "enqueue_downloads completed"
    );

    state.downloader.start_workers();

    Ok(res)
}

#[tauri::command]
#[specta::specta]
pub async fn pause_download(
    state: State<'_, AppState>,
    beatmapset_id: i64,
) -> Result<(), IpcError> {
    state.downloader.pause_download(beatmapset_id);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn resume_download(
    state: State<'_, AppState>,
    beatmapset_id: i64,
) -> Result<(), IpcError> {
    state.downloader.resume_download(beatmapset_id);
    state.downloader.start_workers();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn cancel_download(
    state: State<'_, AppState>,
    beatmapset_id: i64,
) -> Result<(), IpcError> {
    state.downloader.cancel_download(beatmapset_id);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn pause_all_downloads(state: State<'_, AppState>) -> Result<(), IpcError> {
    info!("pause_all_downloads invoked");
    state.downloader.pause_all();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn resume_all_downloads(state: State<'_, AppState>) -> Result<(), IpcError> {
    info!("resume_all_downloads invoked");
    state.downloader.resume_all();
    state.downloader.start_workers();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn retry_failed_downloads(state: State<'_, AppState>) -> Result<usize, IpcError> {
    let count = state.downloader.retry_failed();
    info!(retried = count, "retry_failed_downloads invoked");
    if count > 0 {
        state.downloader.start_workers();
    }
    Ok(count)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_finished_downloads(state: State<'_, AppState>) -> Result<usize, IpcError> {
    let count = state.downloader.clear_finished();
    info!(removed = count, "clear_finished_downloads invoked");
    Ok(count)
}

#[tauri::command]
#[specta::specta]
pub async fn clear_all_downloads(state: State<'_, AppState>) -> Result<(), IpcError> {
    info!("clear_all_downloads invoked");
    state.downloader.clear_all();
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn get_download_queue(state: State<'_, AppState>) -> Result<Vec<QueueItem>, IpcError> {
    Ok(state.downloader.get_active_queue())
}

#[tauri::command]
#[specta::specta]
pub async fn get_download_engine_state(
    state: State<'_, AppState>,
) -> Result<DownloadEngineStateDto, IpcError> {
    Ok(state.downloader.get_engine_state())
}

#[tauri::command]
#[specta::specta]
pub async fn handle_download_recovery(
    state: State<'_, AppState>,
    resume: bool,
) -> Result<bool, IpcError> {
    info!(resume, "handle_download_recovery invoked");
    let res = state.downloader.resolve_recovery(resume);
    if resume {
        state.downloader.start_workers();
    }
    Ok(res)
}

#[tauri::command]
#[specta::specta]
pub async fn check_mirrors_status(
    state: State<'_, AppState>,
) -> Result<Vec<MirrorHealthStatus>, IpcError> {
    Ok(state.downloader.check_mirrors_health().await)
}
