#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::unreadable_literal,
    clippy::assert_is_empty
)]
use bb_core::models::backup::*;
use bb_core::models::beatmap::BpmStats;
use bb_core::models::score::ScoreRecord;
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_realm::LazerNamedFile;
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerScore, LazerSkin,
};
use bb_osu_db::stable_db::{StableBeatmap, StableDatabase};
use bb_osu_db::{LazerDatabaseReader, OsuDbError};
use bb_sqlite::{init_database, upsert_scores};
use beatmap_backup_tauri::commands::backup::compute_backup_estimate;
use beatmap_backup_tauri::commands::multi_backup::{
    compute_score_backup_preview, execute_unified_backup_with_lazer_reader,
    scan_scores_with_lazer_reader,
};
use rusqlite::Connection;
use serde_json::json;
use std::{fs, path::Path, sync::atomic::AtomicBool};

struct Reader(LazerData);
impl LazerDatabaseReader for Reader {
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
        Ok(vec![])
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        Ok(vec![])
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        Ok(self.0.scores.clone())
    }
}
fn lazer_score(pending: bool) -> LazerScore {
    serde_json::from_value(json!({"id":"l1","online_id":123,"legacy_online_id":456,
      "beatmap_md5":"abc","beatmap_online_id":1,"beatmap_set_id":2,"beatmap_set_uuid":"uuid",
      "ruleset_id":0,"ruleset_short_name":"osu","user_name":"p","user_online_id":1,
      "total_score":123,"max_combo":12,"accuracy":0.99,"rank":"S","date":"2025-01-01T00:00:00Z",
      "mods_json":"[]","hash":"h","delete_pending":pending}))
    .unwrap()
}
fn db() -> Connection {
    let c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();
    c
}
fn score(id: &str, md5: &str, set: i32) -> ScoreRecord {
    serde_json::from_value(json!({"id":id,"beatmapMd5":md5,"beatmapOnlineId":1,
      "beatmapSetId":set,"rulesetId":0,"playerName":"p","totalScore":123,"maxCombo":12,
      "accuracy":1.0,"rank":"X","date":"2025-01-01T00:00:00Z","dateTicks":638712864000000000_i64,
      "mods":0,"modsJson":null,"replayHash":"","hasReplayFile":false,
      "replayFilePath":null,"isLazerScore":false,"source":"stable",
      "c300":100,"c100":2,"c50":1,"geki":0,"katu":0,"miss":1,"perfect":false,
      "onlineScoreId":987,"additionalMods":0.5,"scoreVersion":20240101,"hpGraph":"graph"}))
    .unwrap()
}
fn seed(c: &mut Connection, root: &Path) -> (String, String) {
    let map=b"osu file format v14\n\n[General]\nMode:0\n\n[Metadata]\nTitle:Test\nArtist:Test\nCreator:Test\nVersion:Hard\nBeatmapID:101\nBeatmapSetID:100\n";
    let other =
        b"osu file format v14\n\n[Metadata]\nTitle:Other\nBeatmapID:201\nBeatmapSetID:200\n";
    let md5 = bb_osu_db::compute_osu_md5(map);
    let md2 = bb_osu_db::compute_osu_md5(other);
    for (folder, bytes) in [
        ("100 Test", map.as_slice()),
        ("200 Other", other.as_slice()),
        ("300 New", other.as_slice()),
    ] {
        let d = root.join("Songs").join(folder);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("map.osu"), bytes).unwrap();
    }
    c.execute_batch("INSERT INTO beatmapsets(id,title,artist,creator,status,folder_name,data_source,disk_size_bytes) VALUES (100,'Test','Test','Test','unranked','100 Test','osu_db',100),(200,'Other','Other','Test','ranked','200 Other','osu_db',100),(300,'New','Test','Test','ranked','300 New','osu_db',100);").unwrap();
    for (hash, id, set, status) in [
        (&md5, 101, 100, "unranked"),
        (&md2, 201, 200, "ranked"),
        (&"new".to_string(), 0, 300, "unranked"),
    ] {
        c.execute(
            "INSERT INTO beatmaps(md5,id,beatmapset_id,version,status) VALUES (?1,?2,?3,'Hard',?4)",
            rusqlite::params![hash, id, set, status],
        )
        .unwrap();
    }
    let has_flag: bool = c
        .query_row(
            "SELECT count(*) FROM pragma_table_info('beatmaps') WHERE name='is_locally_modified'",
            [],
            |r| r.get::<_, i64>(0),
        )
        .unwrap()
        > 0;
    if has_flag {
        c.execute(
            "UPDATE beatmaps SET is_locally_modified=1 WHERE beatmapset_id=100",
            [],
        )
        .unwrap();
    }
    upsert_scores(c, &[score("s1", &md5, 100), score("s2", &md2, 200)]).unwrap();
    (md5, md2)
}
fn request(root: &Path) -> UnifiedBackupRequest {
    serde_json::from_value(json!({"target":{"mode":"directoryBundle","parentDirectory":root.to_string_lossy()},
    "sourceClient":"stable","includeBeatmaps":false,"backupOnlineIds":false,"backupLocalBeatmaps":false,
    "packageAllBeatmaps":false,"backupSelectedMapReplays":true,"includeOrphanedAndExportedReplays":false,
    "selectedSetIds":null,"selectedSkinIds":null,"mergeDuplicateSkins":false,"includeCollections":false,
    "filterBeatmapsByCollections":false,"mergeCollectionNames":false,"selectedCollectionKeys":null})).unwrap()
}
fn settings(root: &Path) -> AppSettings {
    AppSettings {
        osu_stable_dir: Some(root.to_string_lossy().into_owned()),
        ..Default::default()
    }
}
fn export(c: &mut Connection, root: &Path, req: &UnifiedBackupRequest) -> UnifiedBackupResult {
    execute_unified_backup_with_lazer_reader(
        c,
        &settings(root),
        req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&Reader(LazerData::default())),
        &mut |_| {},
    )
    .unwrap()
}
fn manifest(result: &UnifiedBackupResult) -> BbakManifestV3 {
    serde_json::from_slice(
        &fs::read(Path::new(&result.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap()
}

#[test]
fn tc11_scan_scores_computes_lossless_metadata_filters_delete_pending_rejects_hybrid_and_guards_process(
) {
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    let reader = Reader(LazerData {
        scores: vec![lazer_score(false), lazer_score(true)],
        ..Default::default()
    });
    let rows = scan_scores_with_lazer_reader(
        &mut c,
        ClientSourceType::Lazer,
        dir.path(),
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        serde_json::to_value(&rows[0]).unwrap()["onlineScoreId"],
        123
    );
    let entry = bb_osu_db::scores_db::StableScoreEntry {
        play_mode: 0,
        version: 20240101,
        beatmap_md5: "abc".into(),
        player_name: "p".into(),
        replay_hash: "hash".into(),
        c300: 100,
        c100: 0,
        c50: 0,
        geki: 0,
        katu: 0,
        miss: 0,
        total_score: 123,
        max_combo: 100,
        perfect: true,
        mods: 0,
        hp_graph: "graph".into(),
        date_ticks: 638712864000000000,
        online_score_id: 987,
        additional_mods: None,
    };
    let stable_db = bb_osu_db::scores_db::StableScoresDatabase {
        version: 20240101,
        scores_by_beatmap: [("abc".into(), vec![entry])].into_iter().collect(),
    };
    bb_osu_db::scores_db::write_stable_scores_db(dir.path().join("scores.db"), &stable_db, false)
        .unwrap();
    let stable = scan_scores_with_lazer_reader(
        &mut c,
        ClientSourceType::Stable,
        dir.path(),
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    assert_eq!(stable.len(), 1);
    let value = serde_json::to_value(&stable[0]).unwrap();
    assert_eq!(value["c300"], 100);
    assert_eq!(value["dateTicks"], 638712864000000000_i64);
    assert_eq!(value["onlineScoreId"], 987);
    assert_eq!(stable[0].accuracy, 1.0);
    assert!(scan_scores_with_lazer_reader(
        &mut c,
        ClientSourceType::Hybrid,
        dir.path(),
        Some(&reader),
        &|_, _, _| Ok(())
    )
    .is_err());
    assert!(scan_scores_with_lazer_reader(
        &mut c,
        ClientSourceType::Lazer,
        dir.path(),
        Some(&reader),
        &|_, _, _| Err(bb_fs::FsError::OsuProcessRunning {
            process_name: "test".into()
        })
    )
    .is_err());
}

#[test]
fn tc12_sync_preserves_is_locally_modified_and_skips_in_place_edited_without_exported_scores() {
    let sync_dir = tempfile::tempdir().unwrap();
    let mut sync_conn = db();
    let mut edited = make_stable_bm("edited", 101, 100, "Test", "Test", "100 Test");
    edited.submission_status = 1;
    let stable = StableDatabase {
        version: 20240101,
        folder_count: 1,
        account_unlocked: true,
        unlock_date: 0,
        username: "p".into(),
        beatmaps: vec![edited],
        permissions: 0,
    };
    beatmap_backup_tauri::commands::database::ingest_stable_db_with_guard(
        &mut sync_conn,
        sync_dir.path(),
        stable,
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let flag: bool = sync_conn
        .query_row(
            "SELECT is_locally_modified FROM beatmaps WHERE md5='edited'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(flag);

    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    seed(&mut c, dir.path());
    let options = BackupEstimateOptions {
        stable: true,
        backup_local_beatmaps: true,
        ..Default::default()
    };
    let estimate = compute_backup_estimate(&c, &settings(dir.path()), &options).unwrap();
    assert_eq!(estimate.local_count, 1);
    let mut req = request(dir.path());
    req.include_beatmaps = true;
    req.backup_local_beatmaps = true;
    req.backup_selected_map_replays = false;
    let m = manifest(&export(&mut c, dir.path(), &req));
    assert!(m
        .sets
        .iter()
        .any(|s| s.id == 300 && s.bundled_osz_file.is_some()));
    assert!(!m
        .sets
        .iter()
        .any(|s| s.id == 100 && s.bundled_osz_file.is_some()));
    req.backup_selected_map_replays = true;
    req.selected_set_ids = Some(vec![200]);
    let m = manifest(&export(&mut c, dir.path(), &req));
    assert!(!m
        .pinned_dependencies
        .iter()
        .any(|p| p.beatmap_set_id == 100));
}

#[test]
fn tc13_export_scores_filters_by_source_and_scope_and_avoids_duplicate_packaging() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    let (_, md2) = seed(&mut c, dir.path());
    let mut lazer = score("l1", &md2, 200);
    lazer.source = ClientSourceType::Lazer;
    lazer.is_lazer_score = true;
    upsert_scores(&mut c, &[lazer]).unwrap();
    let mut req = request(dir.path());
    req.selected_set_ids = Some(vec![200]);
    let m = manifest(&export(&mut c, dir.path(), &req));
    assert_eq!(m.scores.len(), 1);
    assert_eq!(m.scores[0].id, "s2");
    req.selected_set_ids = Some(vec![]);
    let m = manifest(&export(&mut c, dir.path(), &req));
    assert!(m.scores.is_empty());
    let hash = "1111111111111111111111111111111111111111111111111111111111111111";
    let storage = dir.path().join("lazer");
    let blob_dir = storage.join("files/1/11");
    fs::create_dir_all(&blob_dir).unwrap();
    let bytes = b"osu file format v14\n[Metadata]\nTitle:Lazer\nBeatmapID:0\nBeatmapSetID:-1\n";
    fs::write(blob_dir.join(hash), bytes).unwrap();
    let md5 = bb_osu_db::compute_osu_md5(bytes);
    let set = make_lazer_set(
        "aaaa1111-0000-0000-0000-000000000001",
        -1,
        "Artist",
        "Lazer",
        &md5,
        vec![LazerNamedFile {
            filename: "map.osu".into(),
            file_hash: hash.into(),
        }],
    );
    let reader = Reader(LazerData {
        beatmap_sets: vec![set],
        ..Default::default()
    });
    beatmap_backup_tauri::commands::database::sync_lazer_with_reader(&mut c, &storage, &reader)
        .unwrap();
    let mut row = score("local-lazer", &md5, 0);
    row.source = ClientSourceType::Lazer;
    row.is_lazer_score = true;
    upsert_scores(&mut c, &[row]).unwrap();
    let mut req = request(dir.path());
    req.source_client = ClientSourceType::Lazer;
    let settings = AppSettings {
        osu_lazer_dir: Some(storage.to_string_lossy().into_owned()),
        ..settings(dir.path())
    };
    let result = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();
    let m = manifest(&result);
    let pin = m
        .pinned_dependencies
        .iter()
        .find(|p| p.beatmap_md5 == md5)
        .unwrap();
    let rel = pin.bundled_osz_file.as_ref().unwrap();
    assert!(rel.starts_with("beatmaps/lazer/"));
    assert!(Path::new(&result.summary.output_path).join(rel).is_file());
}

#[test]
fn tc14_chot_chan_1_verifies_exact_md5_in_osz_and_passes_step1_step2_restore_inspection() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    let (md5, _) = seed(&mut c, dir.path());
    let req = request(dir.path());
    let result = export(&mut c, dir.path(), &req);
    let m = manifest(&result);
    let inspection = bb_osu_db::inspect_restore_bundle_logic(
        Path::new(&result.summary.output_path),
        ClientSourceType::Stable,
        &dir.path().join("fresh"),
    )
    .unwrap();
    assert!(inspection.step1.bundled_osz_count >= 1 && inspection.step1.bundled_osz_bytes > 0);
    assert!(inspection.step2.replays_safe >= 1);
    assert!(m
        .pinned_dependencies
        .iter()
        .any(|p| p.beatmap_md5 == md5 && p.bundled_osz_file.is_some()));
    fs::write(dir.path().join("Songs/100 Test/map.osu"), b"changed again").unwrap();
    let result = export(&mut c, dir.path(), &req);
    let m = manifest(&result);
    assert!(!m
        .pinned_dependencies
        .iter()
        .any(|p| p.beatmap_md5 == md5 && p.bundled_osz_file.is_some()));
    assert!(!result.warnings.is_empty());
    let inspection = bb_osu_db::inspect_restore_bundle_logic(
        Path::new(&result.summary.output_path),
        ClientSourceType::Stable,
        &dir.path().join("fresh"),
    )
    .unwrap();
    assert_eq!(inspection.step2.replays_safe, 0);
}

#[test]
fn tc15_export_scores_enforces_process_guard_rollback_and_tier2_warnings() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    seed(&mut c, dir.path());
    let req = request(dir.path());
    let result = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings(dir.path()),
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| {
            Err(bb_fs::FsError::OsuProcessRunning {
                process_name: "test".into(),
            })
        },
        Some(&Reader(LazerData::default())),
        &mut |_| {},
    );
    assert!(result.is_err());
    assert_eq!(
        fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().contains(".partial"))
            .count(),
        0
    );
    fs::remove_dir_all(dir.path().join("Songs/100 Test")).unwrap();
    let result = export(&mut c, dir.path(), &req);
    assert!(!result.warnings.is_empty());
}

#[test]
fn tc16_compute_score_backup_preview_scopes_counts_and_bytes_accurately() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    seed(&mut c, dir.path());
    let options = ScoreBackupPreviewOptions {
        source_client: ClientSourceType::Stable,
        selected_set_ids: None,
        include_orphaned_and_exported_replays: false,
    };
    let all = compute_score_backup_preview(&c, &settings(dir.path()), &options).unwrap();
    assert_eq!((all.score_count, all.pinned_set_count), (2, 1));
    let clean = compute_score_backup_preview(
        &c,
        &settings(dir.path()),
        &ScoreBackupPreviewOptions {
            selected_set_ids: Some(vec![200]),
            ..options
        },
    )
    .unwrap();
    assert_eq!(
        (
            clean.score_count,
            clean.pinned_set_count,
            clean.pinned_estimated_bytes
        ),
        (1, 0, 0)
    );
}

#[test]
fn tc17_lazer_sidecar_score_preserves_beatmap_set_id_and_uuid_without_breaking_golden() {
    let value = serde_json::to_value(lazer_score(false)).unwrap();
    assert_eq!(value["beatmap_set_id"], 2);
    assert_eq!(value["beatmap_set_uuid"], "uuid");
    let dir = tempfile::tempdir().unwrap();
    let mut c = db();
    let reader = Reader(LazerData {
        scores: vec![lazer_score(false)],
        ..Default::default()
    });
    let rows = scan_scores_with_lazer_reader(
        &mut c,
        ClientSourceType::Lazer,
        dir.path(),
        Some(&reader),
        &|_, _, _| Ok(()),
    )
    .unwrap();
    let row = serde_json::to_value(&rows[0]).unwrap();
    assert_eq!(row["beatmapSetId"], 2);
    assert_eq!(row["onlineScoreId"], 123);
    assert_eq!(row["beatmapSetUuid"], "uuid");
}

fn make_stable_bm(
    md5: &str,
    map_id: i32,
    set_id: i32,
    artist: &str,
    title: &str,
    folder_name: &str,
) -> StableBeatmap {
    StableBeatmap {
        artist_roman: artist.to_string(),
        artist_unicode: artist.to_string(),
        title_roman: title.to_string(),
        title_unicode: title.to_string(),
        creator: "Mapper".to_string(),
        diff_name: "Hard".to_string(),
        audio_file_name: "audio.mp3".to_string(),
        md5: md5.to_string(),
        osu_file_name: "map.osu".to_string(),
        submission_status: 0,
        canonical_status: BeatmapStatus::Unranked,
        status_label: "Unknown",
        circles: 100,
        sliders: 50,
        spinners: 1,
        last_edit_time: 0,
        ar: 8.0,
        cs: 4.0,
        hp: 5.0,
        od: 7.0,
        slider_velocity: 1.4,
        stars_by_mode: [
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        ],
        star_rating: 4.0,
        drain_time_sec: 120,
        total_time_ms: 130_000,
        preview_time_ms: 10_000,
        timing_points: Vec::new(),
        bpm_stats: BpmStats {
            main_bpm: 180.0,
            min_bpm: 180.0,
            max_bpm: 180.0,
        },
        map_id,
        mapset_id: set_id,
        thread_id: 0,
        osu_grade: 9,
        taiko_grade: 9,
        catch_grade: 9,
        mania_grade: 9,
        local_offset: 0,
        stack_leniency: 0.7,
        play_mode: 0,
        source: String::new(),
        tags: String::new(),
        online_offset: 0,
        title_font: String::new(),
        unplayed: true,
        last_played: 0,
        is_osz2: false,
        folder_name: folder_name.to_string(),
        last_checked_repo: 0,
        ignore_hit_sounds: false,
        ignore_skin: false,
        disable_storyboard: false,
        disable_video: false,
        visual_override: false,
        last_modification_time: 0,
        mania_scroll_speed: 0,
    }
}
use std::collections::HashMap;

fn make_lazer_set(
    uuid: &str,
    online_id: i32,
    artist: &str,
    title: &str,
    md5: &str,
    files: Vec<LazerNamedFile>,
) -> LazerBeatmapSet {
    LazerBeatmapSet {
        id: uuid.to_string(),
        online_id,
        date_added: String::new(),
        date_submitted: None,
        date_ranked: None,
        status: if online_id > 0 { 1 } else { -2 },
        canonical_status: if online_id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Graveyard
        },
        status_label: if online_id > 0 { "Ranked" } else { "Graveyard" },
        delete_pending: false,
        hash: uuid.to_string(),
        protected: false,
        files,
        beatmaps: vec![LazerBeatmap {
            id: format!("bm-{uuid}"),
            beatmap_set_id: online_id,
            difficulty_name: "Insane".to_string(),
            ruleset_id: 0,
            ruleset_short_name: "osu".to_string(),
            drain_rate: 5.0,
            circle_size: 4.0,
            overall_difficulty: 8.0,
            approach_rate: 9.0,
            slider_multiplier: 1.4,
            slider_tick_rate: 1.0,
            title: title.to_string(),
            title_unicode: title.to_string(),
            artist: artist.to_string(),
            artist_unicode: artist.to_string(),
            creator: "Mapper".to_string(),
            creator_id: 0,
            source: String::new(),
            tags: String::new(),
            preview_time: 0,
            audio_file: "audio.mp3".to_string(),
            background_file: String::new(),
            status: if online_id > 0 { 1 } else { -2 },
            canonical_status: if online_id > 0 {
                BeatmapStatus::Ranked
            } else {
                BeatmapStatus::Graveyard
            },
            status_label: if online_id > 0 { "Ranked" } else { "Graveyard" },
            online_id: if online_id > 0 { online_id * 10 } else { -1 },
            length: 120_000.0,
            bpm: 180.0,
            hash: md5.to_string(),
            star_rating: 5.0,
            md5: md5.to_string(),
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
        }],
    }
}
