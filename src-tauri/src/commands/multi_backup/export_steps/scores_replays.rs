use super::MultiBackupContext;
use crate::commands::multi_backup::scan_scores::{
    format_replay_export_filename, scan_stable_scores_from_disk,
};
use crate::error::IntoIpcError;
use crate::events::MultiBackupProgressPayload;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    BackupObjectKind, BackupSkippedItem, BbakScoreItem, ClientSourceType, DependencyPinReason,
};
use bb_fs::packaging::package_beatmap_osz;
use bb_fs::BundleAssetCategory;
use bb_osu_db::lazer_realm::resolve_lazer_storage_dir;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

fn resolve_source_osr_path(
    row: &bb_sqlite::ReplayDependencyRow,
    osu_stable_dir: Option<&str>,
    osu_lazer_dir: Option<&str>,
    data_r: Option<&Path>,
) -> Option<PathBuf> {
    if !row.is_lazer_score {
        if let Some(rel_p) = row.file_path.as_deref() {
            if let Some(s_dir) = osu_stable_dir {
                let abs = PathBuf::from(s_dir).join(rel_p);
                if abs.is_file() {
                    return Some(abs);
                }
            }
        }
        if let Some(r_dir) = data_r {
            let score_osr = r_dir.join(format!("{}.osr", row.score_id));
            if score_osr.is_file() {
                return Some(score_osr);
            }
            if let Some((_, ticks_str)) = row.score_id.split_once('_') {
                if let Ok(ticks) = ticks_str.parse::<u64>() {
                    let file_time = ticks.saturating_sub(504_911_232_000_000_000);
                    let ft_path = r_dir.join(format!("{}-{file_time}.osr", row.beatmap_md5));
                    if ft_path.is_file() {
                        return Some(ft_path);
                    }
                }
            }
        }
    } else if let Some(l_dir) = osu_lazer_dir {
        if let Some(hash) = row.file_path.as_deref() {
            let h = hash.to_ascii_lowercase();
            if h.len() >= 3 {
                let resolved = resolve_lazer_storage_dir(Path::new(l_dir));
                let abs = resolved
                    .join("files")
                    .join(&h[0..1])
                    .join(&h[0..2])
                    .join(&h);
                if abs.is_file() {
                    return Some(abs);
                }
            }
        }
    }
    None
}

fn export_standalone_replays_folder(
    ctx: &mut MultiBackupContext<'_>,
    partial_root: &Path,
) -> Result<(), IpcError> {
    let Some(ref s_dir) = ctx.settings.osu_stable_dir else {
        return Ok(());
    };
    let replays_folder = PathBuf::from(s_dir).join("Replays");
    if !replays_folder.is_dir() {
        return Ok(());
    }
    let Ok(entries) = std::fs::read_dir(&replays_folder) else {
        return Ok(());
    };

    for entry in entries.flatten() {
        ctx.check_cancelled()?;
        let path = entry.path();
        if !path.is_file()
            || !path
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
        if let Err(err) = std::fs::copy(&path, &dest) {
            ctx.warnings.push(BackupSkippedItem {
                kind: BackupObjectKind::ScoreReplay,
                source: ClientSourceType::Stable,
                display_name: file_name.to_string(),
                reason: format!("Failed to copy standalone replay: {err}"),
            });
            continue;
        }
        let file_len = dest.metadata().map_or(0, |m| m.len());
        ctx.total_archive_bytes += file_len;

        let (bm_md5, player, date_str, mods, r_hash) =
            if let Ok(hdr) = bb_osu_db::osr_replay::parse_osr_file(&path) {
                let d_str = if hdr.date_ticks > 621_355_968_000_000_000 {
                    let secs = (hdr.date_ticks - 621_355_968_000_000_000) / 10_000_000;
                    chrono::DateTime::from_timestamp(secs, 0)
                        .map_or_else(String::new, |dt| dt.format("%Y-%m-%d").to_string())
                } else {
                    String::new()
                };
                (
                    hdr.beatmap_md5,
                    hdr.player_name,
                    d_str,
                    hdr.mods,
                    hdr.replay_hash,
                )
            } else {
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    0,
                    String::new(),
                )
            };

        ctx.manifest_scores.push(BbakScoreItem {
            id: if r_hash.is_empty() {
                file_name.to_string()
            } else {
                r_hash.clone()
            },
            beatmap_md5: bm_md5,
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            ruleset_id: 0,
            player_name: player,
            total_score: 0,
            max_combo: 0,
            accuracy: 100.0,
            rank: String::new(),
            date: date_str,
            mods,
            mods_json: None,
            replay_hash: r_hash,
            bundled_osr_file: Some(manifest_rel),
            is_lazer_score: false,
        });
    }

    Ok(())
}

fn pin_custom_replay_dependencies(
    ctx: &mut MultiBackupContext<'_>,
    partial_root: &Path,
) -> Result<(), IpcError> {
    for pin in &mut ctx.pinned_dependencies {
        if (pin.reason == DependencyPinReason::TrainerDiff
            || pin.reason == DependencyPinReason::LocallyEdited
            || pin.reason == DependencyPinReason::OutdatedOnline)
            && pin.bundled_osz_file.is_none()
        {
            let set_id = i64::from(pin.beatmap_set_id);
            if ctx.packaged_set_ids.contains(&set_id) {
                continue;
            }
            let Some(ref stable_dir) = ctx.settings.osu_stable_dir else {
                continue;
            };
            let set_query: Option<(String, String, String)> = ctx
                .conn
                .query_row(
                    "SELECT folder_name, artist, title FROM beatmapsets WHERE id = ?",
                    [set_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .ok();

            if let Some((f, a, t)) = set_query {
                let raw_name = format!("{set_id} {a} - {t}.osz");
                let src_folder = PathBuf::from(stable_dir).join("Songs").join(&f);
                if src_folder.is_dir() {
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
                        std::fs::create_dir_all(parent)
                            .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;
                    }
                    match package_beatmap_osz(&src_folder, &osz_dest) {
                        Ok(()) => {
                            if let Ok(meta) = osz_dest.metadata() {
                                ctx.total_archive_bytes += meta.len();
                            }
                            pin.bundled_osz_file = Some(manifest_rel);
                            ctx.packaged_set_ids.insert(set_id);
                        }
                        Err(err) => {
                            ctx.warnings.push(BackupSkippedItem {
                                kind: BackupObjectKind::BeatmapSet,
                                source: ClientSourceType::Stable,
                                display_name: format!("{a} - {t}"),
                                reason: format!("Failed to pin replay dependency: {err}"),
                            });
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

fn export_single_replay_score(
    ctx: &mut MultiBackupContext<'_>,
    r: bb_sqlite::ReplayDependencyRow,
    partial_root: &Path,
    data_r: Option<&Path>,
) -> Result<(), IpcError> {
    let src_osr = resolve_source_osr_path(
        &r,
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
        match std::fs::copy(&src, &dest_osr) {
            Ok(_) => {
                if let Ok(m) = dest_osr.metadata() {
                    ctx.total_archive_bytes += m.len();
                }
                bundled_osr_file = Some(manifest_rel);
            }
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
        beatmap_md5: r.beatmap_md5,
        beatmap_online_id: r.beatmap_online_id,
        beatmap_set_id: r.beatmap_set_id,
        ruleset_id: r.ruleset_id,
        player_name: r.player_name,
        total_score: r.total_score,
        max_combo: r.max_combo,
        accuracy: r.accuracy,
        rank: r.rank,
        date: r.date,
        mods: r.mods,
        mods_json: r.mods_json,
        replay_hash: r.replay_hash,
        bundled_osr_file,
        is_lazer_score: r.is_lazer_score,
    });

    Ok(())
}

pub(in crate::commands::multi_backup) fn export_scores_and_replays_step(
    ctx: &mut MultiBackupContext<'_>,
) -> Result<(), IpcError> {
    let Some(partial_root) = ctx.partial_root else {
        return Ok(());
    };

    let scores_count: i64 = ctx
        .conn
        .query_row("SELECT COUNT(*) FROM scores", [], |r| r.get(0))
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    if scores_count == 0 {
        if let Some(ref stable_dir) = ctx.settings.osu_stable_dir {
            if let Ok(auto_records) = scan_stable_scores_from_disk(Path::new(stable_dir), false) {
                if !auto_records.is_empty() {
                    let _ = bb_sqlite::upsert_scores(ctx.conn, &auto_records);
                }
            }
        }
    }

    let dep_rows =
        bb_sqlite::query_all_replay_dependencies(ctx.conn).map_err(|e| e.into_ipc_error())?;

    let all_candidates: Vec<bb_core::dependency::ReplayDependencyCandidate> =
        dep_rows.iter().cloned().map(Into::into).collect();
    let plan = bb_core::dependency::plan_chot_chan_1(&all_candidates);
    ctx.pinned_dependencies = plan.pinned_dependencies;

    let included_beatmap_md5s: HashSet<String> = ctx
        .manifest_sets
        .iter()
        .flat_map(|s| s.beatmaps.iter().map(|b| b.md5.to_ascii_lowercase()))
        .collect();

    let filtered_rows: Vec<bb_sqlite::ReplayDependencyRow> = dep_rows
        .into_iter()
        .filter(|r| {
            if ctx.request.include_orphaned_and_exported_replays || included_beatmap_md5s.is_empty()
            {
                true
            } else {
                included_beatmap_md5s.contains(&r.beatmap_md5.to_ascii_lowercase())
            }
        })
        .collect();

    let data_r = ctx
        .settings
        .osu_stable_dir
        .as_deref()
        .map(|s| PathBuf::from(s).join("Data").join("r"));

    let total_candidates = filtered_rows.len();
    for (idx, r) in filtered_rows.into_iter().enumerate() {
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

    if ctx.request.include_orphaned_and_exported_replays {
        export_standalone_replays_folder(ctx, partial_root)?;
    }

    // Chốt chặn 1: Auto-package custom diffs for replays even if backup_local_beatmaps was false
    pin_custom_replay_dependencies(ctx, partial_root)?;

    Ok(())
}
