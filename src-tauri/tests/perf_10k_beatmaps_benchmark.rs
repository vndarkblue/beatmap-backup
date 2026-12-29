//! Reproducible 10,000-beatmap (`2,500` beatmapsets × `4` diffs) performance benchmark (`B6-03`).
//!
//! Measures SQLite ingestion, backup size estimation, unpaginated filter queries,
//! Chốt chặn 1 score preview, Lite `.bbak` v3 export, and Bundle `.partial/` export.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_possible_truncation,
    clippy::similar_names
)]

use bb_core::models::backup::{
    BackupEstimateOptions, BackupOutputTarget, BbakManifestV3, ClientSourceType,
    ScoreBackupPreviewOptions, UnifiedBackupRequest,
};
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode};
use bb_core::models::filter::BeatmapFilterQuery;
use bb_core::models::score::ScoreRecord;
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerScore,
    LazerSkin,
};
use bb_osu_db::{compute_osu_md5, OsuDbError};
use bb_sqlite::{
    init_database, register_normalize_function, replace_scores_by_source,
    replace_source_collections, upsert_beatmapsets,
};
use beatmap_backup_tauri::commands::backup::compute_backup_estimate;
use beatmap_backup_tauri::commands::database::query_all_filtered_beatmapset_ids;
use beatmap_backup_tauri::commands::multi_backup::{
    compute_score_backup_preview, execute_unified_backup_with_lazer_reader,
};
use rusqlite::Connection;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use tempfile::tempdir;

struct MockLazerReader(LazerData);

impl LazerDatabaseReader for MockLazerReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        Ok(self.0.clone())
    }
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        Ok(self.0.beatmap_sets.clone())
    }
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        Ok(self.0.collections.clone())
    }
    fn read_beatmaps_by_md5s(&self, _md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(Vec::new())
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        Ok(self.0.skins.clone())
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        Ok(self.0.scores.clone())
    }
}

fn make_set_record(
    id: i64,
    artist: &str,
    title: &str,
    folder_name: &str,
    data_source: BeatmapSource,
    lazer_uuid: Option<String>,
    disk_size_bytes: Option<u64>,
) -> BeatmapSetRecord {
    BeatmapSetRecord {
        id,
        title: title.to_string(),
        title_unicode: title.to_string(),
        artist: artist.to_string(),
        artist_unicode: artist.to_string(),
        creator: "BenchMapper".to_string(),
        source: "osu!".to_string(),
        tags: "benchmark 10k".to_string(),
        status: if id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Unranked
        },
        bpm: 180.0,
        folder_name: folder_name.to_string(),
        audio_filename: "audio.mp3".to_string(),
        background_file: String::new(),
        preview_time: 10_000,
        has_video: false,
        has_storyboard: false,
        last_updated: "2026-06-01T00:00:00Z".to_string(),
        added_at: 1_780_000_000,
        data_source,
        lazer_uuid,
        search_text: String::new(),
        disk_size_bytes,
    }
}

fn make_bm_record(
    md5: String,
    id: i64,
    set_id: i64,
    diff_idx: usize,
    data_source: BeatmapSource,
    is_locally_modified: bool,
) -> BeatmapRecord {
    let modes = [
        GameMode::Osu,
        GameMode::Taiko,
        GameMode::Catch,
        GameMode::Mania,
    ];
    let diff_names = ["Easy", "Normal", "Hard", "Insane"];
    BeatmapRecord {
        md5,
        id,
        beatmapset_id: set_id,
        version: diff_names[diff_idx % 4].to_string(),
        mode: modes[diff_idx % 4],
        stars: 2.5 + (diff_idx as f64) * 1.1,
        ar: 8.5,
        cs: 4.0,
        hp: 5.5,
        od: 7.5,
        bpm: 180.0,
        min_bpm: 180.0,
        max_bpm: 180.0,
        total_length: 120,
        hit_length: 110,
        total_duration_ms: Some(120_000),
        playable_duration_ms: Some(115_000),
        drain_duration_ms: Some(110_000),
        circles: 200,
        sliders: 100,
        spinners: 2,
        max_combo: Some(450),
        osu_filename: "map.osu".to_string(),
        status: if id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Unranked
        },
        played: false,
        last_played: 0,
        highest_grade: None,
        data_source,
        is_locally_modified,
    }
}

fn write_synthetic_osu_folder(
    songs_root: &Path,
    folder_name: &str,
    set_id: i64,
    title: &str,
) -> String {
    let folder = songs_root.join(folder_name);
    fs::create_dir_all(&folder).unwrap();
    let content = format!(
        "osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:{title}\nArtist:BenchArtist\nCreator:BenchMapper\nVersion:Easy\nBeatmapID:0\nBeatmapSetID:{set_id}\n"
    );
    let md5 = compute_osu_md5(content.as_bytes());
    fs::write(folder.join("map.osu"), content.as_bytes()).unwrap();
    md5
}

fn empty_filter_query() -> BeatmapFilterQuery {
    BeatmapFilterQuery {
        search: None,
        modes: None,
        statuses: None,
        data_sources: None,
        stars: None,
        ar: None,
        cs: None,
        hp: None,
        od: None,
        bpm: None,
        length: None,
        collections: None,
        played_filter: None,
        has_video: None,
        has_storyboard: None,
        sort_by: None,
        sort_order: None,
        offset: None,
        limit: None,
    }
}

#[test]
fn perf_10k_beatmaps_benchmark() {
    const ONLINE_STABLE_SETS: usize = 2_350;
    const LOCAL_STABLE_SETS: usize = 100;
    const ONLINE_LAZER_SETS: usize = 50;
    const DIFFS_PER_SET: usize = 4;
    const TOTAL_SETS: usize = ONLINE_STABLE_SETS + LOCAL_STABLE_SETS + ONLINE_LAZER_SETS;
    const TOTAL_BEATMAPS: usize = TOTAL_SETS * DIFFS_PER_SET;

    let temp = tempdir().unwrap();
    let db_path = temp.path().join("perf_10k.db");
    let stable_dir = temp.path().join("osu_stable");
    let songs_dir = stable_dir.join("Songs");
    let lazer_dir = temp.path().join("osu_lazer");
    let export_dir = temp.path().join("exports");
    fs::create_dir_all(&songs_dir).unwrap();
    fs::create_dir_all(&lazer_dir).unwrap();
    fs::create_dir_all(&export_dir).unwrap();

    let mut sets = Vec::with_capacity(TOTAL_SETS);
    let mut beatmaps = Vec::with_capacity(TOTAL_BEATMAPS);
    let mut online_stable_md5s = Vec::with_capacity(ONLINE_STABLE_SETS);
    let mut local_or_edited_pairs: Vec<(i64, String)> = Vec::with_capacity(100);
    let mut clean_online_pairs: Vec<(i64, i64, String)> = Vec::with_capacity(400);

    // 1. 2,350 online Stable sets (first 10 marked locally modified for Chốt chặn 1 pin coverage)
    for i in 0..ONLINE_STABLE_SETS {
        let set_id = 10_001 + i as i64;
        let folder = format!("{set_id} BenchArtist - OnlineSong{i}");
        let is_edited = i < 10;
        let first_md5 = if is_edited {
            let md5 =
                write_synthetic_osu_folder(&songs_dir, &folder, set_id, &format!("OnlineSong{i}"));
            local_or_edited_pairs.push((set_id, md5.clone()));
            md5
        } else {
            format!("{:032x}", 0x1000_0000_u64 + (i as u64) * 4)
        };

        sets.push(make_set_record(
            set_id,
            "BenchArtist",
            &format!("OnlineSong{i}"),
            &folder,
            BeatmapSource::OsuDb,
            None,
            Some(2_500_000),
        ));

        for d in 0..DIFFS_PER_SET {
            let md5 = if d == 0 {
                first_md5.clone()
            } else {
                format!("{:032x}", 0x1000_0000_u64 + (i as u64) * 4 + d as u64)
            };
            let bm_id = set_id * 10 + (d as i64) + 1;
            if d == 0 {
                online_stable_md5s.push(md5.clone());
                if !is_edited && clean_online_pairs.len() < 400 {
                    clean_online_pairs.push((set_id, bm_id, md5.clone()));
                }
            }
            beatmaps.push(make_bm_record(
                md5,
                bm_id,
                set_id,
                d,
                BeatmapSource::OsuDb,
                is_edited && d == 0,
            ));
        }
    }

    // 2. 100 local Stable sets (id <= -2) with real tiny .osu folders on disk
    for i in 0..LOCAL_STABLE_SETS {
        let set_id = -2 - (i as i64);
        let folder = format!("local_{i} LocalArtist - LocalSong{i}");
        let title = format!("LocalSong{i}");
        let first_md5 = write_synthetic_osu_folder(&songs_dir, &folder, set_id, &title);
        if i < 90 {
            local_or_edited_pairs.push((set_id, first_md5.clone()));
        }

        sets.push(make_set_record(
            set_id,
            "LocalArtist",
            &title,
            &folder,
            BeatmapSource::LocalScan,
            None,
            Some(256),
        ));

        for d in 0..DIFFS_PER_SET {
            let md5 = if d == 0 {
                first_md5.clone()
            } else {
                format!("{:032x}", 0x8000_0000_u64 + (i as u64) * 4 + d as u64)
            };
            let bm_id = -(i as i64 * 10 + d as i64 + 1);
            beatmaps.push(make_bm_record(
                md5,
                bm_id,
                set_id,
                d,
                BeatmapSource::LocalScan,
                false,
            ));
        }
    }

    // 3. 50 online Lazer sets (all beatmaps.id > 0, backed by MockLazerReader)
    let mut lazer_sets = Vec::with_capacity(ONLINE_LAZER_SETS);
    for i in 0..ONLINE_LAZER_SETS {
        let set_id = 20_001 + i as i64;
        let uuid = format!("bench-lazer-uuid-{i}");
        sets.push(make_set_record(
            set_id,
            "LazerArtist",
            &format!("LazerSong{i}"),
            "",
            BeatmapSource::LazerDb,
            Some(uuid.clone()),
            Some(2_500_000),
        ));
        let mut l_bms = Vec::with_capacity(DIFFS_PER_SET);
        for d in 0..DIFFS_PER_SET {
            let md5 = format!("{:032x}", 0xC000_0000_u64 + (i as u64) * 4 + d as u64);
            let bm_id = set_id * 10 + (d as i64) + 1;
            beatmaps.push(make_bm_record(
                md5.clone(),
                bm_id,
                set_id,
                d,
                BeatmapSource::LazerDb,
                false,
            ));
            l_bms.push(LazerBeatmap {
                id: format!("lbm-{i}-{d}"),
                beatmap_set_id: set_id as i32,
                difficulty_name: format!("Diff{d}"),
                ruleset_id: 0,
                ruleset_short_name: "osu".to_string(),
                drain_rate: 5.0,
                circle_size: 4.0,
                overall_difficulty: 8.0,
                approach_rate: 9.0,
                slider_multiplier: 1.4,
                slider_tick_rate: 1.0,
                title: format!("LazerSong{i}"),
                title_unicode: format!("LazerSong{i}"),
                artist: "LazerArtist".to_string(),
                artist_unicode: "LazerArtist".to_string(),
                creator: "BenchMapper".to_string(),
                creator_id: 0,
                source: String::new(),
                tags: String::new(),
                preview_time: 0,
                audio_file: "audio.mp3".to_string(),
                background_file: String::new(),
                status: 1,
                canonical_status: BeatmapStatus::Ranked,
                status_label: "Ranked",
                online_id: bm_id as i32,
                length: 120_000.0,
                bpm: 180.0,
                hash: md5.clone(),
                star_rating: 5.0,
                md5,
                online_md5: String::new(),
                last_local_update: None,
                last_online_update: None,
                hidden: false,
                end_time_object_count: 100,
                total_object_count: 200,
                last_played: None,
                beat_divisor: 4,
                editor_timestamp: None,
                audio_offset: 0.0,
            });
        }
        lazer_sets.push(LazerBeatmapSet {
            id: uuid.clone(),
            online_id: set_id as i32,
            date_added: String::new(),
            date_submitted: None,
            date_ranked: None,
            status: 1,
            canonical_status: BeatmapStatus::Ranked,
            status_label: "Ranked",
            delete_pending: false,
            hash: uuid,
            protected: false,
            files: Vec::new(),
            beatmaps: l_bms,
        });
    }

    // 4. 20 collections × 100 MD5 links = 2,000 MD5 links
    let collections: Vec<(String, Vec<String>)> = (0..20)
        .map(|c| {
            let start = c * 100;
            let md5s = online_stable_md5s[start..start + 100].to_vec();
            (format!("Bench Collection {c:02}"), md5s)
        })
        .collect();

    // 5. 500 scores (100 Chốt chặn 1 pinned: 90 local + 10 locally_modified online; 400 clean online)
    let mut scores = Vec::with_capacity(500);
    for (idx, (set_id, md5)) in local_or_edited_pairs.iter().enumerate() {
        scores.push(ScoreRecord {
            id: format!("pin_score_{idx}"),
            beatmap_md5: md5.clone(),
            beatmap_online_id: if *set_id > 0 {
                (*set_id * 10 + 1) as i32
            } else {
                0
            },
            beatmap_set_id: if *set_id > 0 { *set_id as i32 } else { 0 },
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "BenchPlayer".to_string(),
            total_score: 950_000 + idx as i64,
            max_combo: 400,
            accuracy: 0.985,
            rank: "S".to_string(),
            date: "2026-06-01T12:00:00Z".to_string(),
            date_ticks: 638_800_000_000_000_000 + idx as i64,
            mods: 0,
            mods_json: None,
            replay_hash: format!("pin_hash_{idx:04}"),
            has_replay_file: false,
            replay_file_path: None,
            is_lazer_score: false,
            source: ClientSourceType::Stable,
            c300: 250,
            c100: 5,
            c50: 0,
            geki: 50,
            katu: 2,
            miss: 1,
            perfect: false,
            online_score_id: 0,
            additional_mods: None,
            score_version: Some(20_250_108),
            hp_graph: None,
        });
    }
    for (idx, (set_id, bm_id, md5)) in clean_online_pairs.iter().enumerate() {
        scores.push(ScoreRecord {
            id: format!("clean_score_{idx}"),
            beatmap_md5: md5.clone(),
            beatmap_online_id: *bm_id as i32,
            beatmap_set_id: *set_id as i32,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "BenchPlayer".to_string(),
            total_score: 1_000_000 + idx as i64,
            max_combo: 450,
            accuracy: 0.995,
            rank: "S".to_string(),
            date: "2026-06-01T12:30:00Z".to_string(),
            date_ticks: 638_800_001_000_000_000 + idx as i64,
            mods: 8,
            mods_json: None,
            replay_hash: format!("clean_hash_{idx:04}"),
            has_replay_file: false,
            replay_file_path: None,
            is_lazer_score: false,
            source: ClientSourceType::Stable,
            c300: 300,
            c100: 2,
            c50: 0,
            geki: 60,
            katu: 1,
            miss: 0,
            perfect: false,
            online_score_id: 500_000 + idx as i64,
            additional_mods: None,
            score_version: Some(20_250_108),
            hp_graph: None,
        });
    }
    assert_eq!(sets.len(), 2_500);
    assert_eq!(beatmaps.len(), 10_000);
    assert_eq!(collections.len(), 20);
    assert_eq!(scores.len(), 500);

    // Measure 1: init_database + upsert_beatmapsets + collections + scores
    let t_ingest = Instant::now();
    let mut conn = Connection::open(&db_path).unwrap();
    init_database(&conn).unwrap();
    register_normalize_function(&conn).unwrap();
    let upsert_summary = upsert_beatmapsets(&mut conn, &sets, &beatmaps).unwrap();
    let coll_count = replace_source_collections(&mut conn, "stable", &collections).unwrap();
    let score_count =
        replace_scores_by_source(&mut conn, ClientSourceType::Stable, &scores).unwrap();
    let ingest_ms = t_ingest.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(upsert_summary.sets_inserted, 2_500);
    assert_eq!(upsert_summary.beatmaps_inserted, 10_000);
    assert_eq!(coll_count, 20);
    assert_eq!(score_count, 500);

    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().into_owned()),
        osu_lazer_dir: Some(lazer_dir.to_string_lossy().into_owned()),
        ..Default::default()
    };

    // Measure 2: compute_backup_estimate (Hybrid, online + local)
    let t_est = Instant::now();
    let est = compute_backup_estimate(
        &conn,
        &settings,
        &BackupEstimateOptions {
            stable: true,
            lazer: true,
            backup_online_ids: true,
            backup_local_beatmaps: true,
            backup_by_collection: false,
            selected_collections: None,
            package_all_beatmaps: false,
            selected_set_ids: None,
        },
    )
    .unwrap();
    let estimate_ms = t_est.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(est.count, 2_400);
    assert_eq!(est.local_count, 100);

    // Measure 3: query_all_filtered_beatmapset_ids (unpaginated across 10,000 maps)
    let t_query = Instant::now();
    let all_ids = query_all_filtered_beatmapset_ids(&conn, &empty_filter_query()).unwrap();
    let query_ids_ms = t_query.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(all_ids.len(), 2_500);

    // Measure 4: compute_score_backup_preview (Hybrid across 10,000 maps + 500 scores)
    let t_score_prev = Instant::now();
    let score_preview = compute_score_backup_preview(
        &conn,
        &settings,
        &ScoreBackupPreviewOptions {
            source_client: ClientSourceType::Hybrid,
            selected_set_ids: None,
            include_orphaned_and_exported_replays: false,
        },
    )
    .unwrap();
    let score_preview_ms = t_score_prev.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(score_preview.score_count, 500);
    assert_eq!(score_preview.pinned_set_count, 100);
    assert_eq!(score_preview.pinned_beatmap_count, 100);

    let mock_reader = MockLazerReader(LazerData {
        beatmap_sets: lazer_sets,
        ..Default::default()
    });
    let cancel_flag = AtomicBool::new(false);

    // Measure 5a: Lite .bbak v3 export (SingleManifestFile)
    let lite_path = export_dir.join("bench_lite_10k.bbak");
    let lite_req = UnifiedBackupRequest {
        target: BackupOutputTarget::SingleManifestFile {
            file_path: lite_path.to_string_lossy().into_owned(),
        },
        source_client: ClientSourceType::Hybrid,
        include_beatmaps: true,
        backup_online_ids: true,
        backup_local_beatmaps: false,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: true,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    };
    let t_lite = Instant::now();
    let lite_res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &lite_req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        Some(&mock_reader),
        &mut |_| {},
    )
    .unwrap();
    let lite_export_ms = t_lite.elapsed().as_secs_f64() * 1000.0;
    let lite_manifest_bytes = fs::metadata(&lite_path).unwrap().len();
    assert_eq!(lite_res.summary.total_beatmapsets, 2_400);
    assert_eq!(lite_res.summary.total_beatmaps, 9_600);
    assert_eq!(lite_res.summary.total_collections, 20);

    // Measure 5b: Bundle .partial/ export (100 local .osz + Chốt chặn 1 pinned .osz + 20 collections + 500 scores)
    let bundle_parent = export_dir.join("bundle_parent");
    fs::create_dir_all(&bundle_parent).unwrap();
    let bundle_req = UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: bundle_parent.to_string_lossy().into_owned(),
        },
        source_client: ClientSourceType::Hybrid,
        include_beatmaps: true,
        backup_online_ids: true,
        backup_local_beatmaps: true,
        package_all_beatmaps: false,
        backup_selected_map_replays: true,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: true,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    };
    let t_bundle = Instant::now();
    let bundle_res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &bundle_req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        Some(&mock_reader),
        &mut |_| {},
    )
    .unwrap();
    let bundle_export_ms = t_bundle.elapsed().as_secs_f64() * 1000.0;
    let bundle_manifest_path = Path::new(&bundle_res.summary.output_path).join("manifest.bbak");
    let bundle_manifest_bytes = fs::metadata(&bundle_manifest_path).unwrap().len();
    let parsed_manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(&bundle_manifest_path).unwrap()).unwrap();
    assert_eq!(parsed_manifest.sets.len(), 2_500);
    assert_eq!(parsed_manifest.collections.len(), 20);
    assert_eq!(parsed_manifest.scores.len(), 500);
    assert_eq!(parsed_manifest.pinned_dependencies.len(), 500);
    let locally_bundled_pins = parsed_manifest
        .pinned_dependencies
        .iter()
        .filter(|p| p.bundled_osz_file.is_some())
        .count();
    assert_eq!(locally_bundled_pins, 100);
    assert!(
        bundle_res.warnings.is_empty(),
        "Expected 0 warnings in 10k bundle export, got: {:?}",
        bundle_res.warnings
    );

    println!(
        "[PERF-10K] dataset: sets={TOTAL_SETS}, beatmaps={TOTAL_BEATMAPS}, collections=20(2000 md5s), scores=500(100 pinned)"
    );
    println!("[PERF-10K] init_and_ingest_ms={ingest_ms:.2}");
    println!(
        "[PERF-10K] compute_backup_estimate_ms={estimate_ms:.2} online_count={} local_count={} estimated_bytes={}",
        est.count, est.local_count, est.estimated_bytes
    );
    println!(
        "[PERF-10K] query_all_filtered_beatmapset_ids_ms={query_ids_ms:.2} returned_sets={}",
        all_ids.len()
    );
    println!(
        "[PERF-10K] compute_score_backup_preview_ms={score_preview_ms:.2} score_count={} pinned_set_count={} pinned_beatmap_count={}",
        score_preview.score_count, score_preview.pinned_set_count, score_preview.pinned_beatmap_count
    );
    println!(
        "[PERF-10K] lite_bbak_v3_export_ms={lite_export_ms:.2} manifest_bytes={lite_manifest_bytes}"
    );
    println!(
        "[PERF-10K] bundle_partial_export_ms={bundle_export_ms:.2} manifest_bytes={bundle_manifest_bytes} total_archive_bytes={} pinned_deps_total={} locally_bundled_pins={locally_bundled_pins}",
        bundle_res.summary.total_archive_bytes,
        parsed_manifest.pinned_dependencies.len()
    );
}
