#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_core::models::backup::{ClientSourceType, DependencyPinReason};
use bb_core::models::score::ScoreRecord;
use bb_sqlite::{
    count_replay_dependencies_by_reason, count_scores, count_skins, get_score_by_replay_hash,
    get_scores_by_beatmap_md5, init_database, query_replay_dependencies_by_md5s,
    query_replay_dependencies_by_reason, query_unresolvable_orphans, upsert_scores,
    CURRENT_SCHEMA_VERSION,
};
use rusqlite::Connection;

/// Helper to create a legacy Schema v3 database with varied data.
#[allow(clippy::too_many_lines)]
fn create_v3_database_with_data() -> Connection {
    let conn = Connection::open_in_memory().unwrap();

    conn.execute_batch(
        r"
        PRAGMA foreign_keys = OFF;

        CREATE TABLE meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        INSERT INTO meta (key, value) VALUES ('schema_version', '3');

        CREATE TABLE beatmapsets (
            id                 INTEGER PRIMARY KEY,
            title              TEXT NOT NULL DEFAULT '',
            title_unicode      TEXT NOT NULL DEFAULT '',
            artist             TEXT NOT NULL DEFAULT '',
            artist_unicode     TEXT NOT NULL DEFAULT '',
            creator            TEXT NOT NULL DEFAULT '',
            source             TEXT NOT NULL DEFAULT '',
            tags               TEXT NOT NULL DEFAULT '',
            status             TEXT NOT NULL DEFAULT 'unranked',
            bpm                REAL NOT NULL DEFAULT 0,
            folder_name        TEXT NOT NULL DEFAULT '',
            audio_filename     TEXT NOT NULL DEFAULT '',
            background_file    TEXT NOT NULL DEFAULT '',
            preview_time       INTEGER NOT NULL DEFAULT -1,
            has_video          INTEGER NOT NULL DEFAULT 0,
            has_storyboard     INTEGER NOT NULL DEFAULT 0,
            last_updated       TEXT NOT NULL DEFAULT '',
            added_at           INTEGER NOT NULL DEFAULT 0,
            data_source        TEXT NOT NULL DEFAULT 'local_scan',
            lazer_uuid         TEXT DEFAULT NULL,
            search_text        TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE beatmaps (
            md5                TEXT PRIMARY KEY,
            id                 INTEGER NOT NULL DEFAULT 0,
            beatmapset_id      INTEGER NOT NULL REFERENCES beatmapsets(id) ON DELETE CASCADE,
            version            TEXT NOT NULL DEFAULT '',
            mode               TEXT NOT NULL DEFAULT 'osu',
            stars              REAL NOT NULL DEFAULT 0,
            ar                 REAL NOT NULL DEFAULT 0,
            cs                 REAL NOT NULL DEFAULT 0,
            hp                 REAL NOT NULL DEFAULT 0,
            od                 REAL NOT NULL DEFAULT 0,
            bpm                REAL NOT NULL DEFAULT 0,
            min_bpm            REAL NOT NULL DEFAULT 0,
            max_bpm            REAL NOT NULL DEFAULT 0,
            total_length       INTEGER NOT NULL DEFAULT 0,
            hit_length         INTEGER NOT NULL DEFAULT 0,
            total_duration_ms  INTEGER DEFAULT NULL,
            playable_duration_ms INTEGER DEFAULT NULL,
            drain_duration_ms  INTEGER DEFAULT NULL,
            circles            INTEGER NOT NULL DEFAULT 0,
            sliders            INTEGER NOT NULL DEFAULT 0,
            spinners           INTEGER NOT NULL DEFAULT 0,
            max_combo          INTEGER DEFAULT NULL,
            osu_filename       TEXT NOT NULL DEFAULT '',
            status             TEXT NOT NULL DEFAULT 'unranked',
            played             INTEGER NOT NULL DEFAULT 0,
            last_played        INTEGER NOT NULL DEFAULT 0,
            highest_grade      TEXT DEFAULT NULL,
            data_source        TEXT NOT NULL DEFAULT 'local_scan'
        );

        CREATE TABLE collection_map_cache (
            collection_name    TEXT NOT NULL,
            collection_source  TEXT NOT NULL,
            md5                TEXT NOT NULL,
            PRIMARY KEY (collection_name, collection_source, md5)
        );
        ",
    )
    .unwrap();

    // Populate with 100 beatmapsets and 200 beatmaps
    for i in 1..=100 {
        let title = if i % 5 == 0 {
            format!("Bài Hát Số {i} — Tiếng Việt có dấu ' \" ; --")
        } else if i % 7 == 0 {
            format!("東方Project 曲目 #{i} 🌸")
        } else {
            format!("Song Title {i}")
        };

        conn.execute(
            r"
            INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
            VALUES (?1, ?2, 'Various Artists', 'Mapper', 'ranked', ?3)
            ",
            rusqlite::params![i, title, format!("{i} Folder")],
        )
        .unwrap();

        // 2 diffs per set
        let diff1_status = if i % 2 == 0 { "ranked" } else { "approved" };
        let diff2_status = if i % 3 == 0 { "qualified" } else { "loved" };

        conn.execute(
            r"
            INSERT INTO beatmaps (md5, id, beatmapset_id, version, status, total_duration_ms)
            VALUES (?1, ?2, ?3, 'Normal', ?4, 120000)
            ",
            rusqlite::params![format!("md5_set_{i}_diff_1"), i * 10 + 1, i, diff1_status],
        )
        .unwrap();

        conn.execute(
            r"
            INSERT INTO beatmaps (md5, id, beatmapset_id, version, status, total_duration_ms)
            VALUES (?1, ?2, ?3, 'Insane', ?4, 150000)
            ",
            rusqlite::params![format!("md5_set_{i}_diff_2"), i * 10 + 2, i, diff2_status],
        )
        .unwrap();
    }

    // Insert collection cache records
    conn.execute(
        "INSERT INTO collection_map_cache (collection_name, collection_source, md5) VALUES ('Favorites', 'stable', 'md5_set_1_diff_1')",
        [],
    )
    .unwrap();

    conn
}

#[test]
fn test_stress_migration_v3_to_v4_preserves_large_dataset() {
    let conn = create_v3_database_with_data();

    // Check count before migration
    let sets_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmapsets", [], |r| r.get(0))
        .unwrap();
    let maps_before: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmaps", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sets_before, 100);
    assert_eq!(maps_before, 200);

    // Run migration
    init_database(&conn).unwrap();

    // Verify version is 4
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, CURRENT_SCHEMA_VERSION.to_string());

    // Verify all existing records survived exactly
    let sets_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmapsets", [], |r| r.get(0))
        .unwrap();
    let maps_after: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmaps", [], |r| r.get(0))
        .unwrap();
    assert_eq!(sets_after, 100);
    assert_eq!(maps_after, 200);

    // Verify unicode title with quotes and dashes survived intact
    let title: String = conn
        .query_row("SELECT title FROM beatmapsets WHERE id = 5", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(title, "Bài Hát Số 5 — Tiếng Việt có dấu ' \" ; --");

    let jp_title: String = conn
        .query_row("SELECT title FROM beatmapsets WHERE id = 7", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(jp_title, "東方Project 曲目 #7 🌸");

    // Verify new tables are ready and empty
    assert_eq!(count_scores(&conn).unwrap(), 0);
    assert_eq!(count_skins(&conn).unwrap(), 0);

    // Idempotency: Run init_database 10 times consecutively
    for _ in 0..10 {
        init_database(&conn).unwrap();
    }

    let version_recheck: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version_recheck, "8");
}

#[test]
fn test_stress_stepwise_migration_from_v0_v1_v2() {
    // 1. Fresh empty database (v0)
    let conn_v0 = Connection::open_in_memory().unwrap();
    init_database(&conn_v0).unwrap();
    assert_eq!(
        conn_v0
            .query_row::<String, _, _>(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        "8"
    );

    // 2. Database at v1
    let conn_v1 = Connection::open_in_memory().unwrap();
    conn_v1
        .execute_batch(
            r"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta (key, value) VALUES ('schema_version', '1');
        CREATE TABLE beatmapsets (id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '');
        CREATE TABLE beatmaps (md5 TEXT PRIMARY KEY, id INTEGER NOT NULL DEFAULT 0, beatmapset_id INTEGER NOT NULL REFERENCES beatmapsets(id));
        ",
        )
        .unwrap();
    init_database(&conn_v1).unwrap();
    assert_eq!(
        conn_v1
            .query_row::<String, _, _>(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        "8"
    );

    // 3. Database at v2
    let conn_v2 = Connection::open_in_memory().unwrap();
    conn_v2
        .execute_batch(
            r"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta (key, value) VALUES ('schema_version', '2');
        CREATE TABLE beatmapsets (id INTEGER PRIMARY KEY, title TEXT NOT NULL DEFAULT '');
        CREATE TABLE beatmaps (md5 TEXT PRIMARY KEY, id INTEGER NOT NULL DEFAULT 0, beatmapset_id INTEGER NOT NULL REFERENCES beatmapsets(id));
        CREATE TABLE collection_map_cache (collection_name TEXT NOT NULL, collection_source TEXT NOT NULL, md5 TEXT NOT NULL, PRIMARY KEY (collection_name, collection_source, md5));
        ",
        )
        .unwrap();
    init_database(&conn_v2).unwrap();
    assert_eq!(
        conn_v2
            .query_row::<String, _, _>(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0)
            )
            .unwrap(),
        "8"
    );
}

#[test]
fn test_stress_duplicate_score_upserts_and_batch_internal_duplicates() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let make_score = |id: &str, score: i64, acc: f64, rank: &str, rep_hash: &str| ScoreRecord {
        id: id.to_string(),
        beatmap_md5: "test_md5".to_string(),
        beatmap_online_id: 1234,
        beatmap_set_id: 567,
        beatmap_set_uuid: None,
        ruleset_id: 0,
        player_name: "Gamer".to_string(),
        total_score: score,
        max_combo: 500,
        accuracy: acc,
        rank: rank.to_string(),
        date: "2026-03-01T00:00:00Z".to_string(),
        date_ticks: 0,
        mods: 0,
        mods_json: None,
        replay_hash: rep_hash.to_string(),
        has_replay_file: true,
        replay_file_path: Some(format!("Data/r/{rep_hash}.osr")),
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
    };

    // Scenario 1: Batch containing duplicate IDs within the SAME batch
    let batch_with_duplicates = vec![
        make_score("score-dup-1", 1_000_000, 0.90, "B", "hash_v1"),
        make_score("score-unique-2", 3_000_000, 0.95, "A", "hash_2"),
        make_score("score-dup-1", 5_000_000, 0.99, "S", "hash_v2"), // duplicate ID in same batch!
    ];

    let affected = upsert_scores(&mut conn, &batch_with_duplicates).unwrap();
    assert_eq!(affected, 3); // 3 insert/update operations executed
    assert_eq!(count_scores(&conn).unwrap(), 2); // exactly 2 unique rows!

    // Verify score-dup-1 was updated to the latest values
    let updated = get_score_by_replay_hash(&conn, "hash_v2").unwrap();
    assert!(updated.is_some());
    let s = updated.unwrap();
    assert_eq!(s.id, "score-dup-1");
    assert_eq!(s.total_score, 5_000_000);
    assert_eq!(s.accuracy, 0.99);
    assert_eq!(s.rank, "S");
    assert_eq!(s.replay_hash, "hash_v2");

    // Scenario 2: Upserting again with completely updated values
    let second_update = vec![make_score(
        "score-dup-1",
        10_000_000,
        1.0,
        "SS",
        "hash_v3_perfect",
    )];
    upsert_scores(&mut conn, &second_update).unwrap();
    assert_eq!(count_scores(&conn).unwrap(), 2); // still 2 unique rows

    let rechecked = get_score_by_replay_hash(&conn, "hash_v3_perfect").unwrap();
    assert!(rechecked.is_some());
    assert_eq!(rechecked.unwrap().total_score, 10_000_000);

    // Old hash should no longer exist
    assert!(get_score_by_replay_hash(&conn, "hash_v1")
        .unwrap()
        .is_none());
    assert!(get_score_by_replay_hash(&conn, "hash_v2")
        .unwrap()
        .is_none());
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_stress_score_boundary_values_and_special_characters() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let scores = vec![
        // Extreme total_score (i64::MAX)
        ScoreRecord {
            id: "score-huge".to_string(),
            beatmap_md5: "md5_huge".to_string(),
            beatmap_online_id: 1,
            beatmap_set_id: 1,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Whale".to_string(),
            total_score: i64::MAX,
            max_combo: i32::MAX,
            accuracy: 1.0,
            rank: "SS".to_string(),
            date: "2026-03-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: i32::MAX,
            mods_json: Some(r#"{"speed": 1.5, "ac": true}"#.to_string()),
            replay_hash: "hash_huge".to_string(),
            has_replay_file: true,
            replay_file_path: Some("Data/r/huge.osr".to_string()),
            is_lazer_score: true,
            source: ClientSourceType::Lazer,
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
        // Negative score and 0 accuracy
        ScoreRecord {
            id: "score-zero".to_string(),
            beatmap_md5: "md5_zero".to_string(),
            beatmap_online_id: 0,
            beatmap_set_id: 0,
            beatmap_set_uuid: None,
            ruleset_id: 255, // boundary u8 ruleset
            player_name: "Failed Run".to_string(),
            total_score: 0,
            max_combo: 0,
            accuracy: 0.0,
            rank: "F".to_string(),
            date: "2026-03-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: "hash_zero".to_string(),
            has_replay_file: false,
            replay_file_path: None,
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
        // SQL injection attempt and Unicode player name
        ScoreRecord {
            id: "score-inject".to_string(),
            beatmap_md5: "md5_inject".to_string(),
            beatmap_online_id: -1,
            beatmap_set_id: -1,
            beatmap_set_uuid: None,
            ruleset_id: 3, // mania
            player_name: "Robert'); DROP TABLE scores;-- Nguyễn 👑".to_string(),
            total_score: 750_000,
            max_combo: 800,
            accuracy: 0.965,
            rank: "A".to_string(),
            date: "2026-03-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 16,
            mods_json: None,
            replay_hash: "hash_inject".to_string(),
            has_replay_file: true,
            replay_file_path: Some("C:\\osu!\\Data\\r\\special.osr".to_string()),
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
    assert_eq!(count_scores(&conn).unwrap(), 3);

    // Verify huge values
    let huge = get_score_by_replay_hash(&conn, "hash_huge")
        .unwrap()
        .unwrap();
    assert_eq!(huge.total_score, i64::MAX);
    assert_eq!(huge.max_combo, i32::MAX);
    assert_eq!(huge.mods, i32::MAX);

    // Verify SQL injection attempt was safely escaped and Unicode preserved
    let injected = get_score_by_replay_hash(&conn, "hash_inject")
        .unwrap()
        .unwrap();
    assert_eq!(
        injected.player_name,
        "Robert'); DROP TABLE scores;-- Nguyễn 👑"
    );

    // Verify ruleset_id 255
    let zero = get_score_by_replay_hash(&conn, "hash_zero")
        .unwrap()
        .unwrap();
    assert_eq!(zero.ruleset_id, 255);
}

#[test]
fn test_stress_multiple_scores_same_beatmap_ordering() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let mut scores = Vec::new();
    for i in 1..=50 {
        scores.push(ScoreRecord {
            id: format!("score-{i}"),
            beatmap_md5: "common_md5".to_string(),
            beatmap_online_id: 100,
            beatmap_set_id: 10,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: format!("Player {i}"),
            total_score: i64::from(i) * 100_000, // score goes from 100k to 5M
            max_combo: i * 10,
            accuracy: 0.90 + f64::from(i) * 0.001,
            rank: "S".to_string(),
            date: format!("2026-03-{:02}T00:00:00Z", (i % 28) + 1),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: format!("rep_{i}"),
            has_replay_file: true,
            replay_file_path: Some(format!("Data/r/rep_{i}.osr")),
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
        });
    }

    upsert_scores(&mut conn, &scores).unwrap();
    assert_eq!(count_scores(&conn).unwrap(), 50);

    let retrieved = get_scores_by_beatmap_md5(&conn, "common_md5").unwrap();
    assert_eq!(retrieved.len(), 50);

    // Must be ordered by total_score DESC
    for w in retrieved.windows(2) {
        assert!(
            w[0].total_score >= w[1].total_score,
            "Expected descending score ordering: {} < {}",
            w[0].total_score,
            w[1].total_score
        );
    }
    assert_eq!(retrieved[0].total_score, 5_000_000);
    assert_eq!(retrieved[49].total_score, 100_000);
}

#[test]
#[allow(clippy::too_many_lines)]
fn test_stress_complex_dependency_join_pin_reason_matrix() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    // 1. Clean Ranked online set
    conn.execute(
        "INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name) VALUES (10, 'Ranked Set', 'Artist', 'Mapper', 'ranked', '10')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_clean_ranked', 101, 10, 'Insane', 'Ranked')",
        [],
    ).unwrap();

    // 2. Clean Loved online set (case variation 'LOVED')
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_clean_loved', 102, 10, 'Extra', 'LOVED')",
        [],
    ).unwrap();

    // 3. Clean Graveyard online set ('graveyard')
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_clean_graveyard', 103, 10, 'Normal', 'graveyard')",
        [],
    ).unwrap();

    // 4. Various Trainer Diff patterns
    let trainer_diff_names = [
        ("md5_t_1", "Insane [1.2x 200bpm]"),
        ("md5_t_2", "Expert [0.9x]"),
        ("md5_t_3", "Hard [1.5x]"),
        ("md5_t_4", "osu-trainer v1.2"),
        ("md5_t_5", "Speed Up 220BPM"),
        ("md5_t_6", "Pitch Shift +2"),
        ("md5_t_7", "Extreme [2.0x]"),
        ("md5_t_8", "Fast [200bpm]"),
        ("md5_t_9", "Challenge [1.1x]"),
    ];

    for (md5, diff_name) in trainer_diff_names {
        conn.execute(
            "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES (?1, 105, 10, ?2, 'ranked')",
            rusqlite::params![md5, diff_name],
        ).unwrap();
    }

    // Insert parent sets for -1 and 0
    conn.execute(
        "INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name) VALUES (-1, 'Custom Set', 'Local Artist', 'Me', 'unranked', '-1')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name) VALUES (0, 'Zero Set', 'Local Artist', 'Me', 'unranked', '0')",
        [],
    ).unwrap();

    // 5. Trainer diff name that ALSO has negative beatmapset_id
    // Trainer condition MUST take precedence over locally_edited!
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_t_precedence_1', 0, -1, 'Practice [1.2x 200bpm]', 'unranked')",
        [],
    ).unwrap();

    // 6. Trainer diff name that ALSO has status = 'locallymodified'
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_t_precedence_2', 106, 10, 'Edit [1.5x]', 'locallymodified')",
        [],
    ).unwrap();

    // 7. Locally Edited diffs
    // 7a. status = 'locallymodified'
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_local_status_mod', 107, 10, 'Custom CS', 'LocallyModified')",
        [],
    ).unwrap();
    // 7b. status = '0'
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_local_status_zero', 108, 10, 'Zero Status', '0')",
        [],
    ).unwrap();
    // 7c. beatmapset_id = -1
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_local_neg_set', 0, -1, 'Local Song Diff', 'unranked')",
        [],
    ).unwrap();
    // 7d. beatmapset_id = 0
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_local_zero_set', 0, 0, 'Zero Set Diff', 'unranked')",
        [],
    ).unwrap();

    // 8. Outdated online diffs
    // 8a. beatmapset_id > 0 but beatmap.id <= 0 (unsubmitted difficulty)
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_outdated_no_map_id', 0, 10, 'WIP Diff', 'ranked')",
        [],
    ).unwrap();
    // 8b. status = 'unranked'
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_outdated_unranked', 109, 10, 'Unranked Diff', 'unranked')",
        [],
    ).unwrap();
    // 8c. status = 'wip'
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_outdated_wip', 110, 10, 'WIP Diff 2', 'wip')",
        [],
    ).unwrap();

    // 9. Missing parent beatmapset: beatmap points to beatmapset 99999 which does NOT exist in beatmapsets
    // (Simulating a corrupt database where foreign keys were off during insertion)
    conn.execute_batch(
        r"
        PRAGMA foreign_keys = OFF;
        INSERT INTO beatmaps (md5, id, beatmapset_id, version, status) VALUES ('md5_missing_parent_set', 111, 99999, 'Orphaned Parent', 'ranked');
        PRAGMA foreign_keys = ON;
        ",
    ).unwrap();

    // Now insert scores corresponding to each category
    let mut test_scores = Vec::new();

    let mut add_test_score = |id: &str, md5: &str, score_set_id: i32| {
        test_scores.push(ScoreRecord {
            id: id.to_string(),
            beatmap_md5: md5.to_string(),
            beatmap_online_id: 100,
            beatmap_set_id: score_set_id,
            beatmap_set_uuid: None,
            ruleset_id: 0,
            player_name: "Tester".to_string(),
            total_score: 1_000_000,
            max_combo: 500,
            accuracy: 0.98,
            rank: "S".to_string(),
            date: "2026-03-01T00:00:00Z".to_string(),
            date_ticks: 0,
            mods: 0,
            mods_json: None,
            replay_hash: format!("rep_{id}"),
            has_replay_file: true,
            replay_file_path: Some(format!("Data/r/rep_{id}.osr")),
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
        });
    };

    // Clean online
    add_test_score("s_clean_1", "md5_clean_ranked", 10);
    add_test_score("s_clean_2", "md5_clean_loved", 10);
    add_test_score("s_clean_3", "md5_clean_graveyard", 10);

    // Trainer diffs (9 patterns + 2 precedence cases = 11)
    for (i, (md5, _)) in trainer_diff_names.iter().enumerate() {
        add_test_score(&format!("s_trainer_{i}"), md5, 10);
    }
    add_test_score("s_t_prec_1", "md5_t_precedence_1", -1);
    add_test_score("s_t_prec_2", "md5_t_precedence_2", 10);

    // Locally edited
    add_test_score("s_loc_1", "md5_local_status_mod", 10);
    add_test_score("s_loc_2", "md5_local_status_zero", 10);
    add_test_score("s_loc_3", "md5_local_neg_set", -1);
    add_test_score("s_loc_4", "md5_local_zero_set", 0);
    // Score with score.beatmap_set_id <= 0 on an otherwise clean map
    add_test_score("s_loc_score_neg_set", "md5_clean_ranked", -1);

    // Outdated online
    add_test_score("s_out_1", "md5_outdated_no_map_id", 10);
    add_test_score("s_out_2", "md5_outdated_unranked", 10);
    add_test_score("s_out_3", "md5_outdated_wip", 10);

    // Missing parent beatmapset
    add_test_score("s_missing_parent", "md5_missing_parent_set", 99999);

    // Orphaned local (MD5 not in beatmaps table at all)
    add_test_score("s_orphan_1", "md5_completely_missing_from_disk_1", 888);
    add_test_score("s_orphan_2", "md5_completely_missing_from_disk_2", 888);

    upsert_scores(&mut conn, &test_scores).unwrap();

    // Assert counts by reason
    let counts = count_replay_dependencies_by_reason(&conn).unwrap();

    // 1. CleanOnline
    // Note: s_clean_1, s_clean_2, s_clean_3, and s_missing_parent (has b.id>0, b.beatmapset_id>0, status='ranked')
    let clean =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::CleanOnline).unwrap();
    assert_eq!(
        counts.get(&DependencyPinReason::CleanOnline).copied(),
        Some(clean.len())
    );
    assert_eq!(clean.len(), 4);

    // 2. TrainerDiff
    // 9 patterns + 2 precedence cases = 11
    let trainers =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::TrainerDiff).unwrap();
    assert_eq!(
        counts.get(&DependencyPinReason::TrainerDiff).copied(),
        Some(trainers.len())
    );
    assert_eq!(trainers.len(), 11);

    // 3. LocallyEdited
    // 4 local maps + 1 clean map with score.beatmap_set_id = -1
    let local =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::LocallyEdited).unwrap();
    assert_eq!(
        counts.get(&DependencyPinReason::LocallyEdited).copied(),
        Some(local.len())
    );
    assert_eq!(local.len(), 5);

    // 4. OutdatedOnline
    let outdated =
        query_replay_dependencies_by_reason(&conn, DependencyPinReason::OutdatedOnline).unwrap();
    assert_eq!(
        counts.get(&DependencyPinReason::OutdatedOnline).copied(),
        Some(outdated.len())
    );
    assert_eq!(outdated.len(), 3);

    // 5. OrphanedLocal
    let orphans = query_unresolvable_orphans(&conn).unwrap();
    assert_eq!(
        counts.get(&DependencyPinReason::OrphanedLocal).copied(),
        Some(orphans.len())
    );
    assert_eq!(orphans.len(), 2);

    // Verify missing parent beatmapset row was gracefully handled
    let missing_parent_row = clean
        .iter()
        .find(|r| r.score_id == "s_missing_parent")
        .unwrap();
    assert_eq!(missing_parent_row.beatmap_title, None);
    assert_eq!(missing_parent_row.beatmap_artist, None);
    assert_eq!(missing_parent_row.set_folder_name, None);
    assert_eq!(
        missing_parent_row.diff_name,
        Some("Orphaned Parent".to_string())
    );
}

#[test]
fn test_stress_query_by_md5_batch_extremes() {
    let conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    // Query empty list
    let empty = query_replay_dependencies_by_md5s(&conn, &[]).unwrap();
    assert_eq!(empty.len(), 0);

    // Query list with 200 MD5s (batch query stress)
    let md5_list: Vec<String> = (0..200).map(|i| format!("md5_query_{i}")).collect();
    let res = query_replay_dependencies_by_md5s(&conn, &md5_list).unwrap();
    assert_eq!(res.len(), 0);
}
