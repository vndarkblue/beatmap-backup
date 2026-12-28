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

fn check_lazer_pinning_prefers_score_uuid_over_shared_set_metadata(package_all: bool) {
    let dir = tempfile::tempdir().unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();
    let storage = dir.path().join("lazer");
    let hash_a = "1111111111111111111111111111111111111111111111111111111111111111";
    let hash_b = "2222222222222222222222222222222222222222222222222222222222222222";
    let bytes_a =
        b"osu file format v14\n[Metadata]\nTitle:Version A\nBeatmapID:101\nBeatmapSetID:100\n";
    let bytes_b =
        b"osu file format v14\n[Metadata]\nTitle:Version B\nBeatmapID:101\nBeatmapSetID:100\n";
    for (hash, bytes) in [(hash_a, bytes_a.as_slice()), (hash_b, bytes_b.as_slice())] {
        let folder = storage.join("files").join(&hash[0..1]).join(&hash[0..2]);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(hash), bytes).unwrap();
    }
    let md5_a = bb_osu_db::compute_osu_md5(bytes_a);
    let md5_b = bb_osu_db::compute_osu_md5(bytes_b);
    c.execute_batch("INSERT INTO beatmapsets(id,title,artist,creator,status,folder_name,data_source,lazer_uuid) VALUES (100,'Shared','Artist','Mapper','ranked','','lazer_db','uuid-b');").unwrap();
    c.execute("INSERT INTO beatmaps(md5,id,beatmapset_id,version,status,is_locally_modified) VALUES (?1,101,100,'Hard','ranked',1)", [&md5_a]).unwrap();
    let mut record = score("s-lazer-a", &md5_a, 100, ClientSourceType::Lazer);
    record.beatmap_set_uuid = Some("uuid-a".to_string());
    upsert_scores(&mut c, &[record]).unwrap();
    let reader = Reader(LazerData {
        beatmap_sets: vec![
            make_lazer_set("uuid-a", 100, &md5_a, hash_a),
            make_lazer_set("uuid-b", 100, &md5_b, hash_b),
        ],
        ..Default::default()
    });
    let settings = AppSettings {
        osu_lazer_dir: Some(storage.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mut req = hybrid_replay_request(dir.path());
    req.source_client = ClientSourceType::Lazer;
    req.include_beatmaps = package_all;
    req.package_all_beatmaps = package_all;
    let res = execute_unified_backup_with_lazer_reader(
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
    let manifest: BbakManifestV3 = serde_json::from_slice(
        &fs::read(Path::new(&res.summary.output_path).join("manifest.bbak")).unwrap(),
    )
    .unwrap();
    if package_all {
        let existing = manifest
            .sets
            .iter()
            .find_map(|s| s.bundled_osz_file.as_ref());
        let pinned = manifest
            .pinned_dependencies
            .iter()
            .find_map(|p| p.bundled_osz_file.as_ref());
        assert!(existing.is_some(), "Expected the original set archive");
        assert_ne!(existing, pinned, "The score requires a different archive");
    }
    assert!(
        manifest
            .pinned_dependencies
            .iter()
            .any(|p| p.beatmap_md5 == md5_a && p.bundled_osz_file.is_some()),
        "Missing correct archive, warnings={:?}",
        res.warnings
    );
}

#[test]
fn lazer_pinning_prefers_score_uuid_over_shared_set_metadata() {
    check_lazer_pinning_prefers_score_uuid_over_shared_set_metadata(false);
}

#[test]
fn lazer_pinning_retries_when_existing_archive_has_another_version() {
    check_lazer_pinning_prefers_score_uuid_over_shared_set_metadata(true);
}

fn check_replay_destination_failure(standalone: bool) {
    let dir = tempfile::tempdir().unwrap();
    let stable = dir.path().join("stable");
    let output = dir.path().join("output");
    fs::create_dir_all(&stable).unwrap();
    fs::create_dir(&output).unwrap();
    let mut c = Connection::open_in_memory().unwrap();
    init_database(&c).unwrap();
    let blocked_name = if standalone {
        fs::create_dir(stable.join("Replays")).unwrap();
        fs::write(stable.join("Replays/example.osr"), b"replay").unwrap();
        "example.osr"
    } else {
        fs::write(stable.join("source.osr"), b"replay").unwrap();
        let mut record = score("s-stable", "missing-md5", 0, ClientSourceType::Stable);
        record.replay_file_path = Some("source.osr".to_string());
        record.has_replay_file = true;
        upsert_scores(&mut c, &[record]).unwrap();
        "s-stable.osr"
    };
    let settings = AppSettings {
        osu_stable_dir: Some(stable.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mut req = hybrid_replay_request(&output);
    req.source_client = ClientSourceType::Stable;
    req.include_orphaned_and_exported_replays = true;
    let mut prepared = false;
    let result = execute_unified_backup_with_lazer_reader(
        &mut c,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |progress| {
            if progress.stage == "prepare" {
                let partial = fs::read_dir(&output)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|ext| ext == "partial"))
                    .unwrap();
                fs::create_dir_all(partial.join("replays/stable").join(blocked_name)).unwrap();
                prepared = true;
            }
        },
    );
    assert!(prepared);
    assert!(matches!(result, Err(err) if err.code == bb_core::error::ErrorCode::IoError));
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        0,
        "Failed backup must roll back"
    );
}

#[test]
fn score_replay_destination_failure_rolls_back_bundle() {
    check_replay_destination_failure(false);
}

#[test]
fn standalone_replay_destination_failure_rolls_back_bundle() {
    check_replay_destination_failure(true);
}
