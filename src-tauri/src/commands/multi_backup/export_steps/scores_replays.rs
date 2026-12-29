use super::MultiBackupContext;
use crate::commands::backup::{mode_str_to_u8, query_grouped_collections};
use crate::commands::multi_backup::scan_scores::{
    enrich_scores_from_beatmaps_table, format_replay_export_filename, lazer_scores_to_records,
    scan_stable_scores_from_disk,
};
use crate::error::IntoIpcError;
use crate::events::MultiBackupProgressPayload;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    normalize_manifest_set_id, BackupObjectKind, BackupSkippedItem, BbakBeatmapItem, BbakScoreItem,
    BbakSetItemV3, ClientSourceType, DependencyPinReason,
};
use bb_core::score_calc::{calculate_stable_accuracy, calculate_stable_rank, ticks_to_rfc3339};
use bb_fs::packaging::package_beatmap_osz;
use bb_fs::BundleAssetCategory;
use bb_osu_db::lazer_export::{
    export_lazer_beatmapset_osz_to_path, format_beatmapset_osz_filename,
};
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, SidecarRealmReader};
use bb_osu_db::LazerDatabaseReader;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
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

fn is_regular_non_symlink_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|meta| !is_symlink_or_reparse(&meta) && meta.is_file())
}

fn resolve_source_osr_path(
    row: &bb_sqlite::ReplayDependencyRow,
    osu_stable_dir: Option<&str>,
    osu_lazer_dir: Option<&str>,
    data_r: Option<&Path>,
) -> Option<PathBuf> {
    if !row.is_lazer_score {
        if let (Some(rel_p), Some(s_dir)) = (row.file_path.as_deref(), osu_stable_dir) {
            let s_root = Path::new(s_dir);
            if bb_fs::resolve_safe_child_path(s_root, rel_p).is_ok() {
                if let Ok(abs) = bb_fs::resolve_case_insensitive_child(s_root, rel_p) {
                    if is_regular_non_symlink_file(&abs) {
                        return Some(abs);
                    }
                }
            }
        }
        if let Some(r_dir) = data_r {
            let mut candidates = vec![format!("{}.osr", row.score_id)];
            if let Some((_, ticks_str)) = row.score_id.split_once('_') {
                if let Ok(ticks) = ticks_str.parse::<u64>() {
                    let file_time = ticks.saturating_sub(504_911_232_000_000_000);
                    candidates.push(format!("{}-{file_time}.osr", row.beatmap_md5));
                }
            }
            if !row.replay_hash.is_empty() {
                candidates.push(format!("{}.osr", row.replay_hash));
            }
            if row.online_score_id > 0 {
                candidates.push(format!("{}.osr", row.online_score_id));
            }
            for cand in candidates {
                if let Ok(abs) = bb_fs::resolve_case_insensitive_child(r_dir, &cand) {
                    if is_regular_non_symlink_file(&abs) {
                        return Some(abs);
                    }
                }
            }
        }
    } else if let (Some(l_dir), Some(hash)) = (osu_lazer_dir, row.file_path.as_deref()) {
        let resolved = resolve_lazer_storage_dir(Path::new(l_dir));
        if let Some(abs) = bb_osu_db::resolve_lazer_blob_path(&resolved, hash) {
            if is_regular_non_symlink_file(&abs) {
                return Some(abs);
            }
        }
    }
    None
}

fn build_standalone_replay_score_item(
    path: &Path,
    file_name: &str,
    manifest_rel: String,
) -> BbakScoreItem {
    if let Ok(hdr) = bb_osu_db::osr_replay::parse_osr_file(path) {
        let acc = calculate_stable_accuracy(
            hdr.play_mode,
            hdr.c300,
            hdr.c100,
            hdr.c50,
            hdr.geki,
            hdr.katu,
            hdr.miss,
            hdr.mods,
        );
        let rank = calculate_stable_rank(
            hdr.play_mode,
            acc,
            hdr.c300,
            hdr.c100,
            hdr.c50,
            hdr.geki,
            hdr.katu,
            hdr.miss,
            hdr.mods,
        )
        .to_string();
        let date_str = ticks_to_rfc3339(hdr.date_ticks);
        let hp_graph = (!hdr.hp_graph.is_empty()).then_some(hdr.hp_graph);
        let r_hash = hdr.replay_hash;
        BbakScoreItem {
            id: if r_hash.is_empty() {
                file_name.to_string()
            } else {
                r_hash.clone()
            },
            beatmap_md5: hdr.beatmap_md5,
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: hdr.play_mode,
            player_name: hdr.player_name,
            total_score: i64::from(hdr.total_score),
            max_combo: i32::from(hdr.max_combo),
            accuracy: acc,
            rank,
            date: date_str,
            date_ticks: hdr.date_ticks,
            mods: hdr.mods,
            mods_json: None,
            replay_hash: r_hash,
            bundled_osr_file: Some(manifest_rel),
            is_lazer_score: false,
            c300: hdr.c300,
            c100: hdr.c100,
            c50: hdr.c50,
            geki: hdr.geki,
            katu: hdr.katu,
            miss: hdr.miss,
            perfect: hdr.perfect,
            online_score_id: hdr.online_score_id,
            additional_mods: None,
            score_version: Some(hdr.version),
            hp_graph,
        }
    } else {
        BbakScoreItem {
            id: file_name.to_string(),
            beatmap_md5: String::new(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: String::new(),
            total_score: 0,
            max_combo: 0,
            accuracy: 1.0,
            rank: String::new(),
            date: String::new(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: String::new(),
            bundled_osr_file: Some(manifest_rel),
            is_lazer_score: false,
            c300: 0,
            c100: 0,
            c50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            perfect: false,
            online_score_id: 0,
            additional_mods: None,
            score_version: None,
            hp_graph: None,
        }
    }
}

fn export_standalone_replays_folder(
    ctx: &mut MultiBackupContext<'_>,
    partial_root: &Path,
) -> Result<(), IpcError> {
    let Some(ref s_dir) = ctx.settings.osu_stable_dir else {
        return Ok(());
    };
    let Ok(replays_folder) = bb_fs::resolve_case_insensitive_child(Path::new(s_dir), "Replays")
    else {
        return Ok(());
    };
    let Ok(folder_meta) = std::fs::symlink_metadata(&replays_folder) else {
        return Ok(());
    };
    if is_symlink_or_reparse(&folder_meta) || !folder_meta.is_dir() {
        return Ok(());
    }
    let folder_canon = dunce::canonicalize(&replays_folder).ok();
    let Ok(entries) = std::fs::read_dir(&replays_folder) else {
        return Ok(());
    };

    for entry in entries.flatten() {
        ctx.check_cancelled()?;
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if is_symlink_or_reparse(&meta) || !meta.is_file() {
            continue;
        }
        if let Some(ref fc) = folder_canon {
            if !dunce::canonicalize(&path).is_ok_and(|p| p.starts_with(fc)) {
                continue;
            }
        }
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("osr"))
        {
            continue;
        }
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let (dest, manifest_rel) = ctx
            .allocator
            .allocate(
                partial_root,
                BundleAssetCategory::Replays,
                ClientSourceType::Stable,
                file_name,
            )
            .map_err(|e| e.into_ipc_error())?;
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;
        }
        let file_len = match bb_fs::atomic::atomic_copy_file(&path, &dest) {
            Ok(bytes) => bytes,
            Err(err @ bb_fs::FsError::DestinationIo { .. }) => return Err(err.into_ipc_error()),
            Err(err) => {
                ctx.warnings.push(BackupSkippedItem {
                    kind: BackupObjectKind::ScoreReplay,
                    source: ClientSourceType::Stable,
                    display_name: file_name.to_string(),
                    reason: format!("Failed to copy standalone replay: {err}"),
                });
                continue;
            }
        };
        ctx.total_archive_bytes += file_len;

        ctx.manifest_scores.push(build_standalone_replay_score_item(
            &path,
            file_name,
            manifest_rel,
        ));
    }

    Ok(())
}

const fn client_sort_rank(client: ClientSourceType) -> u8 {
    match client {
        ClientSourceType::Stable => 0,
        ClientSourceType::Lazer => 1,
        ClientSourceType::Hybrid => 2,
    }
}

struct PinSetMetadata {
    folder_name: String,
    artist: String,
    title: String,
    creator: String,
    lazer_uuid: Option<String>,
    data_source: String,
}

struct DbPinSetRow {
    folder_name: String,
    artist: String,
    title: String,
    creator: String,
    lazer_uuid: Option<String>,
    data_source: String,
}

fn load_pin_set_metadata_batch(
    conn: &rusqlite::Connection,
    set_ids: &[i64],
) -> Result<HashMap<i64, DbPinSetRow>, IpcError> {
    let mut map = HashMap::with_capacity(set_ids.len());
    for chunk in set_ids.chunks(900) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, folder_name, artist, title, creator, lazer_uuid, data_source \
             FROM beatmapsets WHERE id IN ({placeholders})"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    DbPinSetRow {
                        folder_name: r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        artist: r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        title: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                        creator: r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        lazer_uuid: r.get::<_, Option<String>>(5)?,
                        data_source: r.get::<_, Option<String>>(6)?.unwrap_or_default(),
                    },
                ))
            })
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        for row_res in rows {
            let (id, row) =
                row_res.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            map.insert(id, row);
        }
    }
    Ok(map)
}

fn build_pin_set_metadata(
    db_row: Option<&DbPinSetRow>,
    fallback_row: Option<&bb_sqlite::ReplayDependencyRow>,
) -> PinSetMetadata {
    if let Some(row) = db_row {
        PinSetMetadata {
            folder_name: if row.folder_name.is_empty() {
                fallback_row
                    .and_then(|r| r.set_folder_name.clone())
                    .unwrap_or_default()
            } else {
                row.folder_name.clone()
            },
            artist: if row.artist.is_empty() {
                fallback_row
                    .and_then(|r| r.beatmap_artist.clone())
                    .unwrap_or_default()
            } else {
                row.artist.clone()
            },
            title: if row.title.is_empty() {
                fallback_row
                    .and_then(|r| r.beatmap_title.clone())
                    .unwrap_or_default()
            } else {
                row.title.clone()
            },
            creator: if row.creator.is_empty() {
                fallback_row
                    .and_then(|r| r.beatmap_creator.clone())
                    .unwrap_or_default()
            } else {
                row.creator.clone()
            },
            lazer_uuid: row
                .lazer_uuid
                .clone()
                .or_else(|| fallback_row.and_then(|r| r.lazer_uuid.clone())),
            data_source: row.data_source.clone(),
        }
    } else {
        PinSetMetadata {
            folder_name: fallback_row
                .and_then(|r| r.set_folder_name.clone())
                .unwrap_or_default(),
            artist: fallback_row
                .and_then(|r| r.beatmap_artist.clone())
                .unwrap_or_default(),
            title: fallback_row
                .and_then(|r| r.beatmap_title.clone())
                .unwrap_or_default(),
            creator: fallback_row
                .and_then(|r| r.beatmap_creator.clone())
                .unwrap_or_default(),
            lazer_uuid: fallback_row.and_then(|r| r.lazer_uuid.clone()),
            data_source: String::new(),
        }
    }
}

fn load_beatmaps_by_set_batch(
    conn: &rusqlite::Connection,
    set_ids: &[i64],
) -> Result<HashMap<i64, Vec<BbakBeatmapItem>>, IpcError> {
    let mut map: HashMap<i64, Vec<BbakBeatmapItem>> = HashMap::with_capacity(set_ids.len());
    for chunk in set_ids.chunks(900) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT beatmapset_id, md5, version, mode, id, stars \
             FROM beatmaps WHERE beatmapset_id IN ({placeholders}) \
             ORDER BY beatmapset_id ASC, stars ASC"
        );
        let mut stmt = conn
            .prepare(&sql)
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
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
        for item in rows {
            let (set_id, bm) =
                item.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            map.entry(set_id).or_default().push(bm);
        }
    }
    Ok(map)
}

fn filter_verified_set_beatmaps(
    beatmaps_by_set: &HashMap<i64, Vec<BbakBeatmapItem>>,
    set_id: i64,
    verified_md5s: &HashSet<String>,
) -> Vec<BbakBeatmapItem> {
    beatmaps_by_set.get(&set_id).map_or_else(Vec::new, |items| {
        items
            .iter()
            .filter(|bm| verified_md5s.contains(&bm.md5.to_ascii_lowercase()))
            .cloned()
            .collect()
    })
}

fn display_set_name(artist: &str, title: &str, set_id: i64) -> String {
    let combined = format!("{} - {}", artist.trim(), title.trim());
    if combined == "-" {
        format!("BeatmapSet #{set_id}")
    } else {
        combined
    }
}

#[allow(clippy::too_many_lines)]
fn pin_custom_replay_dependencies(
    ctx: &mut MultiBackupContext<'_>,
    partial_root: &Path,
    filtered_rows: &[bb_sqlite::ReplayDependencyRow],
) -> Result<(), IpcError> {
    let mut row_by_md5: HashMap<String, &bb_sqlite::ReplayDependencyRow> = HashMap::new();
    for row in filtered_rows {
        row_by_md5
            .entry(row.beatmap_md5.to_ascii_lowercase())
            .or_insert(row);
    }

    #[allow(clippy::type_complexity)]
    let mut grouped_pins: BTreeMap<(u8, i64, Option<String>), (ClientSourceType, Vec<usize>)> =
        BTreeMap::new();

    for (idx, pin) in ctx.pinned_dependencies.iter().enumerate() {
        if !matches!(
            pin.reason,
            DependencyPinReason::TrainerDiff
                | DependencyPinReason::LocallyEdited
                | DependencyPinReason::OutdatedOnline
        ) {
            continue;
        }
        let md5_lower = pin.beatmap_md5.to_ascii_lowercase();
        let (source_client, effective_set_id, lazer_uuid) =
            if let Some(row) = row_by_md5.get(&md5_lower) {
                (
                    row.source_client,
                    row.local_set_id
                        .unwrap_or_else(|| i64::from(row.beatmap_set_id)),
                    row.lazer_uuid.clone(),
                )
            } else {
                let fallback_client = match ctx.request.source_client {
                    ClientSourceType::Lazer => ClientSourceType::Lazer,
                    _ => ClientSourceType::Stable,
                };
                (fallback_client, i64::from(pin.beatmap_set_id), None)
            };

        grouped_pins
            .entry((
                client_sort_rank(source_client),
                effective_set_id,
                lazer_uuid,
            ))
            .or_insert_with(|| (source_client, Vec::new()))
            .1
            .push(idx);
    }

    let unique_set_ids: Vec<i64> = grouped_pins
        .keys()
        .map(|(_, set_id, _)| *set_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if unique_set_ids.is_empty() {
        return Ok(());
    }

    let db_set_meta_map = load_pin_set_metadata_batch(ctx.conn, &unique_set_ids)?;
    let beatmaps_by_set = load_beatmaps_by_set_batch(ctx.conn, &unique_set_ids)?;

    let stable_songs_root = ctx
        .settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .and_then(|dir| bb_fs::resolve_case_insensitive_child(Path::new(dir), "Songs").ok());

    for ((_, set_id, key_uuid), (source_client, pin_indices)) in grouped_pins {
        ctx.check_cancelled()?;

        let first_md5 = ctx.pinned_dependencies[pin_indices[0]]
            .beatmap_md5
            .to_ascii_lowercase();
        let fallback_row = row_by_md5.get(&first_md5).copied();
        let mut meta = build_pin_set_metadata(db_set_meta_map.get(&set_id), fallback_row);
        // A shared online set ID can refer to different local Lazer versions.
        // The score's UUID identifies the version whose MD5 we need to preserve.
        let score_lazer_uuid = if source_client == ClientSourceType::Lazer {
            key_uuid
        } else {
            None
        };
        if let Some(uuid) = score_lazer_uuid.as_ref() {
            meta.lazer_uuid = Some(uuid.clone());
        }
        let packaging_source = if score_lazer_uuid.is_some() || meta.data_source == "lazer_db" {
            ClientSourceType::Lazer
        } else if meta.data_source == "osu_db" || meta.data_source == "local_scan" {
            ClientSourceType::Stable
        } else if meta.folder_name.trim().is_empty() && meta.lazer_uuid.is_some() {
            ClientSourceType::Lazer
        } else if meta.lazer_uuid.is_none() && !meta.folder_name.trim().is_empty() {
            ClientSourceType::Stable
        } else {
            source_client
        };
        let set_display = display_set_name(&meta.artist, &meta.title, set_id);

        let existing_rel = ctx
            .packaged_set_paths
            .get(&(packaging_source, set_id))
            .or_else(|| ctx.packaged_set_paths.get(&(source_client, set_id)))
            .cloned()
            .or_else(|| {
                if set_id > 0 {
                    ctx.packaged_set_paths
                        .get(&(ClientSourceType::Stable, set_id))
                        .or_else(|| {
                            ctx.packaged_set_paths
                                .get(&(ClientSourceType::Lazer, set_id))
                        })
                        .cloned()
                } else {
                    None
                }
            });

        if let Some(rel_path) = existing_rel {
            let osz_abs_path = bb_fs::resolve_safe_child_path(partial_root, &rel_path)
                .map_err(|e| e.into_ipc_error())?;
            let osz_md5s = bb_osu_db::collect_osz_osu_md5s(&osz_abs_path).unwrap_or_default();
            if pin_indices.iter().all(|idx| {
                osz_md5s.contains(
                    &ctx.pinned_dependencies[*idx]
                        .beatmap_md5
                        .to_ascii_lowercase(),
                )
            }) {
                for idx in pin_indices {
                    ctx.pinned_dependencies[idx].bundled_osz_file = Some(rel_path.clone());
                }
                continue;
            }
            if score_lazer_uuid.is_none() {
                for idx in pin_indices {
                    let md5_lower = ctx.pinned_dependencies[idx]
                        .beatmap_md5
                        .to_ascii_lowercase();
                    if osz_md5s.contains(&md5_lower) {
                        ctx.pinned_dependencies[idx].bundled_osz_file = Some(rel_path.clone());
                    } else {
                        ctx.pinned_dependencies[idx].bundled_osz_file = None;
                        ctx.warnings.push(BackupSkippedItem {
                        kind: BackupObjectKind::BeatmapSet,
                        source: packaging_source,
                        display_name: set_display.clone(),
                        reason: format!(
                            "MD5 drift: packaged .osz '{rel_path}' no longer contains beatmap {md5_lower}"
                        ),
                    });
                    }
                }
                continue;
            }
            // The cached archive belongs to another version. Package the score's
            // own Lazer set below and verify its MD5 before assigning the pin.
        }

        let raw_name = format_beatmapset_osz_filename(
            packaging_source,
            set_id,
            meta.lazer_uuid.as_deref(),
            &meta.artist,
            &meta.title,
        );

        let packaged_result: Result<(PathBuf, String), String> =
            if packaging_source == ClientSourceType::Stable {
                if meta.folder_name.trim().is_empty() {
                    Err("Missing folder name metadata for beatmapset".to_string())
                } else if let Some(ref songs_root) = stable_songs_root {
                    match bb_fs::resolve_case_insensitive_child(songs_root, &meta.folder_name) {
                        Ok(src_folder) => {
                            let folder_ok = std::fs::symlink_metadata(&src_folder)
                                .is_ok_and(|m| !is_symlink_or_reparse(&m) && m.is_dir());
                            if folder_ok {
                                let (osz_dest, manifest_rel) = ctx
                                    .allocator
                                    .allocate(
                                        partial_root,
                                        BundleAssetCategory::Beatmaps,
                                        ClientSourceType::Stable,
                                        &raw_name,
                                    )
                                    .map_err(|e| e.into_ipc_error())?;
                                if let Some(parent) = osz_dest.parent() {
                                    std::fs::create_dir_all(parent).map_err(|e| {
                                        IpcError::new(ErrorCode::IoError, e.to_string())
                                    })?;
                                }
                                match package_beatmap_osz(&src_folder, &osz_dest) {
                                    Ok(()) => Ok((osz_dest, manifest_rel)),
                                    Err(err @ bb_fs::FsError::DestinationIo { .. }) => {
                                        let _ = std::fs::remove_file(&osz_dest);
                                        return Err(err.into_ipc_error());
                                    }
                                    Err(err) => {
                                        let _ = std::fs::remove_file(&osz_dest);
                                        Err(format!("Failed to pin replay dependency: {err}"))
                                    }
                                }
                            } else {
                                Err(format!(
                                    "Beatmap folder not found on disk: {}",
                                    src_folder.display()
                                ))
                            }
                        }
                        Err(err) => Err(format!(
                            "Unsafe beatmap folder path '{}': {err}",
                            meta.folder_name
                        )),
                    }
                } else {
                    Err("osu!stable Songs directory not found".to_string())
                }
            } else {
                if ctx.lazer_cache.beatmap_sets.is_none() {
                    if let Some(ref lazer_dir) = ctx.settings.osu_lazer_dir {
                        let resolved = ctx
                            .lazer_cache
                            .resolved_dir
                            .clone()
                            .unwrap_or_else(|| resolve_lazer_storage_dir(Path::new(lazer_dir)));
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
                            SidecarRealmReader::new(&realm_path)
                                .read_beatmapsets()
                                .map_err(|e| e.into_ipc_error())?
                        };
                        let map = Arc::new(sets.into_iter().map(|s| (s.id.clone(), s)).collect());
                        ctx.lazer_cache.resolved_dir = Some(resolved);
                        ctx.lazer_cache.beatmap_sets = Some(map);
                    }
                } else if ctx.lazer_cache.resolved_dir.is_none() {
                    if let Some(ref lazer_dir) = ctx.settings.osu_lazer_dir {
                        ctx.lazer_cache.resolved_dir =
                            Some(resolve_lazer_storage_dir(Path::new(lazer_dir)));
                    }
                }

                if let (Some(ref lazer_root), Some(lazer_sets)) = (
                    ctx.lazer_cache.resolved_dir.as_ref(),
                    ctx.lazer_cache.beatmap_sets.as_ref(),
                ) {
                    if let Some(ref uuid) = meta.lazer_uuid {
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
                                Ok(written) => Ok((written, manifest_rel)),
                                Err(err @ bb_osu_db::OsuDbError::DestinationIo { .. }) => {
                                    let _ = std::fs::remove_file(&osz_dest);
                                    return Err(err.into_ipc_error());
                                }
                                Err(err) => {
                                    let _ = std::fs::remove_file(&osz_dest);
                                    Err(format!("Failed to pin Lazer replay dependency: {err}"))
                                }
                            }
                        } else {
                            Err(format!("Lazer beatmapset UUID not found: {uuid}"))
                        }
                    } else {
                        Err("Missing Lazer beatmapset UUID metadata".to_string())
                    }
                } else {
                    Err("osu!lazer directory is not configured".to_string())
                }
            };

        let (osz_dest, manifest_rel) = match packaged_result {
            Ok(pair) => pair,
            Err(reason) => {
                for idx in pin_indices {
                    ctx.pinned_dependencies[idx].bundled_osz_file = None;
                }
                ctx.warnings.push(BackupSkippedItem {
                    kind: BackupObjectKind::BeatmapSet,
                    source: packaging_source,
                    display_name: set_display,
                    reason,
                });
                continue;
            }
        };

        let osz_md5s = match bb_osu_db::collect_osz_osu_md5s(&osz_dest) {
            Ok(md5s) => md5s,
            Err(err) => {
                let _ = std::fs::remove_file(&osz_dest);
                for idx in pin_indices {
                    ctx.pinned_dependencies[idx].bundled_osz_file = None;
                }
                ctx.warnings.push(BackupSkippedItem {
                    kind: BackupObjectKind::BeatmapSet,
                    source: packaging_source,
                    display_name: set_display,
                    reason: format!("Failed to verify packaged .osz MD5s: {err}"),
                });
                continue;
            }
        };

        let mut verified_md5s = HashSet::new();
        for idx in pin_indices {
            let md5_lower = ctx.pinned_dependencies[idx]
                .beatmap_md5
                .to_ascii_lowercase();
            if osz_md5s.contains(&md5_lower) {
                ctx.pinned_dependencies[idx].bundled_osz_file = Some(manifest_rel.clone());
                verified_md5s.insert(md5_lower);
            } else {
                ctx.pinned_dependencies[idx].bundled_osz_file = None;
                ctx.warnings.push(BackupSkippedItem {
                    kind: BackupObjectKind::BeatmapSet,
                    source: packaging_source,
                    display_name: set_display.clone(),
                    reason: format!(
                        "MD5 drift: packaged .osz '{manifest_rel}' no longer contains beatmap {md5_lower}"
                    ),
                });
            }
        }

        if verified_md5s.is_empty() {
            let _ = std::fs::remove_file(&osz_dest);
            continue;
        }

        if let Ok(file_meta) = osz_dest.metadata() {
            ctx.total_archive_bytes += file_meta.len();
        }
        ctx.packaged_set_paths
            .entry((packaging_source, set_id))
            .or_insert_with(|| manifest_rel.clone());

        let manifest_id = normalize_manifest_set_id(set_id);
        if manifest_id > 0 {
            if let Some(existing_set) = ctx.manifest_sets.iter_mut().find(|s| s.id == manifest_id) {
                if existing_set.bundled_osz_file.is_none() {
                    existing_set.bundled_osz_file = Some(manifest_rel);
                }
            } else {
                let verified_beatmaps =
                    filter_verified_set_beatmaps(&beatmaps_by_set, set_id, &verified_md5s);
                ctx.total_beatmaps += verified_beatmaps.len();
                ctx.manifest_sets.push(BbakSetItemV3 {
                    id: manifest_id,
                    artist: meta.artist,
                    title: meta.title,
                    creator: meta.creator,
                    folder_name: (!meta.folder_name.is_empty()).then_some(meta.folder_name),
                    bundled_osz_file: Some(manifest_rel),
                    beatmaps: verified_beatmaps,
                });
            }
        } else if !ctx
            .manifest_sets
            .iter()
            .any(|s| s.id == 0 && s.bundled_osz_file.as_deref() == Some(manifest_rel.as_str()))
        {
            let verified_beatmaps =
                filter_verified_set_beatmaps(&beatmaps_by_set, set_id, &verified_md5s);
            ctx.total_beatmaps += verified_beatmaps.len();
            ctx.manifest_sets.push(BbakSetItemV3 {
                id: 0,
                artist: meta.artist,
                title: meta.title,
                creator: meta.creator,
                folder_name: (!meta.folder_name.is_empty()).then_some(meta.folder_name),
                bundled_osz_file: Some(manifest_rel),
                beatmaps: verified_beatmaps,
            });
        }
    }

    Ok(())
}

fn export_single_replay_score(
    ctx: &mut MultiBackupContext<'_>,
    r: &bb_sqlite::ReplayDependencyRow,
    partial_root: &Path,
    data_r: Option<&Path>,
) -> Result<(), IpcError> {
    let src_osr = resolve_source_osr_path(
        r,
        ctx.settings.osu_stable_dir.as_deref(),
        ctx.settings.osu_lazer_dir.as_deref(),
        data_r,
    );

    let item_source = if r.is_lazer_score {
        ClientSourceType::Lazer
    } else {
        ClientSourceType::Stable
    };

    let mut bundled_osr_file = None;
    if let Some(src) = src_osr {
        let base_name = format_replay_export_filename(
            &r.player_name,
            r.beatmap_artist.as_deref(),
            r.beatmap_title.as_deref(),
            r.diff_name.as_deref(),
            &r.date,
            r.ruleset_id,
            &r.score_id,
        );

        let (dest_osr, manifest_rel) = ctx
            .allocator
            .allocate(
                partial_root,
                BundleAssetCategory::Replays,
                item_source,
                &base_name,
            )
            .map_err(|e| e.into_ipc_error())?;
        if let Some(parent) = dest_osr.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;
        }
        match bb_fs::atomic::atomic_copy_file(&src, &dest_osr) {
            Ok(bytes) => {
                ctx.total_archive_bytes += bytes;
                bundled_osr_file = Some(manifest_rel);
            }
            Err(err @ bb_fs::FsError::DestinationIo { .. }) => return Err(err.into_ipc_error()),
            Err(err) => {
                ctx.warnings.push(BackupSkippedItem {
                    kind: BackupObjectKind::ScoreReplay,
                    source: item_source,
                    display_name: base_name,
                    reason: format!("Failed to copy replay file: {err}"),
                });
            }
        }
    } else if r.file_path.as_deref().is_some_and(|p| !p.trim().is_empty()) {
        ctx.warnings.push(BackupSkippedItem {
            kind: BackupObjectKind::ScoreReplay,
            source: item_source,
            display_name: r.score_id.clone(),
            reason: "Replay file missing on disk".to_string(),
        });
    }

    ctx.manifest_scores.push(BbakScoreItem {
        id: r.score_id.clone(),
        beatmap_md5: r.beatmap_md5.clone(),
        beatmap_online_id: r.beatmap_online_id,
        beatmap_set_id: r.beatmap_set_id,
        beatmap_set_uuid: r.lazer_uuid.clone(),
        ruleset_id: r.ruleset_id,
        player_name: r.player_name.clone(),
        total_score: r.total_score,
        max_combo: r.max_combo,
        accuracy: r.accuracy,
        rank: r.rank.clone(),
        date: r.date.clone(),
        date_ticks: r.date_ticks,
        mods: r.mods,
        mods_json: r.mods_json.clone(),
        replay_hash: r.replay_hash.clone(),
        bundled_osr_file,
        is_lazer_score: r.is_lazer_score,
        c300: r.c300,
        c100: r.c100,
        c50: r.c50,
        geki: r.geki,
        katu: r.katu,
        miss: r.miss,
        perfect: r.perfect,
        online_score_id: r.online_score_id,
        additional_mods: r.additional_mods,
        score_version: r.score_version,
        hp_graph: r.hp_graph.clone(),
    });

    Ok(())
}

fn auto_populate_missing_score_caches(ctx: &mut MultiBackupContext<'_>) -> Result<(), IpcError> {
    let check_stable = matches!(
        ctx.request.source_client,
        ClientSourceType::Stable | ClientSourceType::Hybrid
    );
    let check_lazer = matches!(
        ctx.request.source_client,
        ClientSourceType::Lazer | ClientSourceType::Hybrid
    );

    if check_stable {
        let count: i64 = ctx
            .conn
            .query_row(
                "SELECT COUNT(*) FROM scores WHERE source_client = 'stable'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        if count == 0 {
            if let Some(ref stable_dir) = ctx.settings.osu_stable_dir {
                let stable_path = Path::new(stable_dir);
                if stable_path.is_dir() {
                    let mut records = scan_stable_scores_from_disk(stable_path, false)?;
                    if !records.is_empty() {
                        enrich_scores_from_beatmaps_table(ctx.conn, &mut records)?;
                        bb_sqlite::replace_scores_by_source(
                            ctx.conn,
                            ClientSourceType::Stable,
                            &records,
                        )
                        .map_err(|e| e.into_ipc_error())?;
                    }
                }
            }
        }
    }

    if check_lazer {
        let count: i64 = ctx
            .conn
            .query_row(
                "SELECT COUNT(*) FROM scores WHERE source_client = 'lazer'",
                [],
                |r| r.get(0),
            )
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        if count == 0 {
            let lazer_scores_opt = if let Some(reader) = ctx.lazer_reader_override {
                Some(reader.read_scores().map_err(|e| e.into_ipc_error())?)
            } else if let Some(cached_scores) = ctx.lazer_cache.scores.take() {
                Some(cached_scores)
            } else if let Some(ref lazer_dir) = ctx.settings.osu_lazer_dir {
                let resolved = ctx
                    .lazer_cache
                    .resolved_dir
                    .clone()
                    .unwrap_or_else(|| resolve_lazer_storage_dir(Path::new(lazer_dir)));
                let realm_path = bb_fs::resolve_case_insensitive_child(&resolved, "client.realm")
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
                Some(
                    SidecarRealmReader::new(&realm_path)
                        .read_scores()
                        .map_err(|e| e.into_ipc_error())?,
                )
            } else {
                None
            };

            if let Some(lazer_scores) = lazer_scores_opt {
                let mut records = lazer_scores_to_records(lazer_scores);
                if !records.is_empty() {
                    enrich_scores_from_beatmaps_table(ctx.conn, &mut records)?;
                    bb_sqlite::replace_scores_by_source(
                        ctx.conn,
                        ClientSourceType::Lazer,
                        &records,
                    )
                    .map_err(|e| e.into_ipc_error())?;
                }
            }
        }
    }

    Ok(())
}

fn resolve_collection_selected_md5s(
    ctx: &MultiBackupContext<'_>,
) -> Result<HashSet<String>, IpcError> {
    if ctx
        .request
        .selected_collection_keys
        .as_deref()
        .is_some_and(<[String]>::is_empty)
    {
        return Ok(HashSet::new());
    }

    let (stable_opt, lazer_opt) = match ctx.request.source_client {
        ClientSourceType::Stable => (Some(true), Some(false)),
        ClientSourceType::Lazer => (Some(false), Some(true)),
        ClientSourceType::Hybrid => (Some(true), Some(true)),
    };

    let cols = query_grouped_collections(
        ctx.conn,
        stable_opt,
        lazer_opt,
        ctx.request.selected_collection_keys.as_deref(),
        false,
    )?;

    let mut md5s = HashSet::new();
    for col in cols {
        for md5 in col.md5_list {
            md5s.insert(md5.to_ascii_lowercase());
        }
    }

    Ok(md5s)
}

pub(in crate::commands::multi_backup) fn export_scores_and_replays_step(
    ctx: &mut MultiBackupContext<'_>,
) -> Result<(), IpcError> {
    let stable_dir = ctx
        .settings
        .osu_stable_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    let lazer_dir = ctx
        .settings
        .osu_lazer_dir
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(Path::new);
    (ctx.process_guard_fn)(ctx.request.source_client, stable_dir, lazer_dir)
        .map_err(|e| e.into_ipc_error())?;

    let Some(partial_root) = ctx.partial_root else {
        return Ok(());
    };

    auto_populate_missing_score_caches(ctx)?;

    let filtered_rows = if let Some(ref ids) = ctx.request.selected_set_ids {
        bb_sqlite::query_replay_dependencies_for_backup(
            ctx.conn,
            ctx.request.source_client,
            Some(ids.as_slice()),
            ctx.request.include_orphaned_and_exported_replays,
        )
        .map_err(|e| e.into_ipc_error())?
    } else if ctx.request.filter_beatmaps_by_collections {
        let collection_md5s = resolve_collection_selected_md5s(ctx)?;
        let all_rows = bb_sqlite::query_replay_dependencies_for_backup(
            ctx.conn,
            ctx.request.source_client,
            None,
            ctx.request.include_orphaned_and_exported_replays,
        )
        .map_err(|e| e.into_ipc_error())?;
        all_rows
            .into_iter()
            .filter(|row| {
                collection_md5s.contains(&row.beatmap_md5.to_ascii_lowercase())
                    || (ctx.request.include_orphaned_and_exported_replays
                        && row.local_beatmap_id.is_none())
            })
            .collect()
    } else {
        bb_sqlite::query_replay_dependencies_for_backup(
            ctx.conn,
            ctx.request.source_client,
            None,
            ctx.request.include_orphaned_and_exported_replays,
        )
        .map_err(|e| e.into_ipc_error())?
    };

    let filtered_candidates: Vec<bb_core::dependency::ReplayDependencyCandidate> =
        filtered_rows.iter().cloned().map(Into::into).collect();
    let plan = bb_core::dependency::plan_chot_chan_1(&filtered_candidates);
    ctx.pinned_dependencies = plan.pinned_dependencies;

    let data_r = stable_dir
        .and_then(|s| bb_fs::resolve_case_insensitive_child(s, "Data/r").ok())
        .filter(|p| {
            std::fs::symlink_metadata(p)
                .is_ok_and(|meta| !is_symlink_or_reparse(&meta) && meta.is_dir())
        });

    let total_candidates = filtered_rows.len();
    for (idx, r) in filtered_rows.iter().enumerate() {
        ctx.check_cancelled()?;

        export_single_replay_score(ctx, r, partial_root, data_r.as_deref())?;

        if idx % 20 == 0 || idx + 1 == total_candidates {
            ctx.emit_progress_and_check_cancel(MultiBackupProgressPayload {
                stage: "replays".to_string(),
                current: idx + 1,
                total: total_candidates,
                item_name: format!("Replays {}/{}", idx + 1, total_candidates),
                bytes_written: ctx.total_archive_bytes,
            })?;
        }
    }

    if ctx.request.include_orphaned_and_exported_replays
        && matches!(
            ctx.request.source_client,
            ClientSourceType::Stable | ClientSourceType::Hybrid
        )
    {
        export_standalone_replays_folder(ctx, partial_root)?;
    }

    // Chốt chặn 1: Auto-package custom diffs for replays even if backup_local_beatmaps was false
    pin_custom_replay_dependencies(ctx, partial_root, &filtered_rows)?;

    Ok(())
}
