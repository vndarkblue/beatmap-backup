use crate::commands::{
    backup, collection, database, download, multi_backup, restore, settings, system,
};
use crate::events::{
    DownloadProgressEvent, DownloadQueueCompletedEvent, DownloadStatusEvent, ExportProgressEvent,
    InspectProgressEvent, MultiBackupProgressEvent, OsuDirectDownloadEvent,
    ReplayResolutionProgressEvent, RestoreProgressEvent, SyncProgressEvent,
};

/// Constructs the type-safe IPC builder registering all Tauri commands and event channels.
#[must_use]
pub fn create_ipc_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .dangerously_cast_bigints_to_number()
        .commands(tauri_specta::collect_commands![
            // Database commands
            database::sync_osu_db,
            database::sync_lazer_db,
            database::scan_local_songs,
            database::filter_beatmaps,
            database::filter_beatmapsets,
            database::get_filtered_beatmapset_ids,
            database::get_library_stats,
            database::clear_database,
            // Download commands
            download::enqueue_downloads,
            download::pause_download,
            download::resume_download,
            download::cancel_download,
            download::pause_all_downloads,
            download::resume_all_downloads,
            download::retry_failed_downloads,
            download::clear_finished_downloads,
            download::clear_all_downloads,
            download::get_download_queue,
            download::get_download_engine_state,
            download::handle_download_recovery,
            download::check_mirrors_status,
            // Collection commands
            collection::get_collections,
            collection::save_stable_collections,
            collection::sync_missing_collection_maps,
            // Backup commands
            backup::inspect_bbak,
            backup::estimate_backup,
            // Multi-backup commands
            multi_backup::get_cached_skins,
            multi_backup::scan_skins,
            multi_backup::scan_scores,
            multi_backup::preview_score_backup_scope,
            multi_backup::run_unified_backup,
            multi_backup::cancel_multi_backup,
            // Restore commands
            restore::inspect_restore_bundle,
            restore::execute_restore_stable,
            restore::stage_restore_lazer,
            restore::trigger_lazer_import,
            // Settings commands
            settings::get_settings,
            settings::update_settings,
            settings::reset_settings,
            settings::set_beatconnect_token,
            // System commands
            system::get_app_info,
            system::detect_osu_paths,
            system::check_osu_running,
            system::open_in_shell,
            system::select_directory,
            system::select_backup_file,
            system::select_save_backup_file,
            system::validate_osu_path,
            system::check_for_updates,
            system::report_renderer_error,
            system::get_diagnostic_info,
        ])
        .events(tauri_specta::collect_events![
            DownloadProgressEvent,
            DownloadStatusEvent,
            DownloadQueueCompletedEvent,
            SyncProgressEvent,
            ExportProgressEvent,
            OsuDirectDownloadEvent,
            MultiBackupProgressEvent,
            RestoreProgressEvent,
            ReplayResolutionProgressEvent,
            InspectProgressEvent,
        ])
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn export_bindings() {
        let builder = create_ipc_builder();
        let out_dir = Path::new("../src/bindings");
        std::fs::create_dir_all(out_dir).unwrap();
        builder
            .export(
                specta_typescript::Typescript::default(),
                out_dir.join("tauri.ts"),
            )
            .unwrap();
    }
}
