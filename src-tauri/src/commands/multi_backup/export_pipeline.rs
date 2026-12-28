use super::export_steps::{
    export_beatmaps_step, export_collections_step, export_scores_and_replays_step,
    export_skins_step, MultiBackupContext,
};
use crate::commands::database::dirty_tracker::is_client_source_dirty;
use crate::commands::database::sync_lazer::sync_lazer_into_connection;
use crate::commands::database::sync_stable::sync_stable_into_connection;
use crate::error::IntoIpcError;
use crate::events::{MultiBackupProgressEvent, MultiBackupProgressPayload};
use crate::state::AppState;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    BackupOutputTarget, BackupSummaryMetadata, BbakManifestV3, ClientSourceType,
    UnifiedBackupRequest, UnifiedBackupResult,
};
use bb_core::models::download::QueueItem;
use bb_core::models::settings::AppSettings;
use bb_fs::atomic::atomic_write_file;
use bb_fs::process::ensure_osu_client_not_running;
use bb_fs::{BundlePathAllocator, StagingBundleGuard};
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use bb_osu_db::LazerDatabaseReader;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::State;
use tauri_specta::Event;

#[tauri::command]
#[specta::specta]
pub fn cancel_multi_backup(state: State<'_, AppState>) {
    tracing::info!("cancel_multi_backup called: setting cancel flag to true");
    state.cancel_export_flag.store(true, Ordering::SeqCst);
}

/// Process guard callback signature injected into `execute_unified_backup` (`FR-04`).
pub type ProcessGuardFn =
    dyn Fn(ClientSourceType, Option<&Path>, Option<&Path>) -> Result<(), bb_fs::FsError>;

fn check_cancelled(cancel_flag: &AtomicBool) -> Result<(), IpcError> {
    if cancel_flag.load(Ordering::SeqCst) {
        return Err(IpcError::new(
            ErrorCode::Cancelled,
            "Backup cancelled by user".to_string(),
        ));
    }
    Ok(())
}

fn validate_required_sources(
    settings: &AppSettings,
    source_client: ClientSourceType,
) -> Result<(), IpcError> {
    if source_client == ClientSourceType::Lazer {
        let Some(ref lazer_dir) = settings.osu_lazer_dir else {
            return Err(IpcError::new(
                ErrorCode::FileNotFound,
                "osu!lazer directory is not configured".to_string(),
            ));
        };
        let realm_path = resolve_lazer_storage_dir(Path::new(lazer_dir)).join("client.realm");
        if !realm_path.is_file() {
            return Err(IpcError::new(
                ErrorCode::FileNotFound,
                format!(
                    "osu!lazer client.realm not found at {}",
                    realm_path.display()
                ),
            ));
        }
    }
    Ok(())
}

fn maybe_auto_sync_sources(
    conn: &mut rusqlite::Connection,
    settings: &AppSettings,
    source_client: ClientSourceType,
    cancel_flag: &AtomicBool,
    on_progress: &mut dyn FnMut(MultiBackupProgressPayload),
) -> Result<Vec<ClientSourceType>, IpcError> {
    let mut synced = Vec::new();

    if source_client == ClientSourceType::Stable || source_client == ClientSourceType::Hybrid {
        if let Some(ref stable_dir) = settings.osu_stable_dir {
            let root = Path::new(stable_dir);
            if root.join("osu!.db").is_file()
                && is_client_source_dirty(conn, ClientSourceType::Stable, settings)
            {
                check_cancelled(cancel_flag)?;
                on_progress(MultiBackupProgressPayload {
                    stage: "sync".to_string(),
                    current: 0,
                    total: 1,
                    item_name: "Syncing osu!stable database".to_string(),
                    bytes_written: 0,
                });
                check_cancelled(cancel_flag)?;
                sync_stable_into_connection(conn, root)?;
                synced.push(ClientSourceType::Stable);
                on_progress(MultiBackupProgressPayload {
                    stage: "sync".to_string(),
                    current: 1,
                    total: 1,
                    item_name: "Synced osu!stable database".to_string(),
                    bytes_written: 0,
                });
                check_cancelled(cancel_flag)?;
            }
        }
    }

    if source_client == ClientSourceType::Lazer || source_client == ClientSourceType::Hybrid {
        if let Some(ref lazer_dir) = settings.osu_lazer_dir {
            let root = Path::new(lazer_dir);
            let realm = resolve_lazer_storage_dir(root).join("client.realm");
            if realm.is_file() && is_client_source_dirty(conn, ClientSourceType::Lazer, settings) {
                check_cancelled(cancel_flag)?;
                on_progress(MultiBackupProgressPayload {
                    stage: "sync".to_string(),
                    current: 0,
                    total: 1,
                    item_name: "Syncing osu!lazer database".to_string(),
                    bytes_written: 0,
                });
                check_cancelled(cancel_flag)?;
                sync_lazer_into_connection(conn, root)?;
                synced.push(ClientSourceType::Lazer);
                on_progress(MultiBackupProgressPayload {
                    stage: "sync".to_string(),
                    current: 1,
                    total: 1,
                    item_name: "Synced osu!lazer database".to_string(),
                    bytes_written: 0,
                });
                check_cancelled(cancel_flag)?;
            }
        }
    }

    Ok(synced)
}

fn build_manifest_and_summary(
    request: &UnifiedBackupRequest,
    ctx: &MultiBackupContext<'_>,
    output_path: String,
) -> (BackupSummaryMetadata, BbakManifestV3) {
    let summary = BackupSummaryMetadata {
        total_beatmapsets: ctx.manifest_sets.len(),
        total_beatmaps: ctx.total_beatmaps,
        total_collections: ctx.manifest_collections.len(),
        total_skins: ctx.manifest_skins.len(),
        total_scores: ctx.manifest_scores.len(),
        total_replays: ctx
            .manifest_scores
            .iter()
            .filter(|s| s.bundled_osr_file.is_some())
            .count(),
        total_archive_bytes: ctx.total_archive_bytes,
        output_path,
    };

    let manifest = BbakManifestV3 {
        format_version: 3,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: chrono::Utc::now().to_rfc3339(),
        source_client: request.source_client,
        metadata: summary.clone(),
        sets: ctx.manifest_sets.clone(),
        collections: ctx.manifest_collections.clone(),
        skins: ctx.manifest_skins.clone(),
        scores: ctx.manifest_scores.clone(),
        pinned_dependencies: ctx.pinned_dependencies.clone(),
    };

    (summary, manifest)
}

fn write_manifest_atomic(path: &Path, manifest: &BbakManifestV3) -> Result<(), IpcError> {
    let manifest_bytes = serde_json::to_vec_pretty(manifest)
        .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?;
    atomic_write_file(path, &manifest_bytes).map_err(|e| e.into_ipc_error())
}

/// Core window-independent unified transactional backup pipeline (`FR-01` → `FR-06`).
///
/// # Errors
/// Returns `IpcError` on Tier-1 fatal errors (`OsuProcessRunning`, cancellation, I/O or DB failures).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn execute_unified_backup(
    conn: &mut rusqlite::Connection,
    settings: &AppSettings,
    request: &UnifiedBackupRequest,
    queue_items: &[QueueItem],
    cancel_flag: &AtomicBool,
    process_guard_fn: &ProcessGuardFn,
    on_progress: &mut dyn FnMut(MultiBackupProgressPayload),
) -> Result<UnifiedBackupResult, IpcError> {
    execute_unified_backup_with_lazer_reader(
        conn,
        settings,
        request,
        queue_items,
        cancel_flag,
        process_guard_fn,
        None,
        on_progress,
    )
}

/// Same as [`execute_unified_backup`], allowing tests to inject a mock [`LazerDatabaseReader`]
/// instead of spawning the external `.NET` sidecar (`client.realm` reader seam).
///
/// # Errors
/// Returns `IpcError` on Tier-1 fatal errors (`OsuProcessRunning`, cancellation, I/O or DB failures).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn execute_unified_backup_with_lazer_reader(
    conn: &mut rusqlite::Connection,
    settings: &AppSettings,
    request: &UnifiedBackupRequest,
    queue_items: &[QueueItem],
    cancel_flag: &AtomicBool,
    process_guard_fn: &ProcessGuardFn,
    lazer_reader_override: Option<&dyn LazerDatabaseReader>,
    on_progress: &mut dyn FnMut(MultiBackupProgressPayload),
) -> Result<UnifiedBackupResult, IpcError> {
    // 1. Pre-flight cancellation check
    check_cancelled(cancel_flag)?;

    // 2. Mandatory process locking guard (Red Line #4, FR-04)
    let stable_dir = settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    let lazer_dir = settings
        .osu_lazer_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    process_guard_fn(request.source_client, stable_dir, lazer_dir)
        .map_err(|e| e.into_ipc_error())?;

    // 3. Tier-1 fatal source check before mutating disk (FR-06)
    if lazer_reader_override.is_none() {
        validate_required_sources(settings, request.source_client)?;
    }

    // 4. Dirty check & automatic pre-backup SQLite refresh (FR-05)
    let auto_synced_sources = if lazer_reader_override.is_some() {
        Vec::new()
    } else {
        maybe_auto_sync_sources(
            conn,
            settings,
            request.source_client,
            cancel_flag,
            on_progress,
        )?
    };

    let mut allocator = BundlePathAllocator::new();

    match &request.target {
        BackupOutputTarget::SingleManifestFile { file_path } => {
            check_cancelled(cancel_flag)?;
            let target_file = Path::new(file_path);

            let (summary, manifest, warnings) = {
                let mut ctx = MultiBackupContext {
                    conn,
                    settings,
                    request,
                    partial_root: None,
                    allocator: &mut allocator,
                    queue_items,
                    cancel_flag,
                    on_progress,
                    lazer_reader_override,
                    process_guard_fn,
                    warnings: Vec::new(),
                    total_archive_bytes: 0,
                    manifest_sets: Vec::new(),
                    total_beatmaps: 0,
                    manifest_skins: Vec::new(),
                    manifest_scores: Vec::new(),
                    manifest_collections: Vec::new(),
                    pinned_dependencies: Vec::new(),
                    packaged_set_paths: HashMap::new(),
                };

                if request.include_beatmaps {
                    export_beatmaps_step(&mut ctx)?;
                }
                if request.include_collections {
                    export_collections_step(&mut ctx)?;
                }
                ctx.check_cancelled()?;

                let (summary, manifest) =
                    build_manifest_and_summary(request, &ctx, file_path.clone());
                write_manifest_atomic(target_file, &manifest)?;
                (summary, manifest, ctx.warnings)
            };

            let _ = manifest;
            on_progress(MultiBackupProgressPayload {
                stage: "done".to_string(),
                current: 1,
                total: 1,
                item_name: "Complete".to_string(),
                bytes_written: summary.total_archive_bytes,
            });

            Ok(UnifiedBackupResult {
                summary,
                warnings,
                auto_synced_sources,
            })
        }
        BackupOutputTarget::DirectoryBundle { parent_directory } => {
            let parent_dir = Path::new(parent_directory);
            if !parent_dir.is_dir() {
                return Err(IpcError::new(
                    ErrorCode::FileNotFound,
                    format!("Target export directory not found: {parent_directory}"),
                ));
            }

            let timestamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
            let guard = StagingBundleGuard::create(parent_dir, &timestamp)
                .map_err(|e| e.into_ipc_error())?;
            let partial_root = guard.partial_root().to_path_buf();
            let expected_final_str = guard.expected_final_dir().to_string_lossy().to_string();

            let (mut summary, mut manifest, warnings, total_bytes) = {
                let mut ctx = MultiBackupContext {
                    conn,
                    settings,
                    request,
                    partial_root: Some(&partial_root),
                    allocator: &mut allocator,
                    queue_items,
                    cancel_flag,
                    on_progress,
                    lazer_reader_override,
                    process_guard_fn,
                    warnings: Vec::new(),
                    total_archive_bytes: 0,
                    manifest_sets: Vec::new(),
                    total_beatmaps: 0,
                    manifest_skins: Vec::new(),
                    manifest_scores: Vec::new(),
                    manifest_collections: Vec::new(),
                    pinned_dependencies: Vec::new(),
                    packaged_set_paths: HashMap::new(),
                };

                // Emit initial stage after `.partial` exists on disk so mid-flight cancels can abort cleanly.
                ctx.emit_progress_and_check_cancel(MultiBackupProgressPayload {
                    stage: "prepare".to_string(),
                    current: 0,
                    total: 1,
                    item_name: "Preparing backup bundle".to_string(),
                    bytes_written: 0,
                })?;

                if request.include_beatmaps {
                    export_beatmaps_step(&mut ctx)?;
                }

                if let Some(ref skin_ids) = request.selected_skin_ids {
                    if !skin_ids.is_empty() {
                        export_skins_step(&mut ctx, skin_ids)?;
                    }
                }

                if request.backup_selected_map_replays {
                    export_scores_and_replays_step(&mut ctx)?;
                }

                if request.include_collections {
                    export_collections_step(&mut ctx)?;
                }

                ctx.check_cancelled()?;

                let (summary, manifest) =
                    build_manifest_and_summary(request, &ctx, expected_final_str);
                write_manifest_atomic(&partial_root.join("manifest.bbak"), &manifest)?;
                ctx.check_cancelled()?;

                (summary, manifest, ctx.warnings, ctx.total_archive_bytes)
            };

            let committed_dir = guard.commit().map_err(|e| e.into_ipc_error())?;
            let committed_str = committed_dir.to_string_lossy().to_string();
            if summary.output_path != committed_str {
                summary.output_path.clone_from(&committed_str);
                manifest.metadata.output_path = committed_str;
                write_manifest_atomic(&committed_dir.join("manifest.bbak"), &manifest)?;
            }

            on_progress(MultiBackupProgressPayload {
                stage: "done".to_string(),
                current: 1,
                total: 1,
                item_name: "Complete".to_string(),
                bytes_written: total_bytes,
            });

            Ok(UnifiedBackupResult {
                summary,
                warnings,
                auto_synced_sources,
            })
        }
    }
}

#[tauri::command]
#[specta::specta]
pub async fn run_unified_backup(
    window: tauri::Window,
    state: State<'_, AppState>,
    request: UnifiedBackupRequest,
) -> Result<UnifiedBackupResult, IpcError> {
    let _lock = state.export_lock.try_lock().map_err(|_| {
        IpcError::new(
            ErrorCode::InternalError,
            "An export operation is already running.",
        )
    })?;

    let settings = state.settings.read().clone();
    let db_conn = state.db_conn.clone();
    let queue_items = state.downloader.get_queue();
    state.cancel_export_flag.store(false, Ordering::SeqCst);
    let cancel_flag = state.cancel_export_flag.clone();

    tokio::task::spawn_blocking(move || {
        let mut conn = db_conn.lock();
        let mut emit_progress = |payload: MultiBackupProgressPayload| {
            let _ = MultiBackupProgressEvent(payload).emit(&window);
        };
        execute_unified_backup(
            &mut conn,
            &settings,
            &request,
            &queue_items,
            &cancel_flag,
            &ensure_osu_client_not_running,
            &mut emit_progress,
        )
    })
    .await
    .map_err(|e| IpcError::new(ErrorCode::InternalError, e.to_string()))?
}
