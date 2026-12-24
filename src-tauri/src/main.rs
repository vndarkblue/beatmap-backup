#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Inviolable Red Line 1: Portable path detection and directory initialization MUST execute on Line 1 of main().
    let app_paths = bb_fs::portable::resolve_app_data_dir(None, None);
    if let Err(e) = app_paths.ensure_directories_exist() {
        eprintln!("Failed to initialize app directories: {e}");
        std::process::exit(1);
    }

    let _guard = bb_fs::logger::init_file_logger(
        &app_paths.logs_dir,
        "beatmap-backup",
        cfg!(debug_assertions),
    )
    .ok();

    if let Err(e) = beatmap_backup_tauri::run(app_paths) {
        tracing::error!("Application terminated with error: {e}");
        std::process::exit(1);
    }
}
