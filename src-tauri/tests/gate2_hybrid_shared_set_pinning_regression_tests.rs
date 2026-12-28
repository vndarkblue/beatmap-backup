#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::backup::*;
use bb_core::models::score::ScoreRecord;
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerNamedFile, LazerScore,
    LazerSkin,
};
use bb_osu_db::{LazerDatabaseReader, OsuDbError};
use bb_sqlite::{init_database, upsert_scores};
use beatmap_backup_tauri::commands::multi_backup::execute_unified_backup_with_lazer_reader;
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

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

fn score(id: &str, md5: &str, set_id: i32, source: ClientSourceType) -> ScoreRecord {
    serde_json::from_value(json!({
        "id": id,
        "beatmapMd5": md5,
        "beatmapOnlineId": 101,
        "beatmapSetId": set_id,
        "rulesetId": 0,
        "playerName": "p",
        "totalScore": 123,
        "maxCombo": 12,
        "accuracy": 1.0,
        "rank": "X",
        "date": "2025-01-01T00:00:00Z",
        "dateTicks": 638_712_864_000_000_000_i64,
        "mods": 0,
        "modsJson": null,
        "replayHash": "",
        "hasReplayFile": false,
        "replayFilePath": null,
        "isLazerScore": source == ClientSourceType::Lazer,
        "source": match source {
            ClientSourceType::Lazer => "lazer",
            _ => "stable",
        },
        "c300": 100,
        "c100": 0,
        "c50": 0,
        "geki": 0,
        "katu": 0,
        "miss": 0,
        "perfect": true,
        "onlineScoreId": 0
    }))
    .unwrap()
}

fn make_lazer_set(uuid: &str, online_id: i32, md5: &str, hash: &str) -> LazerBeatmapSet {
    LazerBeatmapSet {
        id: uuid.to_string(),
        online_id,
        date_added: String::new(),
        date_submitted: None,
        date_ranked: None,
        status: 1,
        canonical_status: BeatmapStatus::Ranked,
        status_label: "Ranked",
        delete_pending: false,
        hash: uuid.to_string(),
        protected: false,
        files: vec![LazerNamedFile {
            filename: "map.osu".to_string(),
            file_hash: hash.to_string(),
        }],
        beatmaps: vec![LazerBeatmap {
            id: format!("bm-{uuid}"),
            beatmap_set_id: online_id,
            difficulty_name: "Hard".to_string(),
            ruleset_id: 0,
            ruleset_short_name: "osu".to_string(),
            drain_rate: 5.0,
            circle_size: 4.0,
            overall_difficulty: 8.0,
            approach_rate: 9.0,
            slider_multiplier: 1.4,
            slider_tick_rate: 1.0,
            title: "Shared".to_string(),
            title_unicode: "Shared".to_string(),
            artist: "Artist".to_string(),
            artist_unicode: "Artist".to_string(),
            creator: "Mapper".to_string(),
            creator_id: 0,
            source: String::new(),
            tags: String::new(),
            preview_time: 0,
            audio_file: String::new(),
            background_file: String::new(),
            status: 1,
            canonical_status: BeatmapStatus::Ranked,
            status_label: "Ranked",
            online_id: 101,
            length: 1000.0,
            bpm: 180.0,
            hash: md5.to_string(),
            star_rating: 4.0,
            md5: md5.to_string(),
            online_md5: String::new(),
            last_local_update: None,
            last_online_update: None,
            hidden: false,
            end_time_object_count: 10,
            total_object_count: 10,
            last_played: None,
            beat_divisor: 4,
            editor_timestamp: None,
            audio_offset: 0.0,
        }],
    }
}

fn hybrid_replay_request(root: &Path) -> UnifiedBackupRequest {
    serde_json::from_value(json!({
        "target": { "mode": "directoryBundle", "parentDirectory": root.to_string_lossy() },
        "sourceClient": "hybrid",
        "includeBeatmaps": false,
        "backupOnlineIds": false,
        "backupLocalBeatmaps": false,
        "packageAllBeatmaps": false,
        "backupSelectedMapReplays": true,
        "includeOrphanedAndExportedReplays": false,
        "selectedSetIds": null,
        "selectedSkinIds": null,
        "mergeDuplicateSkins": false,
        "includeCollections": false,
        "filterBeatmapsByCollections": false,
        "mergeCollectionNames": false,
        "selectedCollectionKeys": null
    }))
    .unwrap()
}

#[test]
fn hybrid_stable_score_on_lazer_synced_shared_set_pins_osz() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();

    let storage = dir.path().join("lazer");
    let hash = "1111111111111111111111111111111111111111111111111111111111111111";
    let blob_dir = storage.join("files/1/11");
    fs::create_dir_all(&blob_dir).unwrap();
    let map_bytes =
        b"osu file format v14\n[Metadata]\nTitle:Shared\nBeatmapID:101\nBeatmapSetID:100\n";
    fs::write(blob_dir.join(hash), map_bytes).unwrap();
    let md5 = bb_osu_db::compute_osu_md5(map_bytes);

    c.execute_batch(
        "INSERT INTO beatmapsets(id, title, artist, creator, status, folder_name, data_source, lazer_uuid)
         VALUES (100, 'Shared', 'Artist', 'Mapper', 'ranked', '', 'lazer_db', 'uuid-100');",
    )
    .unwrap();
    c.execute(
        "INSERT INTO beatmaps(md5, id, beatmapset_id, version, status, is_locally_modified)
         VALUES (?1, 101, 100, 'Hard', 'ranked', 1)",
        [&md5],
    )
    .unwrap();
    upsert_scores(
        &mut c,
        &[score("s-stable", &md5, 100, ClientSourceType::Stable)],
    )
    .unwrap();

    let reader = Reader(LazerData {
        beatmap_sets: vec![make_lazer_set("uuid-100", 100, &md5, hash)],
        ..Default::default()
    });
    let settings = AppSettings {
        osu_stable_dir: Some(dir.path().to_string_lossy().into_owned()),
        osu_lazer_dir: Some(storage.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let res = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &hybrid_replay_request(dir.path()),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();

    let manifest: BbakManifestV3 = serde_json::from_slice(
        &fs::read(Path::new(&res.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    assert!(
        manifest
            .pinned_dependencies
            .iter()
            .any(|p| p.beatmap_md5 == md5 && p.bundled_osz_file.is_some()),
        "Expected Chot Chan 1 to package .osz from Lazer beatmapset metadata when Stable score shares set_id=100; warnings={:?}",
        res.warnings
    );
}

#[test]
fn hybrid_lazer_score_on_stable_synced_shared_set_pins_osz() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();

    let songs = dir.path().join("Songs/100 Shared");
    fs::create_dir_all(&songs).unwrap();
    let map_bytes =
        b"osu file format v14\n[Metadata]\nTitle:Shared\nBeatmapID:101\nBeatmapSetID:100\n";
    fs::write(songs.join("map.osu"), map_bytes).unwrap();
    let md5 = bb_osu_db::compute_osu_md5(map_bytes);

    c.execute_batch(
        "INSERT INTO beatmapsets(id, title, artist, creator, status, folder_name, data_source, lazer_uuid)
         VALUES (100, 'Shared', 'Artist', 'Mapper', 'ranked', '100 Shared', 'osu_db', NULL);",
    )
    .unwrap();
    c.execute(
        "INSERT INTO beatmaps(md5, id, beatmapset_id, version, status, is_locally_modified)
         VALUES (?1, 101, 100, 'Hard', 'ranked', 1)",
        [&md5],
    )
    .unwrap();
    upsert_scores(
        &mut c,
        &[score("s-lazer", &md5, 100, ClientSourceType::Lazer)],
    )
    .unwrap();

    let reader = Reader(LazerData::default());
    let settings = AppSettings {
        osu_stable_dir: Some(dir.path().to_string_lossy().into_owned()),
        osu_lazer_dir: Some(dir.path().join("lazer").to_string_lossy().into_owned()),
        ..Default::default()
    };

    let res = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &hybrid_replay_request(dir.path()),
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();

    let manifest: BbakManifestV3 = serde_json::from_slice(
        &fs::read(Path::new(&res.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    assert!(
        manifest
            .pinned_dependencies
            .iter()
            .any(|p| p.beatmap_md5 == md5 && p.bundled_osz_file.is_some()),
        "Expected Chot Chan 1 to package .osz from Stable Songs folder when Lazer score shares set_id=100; warnings={:?}",
        res.warnings
    );
}

struct FailingScoresReader;
impl LazerDatabaseReader for FailingScoresReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        Err(OsuDbError::Sidecar("sidecar crashed".to_string()))
    }
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        Ok(vec![])
    }
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        Ok(vec![])
    }
    fn read_beatmaps_by_md5s(&self, _: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(vec![])
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        Ok(vec![])
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        Err(OsuDbError::Sidecar("sidecar crashed".to_string()))
    }
}

#[test]
fn p1_osz_destination_io_returns_fatal_destination_error() {
    let dir = tempfile::tempdir().unwrap();
    let songs = dir.path().join("Songs/100 Set");
    fs::create_dir_all(&songs).unwrap();
    fs::write(songs.join("map.osu"), b"osu file format v14\n").unwrap();

    // Passing a directory as the destination file triggers a deterministic destination write/rename failure.
    let dest_blocker = dir.path().join("dest_is_dir.osz");
    fs::create_dir_all(&dest_blocker).unwrap();

    let stable_err = bb_fs::packaging::package_beatmap_osz(&songs, &dest_blocker).unwrap_err();
    assert!(
        matches!(stable_err, bb_fs::FsError::DestinationIo { .. }),
        "Expected FsError::DestinationIo, got {stable_err:?}"
    );

    let storage = dir.path().join("lazer");
    let hash = "2222222222222222222222222222222222222222222222222222222222222222";
    let blob_dir = storage.join("files/2/22");
    fs::create_dir_all(&blob_dir).unwrap();
    fs::write(blob_dir.join(hash), b"osu file format v14\n").unwrap();
    let set = make_lazer_set("uuid-dest-io", 100, "md5", hash);

    let lazer_err =
        bb_osu_db::lazer_export::export_lazer_beatmapset_osz_to_path(&storage, &set, &dest_blocker)
            .unwrap_err();
    assert!(
        matches!(lazer_err, OsuDbError::DestinationIo { .. }),
        "Expected OsuDbError::DestinationIo, got {lazer_err:?}"
    );
}

#[test]
fn p1_auto_populate_propagates_corrupt_scores_db_and_lazer_sidecar_errors() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();

    // Corrupt Stable scores.db must fail backup instead of completing with 0 scores.
    fs::write(dir.path().join("scores.db"), b"\x01\x02").unwrap();
    let mut stable_req = hybrid_replay_request(dir.path());
    stable_req.source_client = ClientSourceType::Stable;
    let stable_settings = AppSettings {
        osu_stable_dir: Some(dir.path().to_string_lossy().into_owned()),
        ..Default::default()
    };
    let stable_outcome = execute_unified_backup_with_lazer_reader(
        &mut c,
        &stable_settings,
        &stable_req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    );
    assert!(
        stable_outcome.is_err(),
        "Expected corrupt scores.db to abort score export instead of silently succeeding"
    );

    // Failing Lazer sidecar reader must fail backup instead of completing with 0 scores.
    let mut lazer_req = hybrid_replay_request(dir.path());
    lazer_req.source_client = ClientSourceType::Lazer;
    let lazer_settings = AppSettings {
        osu_lazer_dir: Some(dir.path().join("lazer").to_string_lossy().into_owned()),
        ..Default::default()
    };
    let lazer_outcome = execute_unified_backup_with_lazer_reader(
        &mut c,
        &lazer_settings,
        &lazer_req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&FailingScoresReader),
        &mut |_| {},
    );
    assert!(
        lazer_outcome.is_err(),
        "Expected Lazer sidecar read error to abort score export instead of silently succeeding"
    );
}

#[test]
fn p1_collection_filter_exports_only_scores_for_exact_collection_md5s() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();

    c.execute_batch(
        "INSERT INTO beatmapsets(id, title, artist, creator, status, folder_name, data_source)
         VALUES (100, 'MultiDiff', 'Artist', 'Mapper', 'ranked', '100 MultiDiff', 'osu_db');
         INSERT INTO beatmaps(md5, id, beatmapset_id, version, status)
         VALUES ('md5_in_col', 101, 100, 'Hard', 'ranked'),
                ('md5_out_col', 102, 100, 'Insane', 'ranked');
         INSERT INTO collection_catalog(collection_source, collection_name)
         VALUES ('stable', 'Favs');
         INSERT INTO collection_map_cache(collection_name, md5, collection_source)
         VALUES ('Favs', 'md5_in_col', 'stable');",
    )
    .unwrap();
    upsert_scores(
        &mut c,
        &[
            score("s-in", "md5_in_col", 100, ClientSourceType::Stable),
            score("s-out", "md5_out_col", 100, ClientSourceType::Stable),
        ],
    )
    .unwrap();

    let mut req = hybrid_replay_request(dir.path());
    req.source_client = ClientSourceType::Stable;
    req.filter_beatmaps_by_collections = true;
    req.selected_collection_keys = Some(vec!["stable:Favs".to_string()]);
    let settings = AppSettings {
        osu_stable_dir: Some(dir.path().to_string_lossy().into_owned()),
        ..Default::default()
    };

    let res = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    )
    .unwrap();

    let manifest: BbakManifestV3 = serde_json::from_slice(
        &fs::read(Path::new(&res.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    let exported_ids: Vec<&str> = manifest.scores.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(exported_ids, vec!["s-in"]);
}

#[test]
fn p2_lazer_beatmap_set_uuid_roundtrips_through_sqlite_and_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();

    c.execute_batch(
        "INSERT INTO beatmapsets(id, title, artist, creator, status, folder_name, data_source)
         VALUES (200, 'Online', 'Artist', 'Mapper', 'ranked', '', 'lazer_db');
         INSERT INTO beatmaps(md5, id, beatmapset_id, version, status)
         VALUES ('md5_lazer', 201, 200, 'Hard', 'ranked');",
    )
    .unwrap();

    let mut lazer_score = score("s-uuid", "md5_lazer", 200, ClientSourceType::Lazer);
    lazer_score.beatmap_set_uuid = Some("uuid-lazer-score-999".to_string());
    upsert_scores(&mut c, &[lazer_score]).unwrap();

    let stored = bb_sqlite::get_all_scores(&c).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].beatmap_set_uuid.as_deref(),
        Some("uuid-lazer-score-999")
    );

    let mut req = hybrid_replay_request(dir.path());
    req.source_client = ClientSourceType::Lazer;
    let settings = AppSettings {
        osu_lazer_dir: Some(dir.path().join("lazer").to_string_lossy().into_owned()),
        ..Default::default()
    };

    let res = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&Reader(LazerData::default())),
        &mut |_| {},
    )
    .unwrap();

    let manifest: BbakManifestV3 = serde_json::from_slice(
        &fs::read(Path::new(&res.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest.scores.len(), 1);
    assert_eq!(
        manifest.scores[0].beatmap_set_uuid.as_deref(),
        Some("uuid-lazer-score-999")
    );
}
