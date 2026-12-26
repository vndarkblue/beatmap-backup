use bb_core::models::settings::AppSettings;
use bb_downloader::{DownloadQueueManager, OsuDirectClient};
use bb_fs::atomic::atomic_write_file;
use bb_fs::portable::AppPaths;
use parking_lot::{Mutex, RwLock};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// Global application state managed by Tauri runtime.
pub struct AppState {
    pub paths: AppPaths,
    pub settings: Arc<RwLock<AppSettings>>,
    pub db_conn: Arc<Mutex<rusqlite::Connection>>,
    pub downloader: Arc<DownloadQueueManager>,
    pub osu_direct: Arc<OsuDirectClient>,
    pub collection_sync_lock: Arc<tokio::sync::Mutex<()>>,
    pub sync_lock: Arc<tokio::sync::Mutex<()>>,
    pub export_lock: Arc<tokio::sync::Mutex<()>>,
    pub cancel_export_flag: Arc<AtomicBool>,
}

impl AppState {
    /// Persists current in-memory settings to `<data_dir>/settings.json` using `atomic_write_file`.
    ///
    /// # Errors
    /// Returns `std::io::Error` on serialization or atomic write failure.
    pub fn persist_settings(&self) -> Result<(), std::io::Error> {
        let settings_path = self.paths.data_dir.join("settings.json");
        let settings_guard = self.settings.read();
        let bytes = serde_json::to_vec_pretty(&*settings_guard).map_err(std::io::Error::other)?;
        drop(settings_guard);

        atomic_write_file(&settings_path, &bytes).map_err(std::io::Error::other)?;
        Ok(())
    }
}
