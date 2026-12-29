#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names
)]

use bb_core::error::ErrorCode;
use bb_core::models::backup::{
    BackupEstimateOptions, BackupObjectKind, BackupOutputTarget, BbakManifestV3, ClientSourceType,
    ScoreBackupPreviewOptions, UnifiedBackupRequest,
};
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord, BeatmapSource, GameMode};
use bb_core::models::score::ScoreRecord;
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerNamedFile,
    LazerScore, LazerSkin,
};
use bb_osu_db::{compute_osu_md5, OsuDbError};
use bb_sqlite::{init_database, register_normalize_function, upsert_beatmapsets, upsert_scores};
use beatmap_backup_tauri::commands::backup::compute_backup_estimate;
use beatmap_backup_tauri::commands::multi_backup::{
    compute_score_backup_preview, execute_unified_backup_with_lazer_reader,
};
use rusqlite::Connection;
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::tempdir;

fn open_memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    register_normalize_function(&conn).unwrap();
    conn
}

fn make_set(
    id: i64,
    artist: &str,
    title: &str,
    folder_name: &str,
    data_source: BeatmapSource,
    lazer_uuid: Option<&str>,
    disk_size_bytes: Option<u64>,
) -> BeatmapSetRecord {
    BeatmapSetRecord {
        id,
        title: title.to_string(),
        title_unicode: title.to_string(),
        artist: artist.to_string(),
        artist_unicode: artist.to_string(),
        creator: "Mapper".to_string(),
        source: String::new(),
        tags: String::new(),
        status: if id > 0 {
            BeatmapStatus::Ranked
        } else {
            BeatmapStatus::Unranked
        },
        bpm: 180.0,
        folder_name: folder_name.to_string(),
        audio_filename: "audio.mp3".to_string(),
        background_file: String::new(),
        preview_time: 0,
        has_video: false,
        has_storyboard: false,
        last_updated: String::new(),
        added_at: 0,
        data_source,
        lazer_uuid: lazer_uuid.map(str::to_string),
        search_text: String::new(),
        disk_size_bytes,
    }
}

fn make_bm(
    md5: &str,
    id: i64,
    set_id: i64,
    diff: &str,
    data_source: BeatmapSource,
    is_locally_modified: bool,
) -> BeatmapRecord {
    BeatmapRecord {
        md5: md5.to_string(),
        id,
        beatmapset_id: set_id,
        version: diff.to_string(),
        mode: GameMode::Osu,
        stars: 5.0,
        ar: 9.0,
        cs: 4.0,
        hp: 6.0,
        od: 8.0,
        bpm: 180.0,
        min_bpm: 180.0,
        max_bpm: 180.0,
        total_length: 120,
        hit_length: 110,
        total_duration_ms: Some(120_000),
        playable_duration_ms: None,
        drain_duration_ms: Some(110_000),
        circles: 200,
        sliders: 100,
        spinners: 2,
        max_combo: None,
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

fn make_lazer_set(uuid: &str, online_id: i32, md5: &str, hash: &str) -> LazerBeatmapSet {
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
            title: "Title".to_string(),
            title_unicode: "Title".to_string(),
            artist: "Artist".to_string(),
            artist_unicode: "Artist".to_string(),
            creator: "Mapper".to_string(),
            creator_id: 0,
            source: String::new(),
            tags: String::new(),
            preview_time: 0,
            audio_file: String::new(),
            background_file: String::new(),
            status: if online_id > 0 { 1 } else { -2 },
            canonical_status: if online_id > 0 {
                BeatmapStatus::Ranked
            } else {
                BeatmapStatus::Graveyard
            },
            status_label: if online_id > 0 { "Ranked" } else { "Graveyard" },
            online_id: if online_id > 0 { 101 } else { -1 },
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

fn bundle_request(parent_dir: &Path, source_client: ClientSourceType) -> UnifiedBackupRequest {
    UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: parent_dir.to_string_lossy().to_string(),
        },
        source_client,
        include_beatmaps: true,
        backup_online_ids: false,
        backup_local_beatmaps: true,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: None,
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: false,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    }
}

struct CountingLazerReader {
    data: LazerData,
    beatmapset_calls: AtomicUsize,
    skin_calls: AtomicUsize,
    score_calls: AtomicUsize,
}

impl CountingLazerReader {
    fn new(data: LazerData) -> Self {
        Self {
            data,
            beatmapset_calls: AtomicUsize::new(0),
            skin_calls: AtomicUsize::new(0),
            score_calls: AtomicUsize::new(0),
        }
    }
}

impl LazerDatabaseReader for CountingLazerReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        Ok(self.data.clone())
    }
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        self.beatmapset_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.data.beatmap_sets.clone())
    }
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        Ok(self.data.collections.clone())
    }
    fn read_beatmaps_by_md5s(&self, _: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(Vec::new())
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        self.skin_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.data.skins.clone())
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        self.score_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.data.scores.clone())
    }
}

fn create_directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction creation failed: {result:?}"
        );
    }
}

#[test]
fn f01_stable_beatmap_destination_io_aborts_and_cleans_partial() {
    let dir = tempdir().unwrap();
    let stable = dir.path().join("stable");
    let song_folder = stable.join("Songs/local Artist - Title");
    fs::create_dir_all(&song_folder).unwrap();
    fs::write(song_folder.join("map.osu"), b"osu file format v14\n").unwrap();

    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();

    let mut conn = open_memory_db();
    upsert_beatmapsets(
        &mut conn,
        &[make_set(
            -2,
            "Artist",
            "Title",
            "local Artist - Title",
            BeatmapSource::OsuDb,
            None,
            None,
        )],
        &[make_bm(
            "11111111111111111111111111111111",
            -2,
            -2,
            "Hard",
            BeatmapSource::OsuDb,
            false,
        )],
    )
    .unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(stable.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let req = bundle_request(&output, ClientSourceType::Stable);

    let mut blocked = false;
    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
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
                fs::create_dir_all(partial.join("beatmaps/stable/local Artist - Title.osz"))
                    .unwrap();
                blocked = true;
            }
        },
    );

    assert!(blocked);
    let err = res.unwrap_err();
    assert_eq!(err.code, ErrorCode::IoError);
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        0,
        "DestinationIo in Stable beatmap export must roll back .partial/"
    );
}

#[test]
fn f01_lazer_beatmap_destination_io_aborts_and_cleans_partial() {
    let dir = tempdir().unwrap();
    let lazer = dir.path().join("lazer");
    let hash = "2222222222222222222222222222222222222222222222222222222222222222";
    let blob_dir = lazer.join("files/2/22");
    fs::create_dir_all(&blob_dir).unwrap();
    let map_bytes = b"osu file format v14\n[Metadata]\nTitle:Title\n";
    fs::write(blob_dir.join(hash), map_bytes).unwrap();
    let md5 = compute_osu_md5(map_bytes);

    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();

    let uuid = "aaaa1111-0000-0000-0000-000000000001";
    let mut conn = open_memory_db();
    upsert_beatmapsets(
        &mut conn,
        &[make_set(
            -3,
            "Artist",
            "Title",
            "",
            BeatmapSource::LazerDb,
            Some(uuid),
            None,
        )],
        &[make_bm(&md5, -3, -3, "Hard", BeatmapSource::LazerDb, false)],
    )
    .unwrap();

    let reader = CountingLazerReader::new(LazerData {
        beatmap_sets: vec![make_lazer_set(uuid, -1, &md5, hash)],
        ..Default::default()
    });
    let settings = AppSettings {
        osu_lazer_dir: Some(lazer.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let req = bundle_request(&output, ClientSourceType::Lazer);

    let mut blocked = false;
    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |progress| {
            if progress.stage == "prepare" {
                let partial = fs::read_dir(&output)
                    .unwrap()
                    .flatten()
                    .map(|e| e.path())
                    .find(|p| p.extension().is_some_and(|ext| ext == "partial"))
                    .unwrap();
                fs::create_dir_all(partial.join("beatmaps/lazer/aaaa1111 Artist - Title.osz"))
                    .unwrap();
                blocked = true;
            }
        },
    );

    assert!(blocked);
    let err = res.unwrap_err();
    assert_eq!(err.code, ErrorCode::IoError);
    assert_eq!(
        fs::read_dir(&output).unwrap().count(),
        0,
        "DestinationIo in Lazer beatmap export must roll back .partial/"
    );
}

#[test]
fn f03_empty_stable_beatmap_folder_emits_tier2_warning_and_no_empty_osz() {
    let dir = tempdir().unwrap();
    let stable = dir.path().join("stable");
    fs::create_dir_all(stable.join("Songs/local Empty - Local")).unwrap();
    fs::create_dir_all(stable.join("Songs/500 Empty - Online")).unwrap();

    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();

    let mut conn = open_memory_db();
    upsert_beatmapsets(
        &mut conn,
        &[
            make_set(
                -5,
                "Empty",
                "Local",
                "local Empty - Local",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
            make_set(
                500,
                "Empty",
                "Online",
                "500 Empty - Online",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
        ],
        &[
            make_bm(
                "33333333333333333333333333333333",
                -5,
                -5,
                "Hard",
                BeatmapSource::OsuDb,
                false,
            ),
            make_bm(
                "44444444444444444444444444444444",
                501,
                500,
                "Hard",
                BeatmapSource::OsuDb,
                false,
            ),
        ],
    )
    .unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(stable.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mut req = bundle_request(&output, ClientSourceType::Stable);
    req.backup_online_ids = true;
    req.package_all_beatmaps = true;

    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(res.warnings.len(), 2);
    assert!(res
        .warnings
        .iter()
        .all(|w| w.kind == BackupObjectKind::BeatmapSet && w.source == ClientSourceType::Stable));

    let bundle_dir = Path::new(&res.summary.output_path);
    let manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(bundle_dir.join("manifest.bbak")).unwrap()).unwrap();
    assert_eq!(
        manifest.sets.len(),
        1,
        "Local empty set must be excluded; online empty set kept without bundled_osz_file"
    );
    assert_eq!(manifest.sets[0].id, 500);
    assert_eq!(manifest.sets[0].bundled_osz_file, None);
    assert!(!bundle_dir.join("beatmaps/stable").exists());
}

#[test]
fn f05_symlinked_stable_beatmap_folder_is_skipped_as_tier2_warning() {
    let dir = tempdir().unwrap();
    let stable = dir.path().join("stable");
    let songs = stable.join("Songs");
    let valid_folder = songs.join("local Valid - Map");
    let outside_secret = dir.path().join("outside_secret");
    fs::create_dir_all(&valid_folder).unwrap();
    fs::create_dir_all(&outside_secret).unwrap();
    fs::write(valid_folder.join("map.osu"), b"osu file format v14\n").unwrap();
    fs::write(outside_secret.join("secret.osu"), b"secret payload").unwrap();

    let junction_folder = songs.join("local Link - Secret");
    create_directory_link(&outside_secret, &junction_folder);

    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();

    let mut conn = open_memory_db();
    upsert_beatmapsets(
        &mut conn,
        &[
            make_set(
                -10,
                "Valid",
                "Map",
                "local Valid - Map",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
            make_set(
                -11,
                "Link",
                "Secret",
                "local Link - Secret",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
        ],
        &[
            make_bm(
                "55555555555555555555555555555555",
                -10,
                -10,
                "Hard",
                BeatmapSource::OsuDb,
                false,
            ),
            make_bm(
                "66666666666666666666666666666666",
                -11,
                -11,
                "Hard",
                BeatmapSource::OsuDb,
                false,
            ),
        ],
    )
    .unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(stable.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let req = bundle_request(&output, ClientSourceType::Stable);

    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(res.warnings.len(), 1);
    assert_eq!(res.warnings[0].kind, BackupObjectKind::BeatmapSet);
    assert_eq!(res.warnings[0].display_name, "Link - Secret");

    let bundle_dir = Path::new(&res.summary.output_path);
    let manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(bundle_dir.join("manifest.bbak")).unwrap()).unwrap();
    assert_eq!(manifest.sets.len(), 1);
    assert_eq!(manifest.sets[0].title, "Map");
    assert!(!bundle_dir
        .join("beatmaps/stable/local Link - Secret.osz")
        .exists());
}

#[test]
fn f06_hybrid_export_invokes_read_beatmapsets_at_most_once() {
    let dir = tempdir().unwrap();
    let lazer = dir.path().join("lazer");
    let hash_local = "7777777777777777777777777777777777777777777777777777777777777777";
    let hash_edited = "8888888888888888888888888888888888888888888888888888888888888888";
    let bytes_local = b"osu file format v14\n[Metadata]\nTitle:LocalLazer\nBeatmapSetID:-1\n";
    let bytes_edited =
        b"osu file format v14\n[Metadata]\nTitle:EditedLazer\nBeatmapID:901\nBeatmapSetID:900\n";

    for (h, b) in [
        (hash_local, bytes_local.as_slice()),
        (hash_edited, bytes_edited.as_slice()),
    ] {
        let p = lazer.join("files").join(&h[0..1]).join(&h[0..2]);
        fs::create_dir_all(&p).unwrap();
        fs::write(p.join(h), b).unwrap();
    }
    let md5_local = compute_osu_md5(bytes_local);
    let md5_edited = compute_osu_md5(bytes_edited);

    let uuid_local = "bbbb1111-0000-0000-0000-000000000001";
    let uuid_edited = "cccc2222-0000-0000-0000-000000000002";

    let mut conn = open_memory_db();
    upsert_beatmapsets(
        &mut conn,
        &[
            make_set(
                -20,
                "Artist",
                "LocalLazer",
                "",
                BeatmapSource::LazerDb,
                Some(uuid_local),
                None,
            ),
            make_set(
                900,
                "Artist",
                "EditedLazer",
                "",
                BeatmapSource::LazerDb,
                Some(uuid_edited),
                None,
            ),
        ],
        &[
            make_bm(&md5_local, -201, -20, "Hard", BeatmapSource::LazerDb, false),
            make_bm(
                &md5_edited,
                901,
                900,
                "Insane",
                BeatmapSource::LazerDb,
                true,
            ),
        ],
    )
    .unwrap();

    let score: ScoreRecord = serde_json::from_value(json!({
        "id": "lazer-score-1",
        "beatmapMd5": md5_edited,
        "beatmapOnlineId": 901,
        "beatmapSetId": 900,
        "beatmapSetUuid": uuid_edited,
        "rulesetId": 0,
        "playerName": "p",
        "totalScore": 500_000,
        "maxCombo": 120,
        "accuracy": 0.99,
        "rank": "S",
        "date": "2026-01-01T00:00:00Z",
        "dateTicks": 638_712_864_000_000_000_i64,
        "mods": 0,
        "modsJson": null,
        "replayHash": "",
        "hasReplayFile": false,
        "replayFilePath": null,
        "isLazerScore": true,
        "source": "lazer",
        "c300": 100,
        "c100": 0,
        "c50": 0,
        "geki": 0,
        "katu": 0,
        "miss": 0,
        "perfect": true,
        "onlineScoreId": 0
    }))
    .unwrap();
    upsert_scores(&mut conn, &[score]).unwrap();

    let reader = CountingLazerReader::new(LazerData {
        beatmap_sets: vec![
            make_lazer_set(uuid_local, -1, &md5_local, hash_local),
            make_lazer_set(uuid_edited, 900, &md5_edited, hash_edited),
        ],
        ..Default::default()
    });

    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();
    let settings = AppSettings {
        osu_lazer_dir: Some(lazer.to_string_lossy().into_owned()),
        ..Default::default()
    };
    let mut req = bundle_request(&output, ClientSourceType::Hybrid);
    req.backup_selected_map_replays = true;

    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&reader),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(
        reader.beatmapset_calls.load(Ordering::SeqCst),
        1,
        "read_beatmapsets must be invoked at most once across beatmaps + Chốt chặn 1 pinning"
    );

    let bundle_dir = Path::new(&res.summary.output_path);
    let manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(bundle_dir.join("manifest.bbak")).unwrap()).unwrap();
    assert!(manifest
        .pinned_dependencies
        .iter()
        .any(|p| p.beatmap_md5 == md5_edited && p.bundled_osz_file.is_some()));
}

#[test]
fn f08_score_backup_preview_populates_pinned_extra_bytes_without_double_counting() {
    let dir = tempdir().unwrap();
    let mut conn = open_memory_db();

    upsert_beatmapsets(
        &mut conn,
        &[
            make_set(
                100,
                "EditedArtist",
                "EditedTitle",
                "100 Edited",
                BeatmapSource::OsuDb,
                None,
                Some(4096),
            ),
            make_set(
                -2,
                "LocalArtist",
                "LocalTitle",
                "local Map",
                BeatmapSource::LocalScan,
                None,
                Some(2048),
            ),
            make_set(
                200,
                "CleanArtist",
                "CleanTitle",
                "200 Clean",
                BeatmapSource::OsuDb,
                None,
                Some(8192),
            ),
        ],
        &[
            make_bm(
                "md5_edited_online_set",
                101,
                100,
                "Hard",
                BeatmapSource::OsuDb,
                true,
            ),
            make_bm(
                "md5_local_trainer_set",
                -20,
                -2,
                "Insane [1.2x]",
                BeatmapSource::LocalScan,
                false,
            ),
            make_bm(
                "md5_clean_online_set",
                201,
                200,
                "Normal",
                BeatmapSource::OsuDb,
                false,
            ),
        ],
    )
    .unwrap();

    // Unindexed beatmap row (beatmapsets row 300 missing) to verify fallback branch (`row_opt.is_none()`)
    conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status, data_source, is_locally_modified) \
         VALUES ('md5_unindexed_set', 0, 300, 'Extra [1.1x]', 'unranked', 'osu_db', 0)",
        [],
    )
    .unwrap();

    let make_score = |id: &str, md5: &str, set_id: i32| -> ScoreRecord {
        serde_json::from_value(json!({
            "id": id,
            "beatmapMd5": md5,
            "beatmapOnlineId": 0,
            "beatmapSetId": set_id,
            "rulesetId": 0,
            "playerName": "p",
            "totalScore": 100_000,
            "maxCombo": 50,
            "accuracy": 0.98,
            "rank": "A",
            "date": "2026-01-01T00:00:00Z",
            "dateTicks": 638_712_864_000_000_000_i64,
            "mods": 0,
            "modsJson": null,
            "replayHash": "",
            "hasReplayFile": false,
            "replayFilePath": null,
            "isLazerScore": false,
            "source": "stable",
            "c300": 50,
            "c100": 1,
            "c50": 0,
            "geki": 0,
            "katu": 0,
            "miss": 0,
            "perfect": false,
            "onlineScoreId": 0
        }))
        .unwrap()
    };

    upsert_scores(
        &mut conn,
        &[
            make_score("s1", "md5_edited_online_set", 100),
            make_score("s2", "md5_local_trainer_set", -2),
            make_score("s3", "md5_clean_online_set", 200),
            make_score("s4", "md5_unindexed_set", 300),
        ],
    )
    .unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(dir.path().to_string_lossy().into_owned()),
        ..Default::default()
    };

    let estimate = compute_backup_estimate(
        &conn,
        &settings,
        &BackupEstimateOptions {
            stable: true,
            lazer: false,
            backup_online_ids: false,
            backup_local_beatmaps: true,
            backup_by_collection: false,
            selected_collections: None,
            package_all_beatmaps: false,
            selected_set_ids: None,
        },
    )
    .unwrap();
    // Only set -2 (2048 bytes) is counted in local_bytes; set 100 has all beatmaps.id > 0!
    assert_eq!(estimate.local_bytes, Some(2048));

    let preview = compute_score_backup_preview(
        &conn,
        &settings,
        &ScoreBackupPreviewOptions {
            source_client: ClientSourceType::Stable,
            selected_set_ids: None,
            include_orphaned_and_exported_replays: false,
        },
    )
    .unwrap();

    assert_eq!(preview.score_count, 4);
    assert_eq!(preview.pinned_set_count, 3);
    assert_eq!(preview.pinned_estimated_bytes, 4096 + 2048);
    assert_eq!(
        preview.pinned_extra_bytes, 4096,
        "pinned_extra_bytes must include LocallyEdited set 100 (4096) and exclude local set -2 (2048)"
    );
}

#[test]
fn f06_sqlite_batch_chunking_over_900_sets_succeeds() {
    use bb_sqlite::{
        replace_source_collections, upsert_md5_resolution, Md5ResolutionEntry, Md5ResolutionStatus,
    };

    const SET_COUNT: usize = 905;

    let dir = tempdir().unwrap();
    let stable = dir.path().join("stable");
    let songs = stable.join("Songs");
    fs::create_dir_all(&songs).unwrap();
    let mut conn = open_memory_db();

    let mut sets = Vec::with_capacity(SET_COUNT);
    let mut bms = Vec::with_capacity(SET_COUNT);
    let mut scores = Vec::with_capacity(SET_COUNT);
    let mut coll_md5s = Vec::with_capacity(SET_COUNT);

    for i in 0..SET_COUNT {
        let set_id = 10_000 + i64::try_from(i).unwrap();
        let folder = format!("{set_id} Artist - Set{i}");
        // Create 1 real folder (set 0) and leave others absent to test metadata batching across >900 IDs cleanly & fast.
        if i == 0 {
            fs::create_dir_all(songs.join(&folder)).unwrap();
            let osu_bytes = format!(
                "osu file format v14\n[Metadata]\nTitle:Set{i}\nArtist:Artist\nBeatmapSetID:{set_id}\n"
            );
            fs::write(songs.join(&folder).join("map.osu"), osu_bytes.as_bytes()).unwrap();
        }
        let bm_md5 = format!("{:032x}", 0xA000_0000_u64 + u64::try_from(i).unwrap());
        let missing_coll_md5 = format!("{:032x}", 0xB000_0000_u64 + u64::try_from(i).unwrap());
        let missing_set_id = 50_000 + i64::try_from(i).unwrap();

        sets.push(make_set(
            set_id,
            "Artist",
            &format!("Set{i}"),
            &folder,
            BeatmapSource::OsuDb,
            None,
            Some(1024),
        ));
        bms.push(make_bm(
            &bm_md5,
            set_id * 10,
            set_id,
            "Hard",
            BeatmapSource::OsuDb,
            true, // LocallyEdited -> Chốt chặn 1 pin
        ));
        scores.push(
            serde_json::from_value::<ScoreRecord>(json!({
                "id": format!("score_{i}"),
                "beatmapMd5": bm_md5,
                "beatmapOnlineId": set_id * 10,
                "beatmapSetId": set_id,
                "rulesetId": 0,
                "playerName": "p",
                "totalScore": 100_000,
                "maxCombo": 50,
                "accuracy": 0.99,
                "rank": "S",
                "date": "2026-01-01T00:00:00Z",
                "dateTicks": 638_712_864_000_000_000_i64,
                "mods": 0,
                "modsJson": null,
                "replayHash": "",
                "hasReplayFile": false,
                "replayFilePath": null,
                "isLazerScore": false,
                "source": "stable",
                "c300": 50,
                "c100": 0,
                "c50": 0,
                "geki": 0,
                "katu": 0,
                "miss": 0,
                "perfect": true,
                "onlineScoreId": 0
            }))
            .unwrap(),
        );

        // Also seed missing_set_id in beatmapsets + md5_resolution_cache for collections.rs >900 batching
        sets.push(make_set(
            missing_set_id,
            "CollArtist",
            &format!("CollTitle{i}"),
            "",
            BeatmapSource::OsuDb,
            None,
            None,
        ));
        upsert_md5_resolution(
            &conn,
            &Md5ResolutionEntry {
                md5: missing_coll_md5.clone(),
                status: Md5ResolutionStatus::Resolved,
                beatmapset_id: Some(missing_set_id),
                beatmap_id: Some(missing_set_id * 10),
                checked_at: 1_700_000_000_000,
            },
        )
        .unwrap();
        coll_md5s.push(missing_coll_md5);
    }

    upsert_beatmapsets(&mut conn, &sets, &bms).unwrap();
    upsert_scores(&mut conn, &scores).unwrap();
    replace_source_collections(&mut conn, "stable", &[("BigColl".to_string(), coll_md5s)]).unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(stable.to_string_lossy().into_owned()),
        ..Default::default()
    };

    // 1. scan_scores.rs: compute_score_backup_preview across 905 pinned sets (>900 chunks)
    let preview = compute_score_backup_preview(
        &conn,
        &settings,
        &ScoreBackupPreviewOptions {
            source_client: ClientSourceType::Stable,
            selected_set_ids: None,
            include_orphaned_and_exported_replays: false,
        },
    )
    .unwrap();
    assert_eq!(preview.score_count, SET_COUNT);
    assert_eq!(preview.pinned_set_count, SET_COUNT);
    assert_eq!(preview.pinned_extra_bytes, (SET_COUNT as u64) * 1024);

    // 2. collections.rs (append_collection_set_ids) + scores_replays.rs (pin_custom_replay_dependencies) >900 chunks
    let output = dir.path().join("output");
    fs::create_dir_all(&output).unwrap();
    let mut req = bundle_request(&output, ClientSourceType::Stable);
    req.include_beatmaps = false;
    req.backup_online_ids = true;
    req.backup_local_beatmaps = false;
    req.backup_selected_map_replays = true;
    req.include_collections = true;

    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        None,
        &mut |_| {},
    )
    .unwrap();

    let bundle_dir = Path::new(&res.summary.output_path);
    let manifest: BbakManifestV3 =
        serde_json::from_slice(&fs::read(bundle_dir.join("manifest.bbak")).unwrap()).unwrap();
    assert_eq!(manifest.pinned_dependencies.len(), SET_COUNT);
    assert_eq!(manifest.sets.len(), SET_COUNT);
    assert!(manifest
        .sets
        .iter()
        .any(|s| s.id == 50_904 && s.title == "CollTitle904" && s.artist == "CollArtist"));
}
