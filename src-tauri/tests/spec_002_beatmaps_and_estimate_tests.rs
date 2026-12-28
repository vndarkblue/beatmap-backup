//! Spec `002-backup-beatmaps-and-estimate` — Locked Integration Test Suite (Group C: `TC-08` → `TC-11`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::assert_is_empty
)]

use bb_core::models::backup::{
    BackupEstimateOptions, BackupObjectKind, BackupOutputTarget, BbakManifestV3, ClientSourceType,
    UnifiedBackupRequest,
};
use bb_core::models::beatmap::{
    BeatmapRecord, BeatmapSetRecord, BeatmapSource, BpmStats, GameMode,
};
use bb_core::models::filter::BeatmapFilterQuery;
use bb_core::models::settings::AppSettings;
use bb_core::status::BeatmapStatus;
use bb_osu_db::lazer_realm::{
    LazerBeatmap, LazerBeatmapSet, LazerCollection, LazerData, LazerDatabaseReader, LazerNamedFile,
    LazerScore, LazerSkin,
};
use bb_osu_db::stable_db::{StableBeatmap, StableDatabase};
use bb_osu_db::OsuDbError;
use bb_sqlite::{
    init_database, register_normalize_function, sync_collection_cache, upsert_beatmapsets,
};
use beatmap_backup_tauri::commands::backup::compute_backup_estimate;
use beatmap_backup_tauri::commands::database::{
    ingest_stable_db_into_connection, query_all_filtered_beatmapset_ids,
    scan_local_songs_into_connection, sync_lazer_with_reader,
};
use beatmap_backup_tauri::commands::multi_backup::{
    execute_unified_backup, execute_unified_backup_with_lazer_reader,
};
use rusqlite::Connection;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::AtomicBool;

struct MockLazerReader {
    data: LazerData,
}

impl LazerDatabaseReader for MockLazerReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        Ok(self.data.clone())
    }
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        Ok(self.data.beatmap_sets.clone())
    }
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        Ok(self.data.collections.clone())
    }
    fn read_beatmaps_by_md5s(&self, _md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        Ok(Vec::new())
    }
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        Ok(self.data.skins.clone())
    }
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        Ok(self.data.scores.clone())
    }
}

fn open_memory_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    register_normalize_function(&conn).unwrap();
    conn
}

fn write_sharded_lazer_file(storage_root: &Path, hash: &str, bytes: &[u8]) {
    let h = hash.to_ascii_lowercase();
    let dir = storage_root.join("files").join(&h[0..1]).join(&h[0..2]);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(&h), bytes).unwrap();
}

fn read_zip_entry_bytes(zip_path: &Path, entry_name: &str) -> Vec<u8> {
    let extract_dir = tempfile::tempdir().unwrap();
    bb_fs::extract_osz(zip_path, extract_dir.path()).unwrap();
    fs::read(extract_dir.path().join(entry_name)).unwrap()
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
        offset: Some(0),
        limit: Some(25),
    }
}

fn make_set_record(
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

fn make_bm_record(md5: &str, id: i64, set_id: i64, data_source: BeatmapSource) -> BeatmapRecord {
    BeatmapRecord {
        md5: md5.to_string(),
        id,
        beatmapset_id: set_id,
        version: "Insane".to_string(),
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
        is_locally_modified: false,
    }
}

// TC-08 (`FR-01`, `BUG-05`): Multiple Stable local sets (in lowercase `songs/` folder, including
// two distinct sets sharing identical `Artist - Title`), multiple Lazer local sets (via `storage.ini`),
// and scanned local folders do NOT collide in SQLite v5 or overwrite on disk (` (2).osz` with distinct
// ZIP contents); exported `.osz` filenames match `manifest.bbak` (`set.id == 0`), and a Lazer set with
// zero files on disk produces 1 warning and NO empty 22-byte `.osz`.
#[test]
fn tc08_multiple_stable_and_lazer_local_sets_do_not_collide_and_match_manifest_paths() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("stable");
    let songs_lower = stable_dir.join("songs"); // lowercase to verify NOTE-XPLAT
    fs::create_dir_all(songs_lower.join("local Stable One")).unwrap();
    fs::create_dir_all(songs_lower.join("local Stable Two")).unwrap();
    fs::create_dir_all(songs_lower.join("local Custom Dup 1")).unwrap();
    fs::create_dir_all(songs_lower.join("local Custom Dup 2")).unwrap();
    fs::write(
        songs_lower.join("local Stable One").join("map.osu"),
        b"osu one",
    )
    .unwrap();
    fs::write(
        songs_lower.join("local Stable Two").join("map.osu"),
        b"osu two",
    )
    .unwrap();
    fs::write(
        songs_lower.join("local Custom Dup 1").join("map.osu"),
        b"dup one payload",
    )
    .unwrap();
    fs::write(
        songs_lower.join("local Custom Dup 2").join("map.osu"),
        b"dup two payload",
    )
    .unwrap();

    let lazer_config = temp.path().join("lazer_config");
    let lazer_storage = temp.path().join("lazer_external");
    fs::create_dir_all(&lazer_config).unwrap();
    fs::create_dir_all(&lazer_storage).unwrap();
    fs::write(
        lazer_config.join("storage.ini"),
        format!("\u{feff}FullPath = \"{}\"\n", lazer_storage.display()),
    )
    .unwrap();

    let h1 = "1111111111111111111111111111111111111111111111111111111111111111";
    let h2 = "2222222222222222222222222222222222222222222222222222222222222222";
    write_sharded_lazer_file(&lazer_storage, h1, b"lazer map one payload");
    write_sharded_lazer_file(&lazer_storage, h2, b"lazer map two payload");

    let mut conn = open_memory_db();

    // 1. Ingest 4 Stable local sets (2 unique + 2 identical Artist - Title) all with raw mapset_id = -1
    let stable_db = StableDatabase {
        version: 20_250_108,
        folder_count: 4,
        account_unlocked: true,
        unlock_date: 0,
        username: "Player".to_string(),
        permissions: 0,
        beatmaps: vec![
            make_stable_bm(
                "st_md5_1",
                -1,
                -1,
                "ArtistA",
                "Stable One",
                "local Stable One",
            ),
            make_stable_bm(
                "st_md5_2",
                -1,
                -1,
                "ArtistB",
                "Stable Two",
                "local Stable Two",
            ),
            make_stable_bm(
                "st_dup_1",
                -1,
                -1,
                "DupArtist",
                "DupTitle",
                "local Custom Dup 1",
            ),
            make_stable_bm(
                "st_dup_2",
                -1,
                -1,
                "DupArtist",
                "DupTitle",
                "local Custom Dup 2",
            ),
        ],
    };
    ingest_stable_db_into_connection(&mut conn, &stable_dir, stable_db).unwrap();

    // 2. Also scan 2 local folders directly with unsubmitted metadata
    let scan_dir = temp.path().join("scan_songs");
    fs::create_dir_all(scan_dir.join("Scan Folder One")).unwrap();
    fs::create_dir_all(scan_dir.join("Scan Folder Two")).unwrap();
    fs::write(
        scan_dir.join("Scan Folder One").join("a.osu"),
        "osu file format v14\n[Metadata]\nTitle:ScanOne\nArtist:SA\nBeatmapID:0\nBeatmapSetID:-1\n",
    )
    .unwrap();
    fs::write(
        scan_dir.join("Scan Folder Two").join("b.osu"),
        "osu file format v14\n[Metadata]\nTitle:ScanTwo\nArtist:SB\nBeatmapID:0\nBeatmapSetID:-1\n",
    )
    .unwrap();
    scan_local_songs_into_connection(&mut conn, &scan_dir).unwrap();

    // 3. Ingest 3 Lazer local sets all with online_id = -1 (2 valid, 1 missing files)
    let mock_lazer = MockLazerReader {
        data: LazerData {
            beatmap_sets: vec![
                make_lazer_set(
                    "aaaa1111-0000-0000-0000-000000000001",
                    -1,
                    "LazerArtistA",
                    "Lazer One",
                    "lz_md5_1",
                    vec![LazerNamedFile {
                        filename: "map1.osu".to_string(),
                        file_hash: h1.to_string(),
                    }],
                ),
                make_lazer_set(
                    "bbbb2222-0000-0000-0000-000000000002",
                    -1,
                    "LazerArtistB",
                    "Lazer Two",
                    "lz_md5_2",
                    vec![LazerNamedFile {
                        filename: "map2.osu".to_string(),
                        file_hash: h2.to_string(),
                    }],
                ),
                make_lazer_set(
                    "cccc3333-0000-0000-0000-000000000003",
                    -1,
                    "GhostArtist",
                    "Missing Files Set",
                    "lz_md5_ghost",
                    vec![LazerNamedFile {
                        filename: "missing.osu".to_string(),
                        file_hash:
                            "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff"
                                .to_string(),
                    }],
                ),
            ],
            ..LazerData::default()
        },
    };
    sync_lazer_with_reader(&mut conn, &lazer_config, &mock_lazer).unwrap();

    // Must have 9 distinct negative beatmapset rows (4 stable + 2 scan + 3 lazer)
    let total_rows: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmapsets WHERE id <= -2", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(
        total_rows, 9,
        "All 9 local beatmapsets must occupy distinct negative IDs"
    );

    // 4. Export as DirectoryBundle
    let out_parent = temp.path().join("bundle_out");
    fs::create_dir_all(&out_parent).unwrap();
    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_config.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let req = UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: out_parent.to_string_lossy().to_string(),
        },
        source_client: ClientSourceType::Hybrid,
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
    };
    let cancel_flag = AtomicBool::new(false);
    let res = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        Some(&mock_lazer),
        &mut |_| {},
    )
    .unwrap();

    let bundle_dir = Path::new(&res.summary.output_path);
    let manifest_bytes = fs::read(bundle_dir.join("manifest.bbak")).unwrap();
    let manifest: BbakManifestV3 = serde_json::from_slice(&manifest_bytes).unwrap();

    // Every exported local set must normalize manifest id to 0 and have an existing non-empty `.osz`
    let exported_paths: Vec<String> = manifest
        .sets
        .iter()
        .filter_map(|s| {
            assert_eq!(s.id, 0, "Local manifest set ID must be normalized to 0");
            s.bundled_osz_file.clone()
        })
        .collect();
    assert!(exported_paths.contains(&"beatmaps/stable/local ArtistA - Stable One.osz".to_string()));
    assert!(exported_paths.contains(&"beatmaps/stable/local ArtistB - Stable Two.osz".to_string()));
    assert!(exported_paths.contains(&"beatmaps/stable/local DupArtist - DupTitle.osz".to_string()));
    assert!(
        exported_paths.contains(&"beatmaps/stable/local DupArtist - DupTitle (2).osz".to_string())
    );
    assert!(exported_paths
        .contains(&"beatmaps/lazer/aaaa1111 LazerArtistA - Lazer One.osz".to_string()));
    assert!(exported_paths
        .contains(&"beatmaps/lazer/bbbb2222 LazerArtistB - Lazer Two.osz".to_string()));

    // Verify duplicate-named local sets keep distinct ZIP payloads (zero overwrite!)
    let dup1 = read_zip_entry_bytes(
        &bundle_dir.join("beatmaps/stable/local DupArtist - DupTitle.osz"),
        "map.osu",
    );
    let dup2 = read_zip_entry_bytes(
        &bundle_dir.join("beatmaps/stable/local DupArtist - DupTitle (2).osz"),
        "map.osu",
    );
    let mut dup_payloads = vec![dup1, dup2];
    dup_payloads.sort();
    assert_eq!(
        dup_payloads,
        vec![b"dup one payload".to_vec(), b"dup two payload".to_vec()]
    );

    for rel in &exported_paths {
        let abs = bundle_dir.join(rel);
        assert!(abs.is_file(), "Manifest path {rel} must exist on disk");
        assert!(
            fs::metadata(&abs).unwrap().len() > 22,
            "Exported .osz {rel} must not be an empty 22-byte ZIP"
        );
    }

    // Missing Lazer set must yield a Tier-2 warning (and NO ghost empty .osz on disk)
    assert!(
        res.warnings
            .iter()
            .any(|w| w.kind == BackupObjectKind::BeatmapSet
                && w.display_name.contains("Missing Files Set")),
        "Missing Lazer asset must emit BeatmapSet warning: {:?}",
        res.warnings
    );
    assert!(!bundle_dir
        .join("beatmaps/lazer/cccc3333 GhostArtist - Missing Files Set.osz")
        .exists());
}

// TC-09 (`FR-02`, `BUG-06`, Q2): `query_all_filtered_beatmapset_ids` bypasses the 100-row pagination
// clamp and returns the exact set of 250 IDs (`1001..=1250`); exporting writes 250 sets and 0 collections.
#[test]
fn tc09_unpaginated_filter_exports_all_250_matching_sets_without_100_row_truncation() {
    let temp = tempfile::tempdir().unwrap();
    let mut conn = open_memory_db();

    let mut sets = Vec::new();
    let mut maps = Vec::new();
    for i in 1..=250_i64 {
        sets.push(make_set_record(
            1000 + i,
            "Artist",
            &format!("Matched Song {i}"),
            &format!("{} Matched", 1000 + i),
            BeatmapSource::OsuDb,
            None,
            None,
        ));
        maps.push(make_bm_record(
            &format!("match_md5_{i}"),
            10_000 + i,
            1000 + i,
            BeatmapSource::OsuDb,
        ));
    }
    for i in 1..=30_i64 {
        let mut s = make_set_record(
            5000 + i,
            "Other",
            &format!("Filtered Out {i}"),
            &format!("{} Out", 5000 + i),
            BeatmapSource::LazerDb,
            Some(&format!("uuid-{i}")),
            None,
        );
        s.status = BeatmapStatus::Graveyard;
        sets.push(s);
        let mut m = make_bm_record(
            &format!("out_md5_{i}"),
            50_000 + i,
            5000 + i,
            BeatmapSource::LazerDb,
        );
        m.status = BeatmapStatus::Graveyard;
        maps.push(m);
    }
    upsert_beatmapsets(&mut conn, &sets, &maps).unwrap();
    sync_collection_cache(&mut conn, "Col A", "stable", &["match_md5_1".to_string()]).unwrap();
    sync_collection_cache(&mut conn, "Col B", "lazer", &["out_md5_1".to_string()]).unwrap();

    let mut query = empty_filter_query();
    query.data_sources = Some(vec![BeatmapSource::OsuDb, BeatmapSource::LocalScan]);
    query.limit = Some(25); // Must NOT truncate query_all_filtered_beatmapset_ids!

    let expected_ids: Vec<i64> = (1001..=1250).collect();
    let ids = query_all_filtered_beatmapset_ids(&conn, &query).unwrap();
    assert_eq!(
        ids, expected_ids,
        "Must return exact 250 matching beatmapset IDs"
    );

    let out_file = temp.path().join("filtered_250.bbak");
    let req = UnifiedBackupRequest {
        target: BackupOutputTarget::SingleManifestFile {
            file_path: out_file.to_string_lossy().to_string(),
        },
        source_client: ClientSourceType::Stable,
        include_beatmaps: true,
        backup_online_ids: true,
        backup_local_beatmaps: false,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: Some(ids),
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: false,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    };

    let cancel_flag = AtomicBool::new(false);
    let res = execute_unified_backup(
        &mut conn,
        &AppSettings::default(),
        &req,
        &[],
        &cancel_flag,
        &|_, _, _| Ok(()),
        &mut |_| {},
    )
    .unwrap();

    assert_eq!(res.summary.total_beatmapsets, 250);
    assert_eq!(res.summary.total_collections, 0);

    let manifest: BbakManifestV3 = serde_json::from_slice(&fs::read(&out_file).unwrap()).unwrap();
    let manifest_ids: Vec<i64> = manifest.sets.iter().map(|s| i64::from(s.id)).collect();
    assert_eq!(manifest_ids, expected_ids);
    assert!(manifest.collections.is_empty());
}

// TC-10 (`FR-03`, `D-05`, Q1): Covers BOTH:
// (a) Default offline-only mode (`backup_local_beatmaps = true, package_all_beatmaps = false`):
//     packages offline sets AND online sets that contain at least one local difficulty (`id <= 0`),
//     while NOT packaging pure online sets (`id > 0`, all diffs `> 0`).
// (b) `package_all_beatmaps = true` (even with `backup_local_beatmaps = false`):
//     packages 100% of selected Online + Offline sets across Stable & Lazer, disambiguating
//     duplicate filenames (` (2).osz`) without overwriting.
#[test]
fn tc10_package_all_beatmaps_exports_both_online_and_offline_filtered_sets_as_osz() {
    let temp = tempfile::tempdir().unwrap();
    let stable_dir = temp.path().join("stable");
    let songs_lower = stable_dir.join("songs");
    for (folder, content) in [
        ("100 Online Stable", b"pure online stable".as_slice()),
        (
            "150 Hybrid Stable",
            b"online set with local diff stable".as_slice(),
        ),
        ("local Stable", b"local stable osu".as_slice()),
        ("local Stable Dup", b"local stable dup osu".as_slice()),
    ] {
        fs::create_dir_all(songs_lower.join(folder)).unwrap();
        fs::write(songs_lower.join(folder).join("map.osu"), content).unwrap();
    }

    let lazer_dir = temp.path().join("lazer");
    let h_on = "3333333333333333333333333333333333333333333333333333333333333333";
    let h_hyb = "5555555555555555555555555555555555555555555555555555555555555555";
    let h_loc = "4444444444444444444444444444444444444444444444444444444444444444";
    write_sharded_lazer_file(&lazer_dir, h_on, b"pure online lazer");
    write_sharded_lazer_file(&lazer_dir, h_hyb, b"online set with local diff lazer");
    write_sharded_lazer_file(&lazer_dir, h_loc, b"local lazer osu");

    let mut conn = open_memory_db();
    let sets = vec![
        make_set_record(
            100,
            "SArt",
            "Online Stable",
            "100 Online Stable",
            BeatmapSource::OsuDb,
            None,
            None,
        ),
        make_set_record(
            150,
            "SArt",
            "Hybrid Stable",
            "150 Hybrid Stable",
            BeatmapSource::OsuDb,
            None,
            None,
        ),
        make_set_record(
            -100,
            "SArt",
            "Local Stable",
            "local Stable",
            BeatmapSource::OsuDb,
            None,
            None,
        ),
        make_set_record(
            -101,
            "SArt",
            "Local Stable",
            "local Stable Dup",
            BeatmapSource::OsuDb,
            None,
            None,
        ),
        make_set_record(
            200,
            "LArt",
            "Online Lazer",
            "hash200",
            BeatmapSource::LazerDb,
            Some("dddd4444-0000-0000-0000-000000000001"),
            None,
        ),
        make_set_record(
            250,
            "LArt",
            "Hybrid Lazer",
            "hash250",
            BeatmapSource::LazerDb,
            Some("ffff6666-0000-0000-0000-000000000003"),
            None,
        ),
        make_set_record(
            -200,
            "LArt",
            "Local Lazer",
            "hash-200",
            BeatmapSource::LazerDb,
            Some("eeee5555-0000-0000-0000-000000000002"),
            None,
        ),
    ];
    let maps = vec![
        make_bm_record("m_100", 1001, 100, BeatmapSource::OsuDb),
        make_bm_record("m_150_on", 1501, 150, BeatmapSource::OsuDb),
        make_bm_record("m_150_loc", 0, 150, BeatmapSource::OsuDb), // online set containing local diff
        make_bm_record("m_-100", -1, -100, BeatmapSource::OsuDb),
        make_bm_record("m_-101", -1, -101, BeatmapSource::OsuDb),
        make_bm_record("m_200", 2001, 200, BeatmapSource::LazerDb),
        make_bm_record("m_250_on", 2501, 250, BeatmapSource::LazerDb),
        make_bm_record("m_250_loc", -1, 250, BeatmapSource::LazerDb), // online Lazer set with local diff
        make_bm_record("m_-200", -1, -200, BeatmapSource::LazerDb),
    ];
    upsert_beatmapsets(&mut conn, &sets, &maps).unwrap();

    let mock_lazer = MockLazerReader {
        data: LazerData {
            beatmap_sets: vec![
                make_lazer_set(
                    "dddd4444-0000-0000-0000-000000000001",
                    200,
                    "LArt",
                    "Online Lazer",
                    "m_200",
                    vec![LazerNamedFile {
                        filename: "map.osu".to_string(),
                        file_hash: h_on.to_string(),
                    }],
                ),
                make_lazer_set(
                    "ffff6666-0000-0000-0000-000000000003",
                    250,
                    "LArt",
                    "Hybrid Lazer",
                    "m_250_on",
                    vec![LazerNamedFile {
                        filename: "map.osu".to_string(),
                        file_hash: h_hyb.to_string(),
                    }],
                ),
                make_lazer_set(
                    "eeee5555-0000-0000-0000-000000000002",
                    -1,
                    "LArt",
                    "Local Lazer",
                    "m_-200",
                    vec![LazerNamedFile {
                        filename: "map.osu".to_string(),
                        file_hash: h_loc.to_string(),
                    }],
                ),
            ],
            ..LazerData::default()
        },
    };

    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_dir.to_string_lossy().to_string()),
        ..AppSettings::default()
    };
    let selected = vec![100, 150, -100, -101, 200, 250, -200];

    // (a) Default offline-only mode: packages offline + online-with-local-diff, skips pure online
    let offline_out = temp.path().join("offline_only_out");
    fs::create_dir_all(&offline_out).unwrap();
    let req_offline = UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: offline_out.to_string_lossy().to_string(),
        },
        source_client: ClientSourceType::Hybrid,
        include_beatmaps: true,
        backup_online_ids: true,
        backup_local_beatmaps: true,
        package_all_beatmaps: false,
        backup_selected_map_replays: false,
        include_orphaned_and_exported_replays: false,
        selected_set_ids: Some(selected.clone()),
        selected_skin_ids: None,
        merge_duplicate_skins: false,
        include_collections: false,
        filter_beatmaps_by_collections: false,
        merge_collection_names: false,
        selected_collection_keys: None,
    };
    let res_offline = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req_offline,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&mock_lazer),
        &mut |_| {},
    )
    .unwrap();
    let off_dir = Path::new(&res_offline.summary.output_path);
    assert!(!off_dir
        .join("beatmaps/stable/100 SArt - Online Stable.osz")
        .exists());
    assert!(!off_dir
        .join("beatmaps/lazer/200 LArt - Online Lazer.osz")
        .exists());
    assert!(off_dir
        .join("beatmaps/stable/150 SArt - Hybrid Stable.osz")
        .is_file());
    assert!(off_dir
        .join("beatmaps/lazer/250 LArt - Hybrid Lazer.osz")
        .is_file());
    assert!(off_dir
        .join("beatmaps/stable/local SArt - Local Stable.osz")
        .is_file());
    assert!(off_dir
        .join("beatmaps/stable/local SArt - Local Stable (2).osz")
        .is_file());
    assert!(off_dir
        .join("beatmaps/lazer/eeee5555 LArt - Local Lazer.osz")
        .is_file());

    // (b) 100% filtered `.osz` mode: packages ALL selected sets including pure online & duplicates
    let all_out = temp.path().join("all_osz_out");
    fs::create_dir_all(&all_out).unwrap();
    let req_all = UnifiedBackupRequest {
        target: BackupOutputTarget::DirectoryBundle {
            parent_directory: all_out.to_string_lossy().to_string(),
        },
        backup_local_beatmaps: false,
        package_all_beatmaps: true,
        ..req_offline
    };
    let res_all = execute_unified_backup_with_lazer_reader(
        &mut conn,
        &settings,
        &req_all,
        &[],
        &AtomicBool::new(false),
        &|_, _, _| Ok(()),
        Some(&mock_lazer),
        &mut |_| {},
    )
    .unwrap();

    let bundle_dir = Path::new(&res_all.summary.output_path);
    assert!(bundle_dir
        .join("beatmaps/stable/100 SArt - Online Stable.osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/stable/150 SArt - Hybrid Stable.osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/stable/local SArt - Local Stable.osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/stable/local SArt - Local Stable (2).osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/lazer/200 LArt - Online Lazer.osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/lazer/250 LArt - Hybrid Lazer.osz")
        .is_file());
    assert!(bundle_dir
        .join("beatmaps/lazer/eeee5555 LArt - Local Lazer.osz")
        .is_file());
    let mut dup_contents = vec![
        read_zip_entry_bytes(
            &bundle_dir.join("beatmaps/stable/local SArt - Local Stable.osz"),
            "map.osu",
        ),
        read_zip_entry_bytes(
            &bundle_dir.join("beatmaps/stable/local SArt - Local Stable (2).osz"),
            "map.osu",
        ),
    ];
    dup_contents.sort();
    assert_eq!(
        dup_contents,
        vec![
            b"local stable dup osu".to_vec(),
            b"local stable osu".to_vec()
        ]
    );
    assert!(res_all.warnings.is_empty());
}

// TC-11 (`FR-04`, `BUG-07`, Q4): Full end-to-end chain:
// `sync_lazer_with_reader` (real content-addressed files via `storage.ini`) +
// `ingest_stable_db_into_connection` + `scan_local_songs_into_connection` -> `disk_size_bytes` in SQLite ->
// Migration v4->v5 & `upsert_beatmapsets` `COALESCE` preservation -> `compute_backup_estimate`
// (including lowercase `songs/` fallback when `NULL`, online-with-local-diff in default mode,
// missing folder graceful `0 B`, and pure-online Lazer sets in `package_all_beatmaps = true`).
#[test]
fn tc11_compute_backup_estimate_uses_real_disk_bytes_and_supports_filtered_all_osz() {
    let temp = tempfile::tempdir().unwrap();

    // 1. Verify Migration v4 -> v5 adds nullable `disk_size_bytes` while preserving existing rows
    {
        let mig_conn = Connection::open_in_memory().unwrap();
        mig_conn
            .execute_batch(
                r"
                CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
                INSERT INTO meta (key, value) VALUES ('schema_version', '4');
                CREATE TABLE beatmapsets (
                    id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '', title_unicode TEXT NOT NULL DEFAULT '',
                    artist TEXT NOT NULL DEFAULT '', artist_unicode TEXT NOT NULL DEFAULT '', creator TEXT NOT NULL DEFAULT '',
                    source TEXT NOT NULL DEFAULT '', tags TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'unranked',
                    bpm REAL NOT NULL DEFAULT 0, folder_name TEXT NOT NULL DEFAULT '', audio_filename TEXT NOT NULL DEFAULT '',
                    background_file TEXT NOT NULL DEFAULT '', preview_time INTEGER NOT NULL DEFAULT -1,
                    has_video INTEGER NOT NULL DEFAULT 0, has_storyboard INTEGER NOT NULL DEFAULT 0,
                    last_updated TEXT NOT NULL DEFAULT '', added_at INTEGER NOT NULL DEFAULT 0,
                    data_source TEXT NOT NULL DEFAULT 'local_scan', lazer_uuid TEXT DEFAULT NULL,
                    search_text TEXT NOT NULL DEFAULT ''
                );
                INSERT INTO beatmapsets (id, title) VALUES (777, 'Legacy Row');
                ",
            )
            .unwrap();
        init_database(&mig_conn).unwrap();
        let disk_sz: Option<i64> = mig_conn
            .query_row(
                "SELECT disk_size_bytes FROM beatmapsets WHERE id = 777",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(disk_sz, None);
    }

    // 2. Real Stable (`songs/` lowercase) + Scanned + Lazer (`storage.ini` sharded files) fixtures
    let stable_dir = temp.path().join("stable");
    let songs_lower = stable_dir.join("songs");
    fs::create_dir_all(songs_lower.join("101 Online")).unwrap();
    fs::write(
        songs_lower.join("101 Online").join("audio.mp3"),
        vec![0x01_u8; 3_000],
    )
    .unwrap();
    fs::create_dir_all(songs_lower.join("150 Hybrid")).unwrap();
    fs::write(
        songs_lower.join("150 Hybrid").join("audio.mp3"),
        vec![0x02_u8; 2_500],
    )
    .unwrap();
    fs::create_dir_all(songs_lower.join("local Fallback")).unwrap();
    fs::write(
        songs_lower.join("local Fallback").join("audio.mp3"),
        vec![0x11_u8; 4_000],
    )
    .unwrap();
    fs::write(
        songs_lower.join("local Fallback").join("map.osu"),
        vec![0x22_u8; 1_000],
    )
    .unwrap();

    let scan_dir = temp.path().join("scan_songs");
    fs::create_dir_all(scan_dir.join("Scanned Local")).unwrap();
    let scan_osu = b"osu file format v14\n[Metadata]\nTitle:ScanEst\nArtist:SA\nBeatmapID:0\nBeatmapSetID:-1\n";
    fs::write(scan_dir.join("Scanned Local").join("map.osu"), scan_osu).unwrap();
    fs::write(
        scan_dir.join("Scanned Local").join("bg.jpg"),
        vec![0x33_u8; 1_200],
    )
    .unwrap();
    let expected_scan_bytes = (scan_osu.len() + 1_200) as u64;

    let lazer_config = temp.path().join("lazer_config");
    let lazer_storage = temp.path().join("lazer_storage");
    fs::create_dir_all(&lazer_config).unwrap();
    fs::create_dir_all(&lazer_storage).unwrap();
    fs::write(
        lazer_config.join("storage.ini"),
        format!("\u{feff}FullPath = \"{}\"\n", lazer_storage.display()),
    )
    .unwrap();
    let lh_on = "7777777777777777777777777777777777777777777777777777777777777777";
    let lh_loc = "8888888888888888888888888888888888888888888888888888888888888888";
    write_sharded_lazer_file(&lazer_storage, lh_on, &vec![0x44_u8; 7_000]);
    write_sharded_lazer_file(&lazer_storage, lh_loc, &vec![0x55_u8; 9_000]);

    let mut conn = open_memory_db();

    // Ingest Stable (101 pure online = 3_000 B, 150 online w/ local diff = 2_500 B)
    let stable_db = StableDatabase {
        version: 20_250_108,
        folder_count: 2,
        account_unlocked: true,
        unlock_date: 0,
        username: "Player".to_string(),
        permissions: 0,
        beatmaps: vec![
            make_stable_bm("st_101", 1011, 101, "Art", "Online Known", "101 Online"),
            make_stable_bm("st_150_on", 1501, 150, "Art", "Hybrid Known", "150 Hybrid"),
            make_stable_bm("st_150_loc", 0, 150, "Art", "Hybrid Known", "150 Hybrid"),
        ],
    };
    ingest_stable_db_into_connection(&mut conn, &stable_dir, stable_db).unwrap();
    scan_local_songs_into_connection(&mut conn, &scan_dir).unwrap();

    // Sync Lazer via real storage.ini sharded files (200 pure online = 7_000 B, local = 9_000 B)
    let mock_lazer = MockLazerReader {
        data: LazerData {
            beatmap_sets: vec![
                make_lazer_set(
                    "1111aaaa-0000-0000-0000-000000000001",
                    200,
                    "LArt",
                    "Lazer Online",
                    "lz_200",
                    vec![LazerNamedFile {
                        filename: "audio.mp3".to_string(),
                        file_hash: lh_on.to_string(),
                    }],
                ),
                make_lazer_set(
                    "2222bbbb-0000-0000-0000-000000000002",
                    -1,
                    "LArt",
                    "Lazer Local",
                    "lz_loc",
                    vec![LazerNamedFile {
                        filename: "audio.mp3".to_string(),
                        file_hash: lh_loc.to_string(),
                    }],
                ),
            ],
            ..LazerData::default()
        },
    };
    sync_lazer_with_reader(&mut conn, &lazer_config, &mock_lazer).unwrap();

    // Verify all 3 ingestion paths persisted exact `disk_size_bytes` in SQLite
    let db_101: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE id = 101",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let db_150: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE id = 150",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let db_200: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE id = 200",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let db_lz_loc: Option<u64> = conn.query_row("SELECT disk_size_bytes FROM beatmapsets WHERE lazer_uuid = '2222bbbb-0000-0000-0000-000000000002'", [], |r| r.get(0)).unwrap();
    let db_scan: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE data_source = 'local_scan'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(db_101, Some(3_000));
    assert_eq!(db_150, Some(2_500));
    assert_eq!(db_200, Some(7_000));
    assert_eq!(db_lz_loc, Some(9_000));
    assert_eq!(db_scan, Some(expected_scan_bytes));

    // Verify `upsert_beatmapsets` COALESCE preserves non-null `disk_size_bytes` on both update_full & update_partial
    upsert_beatmapsets(
        &mut conn,
        &[
            make_set_record(
                101,
                "Art",
                "Online Known",
                "101 Online",
                BeatmapSource::OsuDb,
                None,
                None,
            ), // update_full with None
            make_set_record(
                200,
                "LArt",
                "Lazer Online",
                "hash200",
                BeatmapSource::LocalScan,
                None,
                None,
            ), // update_partial with None
        ],
        &[],
    )
    .unwrap();
    let preserved_101: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE id = 101",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let preserved_200: Option<u64> = conn
        .query_row(
            "SELECT disk_size_bytes FROM beatmapsets WHERE id = 200",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(preserved_101, Some(3_000));
    assert_eq!(preserved_200, Some(7_000));

    // Add one legacy NULL-size Stable folder fallback (5_000 B) and one missing folder (0 B)
    upsert_beatmapsets(
        &mut conn,
        &[
            make_set_record(
                -102,
                "Art",
                "Local Fallback",
                "local Fallback",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
            make_set_record(
                -103,
                "Art",
                "Local Missing",
                "nonexistent",
                BeatmapSource::OsuDb,
                None,
                None,
            ),
        ],
        &[
            make_bm_record("e_-102", -1, -102, BeatmapSource::OsuDb),
            make_bm_record("e_-103", -1, -103, BeatmapSource::OsuDb),
        ],
    )
    .unwrap();

    let settings = AppSettings {
        osu_stable_dir: Some(stable_dir.to_string_lossy().to_string()),
        osu_lazer_dir: Some(lazer_config.to_string_lossy().to_string()),
        ..AppSettings::default()
    };

    // 3. Offline-only estimate includes: 150 (online w/ local diff = 2_500) + scan + lz_loc (9_000) + fallback (5_000) + missing (0)
    let est_offline = compute_backup_estimate(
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
    assert_eq!(est_offline.local_count, 5);
    assert_eq!(
        est_offline.local_bytes,
        Some(2_500 + expected_scan_bytes + 9_000 + 5_000)
    );

    // 4. Filtered 100% `.osz` estimate includes pure online Stable (3_000) + pure online Lazer (7_000)
    let est_all_filtered = compute_backup_estimate(
        &conn,
        &settings,
        &BackupEstimateOptions {
            stable: true,
            lazer: true,
            backup_online_ids: true,
            backup_local_beatmaps: false,
            backup_by_collection: false,
            selected_collections: None,
            package_all_beatmaps: true,
            selected_set_ids: Some(vec![101, 200]),
        },
    )
    .unwrap();
    assert_eq!(est_all_filtered.local_bytes, Some(3_000 + 7_000));
}
