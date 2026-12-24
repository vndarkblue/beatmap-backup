use crate::error::IntoIpcError;
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::download::DownloadStatus;
use bb_core::models::system::{RendererErrorPayload, UpdateCheckResultDto};
use bb_downloader::check_github_release;
use bb_fs::logger::read_recent_logs;
use bb_fs::process::is_osu_process_running;
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use tauri::State;

#[tauri::command]
#[specta::specta]
pub async fn check_for_updates() -> Result<UpdateCheckResultDto, IpcError> {
    let current = env!("CARGO_PKG_VERSION");
    check_github_release(current)
        .await
        .map_err(|e| e.into_ipc_error())
}

#[tauri::command]
#[specta::specta]
pub async fn report_renderer_error(payload: RendererErrorPayload) -> Result<(), IpcError> {
    let component = payload.component.as_deref().unwrap_or("window");
    if let Some(ref stack) = payload.stack {
        tracing::error!(
            target: "renderer",
            component = component,
            stack = %stack,
            "Renderer error: {}",
            payload.message
        );
    } else {
        tracing::error!(
            target: "renderer",
            component = component,
            "Renderer error: {}",
            payload.message
        );
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn get_diagnostic_info(state: State<'_, AppState>) -> Result<String, IpcError> {
    let paths = state.paths.clone();
    let settings = state.settings.read().clone();
    let has_beatconnect_key = state.downloader.has_beatconnect_token();
    let queue_items = state.downloader.get_queue();
    let db_conn = state.db_conn.clone();

    tokio::task::spawn_blocking(move || {
        let mut out = String::with_capacity(4096);
        let version = env!("CARGO_PKG_VERSION");
        let dist = paths.distribution_type();

        let _ = writeln!(
            out,
            "=== osu!backup Diagnostic Report (Rust / Tauri v2) ==="
        );
        let _ = writeln!(out, "[Application]");
        let _ = writeln!(out, "Version: v{version}");
        let _ = writeln!(
            out,
            "Distribution: {dist:?} (portable = {})",
            paths.is_portable
        );
        let _ = writeln!(
            out,
            "OS / Arch: {} ({})",
            std::env::consts::OS,
            std::env::consts::ARCH
        );
        let _ = writeln!(out, "Data Directory: {}", paths.data_dir.display());
        let _ = writeln!(out, "Logs Directory: {}", paths.logs_dir.display());

        let log_summary = read_recent_logs(&paths.logs_dir, 25, 15);
        let _ = writeln!(
            out,
            "Log Files: {} file(s) ({} bytes)",
            log_summary.log_file_count, log_summary.total_size_bytes
        );

        append_config_section(&mut out, &settings, has_beatconnect_key);
        append_process_and_db_section(&mut out, &paths.data_dir, &db_conn);
        append_queue_and_logs_section(&mut out, &queue_items, &log_summary);

        Ok(out)
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}

fn append_config_section(
    out: &mut String,
    settings: &bb_core::models::settings::AppSettings,
    has_beatconnect_key: bool,
) {
    let _ = writeln!(out, "\n[Configuration]");
    let _ = writeln!(
        out,
        "Theme / Locale: {:?} / {:?}",
        settings.theme, settings.locale
    );

    match &settings.osu_stable_dir {
        Some(dir) if !dir.trim().is_empty() => {
            let db_exists = PathBuf::from(dir).join("osu!.db").exists();
            let _ = writeln!(out, "osu!stable Path: {dir} (osu!.db exists = {db_exists})");
        }
        _ => {
            let _ = writeln!(out, "osu!stable Path: (not configured)");
        }
    }

    match &settings.osu_lazer_dir {
        Some(dir) if !dir.trim().is_empty() => {
            let resolved = resolve_lazer_storage_dir(Path::new(dir));
            let realm_exists = resolved.join("client.realm").exists();
            let _ = writeln!(
                out,
                "osu!lazer Path: {dir} (client.realm exists = {realm_exists})"
            );
        }
        _ => {
            let _ = writeln!(out, "osu!lazer Path: (not configured)");
        }
    }

    let dl_dir = settings
        .download_directory
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("(default)");
    let _ = writeln!(out, "Download Directory: {dl_dir}");
    let _ = writeln!(
        out,
        "Max Parallel Downloads: {}",
        settings.max_parallel_downloads
    );
    let _ = writeln!(out, "No Video Default: {}", settings.no_video_default);

    let enabled_mirrors: Vec<String> = settings
        .mirrors
        .iter()
        .filter(|m| m.enabled)
        .map(|m| format!("{:?}", m.id))
        .collect();
    let _ = writeln!(out, "Enabled Mirrors: {}", enabled_mirrors.join(", "));
    let _ = writeln!(
        out,
        "BeatConnect API Key: {}",
        if has_beatconnect_key {
            "Configured (OS Keyring)"
        } else {
            "Not configured"
        }
    );
}

fn append_process_and_db_section(
    out: &mut String,
    data_dir: &Path,
    db_conn: &std::sync::Arc<parking_lot::Mutex<rusqlite::Connection>>,
) {
    let _ = writeln!(out, "\n[Process Guard]");
    match is_osu_process_running(None) {
        Ok(proc_info) if proc_info.running => {
            let _ = writeln!(
                out,
                "osu! Running: true (name = {:?}, pid = {:?})",
                proc_info.process_name, proc_info.process_id
            );
        }
        Ok(_) => {
            let _ = writeln!(out, "osu! Running: false");
        }
        Err(e) => {
            let _ = writeln!(out, "osu! Running: check failed ({e})");
        }
    }

    let _ = writeln!(out, "\n[SQLite Library Index]");
    let stats_res = {
        let conn = db_conn.lock();
        bb_sqlite::get_library_stats(&conn)
    };
    let mut db_disk_bytes = 0u64;
    if let Ok(m) = std::fs::metadata(data_dir.join("beatmaps.db")) {
        db_disk_bytes += m.len();
    }
    if let Ok(m) = std::fs::metadata(data_dir.join("beatmaps.db-wal")) {
        db_disk_bytes += m.len();
    }
    match stats_res {
        Ok(lib_stats) => {
            let _ = writeln!(
                out,
                "Beatmapsets / Beatmaps: {} / {}",
                lib_stats.total_beatmapsets, lib_stats.total_beatmaps
            );
            let _ = writeln!(
                out,
                "Collections / Skins / Scores / Replays: {} / {} / {} / {}",
                lib_stats.total_collections,
                lib_stats.total_skins,
                lib_stats.total_scores,
                lib_stats.total_replays
            );
            let _ = writeln!(out, "Database Disk Size: {db_disk_bytes} bytes");
            let _ = writeln!(
                out,
                "Last Sync Time: {}",
                lib_stats.last_sync_time.as_deref().unwrap_or("Never")
            );
        }
        Err(e) => {
            let _ = writeln!(out, "Failed to query SQLite stats: {e}");
        }
    }
}

fn append_queue_and_logs_section(
    out: &mut String,
    queue_items: &[bb_core::models::download::QueueItem],
    log_summary: &bb_fs::logger::RecentLogsSummary,
) {
    let _ = writeln!(out, "\n[Download Queue]");
    let downloading = queue_items
        .iter()
        .filter(|i| i.status == DownloadStatus::Downloading)
        .count();
    let queued = queue_items
        .iter()
        .filter(|i| i.status == DownloadStatus::Queued)
        .count();
    let paused = queue_items
        .iter()
        .filter(|i| i.status == DownloadStatus::Paused)
        .count();
    let completed = queue_items
        .iter()
        .filter(|i| i.status == DownloadStatus::Completed)
        .count();
    let failed = queue_items
        .iter()
        .filter(|i| i.status == DownloadStatus::Failed)
        .count();
    let _ = writeln!(
        out,
        "Total: {} (downloading = {downloading}, queued = {queued}, paused = {paused}, completed = {completed}, failed = {failed})",
        queue_items.len()
    );

    let _ = writeln!(out, "\n[Recent Warnings & Errors]");
    if log_summary.recent_errors.is_empty() {
        let _ = writeln!(out, "(none)");
    } else {
        for line in &log_summary.recent_errors {
            let _ = writeln!(out, "{line}");
        }
    }

    let _ = writeln!(out, "\n[Recent Log Tail]");
    if log_summary.tail_lines.is_empty() {
        let _ = writeln!(out, "(no log entries found)");
    } else {
        for line in &log_summary.tail_lines {
            let _ = writeln!(out, "{line}");
        }
    }
}
