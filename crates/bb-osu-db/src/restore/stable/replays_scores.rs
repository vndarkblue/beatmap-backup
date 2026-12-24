use crate::error::OsuDbError;
use crate::osr_replay::read_osr_header;
use crate::scores_db::{
    read_stable_scores_db, write_stable_scores_db, StableScoreEntry, StableScoresDatabase,
};
use bb_core::dependency::ChotChan2Plan;
use bb_core::models::restore::{RestoreExecutionOptions, ScoreMergePolicy};
use bb_fs::atomic::atomic_write_file;
use bb_fs::path_guards::{resolve_safe_child_path, sanitize_archive_filename};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub(super) fn restore_replays_step(
    bundle_dir: &Path,
    data_r_dir: &Path,
    orphaned_dir: &Path,
    chot_chan_plan: &ChotChan2Plan,
) -> Result<(usize, usize, Option<String>), OsuDbError> {
    let mut replays_restored = 0;
    let mut replays_quarantined = 0;
    let mut orphaned_report_path = None;

    if !chot_chan_plan.safe_scores.is_empty() {
        fs::create_dir_all(data_r_dir)?;
        for score in &chot_chan_plan.safe_scores {
            let Some(rel_path) = &score.bundled_osr_file else {
                continue;
            };
            let safe_hash = sanitize_archive_filename(&score.replay_hash);
            let mut osr_candidates = Vec::new();
            if let Ok(p) = resolve_safe_child_path(bundle_dir, rel_path) {
                osr_candidates.push(p);
            }
            if let Ok(p) = resolve_safe_child_path(&bundle_dir.join("replays"), rel_path) {
                osr_candidates.push(p);
            }
            if let Ok(p) =
                resolve_safe_child_path(&bundle_dir.join("replays"), &format!("{safe_hash}.osr"))
            {
                osr_candidates.push(p);
            }

            if let Some(cand) = osr_candidates.into_iter().find(|p| p.is_file()) {
                let dest = data_r_dir.join(format!("{safe_hash}.osr"));
                if fs::copy(&cand, &dest).is_ok() {
                    replays_restored += 1;
                    if let Ok(bytes) = fs::read(&cand) {
                        let mut slice = bytes.as_slice();
                        if let Ok(hdr) = read_osr_header(&mut slice) {
                            if hdr.date_ticks > 504_911_232_000_000_000 {
                                let file_time = hdr.date_ticks - 504_911_232_000_000_000;
                                let safe_md5 = sanitize_archive_filename(&score.beatmap_md5);
                                let stable_named_dest =
                                    data_r_dir.join(format!("{safe_md5}-{file_time}.osr"));
                                if stable_named_dest != dest {
                                    let _ = fs::copy(&cand, &stable_named_dest);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !chot_chan_plan.quarantined_replays.is_empty() {
        fs::create_dir_all(orphaned_dir)?;
        for q in &chot_chan_plan.quarantined_replays {
            if let Some(rel_path) = &q.replay_file {
                let safe_md5 = sanitize_archive_filename(&q.missing_beatmap_md5);
                let mut osr_candidates = Vec::new();
                if let Ok(p) = resolve_safe_child_path(bundle_dir, rel_path) {
                    osr_candidates.push(p);
                }
                if let Ok(p) = resolve_safe_child_path(&bundle_dir.join("replays"), rel_path) {
                    osr_candidates.push(p);
                }
                if let Ok(p) =
                    resolve_safe_child_path(&bundle_dir.join("replays"), &format!("{safe_md5}.osr"))
                {
                    osr_candidates.push(p);
                }

                if let Some(cand) = osr_candidates.into_iter().find(|p| p.is_file()) {
                    let raw_file_name = cand
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("quarantined.osr");
                    let safe_file_name = sanitize_archive_filename(raw_file_name);
                    let dest = orphaned_dir.join(safe_file_name);
                    if fs::copy(&cand, &dest).is_ok() {
                        replays_quarantined += 1;
                    }
                }
            } else {
                replays_quarantined += 1;
            }
        }

        let report_file = orphaned_dir.join("orphaned_replays_report.json");
        let report_bytes = serde_json::to_vec_pretty(&chot_chan_plan.report)?;
        atomic_write_file(&report_file, &report_bytes)?;
        orphaned_report_path = Some(report_file.to_string_lossy().to_string());
    }

    Ok((replays_restored, replays_quarantined, orphaned_report_path))
}

fn build_stable_score_entry(
    safe_score: &bb_core::models::backup::BbakScoreItem,
    bundle_dir: &Path,
    data_r_dir: &Path,
) -> StableScoreEntry {
    let mut osr_header = None;
    if let Some(rel_path) = &safe_score.bundled_osr_file {
        let safe_hash = sanitize_archive_filename(&safe_score.replay_hash);
        let mut osr_candidates = Vec::new();
        if let Ok(p) = resolve_safe_child_path(bundle_dir, rel_path) {
            osr_candidates.push(p);
        }
        if let Ok(p) = resolve_safe_child_path(&bundle_dir.join("replays"), rel_path) {
            osr_candidates.push(p);
        }
        if let Ok(p) =
            resolve_safe_child_path(&bundle_dir.join("replays"), &format!("{safe_hash}.osr"))
        {
            osr_candidates.push(p);
        }
        osr_candidates.push(data_r_dir.join(format!("{safe_hash}.osr")));

        for cand in &osr_candidates {
            if cand.is_file() {
                if let Ok(bytes) = fs::read(cand) {
                    let mut slice = bytes.as_slice();
                    if let Ok(hdr) = read_osr_header(&mut slice) {
                        osr_header = Some(hdr);
                        break;
                    }
                }
            }
        }
    }

    if let Some(hdr) = osr_header {
        StableScoreEntry {
            play_mode: hdr.play_mode,
            version: hdr.version,
            beatmap_md5: safe_score.beatmap_md5.clone(),
            player_name: hdr.player_name,
            replay_hash: hdr.replay_hash,
            c300: hdr.c300,
            c100: hdr.c100,
            c50: hdr.c50,
            geki: hdr.geki,
            katu: hdr.katu,
            miss: hdr.miss,
            total_score: hdr.total_score,
            max_combo: hdr.max_combo,
            perfect: hdr.perfect,
            mods: hdr.mods,
            hp_graph: hdr.hp_graph,
            date_ticks: hdr.date_ticks,
            online_score_id: hdr.online_score_id,
            additional_mods: None,
        }
    } else {
        StableScoreEntry {
            play_mode: safe_score.ruleset_id,
            version: 20_250_108,
            beatmap_md5: safe_score.beatmap_md5.clone(),
            player_name: safe_score.player_name.clone(),
            replay_hash: safe_score.replay_hash.clone(),
            c300: 0,
            c100: 0,
            c50: 0,
            geki: 0,
            katu: 0,
            miss: 0,
            total_score: i32::try_from(safe_score.total_score).unwrap_or(0),
            max_combo: i16::try_from(safe_score.max_combo).unwrap_or(0),
            perfect: false,
            mods: safe_score.mods,
            hp_graph: String::new(),
            date_ticks: 0,
            online_score_id: 0,
            additional_mods: None,
        }
    }
}

pub(super) fn merge_scores_db_step(
    stable_root: &Path,
    bundle_dir: &Path,
    data_r_dir: &Path,
    chot_chan_plan: &ChotChan2Plan,
    options: &RestoreExecutionOptions,
) -> Result<(usize, usize, String), OsuDbError> {
    let scores_db_path = stable_root.join("scores.db");
    let mut target_scores_db = if scores_db_path.is_file() {
        read_stable_scores_db(&scores_db_path, false)?
    } else {
        StableScoresDatabase {
            version: 20_250_108,
            scores_by_beatmap: HashMap::new(),
        }
    };

    let mut scores_restored = 0;
    let mut scores_deduplicated = 0;
    let mut overwritten_md5s = HashSet::new();

    for safe_score in &chot_chan_plan.safe_scores {
        let md5_key = safe_score.beatmap_md5.to_ascii_lowercase();
        let entries = target_scores_db
            .scores_by_beatmap
            .entry(md5_key.clone())
            .or_default();

        if options.score_merge_policy == ScoreMergePolicy::OverwriteExisting
            && overwritten_md5s.insert(md5_key)
        {
            entries.clear();
        }

        let is_duplicate = match options.score_merge_policy {
            ScoreMergePolicy::SmartMergeDeduplicate => entries.iter().any(|e| {
                (!safe_score.replay_hash.is_empty() && e.replay_hash == safe_score.replay_hash)
                    || (e.player_name == safe_score.player_name
                        && i64::from(e.total_score) == safe_score.total_score
                        && e.mods == safe_score.mods)
            }),
            ScoreMergePolicy::DeduplicateByHash => entries.iter().any(|e| {
                !safe_score.replay_hash.is_empty() && e.replay_hash == safe_score.replay_hash
            }),
            ScoreMergePolicy::KeepAll | ScoreMergePolicy::OverwriteExisting => false,
        };

        if is_duplicate {
            scores_deduplicated += 1;
            continue;
        }

        entries.push(build_stable_score_entry(safe_score, bundle_dir, data_r_dir));
        scores_restored += 1;
    }

    write_stable_scores_db(&scores_db_path, &target_scores_db, false)?;
    let bak_path = scores_db_path
        .with_extension("db.bak")
        .to_string_lossy()
        .to_string();

    Ok((scores_restored, scores_deduplicated, bak_path))
}
