use super::export_steps::{
    export_beatmaps_step, export_collections_step, export_scores_and_replays_step,
    export_skins_step, LazerRunCache, MultiBackupContext,
};
use crate::commands::database::dirty_tracker::is_client_source_dirty;
use crate::commands::database::sync_lazer::sync_lazer_into_connection_with_data;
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
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, LazerData};
use bb_osu_db::LazerDatabaseReader;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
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
        let resolved_lazer = resolve_lazer_storage_dir(Path::new(lazer_dir));
        let realm_path = bb_fs::resolve_case_insensitive_child(&resolved_lazer, "client.realm")
            .map_err(|e| e.into_ipc_error())?;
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

fn seed_lazer_cache_from_data(
    lazer_cache: &mut LazerRunCache,
    resolved_lazer: std::path::PathBuf,
    lazer_data: LazerData,
) {
    lazer_cache.resolved_dir = Some(resolved_lazer);
    lazer_cache.beatmap_sets = Some(Arc::new(
        lazer_data
            .beatmap_sets
            .into_iter()
            .map(|s| (s.id.clone(), s))
            .collect(),
    ));
    lazer_cache.skins = Some(lazer_data.skins);
    lazer_cache.scores = Some(lazer_data.scores);
}

type LazerSyncFn<'a> = dyn FnMut(
        &mut rusqlite::Connection,
        &Path,
    ) -> Result<(bb_core::models::beatmap::SyncSummary, LazerData), IpcError>
    + 'a;

fn maybe_auto_sync_sources_inner(
    conn: &mut rusqlite::Connection,
    settings: &AppSettings,
    source_client: ClientSourceType,
    cancel_flag: &AtomicBool,
    lazer_cache: &mut LazerRunCache,
    lazer_sync_fn: &mut LazerSyncFn<'_>,
    on_progress: &mut dyn FnMut(MultiBackupProgressPayload),
) -> Result<Vec<ClientSourceType>, IpcError> {
    let mut synced = Vec::new();

    if source_client == ClientSourceType::Stable || source_client == ClientSourceType::Hybrid {
        if let Some(ref stable_dir) = settings.osu_stable_dir {
            let root = Path::new(stable_dir);
            let osu_db_exists =
                bb_fs::resolve_case_insensitive_child(root, "osu!.db").is_ok_and(|p| p.is_file());
            if osu_db_exists && is_client_source_dirty(conn, ClientSourceType::Stable, settings) {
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
            let resolved_lazer = resolve_lazer_storage_dir(root);
            let realm_exists =
                bb_fs::resolve_case_insensitive_child(&resolved_lazer, "client.realm")
                    .is_ok_and(|p| p.is_file());
            if realm_exists && is_client_source_dirty(conn, ClientSourceType::Lazer, settings) {
                check_cancelled(cancel_flag)?;
                on_progress(MultiBackupProgressPayload {
                    stage: "sync".to_string(),
                    current: 0,
                    total: 1,
                    item_name: "Syncing osu!lazer database".to_string(),
                    bytes_written: 0,
                });
                check_cancelled(cancel_flag)?;
                let (_summary, lazer_data) = lazer_sync_fn(conn, root)?;
                seed_lazer_cache_from_data(lazer_cache, resolved_lazer, lazer_data);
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

fn maybe_auto_sync_sources(
    conn: &mut rusqlite::Connection,
    settings: &AppSettings,
    source_client: ClientSourceType,
    cancel_flag: &AtomicBool,
    lazer_cache: &mut LazerRunCache,
    on_progress: &mut dyn FnMut(MultiBackupProgressPayload),
) -> Result<Vec<ClientSourceType>, IpcError> {
    maybe_auto_sync_sources_inner(
        conn,
        settings,
        source_client,
        cancel_flag,
        lazer_cache,
        &mut sync_lazer_into_connection_with_data,
        on_progress,
    )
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
    let mut lazer_cache = LazerRunCache::default();
    let auto_synced_sources = if lazer_reader_override.is_some() {
        Vec::new()
    } else {
        maybe_auto_sync_sources(
            conn,
            settings,
            request.source_client,
            cancel_flag,
            &mut lazer_cache,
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
                    lazer_cache,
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
                    lazer_cache,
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::commands::database::sync_lazer::sync_lazer_with_reader;
    use bb_core::status::BeatmapStatus;
    use bb_osu_db::lazer_realm::{
        LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerNamedFile, LazerScore, LazerSkin,
    };
    use bb_osu_db::OsuDbError;
    use bb_sqlite::init_database;

    struct StaticLazerReader(LazerData);
    impl LazerDatabaseReader for StaticLazerReader {
        fn read_all(&self) -> Result<LazerData, OsuDbError> {
            Ok(self.0.clone())
        }
        fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
            Ok(self.0.beatmap_sets.clone())
        }
        fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
            Ok(self.0.collections.clone())
        }
        fn read_beatmaps_by_md5s(&self, _: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
            Ok(Vec::new())
        }
        fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
            Ok(self.0.skins.clone())
        }
        fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
            Ok(self.0.scores.clone())
        }
    }

    #[test]
    fn f06_auto_sync_seeds_lazer_run_cache_for_downstream_steps() {
        let dir = tempfile::tempdir().unwrap();
        let lazer = dir.path().join("lazer");
        std::fs::create_dir_all(&lazer).unwrap();
        std::fs::write(lazer.join("CLIENT.REALM"), b"realm").unwrap();

        let data = LazerData {
            beatmap_sets: vec![LazerBeatmapSet {
                id: "uuid-cache-1".to_string(),
                online_id: -1,
                date_added: String::new(),
                date_submitted: None,
                date_ranked: None,
                status: -2,
                canonical_status: BeatmapStatus::Graveyard,
                status_label: "Graveyard",
                delete_pending: false,
                hash: "uuid-cache-1".to_string(),
                protected: false,
                files: vec![LazerNamedFile {
                    filename: "map.osu".to_string(),
                    file_hash: "111".to_string(),
                }],
                beatmaps: Vec::new(),
            }],
            collections: Vec::new(),
            skins: vec![LazerSkin {
                id: "skin-1".to_string(),
                name: "CachedSkin".to_string(),
                creator: "Mapper".to_string(),
                instantiation_info: String::new(),
                hash: "skin-hash".to_string(),
                protected: false,
                delete_pending: false,
                files: vec![LazerNamedFile {
                    filename: "skin.ini".to_string(),
                    file_hash: "222".to_string(),
                }],
            }],
            scores: vec![LazerScore {
                id: "score-1".to_string(),
                online_id: 0,
                legacy_online_id: 0,
                beatmap_md5: "abc".to_string(),
                beatmap_online_id: 0,
                beatmap_set_id: 0,
                beatmap_set_uuid: "uuid-cache-1".to_string(),
                beatmap_hash: String::new(),
                ruleset_id: 0,
                ruleset_short_name: "osu".to_string(),
                user_name: "p".to_string(),
                user_online_id: 0,
                total_score: 100,
                max_combo: 10,
                accuracy: 1.0,
                rank: "X".to_string(),
                rank_int: 0,
                date: "2026-01-01T00:00:00Z".to_string(),
                pp: None,
                mods_json: "[]".to_string(),
                hash: "h".to_string(),
                delete_pending: false,
                files: Vec::new(),
            }],
        };

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();
        let settings = AppSettings {
            osu_lazer_dir: Some(lazer.to_string_lossy().into_owned()),
            ..Default::default()
        };

        let mut cache = LazerRunCache::default();
        let cancel = AtomicBool::new(false);
        let reader = StaticLazerReader(data.clone());
        let mut sync_calls = 0usize;
        let synced = maybe_auto_sync_sources_inner(
            &mut conn,
            &settings,
            ClientSourceType::Lazer,
            &cancel,
            &mut cache,
            &mut |c, p| {
                sync_calls += 1;
                let summary = sync_lazer_with_reader(c, p, &reader)?;
                Ok((summary, data.clone()))
            },
            &mut |_| {},
        )
        .unwrap();

        assert_eq!(sync_calls, 1);
        assert_eq!(synced, vec![ClientSourceType::Lazer]);
        assert!(cache.resolved_dir.is_some());
        assert!(cache
            .beatmap_sets
            .as_ref()
            .is_some_and(|m| m.contains_key("uuid-cache-1")));
        assert_eq!(cache.skins.as_ref().map(Vec::len), Some(1));
        assert_eq!(cache.scores.as_ref().map(Vec::len), Some(1));
    }
}
