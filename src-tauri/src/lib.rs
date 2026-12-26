#![allow(
    clippy::missing_errors_doc,
    clippy::redundant_closure_for_method_calls,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::cast_lossless,
    clippy::doc_markdown,
    clippy::needless_pass_by_value
)]

pub mod commands;
pub mod error;
pub mod events;
pub mod ipc_builder;
pub mod state;

use bb_core::models::settings::AppSettings;
use bb_downloader::DownloadQueueManager;
use bb_fs::portable::AppPaths;
use events::{DownloadProgressEvent, DownloadQueueCompletedEvent, DownloadStatusEvent};
use ipc_builder::create_ipc_builder;
use keyring::Entry;
use parking_lot::{Mutex, RwLock};
use state::AppState;
use std::sync::Arc;
use tauri::Manager;
use tauri_specta::Event;
use tracing::info;

const KEYRING_SERVICE: &str = "osu-beatmap-backup";
const KEYRING_USER: &str = "beatconnect_api_key";

/// Core runner for the Tauri v2 application.
///
/// # Errors
/// Returns an error if SQLite initialization, queue manager creation, or Tauri runtime fails.
pub fn run(paths: AppPaths) -> Result<(), Box<dyn std::error::Error>> {
    info!(
        "Starting osu! Beatmap Backup (portable = {})",
        paths.is_portable
    );

    // Step 3: Load settings.json
    let settings_file = paths.data_dir.join("settings.json");
    let initial_settings = if settings_file.exists() {
        std::fs::read(&settings_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<AppSettings>(&bytes).ok())
            .unwrap_or_default()
    } else {
        AppSettings::default()
    };

    let beatconnect_token = Entry::new(KEYRING_SERVICE, KEYRING_USER)
        .ok()
        .and_then(|e| e.get_password().ok())
        .filter(|t| !t.trim().is_empty());

    // Step 4: Open SQLite database and run migrations
    let db_path = paths.data_dir.join("beatmaps.db");
    let db_conn = rusqlite::Connection::open(&db_path)?;
    bb_sqlite::init_database(&db_conn)?;

    // Step 5: Initialize DownloadQueueManager
    let default_dl_dir = paths.data_dir.join("Downloads");
    let dl_dir = initial_settings
        .download_directory
        .as_ref()
        .map_or(default_dl_dir, std::path::PathBuf::from);

    let queue_snapshot_path = paths.data_dir.join("download-queue.json");
    let enabled_mirrors: Vec<_> = initial_settings
        .mirrors
        .iter()
        .filter(|m| m.enabled)
        .map(|m| m.id)
        .collect();

    let downloader = DownloadQueueManager::new(
        dl_dir,
        Some(queue_snapshot_path),
        &enabled_mirrors,
        initial_settings.no_video_default,
    )?;

    downloader.set_max_parallel_downloads(initial_settings.max_parallel_downloads);
    downloader.set_wait_for_downloads_on_pause(initial_settings.wait_for_downloads_on_pause);

    if let Some(ref token) = beatconnect_token {
        downloader.set_beatconnect_token(Some(token.clone()));
    }

    // Step 6: Create AppState
    let app_state = AppState {
        paths,
        settings: Arc::new(RwLock::new(initial_settings)),
        db_conn: Arc::new(Mutex::new(db_conn)),
        downloader: Arc::new(downloader),
        osu_direct: Arc::new(bb_downloader::OsuDirectClient::new()),
        collection_sync_lock: Arc::new(tokio::sync::Mutex::new(())),
        sync_lock: Arc::new(tokio::sync::Mutex::new(())),
        export_lock: Arc::new(tokio::sync::Mutex::new(())),
        cancel_export_flag: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    };

    let ipc_builder = create_ipc_builder();

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(ipc_builder.invoke_handler())
        .setup(move |app| {
            ipc_builder.mount_events(app);

            let handle_for_status = app.handle().clone();
            let handle_for_progress = app.handle().clone();
            let handle_for_completed = app.handle().clone();
            let state = app.state::<AppState>();
            state.downloader.set_callbacks(
                Some(Arc::new(move |item| {
                    let _ = DownloadStatusEvent(item).emit(&handle_for_status);
                })),
                Some(Arc::new(move |progress| {
                    let _ = DownloadProgressEvent(progress).emit(&handle_for_progress);
                })),
            );
            state
                .downloader
                .set_on_queue_completed(Some(Arc::new(move |summary| {
                    let _ = DownloadQueueCompletedEvent(summary).emit(&handle_for_completed);
                })));

            #[cfg(debug_assertions)]
            {
                if let Some(window) = app.get_webview_window("main") {
                    window.open_devtools();
                }
            }

            Ok(())
        })
        .run(tauri::generate_context!())?;

    Ok(())
}
