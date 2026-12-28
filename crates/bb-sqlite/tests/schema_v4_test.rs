#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::backup::{ClientSourceType, DependencyPinReason};
use bb_core::models::score::ScoreRecord;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use bb_sqlite::{
    count_replay_dependencies_by_reason, count_scores, count_skins, delete_skin, get_all_skins,
    get_score_by_replay_hash, get_scores_by_beatmap_md5, get_skin_by_id, init_database,
    query_all_replay_dependencies, query_replay_dependencies_by_md5s,
    query_replay_dependencies_by_reason, query_unresolvable_orphans, upsert_scores, upsert_skins,
    CURRENT_SCHEMA_VERSION,
};
use rusqlite::Connection;

#[test]
fn test_t1_11_01_fresh_db_schema_version_is_4() {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();

    assert_eq!(version, "8");
    assert_eq!(CURRENT_SCHEMA_VERSION, 8);
}

#[test]
fn test_t1_11_02_migration_from_v3_to_v4_preserves_data() {
    let conn = Connection::open_in_memory().unwrap();

    // Set up schema v3 manually with some existing beatmaps and beatmapsets
    conn.execute_batch(
        r"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta (key, value) VALUES ('schema_version', '3');

        CREATE TABLE beatmapsets (
            id INTEGER PRIMARY KEY,
            title TEXT NOT NULL DEFAULT '',
            title_unicode TEXT NOT NULL DEFAULT '',
            artist TEXT NOT NULL DEFAULT '',
            artist_unicode TEXT NOT NULL DEFAULT '',
            creator TEXT NOT NULL DEFAULT '',
            source TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'unranked',
            bpm REAL NOT NULL DEFAULT 0,
            folder_name TEXT NOT NULL DEFAULT '',
            audio_filename TEXT NOT NULL DEFAULT '',
            background_file TEXT NOT NULL DEFAULT '',
            preview_time INTEGER NOT NULL DEFAULT -1,
            has_video INTEGER NOT NULL DEFAULT 0,
            has_storyboard INTEGER NOT NULL DEFAULT 0,
            last_updated TEXT NOT NULL DEFAULT '',
            added_at INTEGER NOT NULL DEFAULT 0,
            data_source TEXT NOT NULL DEFAULT 'local_scan',
            lazer_uuid TEXT DEFAULT NULL,
            search_text TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE beatmaps (
            md5 TEXT PRIMARY KEY,
            id INTEGER NOT NULL DEFAULT 0,
            beatmapset_id INTEGER NOT NULL REFERENCES beatmapsets(id) ON DELETE CASCADE,
            version TEXT NOT NULL DEFAULT '',
            mode TEXT NOT NULL DEFAULT 'osu',
            stars REAL NOT NULL DEFAULT 0,
            ar REAL NOT NULL DEFAULT 0,
            cs REAL NOT NULL DEFAULT 0,
            hp REAL NOT NULL DEFAULT 0,
            od REAL NOT NULL DEFAULT 0,
            bpm REAL NOT NULL DEFAULT 0,
            min_bpm REAL NOT NULL DEFAULT 0,
            max_bpm REAL NOT NULL DEFAULT 0,
            total_length INTEGER NOT NULL DEFAULT 0,
            hit_length INTEGER NOT NULL DEFAULT 0,
            total_duration_ms INTEGER DEFAULT NULL,
            playable_duration_ms INTEGER DEFAULT NULL,
            drain_duration_ms INTEGER DEFAULT NULL,
            circles INTEGER NOT NULL DEFAULT 0,
            sliders INTEGER NOT NULL DEFAULT 0,
            spinners INTEGER NOT NULL DEFAULT 0,
            max_combo INTEGER DEFAULT NULL,
            osu_filename TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'unranked',
            played INTEGER NOT NULL DEFAULT 0,
            last_played INTEGER NOT NULL DEFAULT 0,
            highest_grade TEXT DEFAULT NULL,
            data_source TEXT NOT NULL DEFAULT 'local_scan'
        );

        INSERT INTO beatmapsets (id, title, artist) VALUES (555, 'Existing Set', 'Existing Artist');
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
        VALUES ('existing_md5', 5551, 555, 'Normal', 'ranked');
        ",
    )
    .unwrap();

    // Now run migration via init_database
    init_database(&conn).unwrap();

    // Verify version is now 8
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "8");

    // Verify existing data preserved
    let title: String = conn
        .query_row("SELECT title FROM beatmapsets WHERE id = 555", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(title, "Existing Set");

    // Verify skins and scores tables exist
    let skins_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM skins", [], |r| r.get(0))
        .unwrap();
    assert_eq!(skins_count, 0);

    let scores_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM scores", [], |r| r.get(0))
        .unwrap();
    assert_eq!(scores_count, 0);
}

#[test]
fn test_t1_11_03_scores_table_indexes() {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let mut stmt = conn
        .prepare("SELECT name FROM pragma_index_list('scores')")
        .unwrap();
    let index_names: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();

    assert!(index_names.contains(&"idx_scores_beatmap_md5".to_string()));
    assert!(index_names.contains(&"idx_scores_replay_hash".to_string()));
    assert!(index_names.contains(&"idx_scores_beatmap_set_id".to_string()));
}

#[test]
fn test_t1_11_04_view_replay_dependencies_exists() {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let view_type: String = conn
        .query_row(
            "SELECT type FROM sqlite_master WHERE name = 'view_replay_dependencies'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(view_type, "view");
}

#[test]
fn test_t1_11_05_migration_idempotency() {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();
    init_database(&conn).unwrap();
    init_database(&conn).unwrap();

    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "8");
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_t1_12_replay_dependency_queries_comprehensive() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    // Populate library:
    // 1. Clean Ranked online set
    conn.execute(
        r"
        INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
        VALUES (10, 'Ranked Set', 'Ranked Artist', 'Mapper', 'ranked', '10 Ranked Set')
        ",
        [],
    )
    .unwrap();
    conn.execute(
        r"
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
        VALUES ('clean_md5', 101, 10, 'Insane', 'ranked')
        ",
        [],
    )
    .unwrap();

    // 2. Custom diff with beatmapset_id <= 0 (Locally Edited)
    conn.execute(
        r"
        INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
        VALUES (-1, 'Custom Set', 'Local Artist', 'Me', 'unranked', '-1 Custom Set')
        ",
        [],
    )
    .unwrap();
    conn.execute(
        r"
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
        VALUES ('custom_md5', 0, -1, 'Practice Diff', 'unranked')
        ",
        [],
    )
    .unwrap();

    // 3. osu-trainer diff (diff name contains '[1.2x 200bpm]')
    conn.execute(
        r"
        INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
        VALUES (20, 'Trainer Parent Set', 'Fast Artist', 'Mapper2', 'ranked', '20 Trainer Set')
        ",
        [],
    )
    .unwrap();
    conn.execute(
        r"
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
        VALUES ('trainer_md5', 201, 20, 'Expert [1.2x 200bpm]', 'ranked')
        ",
        [],
    )
    .unwrap();

    // 4. Outdated online map (beatmapset_id > 0, but unranked/updated diff)
    conn.execute(
        r"
        INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
        VALUES (30, 'Outdated Set', 'Outdated Artist', 'Mapper3', 'unranked', '30 Outdated Set')
        ",
        [],
    )
    .unwrap();
    conn.execute(
        r"
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
        VALUES ('outdated_md5', 0, 30, 'Hard', 'unranked')
        ",
        [],
    )
    .unwrap();

    // Scores
    let scores = vec![
        ScoreRecord {
            id: "s_clean".to_string(),
            beatmap_md5: "clean_md5".to_string(),
            beatmap_online_id: 101,
            beatmap_set_id: 10,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Gamer".to_string(),
            total_score: 10_000_000,
            max_combo: 1200,
            accuracy: 0.99,
            rank: "S".to_string(),
            date: "2026-02-01T12:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_clean".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/hash_clean.osr".to_string()),
            is_lazer_score: false,
            source: ClientSourceType::Stable,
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
        },
        ScoreRecord {
            id: "s_custom".to_string(),
            beatmap_md5: "custom_md5".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: -1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Gamer".to_string(),
            total_score: 5_000_000,
            max_combo: 600,
            accuracy: 0.95,
            rank: "A".to_string(),
            date: "2026-02-02T12:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_custom".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/hash_custom.osr".to_string()),
            is_lazer_score: false,
            source: ClientSourceType::Stable,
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
        },
        ScoreRecord {
            id: "s_trainer".to_string(),
            beatmap_md5: "trainer_md5".to_string(),
            beatmap_online_id: 201,
            beatmap_set_id: 20,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Gamer".to_string(),
            total_score: 8_500_000,
            max_combo: 900,
            accuracy: 0.97,
            rank: "A".to_string(),
            date: "2026-02-03T12:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_trainer".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/hash_trainer.osr".to_string()),
            is_lazer_score: false,
            source: ClientSourceType::Stable,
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
        },
        ScoreRecord {
            id: "s_outdated".to_string(),
            beatmap_md5: "outdated_md5".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 30,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Gamer".to_string(),
            total_score: 7_000_000,
            max_combo: 750,
            accuracy: 0.96,
            rank: "B".to_string(),
            date: "2026-02-04T12:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_outdated".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/hash_outdated.osr".to_string()),
            is_lazer_score: false,
            source: ClientSourceType::Stable,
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
        },
        ScoreRecord {
            id: "s_orphan".to_string(),
            beatmap_md5: "missing_on_disk_md5".to_string(),
            beatmap_online_id: 99999,
            beatmap_set_id: 9999,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Gamer".to_string(),
            total_score: 9_999_999,
            max_combo: 1100,
            accuracy: 0.98,
            rank: "S".to_string(),
            date: "2026-02-05T12:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_orphan".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/hash_orphan.osr".to_string()),
            is_lazer_score: false,
            source: ClientSourceType::Stable,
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
        },
    ];

    upsert_scores(&mut conn, &scores).unwrap();

    // T1.12.01: Query replays whose beatmap MD5 exists in installed beatmaps table
    let all_deps = query_all_replay_dependencies(&conn).unwrap();
    assert_eq!(all_deps.len(), 5);

    let installed_deps: Vec<_> = all_deps
        .iter()
        .filter(|d| d.local_beatmap_id.is_some())
        .collect();
    assert_eq!(installed_deps.len(), 4);

    // T1.12.02: Query replays whose beatmap MD5 is missing from local database
    let orphans = query_unresolvable_orphans(&conn).unwrap();
    assert_eq!(orphans.len(), 1);
    assert_eq!(orphans[0].beatmap_md5, "missing_on_disk_md5");
    assert_eq!(orphans[0].pin_reason, DependencyPinReason::OrphanedLocal);

    // T1.12.03: Query custom difficulty replays where beatmapset_id <= 0
    let custom_deps =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::LocallyEdited).unwrap();
    assert_eq!(custom_deps.len(), 1);
    assert_eq!(custom_deps[0].beatmap_md5, "custom_md5");

    // T1.12.04: Query clean online replays where beatmapset_id > 0 and status is Ranked
    let clean_deps =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::CleanOnline).unwrap();
    assert_eq!(clean_deps.len(), 1);
    assert_eq!(clean_deps[0].beatmap_md5, "clean_md5");

    // Trainer query
    let trainer_deps =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::TrainerDiff).unwrap();
    assert_eq!(trainer_deps.len(), 1);
    assert_eq!(trainer_deps[0].beatmap_md5, "trainer_md5");

    // Outdated query
    let outdated_deps =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::OutdatedOnline).unwrap();
    assert_eq!(outdated_deps.len(), 1);
    assert_eq!(outdated_deps[0].beatmap_md5, "outdated_md5");

    // T1.12.05: Count distinct replays grouped by dependency pin reason
    let counts = count_replay_dependencies_by_reason(&conn).unwrap();
    assert_eq!(counts.get(&DependencyPinReason::CleanOnline), Some(&1));
    assert_eq!(counts.get(&DependencyPinReason::LocallyEdited), Some(&1));
    assert_eq!(counts.get(&DependencyPinReason::TrainerDiff), Some(&1));
    assert_eq!(counts.get(&DependencyPinReason::OutdatedOnline), Some(&1));
    assert_eq!(counts.get(&DependencyPinReason::OrphanedLocal), Some(&1));

    // Test query by list of MD5s
    let selected = query_replay_dependencies_by_md5s(
        &conn,
        &["clean_md5".to_string(), "trainer_md5".to_string()],
    )
    .unwrap();
    assert_eq!(selected.len(), 2);

    // Test scores repo queries
    let total_scores = count_scores(&conn).unwrap();
    assert_eq!(total_scores, 5);

    let clean_scores = get_scores_by_beatmap_md5(&conn, "clean_md5").unwrap();
    assert_eq!(clean_scores.len(), 1);
    assert_eq!(clean_scores[0].id, "s_clean");

    let by_hash = get_score_by_replay_hash(&conn, "hash_clean").unwrap();
    assert!(by_hash.is_some());
    assert_eq!(by_hash.unwrap().id, "s_clean");
}

#[test]
fn test_skins_repository_v4_integration() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let skin = SkinRecord {
        id: "skin-123".to_string(),
        name: "Test Skin".to_string(),
        creator: "Skinner".to_string(),
        source: ClientSourceType::Stable,
        classification: SkinClassification::Universal,
        file_count: 50,
        total_bytes: 10_000_000,
        folder_or_hash_path: "Skins/Test Skin".to_string(),
        is_protected: false,
        delete_pending: false,
        normalized_name: String::new(),
        content_fingerprint: None,
    };

    let affected = upsert_skins(&mut conn, &[skin]).unwrap();
    assert_eq!(affected, 1);

    assert_eq!(count_skins(&conn).unwrap(), 1);

    let fetched = get_skin_by_id(&conn, "skin-123").unwrap();
    assert!(fetched.is_some());
    assert_eq!(fetched.unwrap().name, "Test Skin");

    let all = get_all_skins(&conn).unwrap();
    assert_eq!(all.len(), 1);

    let deleted = delete_skin(&conn, "skin-123").unwrap();
    assert!(deleted);
    assert_eq!(count_skins(&conn).unwrap(), 0);
}
