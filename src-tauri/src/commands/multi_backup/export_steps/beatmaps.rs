use super::MultiBackupContext;
use crate::commands::backup::{
    append_collection_where_clause, append_source_where_clause, mode_str_to_u8,
};
use crate::error::IntoIpcError;
use crate::events::MultiBackupProgressPayload;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    normalize_manifest_set_id, BackupObjectKind, BackupSkippedItem, BbakBeatmapItem, BbakSetItemV3,
    ClientSourceType,
};
use bb_fs::packaging::package_beatmap_osz;
use bb_fs::BundleAssetCategory;
use bb_osu_db::lazer_export::{
    export_lazer_beatmapset_osz_to_path, format_beatmapset_osz_filename,
};
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, LazerBeatmapSet, SidecarRealmReader};
use bb_osu_db::LazerDatabaseReader;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn is_symlink_or_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
            return true;
        }
    }
    false
}

struct BackupSetRow {
    id: i64,
    title: String,
    artist: String,
    creator: String,
    folder_name: String,
    lazer_uuid: Option<String>,
    data_source: String,
}

fn enrich_missing_selected_sets_from_queue(ctx: &mut MultiBackupContext<'_>) {
    let Some(ref requested_ids) = ctx.request.selected_set_ids else {
        return;
    };
    let found_ids: HashSet<i32> = ctx.manifest_sets.iter().map(|s| s.id).collect();
    for &req_id in requested_ids {
        if req_id <= 0 {
            continue;
        }
        let Ok(id_i32) = i32::try_from(req_id) else {
            continue;
        };
        if id_i32 > 0 && !found_ids.contains(&id_i32) {
            let q_item = ctx.queue_items.iter().find(|q| q.beatmapset_id == req_id);
            ctx.manifest_sets.push(BbakSetItemV3 {
                id: id_i32,
                artist: q_item.map_or_else(String::new, |q| q.artist.clone()),
                title: q_item.map_or_else(String::new, |q| q.title.clone()),
                creator: q_item.map_or_else(String::new, |q| q.creator.clone()),
                folder_name: None,
                bundled_osz_file: None,
                beatmaps: Vec::new(),
            });
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(in crate::commands::multi_backup) fn export_beatmaps_step(
    ctx: &mut MultiBackupContext<'_>,
) -> Result<(), IpcError> {
    let mut bm_where = Vec::new();
    let mut bm_params: Vec<rusqlite::types::Value> = Vec::new();

    let (stable_opt, lazer_opt) = match ctx.request.source_client {
        ClientSourceType::Stable => (Some(true), Some(false)),
        ClientSourceType::Lazer => (Some(false), Some(true)),
        ClientSourceType::Hybrid => (Some(true), Some(true)),
    };

    let mut query_sets = append_source_where_clause(stable_opt, lazer_opt, &mut bm_where);

    if let Some(ref ids) = ctx.request.selected_set_ids {
        if ids.is_empty() {
            query_sets = false;
        } else {
            let placeholders = vec!["?"; ids.len()].join(", ");
            bm_where.push(format!("s.id IN ({placeholders})"));
            for id in ids {
                bm_params.push(rusqlite::types::Value::Integer(*id));
            }
        }
    }

    if ctx.request.filter_beatmaps_by_collections {
        if let Some(ref keys) = ctx.request.selected_collection_keys {
            if !append_collection_where_clause(keys, &mut bm_where, &mut bm_params) {
                query_sets = false;
            }
        }
    }

    let package_osz = (ctx.request.backup_local_beatmaps || ctx.request.package_all_beatmaps)
        && ctx.partial_root.is_some();

    let stable_songs_root = ctx
        .settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|dir| bb_fs::resolve_case_insensitive_child(Path::new(dir), "Songs").ok());

    let (lazer_resolved_dir, lazer_sets_by_uuid): (
        Option<PathBuf>,
        Option<Arc<HashMap<String, LazerBeatmapSet>>>,
    ) = if package_osz
        && (ctx.request.source_client == ClientSourceType::Lazer
            || ctx.request.source_client == ClientSourceType::Hybrid)
    {
        if let Some(ref dir) = ctx.settings.osu_lazer_dir {
            let resolved = ctx
                .lazer_cache
                .resolved_dir
                .clone()
                .unwrap_or_else(|| resolve_lazer_storage_dir(Path::new(dir)));
            let sets_arc = if let Some(cached) = ctx.lazer_cache.beatmap_sets.as_ref() {
                Arc::clone(cached)
            } else {
                let sets = if let Some(reader) = ctx.lazer_reader_override {
                    reader.read_beatmapsets().map_err(|e| e.into_ipc_error())?
                } else {
                    let realm_path =
                        bb_fs::resolve_case_insensitive_child(&resolved, "client.realm")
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
                    let sidecar = SidecarRealmReader::new(&realm_path);
                    sidecar.read_beatmapsets().map_err(|e| e.into_ipc_error())?
                };
                let map = Arc::new(sets.into_iter().map(|s| (s.id.clone(), s)).collect());
                ctx.lazer_cache.resolved_dir = Some(resolved.clone());
                ctx.lazer_cache.beatmap_sets = Some(Arc::clone(&map));
                map
            };
            (Some(resolved), Some(sets_arc))
        } else if ctx.request.source_client == ClientSourceType::Lazer {
            return Err(IpcError::new(
                ErrorCode::FileNotFound,
                "osu!lazer directory is not configured".to_string(),
            ));
        } else {
            (None, None)
        }
    } else {
        (None, None)
    };

    if query_sets {
        let where_sql = if bm_where.is_empty() {
            String::new()
        } else {
            format!("WHERE {}", bm_where.join(" AND "))
        };
        let sql = format!(
            "SELECT s.id, s.title, s.artist, s.creator, s.folder_name, s.lazer_uuid, s.data_source FROM beatmapsets s {where_sql} ORDER BY s.id ASC"
        );

        let set_rows: Vec<BackupSetRow> = {
            let mut stmt = ctx
                .conn
                .prepare(&sql)
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bm_params.iter()), |r| {
                    Ok(BackupSetRow {
                        id: r.get(0)?,
                        title: r.get(1)?,
                        artist: r.get(2)?,
                        creator: r.get(3)?,
                        folder_name: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        lazer_uuid: r.get::<_, Option<String>>(5)?,
                        data_source: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                    })
                })
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            let mut collected = Vec::new();
            for row_res in rows {
                collected.push(
                    row_res.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?,
                );
            }
            collected
        };

        let mut beatmaps_by_set: HashMap<i64, Vec<BbakBeatmapItem>> = HashMap::new();
        if !set_rows.is_empty() {
            let bm_sql = format!(
                "SELECT b.beatmapset_id, b.md5, b.version, b.mode, b.id, b.stars \
                 FROM beatmaps b \
                 JOIN beatmapsets s ON s.id = b.beatmapset_id \
                 {where_sql} \
                 ORDER BY b.beatmapset_id ASC, b.stars ASC"
            );
            let mut bm_stmt = ctx
                .conn
                .prepare(&bm_sql)
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            let bm_rows = bm_stmt
                .query_map(rusqlite::params_from_iter(bm_params.iter()), |r| {
                    let set_id: i64 = r.get(0)?;
                    let md5: String = r.get(1)?;
                    let version: String = r.get(2)?;
                    let mode_str: String = r.get(3)?;
                    let bm_id: i64 = r.get(4)?;
                    let stars: f64 = r.get(5)?;
                    Ok((
                        set_id,
                        BbakBeatmapItem {
                            md5,
                            diff_name: version,
                            mode: mode_str_to_u8(&mode_str),
                            online_id: i32::try_from(bm_id).unwrap_or(0),
                            star_rating: stars,
                        },
                    ))
                })
                .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            for row_res in bm_rows {
                let (set_id, item) =
                    row_res.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
                beatmaps_by_set.entry(set_id).or_default().push(item);
            }
        }

        let total_sets = set_rows.len();
        for (idx, row) in set_rows.into_iter().enumerate() {
            ctx.check_cancelled()?;

            let id = row.id;
            let title = row.title;
            let artist = row.artist;
            let creator = row.creator;
            let folder_name = row.folder_name;
            let lazer_uuid = row.lazer_uuid;
            let data_source = row.data_source;

            let beatmaps = beatmaps_by_set.remove(&id).unwrap_or_default();

            let is_offline_beatmap = id <= 0 || beatmaps.iter().any(|b| b.online_id <= 0);
            let should_package_set =
                package_osz && (ctx.request.package_all_beatmaps || is_offline_beatmap);
            let mut bundled_osz_file = None;

            if should_package_set {
                let Some(partial_root) = ctx.partial_root else {
                    continue;
                };
                let is_stable_source = data_source == "osu_db" || data_source == "local_scan";
                let item_source = if is_stable_source {
                    ClientSourceType::Stable
                } else {
                    ClientSourceType::Lazer
                };

                let raw_name = format_beatmapset_osz_filename(
                    item_source,
                    id,
                    lazer_uuid.as_deref(),
                    &artist,
                    &title,
                );
                let mut exported_local = false;
                let mut skip_reason: Option<String> = None;

                if is_stable_source && !folder_name.is_empty() {
                    if let Some(ref songs_root) = stable_songs_root {
                        match bb_fs::resolve_case_insensitive_child(songs_root, &folder_name) {
                            Ok(src_folder) => match std::fs::symlink_metadata(&src_folder) {
                                Ok(meta) if is_symlink_or_reparse(&meta) => {
                                    skip_reason = Some(format!(
                                        "Beatmap folder rejected (symlink/reparse): {}",
                                        src_folder.display()
                                    ));
                                }
                                Ok(meta) if meta.is_dir() => {
                                    let (osz_dest, manifest_rel) = ctx
                                        .allocator
                                        .allocate(
                                            partial_root,
                                            BundleAssetCategory::Beatmaps,
                                            ClientSourceType::Stable,
                                            &raw_name,
                                        )
                                        .map_err(|e| e.into_ipc_error())?;
                                    match package_beatmap_osz(&src_folder, &osz_dest) {
                                        Ok(()) => {
                                            let meta = osz_dest.metadata().map_err(|e| {
                                                IpcError::new(ErrorCode::IoError, e.to_string())
                                            })?;
                                            ctx.total_archive_bytes += meta.len();
                                            ctx.packaged_set_paths.insert(
                                                (ClientSourceType::Stable, id),
                                                manifest_rel.clone(),
                                            );
                                            bundled_osz_file = Some(manifest_rel);
                                            exported_local = true;
                                        }
                                        Err(err @ bb_fs::FsError::DestinationIo { .. }) => {
                                            return Err(err.into_ipc_error());
                                        }
                                        Err(err) => {
                                            skip_reason =
                                                Some(format!("Failed to package .osz: {err}"));
                                        }
                                    }
                                }
                                _ => {
                                    skip_reason = Some(format!(
                                        "Beatmap folder not found on disk: {}",
                                        src_folder.display()
                                    ));
                                }
                            },
                            Err(err) => {
                                skip_reason = Some(format!(
                                    "Unsafe beatmap folder path '{folder_name}': {err}"
                                ));
                            }
                        }
                    } else if ctx.settings.osu_stable_dir.is_none() {
                        skip_reason = Some("osu!stable directory is not configured".to_string());
                    } else {
                        skip_reason = Some("osu!stable Songs directory not found".to_string());
                    }
                } else if is_stable_source {
                    skip_reason =
                        Some("Missing folder name metadata for local beatmapset".to_string());
                }

                if !exported_local {
                    if let (Some(uuid), Some(ref lazer_root), Some(lazer_sets)) = (
                        lazer_uuid.as_deref(),
                        lazer_resolved_dir.as_ref(),
                        lazer_sets_by_uuid.as_ref(),
                    ) {
                        if let Some(lset) = lazer_sets.get(uuid) {
                            let (osz_dest, manifest_rel) = ctx
                                .allocator
                                .allocate(
                                    partial_root,
                                    BundleAssetCategory::Beatmaps,
                                    ClientSourceType::Lazer,
                                    &raw_name,
                                )
                                .map_err(|e| e.into_ipc_error())?;
                            match export_lazer_beatmapset_osz_to_path(lazer_root, lset, &osz_dest) {
                                Ok(written_path) => {
                                    let meta = written_path.metadata().map_err(|e| {
                                        IpcError::new(ErrorCode::IoError, e.to_string())
                                    })?;
                                    ctx.total_archive_bytes += meta.len();
                                    ctx.packaged_set_paths.insert(
                                        (ClientSourceType::Lazer, id),
                                        manifest_rel.clone(),
                                    );
                                    bundled_osz_file = Some(manifest_rel);
                                    exported_local = true;
                                    skip_reason = None;
                                }
                                Err(err @ bb_osu_db::OsuDbError::DestinationIo { .. }) => {
                                    return Err(err.into_ipc_error());
                                }
                                Err(err) => {
                                    skip_reason =
                                        Some(format!("Failed to export Lazer .osz: {err}"));
                                }
                            }
                        } else if skip_reason.is_none() {
                            skip_reason = Some(format!("Lazer beatmapset UUID not found: {uuid}"));
                        }
                    }
                }

                if !exported_local {
                    let display_name = format!("{artist} - {title}");
                    ctx.warnings.push(BackupSkippedItem {
                        kind: BackupObjectKind::BeatmapSet,
                        source: item_source,
                        display_name: if display_name.trim() == "-" {
                            format!("BeatmapSet #{id}")
                        } else {
                            display_name
                        },
                        reason: skip_reason
                            .unwrap_or_else(|| "Beatmap assets not found on disk".to_string()),
                    });
                }
            }

            let should_include_in_manifest =
                bundled_osz_file.is_some() || (ctx.request.backup_online_ids && id > 0);

            if should_include_in_manifest {
                ctx.total_beatmaps += beatmaps.len();
                ctx.manifest_sets.push(BbakSetItemV3 {
                    id: normalize_manifest_set_id(id),
                    artist,
                    title,
                    creator,
                    folder_name: if folder_name.is_empty() {
                        None
                    } else {
                        Some(folder_name)
                    },
                    bundled_osz_file,
                    beatmaps,
                });
            }

            if idx % 10 == 0 || idx + 1 == total_sets {
                ctx.emit_progress_and_check_cancel(MultiBackupProgressPayload {
                    stage: "beatmaps".to_string(),
                    current: idx + 1,
                    total: total_sets,
                    item_name: format!("BeatmapSet {}/{}", idx + 1, total_sets),
                    bytes_written: ctx.total_archive_bytes,
                })?;
            }
        }
    }

    if ctx.request.backup_online_ids {
        enrich_missing_selected_sets_from_queue(ctx);
        if ctx.request.filter_beatmaps_by_collections && !ctx.request.include_collections {
            super::collections::append_collection_set_ids(ctx)?;
        }
    }

    Ok(())
}
