//! Spec `003-backup-collections-md5-sync` — Locked Test Suite (Group A: `TC-01` → `TC-04`).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::assert_is_empty
)]

use bb_core::models::backup::{
    disambiguate_collection_items, BbakCollectionItem, CollectionExportSource,
};
use bb_sqlite::{
    clear_not_found_md5_resolutions, get_library_stats, init_database,
    list_source_collections_with_counts, query_resolved_set_ids_for_md5s,
    replace_source_collections, upsert_md5_resolution, Md5ResolutionEntry, Md5ResolutionStatus,
};
use rusqlite::{params, Connection};

fn seed_v5_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        r"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta (key, value) VALUES ('schema_version', '5');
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
            data_source TEXT NOT NULL DEFAULT 'osu_db',
            lazer_uuid TEXT DEFAULT NULL,
            search_text TEXT NOT NULL DEFAULT '',
            disk_size_bytes INTEGER DEFAULT NULL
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
            circles INTEGER NOT NULL DEFAULT 0,
            sliders INTEGER NOT NULL DEFAULT 0,
            spinners INTEGER NOT NULL DEFAULT 0,
            max_combo INTEGER DEFAULT NULL,
            osu_filename TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'unranked',
            played INTEGER NOT NULL DEFAULT 0,
            last_played INTEGER NOT NULL DEFAULT 0,
            highest_grade TEXT DEFAULT NULL,
            data_source TEXT NOT NULL DEFAULT 'osu_db',
            total_duration_ms INTEGER DEFAULT NULL,
            playable_duration_ms INTEGER DEFAULT NULL,
            drain_duration_ms INTEGER DEFAULT NULL
        );
        CREATE TABLE collection_map_cache (
            collection_name TEXT NOT NULL,
            collection_source TEXT NOT NULL,
            md5 TEXT NOT NULL,
            PRIMARY KEY (collection_name, collection_source, md5)
        );
        INSERT INTO collection_map_cache VALUES ('LegacyFav', 'stable', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa');
        INSERT INTO collection_map_cache VALUES ('LegacyLazer', 'lazer', 'bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb');
        ",
    )
    .unwrap();
    conn
}

fn insert_set_and_map(conn: &Connection, set_id: i64, md5: &str, data_source: &str) {
    conn.execute(
        "INSERT OR IGNORE INTO beatmapsets (id, title, artist, creator, status, data_source) VALUES (?1, 'T', 'A', 'C', 'ranked', ?2)",
        params![set_id, data_source],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO beatmaps (md5, id, beatmapset_id, version, data_source) VALUES (?1, ?2, ?3, 'Normal', ?4)",
        params![md5, set_id * 10, set_id, data_source],
    )
    .unwrap();
}

// TC-01 (`FR-01`, `FR-05`): Migration v5 -> v6 runs atomically inside `SAVEPOINT migration_v6`,
// backfills `collection_catalog`, enforces strict `CHECK` on `md5_resolution_cache`, handles
// synthetic v4 DBs without `collection_map_cache`, and rolls back cleanly on failure.
#[test]
fn tc01_migration_v5_to_v6_is_atomic_backfills_catalog_and_enforces_strict_check() {
    // (a) Standard v5 -> v6 migration & backfill
    let conn = seed_v5_db();
    init_database(&conn).unwrap();

    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(version, "8");

    let mut stmt = conn
        .prepare("SELECT collection_name, collection_source FROM collection_catalog ORDER BY collection_source, collection_name")
        .unwrap();
    let catalog: Vec<(String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        catalog,
        vec![
            ("LegacyLazer".to_string(), "lazer".to_string()),
            ("LegacyFav".to_string(), "stable".to_string()),
        ]
    );

    // Strict CHECK constraints on md5_resolution_cache
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m1', 'invalid', 1, 10, 100)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m2', 'resolved', NULL, 10, 100)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m3', 'resolved', 0, 10, 100)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m4', 'not_found', 123, NULL, 100)",
            [],
        )
        .is_err());
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m5', 'resolved', 123, 456, 100)",
            [],
        )
        .is_ok());
    assert!(conn
        .execute(
            "INSERT INTO md5_resolution_cache VALUES ('m6', 'not_found', NULL, NULL, 100)",
            [],
        )
        .is_ok());

    // Idempotent re-init
    init_database(&conn).unwrap();

    // (b) Synthetic v4 DB without collection_map_cache still migrates cleanly to v6
    let v4_conn = Connection::open_in_memory().unwrap();
    v4_conn
        .execute_batch(
            "CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             INSERT INTO meta VALUES ('schema_version', '4');
             CREATE TABLE beatmapsets (id INTEGER PRIMARY KEY);",
        )
        .unwrap();
    init_database(&v4_conn).unwrap();
    let v4_after: String = v4_conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(v4_after, "8");

    // (c) Atomic rollback safety: injected failure during migration preserves v5 version & rows
    let fail_conn = seed_v5_db();
    fail_conn
        .execute_batch(
            "CREATE TABLE collection_catalog (
                 collection_name TEXT NOT NULL,
                 collection_source TEXT NOT NULL,
                 PRIMARY KEY (collection_name, collection_source)
             );
             CREATE TRIGGER fail_catalog_backfill BEFORE INSERT ON collection_catalog
             BEGIN
                 SELECT RAISE(ABORT, 'simulated migration failure');
             END;",
        )
        .unwrap();
    assert!(init_database(&fail_conn).is_err());
    let still_v5: String = fail_conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(still_v5, "5");
    let map_rows: i64 = fail_conn
        .query_row("SELECT COUNT(*) FROM collection_map_cache", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(map_rows, 2);
}

// TC-02 (`FR-05`, `BUG-17`, Q4): `replace_source_collections` prunes deleted/renamed zombies,
// preserves 0-map collections (safe SQL & counted in `get_library_stats`), leaves other source and
// `md5_resolution_cache` untouched, and handles truly empty `&[]`.
#[test]
fn tc02_replace_source_collections_prunes_zombies_preserves_empty_and_handles_true_empty() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let md5_old = "11111111111111111111111111111111".to_string();
    let md5_kept = "22222222222222222222222222222222".to_string();
    let md5_lazer = "33333333333333333333333333333333".to_string();

    replace_source_collections(
        &mut conn,
        "stable",
        &[
            ("Old".to_string(), vec![md5_old.clone()]),
            ("Kept".to_string(), vec![md5_kept.clone()]),
            ("EmptyStable".to_string(), Vec::new()),
        ],
    )
    .unwrap();
    replace_source_collections(
        &mut conn,
        "lazer",
        &[("LazerOnly".to_string(), vec![md5_lazer.clone()])],
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_kept.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(777),
            beatmap_id: Some(7770),
            checked_at: 100,
        },
    )
    .unwrap();

    // (a) Replace stable: drop "Old", rename to "Renamed", keep "Kept" & "EmptyStable"
    replace_source_collections(
        &mut conn,
        "stable",
        &[
            ("Kept".to_string(), vec![md5_kept.clone()]),
            ("Renamed".to_string(), vec![md5_old.clone()]),
            ("EmptyStable".to_string(), Vec::new()),
        ],
    )
    .unwrap();

    let stable_cols = list_source_collections_with_counts(&conn, "stable").unwrap();
    let names: Vec<&str> = stable_cols.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, vec!["EmptyStable", "Kept", "Renamed"]);
    assert!(stable_cols[0].md5_list.is_empty());
    assert_eq!(stable_cols[0].beatmapset_count, 0);

    // `get_library_stats.total_collections` includes 0-map "EmptyStable" (distinct names: EmptyStable, Kept, Renamed, LazerOnly = 4)
    let stats = get_library_stats(&conn).unwrap();
    assert_eq!(stats.total_collections, 4);

    // Lazer & md5_resolution_cache remain untouched
    let lazer_cols = list_source_collections_with_counts(&conn, "lazer").unwrap();
    assert_eq!(lazer_cols.len(), 1);
    assert_eq!(lazer_cols[0].name, "LazerOnly");
    assert_eq!(
        query_resolved_set_ids_for_md5s(&conn, &[md5_kept]).unwrap(),
        vec![777]
    );

    // (b) Truly empty stable source clears all stable collections, keeps lazer & cache
    replace_source_collections(&mut conn, "stable", &[]).unwrap();
    assert!(list_source_collections_with_counts(&conn, "stable")
        .unwrap()
        .is_empty());
    assert_eq!(
        list_source_collections_with_counts(&conn, "lazer")
            .unwrap()
            .len(),
        1
    );
    let cache_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM md5_resolution_cache", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(cache_count, 1);
}

// TC-03 (`FR-01`, `FR-02`, `BUG-08`, Q3): Real local/resolved_online/not_found/pending counts,
// `query_resolved_set_ids_for_md5s` deduplicates overlapping `beatmapset_id`, and scoped
// `clear_not_found_md5_resolutions` leaves out-of-scope `not_found` and `resolved` rows intact.
#[test]
fn tc03_collection_counts_dedup_set_ids_and_scoped_clear_not_found() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let md5_local = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa0001".to_string();
    let md5_cache_same_set = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa0002".to_string();
    let md5_cache_other = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa0003".to_string();
    let md5_404_in = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa0004".to_string();
    let md5_pending = "aaaaaaaaaaaaaaaaaaaaaaaaaaaa0005".to_string();
    let md5_404_out = "bbbbbbbbbbbbbbbbbbbbbbbbbbbb0001".to_string();

    insert_set_and_map(&conn, 1001, &md5_local, "osu_db");
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_cache_same_set.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(1001),
            beatmap_id: Some(10011),
            checked_at: 100,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_cache_other.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(2002),
            beatmap_id: Some(20022),
            checked_at: 100,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_404_in.clone(),
            status: Md5ResolutionStatus::NotFound,
            beatmapset_id: None,
            beatmap_id: None,
            checked_at: 100,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: md5_404_out.clone(),
            status: Md5ResolutionStatus::NotFound,
            beatmapset_id: None,
            beatmap_id: None,
            checked_at: 100,
        },
    )
    .unwrap();

    let all_in = vec![
        md5_local.clone(),
        md5_cache_same_set.clone(),
        md5_cache_other.clone(),
        md5_404_in.clone(),
        md5_pending.clone(),
    ];
    replace_source_collections(
        &mut conn,
        "stable",
        &[
            ("InScope".to_string(), all_in.clone()),
            ("OutOfScope".to_string(), vec![md5_404_out.clone()]),
        ],
    )
    .unwrap();

    let cols = list_source_collections_with_counts(&conn, "stable").unwrap();
    let in_col = cols.iter().find(|c| c.name == "InScope").unwrap();
    assert_eq!(in_col.local_count, 1);
    assert_eq!(in_col.resolved_online_count, 2);
    assert_eq!(in_col.not_found_count, 1);
    assert_eq!(in_col.pending_count, 1);
    assert_eq!(in_col.resolved_online_md5s.len(), 2);
    assert_eq!(in_col.not_found_md5s, vec![md5_404_in.clone()]);
    assert_eq!(in_col.pending_md5s, vec![md5_pending.clone()]);

    // Two distinct MD5s mapping to set 1001 deduplicate to [1001, 2002]
    let resolved_ids = query_resolved_set_ids_for_md5s(&conn, &all_in).unwrap();
    assert_eq!(resolved_ids, vec![1001, 2002]);

    // Scoped clear removes only md5_404_in
    let deleted_empty = clear_not_found_md5_resolutions(&conn, Some(&[])).unwrap();
    assert_eq!(deleted_empty, 0);

    let deleted = clear_not_found_md5_resolutions(&conn, Some(&all_in)).unwrap();
    assert_eq!(deleted, 1);

    let cols_after = list_source_collections_with_counts(&conn, "stable").unwrap();
    let in_after = cols_after.iter().find(|c| c.name == "InScope").unwrap();
    let out_after = cols_after.iter().find(|c| c.name == "OutOfScope").unwrap();
    assert_eq!(in_after.not_found_count, 0);
    assert_eq!(in_after.pending_count, 2);
    assert_eq!(in_after.resolved_online_count, 2);
    assert_eq!(out_after.not_found_count, 1);
}

// TC-04 (`FR-01`, `FR-03`, `FR-05`): MD5 trim/lowercase/empty/dup normalization, empty slices,
// idempotent `upsert_md5_resolution` (rejects/coerces invalid Resolved row), and collision-free
// `disambiguate_collection_items` (including pre-existing `"Favorites (stable)"` & legacy `None`).
#[test]
fn tc04_md5_normalization_empty_slices_and_collision_free_disambiguation() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    replace_source_collections(
        &mut conn,
        "stable",
        &[(
            "Messy".to_string(),
            vec![
                "  ABCDEF0123456789ABCDEF0123456789  ".to_string(),
                "abcdef0123456789abcdef0123456789".to_string(),
                "   ".to_string(),
                String::new(),
            ],
        )],
    )
    .unwrap();

    let cols = list_source_collections_with_counts(&conn, "stable").unwrap();
    assert_eq!(cols.len(), 1);
    assert_eq!(
        cols[0].md5_list,
        vec!["abcdef0123456789abcdef0123456789".to_string()]
    );

    // Empty slice safety
    assert!(query_resolved_set_ids_for_md5s(&conn, &[])
        .unwrap()
        .is_empty());

    // Idempotent upsert with uppercase MD5 & strict guard against invalid Resolved (set_id <= 0 / None)
    let upper = "  ABCDEF0123456789ABCDEF0123456789 ".to_string();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: upper.clone(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(1234),
            beatmap_id: Some(5678),
            checked_at: 10,
        },
    )
    .unwrap();
    upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: "abcdef0123456789abcdef0123456789".to_string(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(9999),
            beatmap_id: Some(8888),
            checked_at: 20,
        },
    )
    .unwrap();
    let row_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM md5_resolution_cache", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(row_count, 1);
    assert_eq!(
        query_resolved_set_ids_for_md5s(&conn, &[upper]).unwrap(),
        vec![9999]
    );

    // Invalid Resolved row without positive beatmapset_id must NOT be stored as 'resolved'
    let invalid_res = upsert_md5_resolution(
        &conn,
        &Md5ResolutionEntry {
            md5: "00000000000000000000000000000bad".to_string(),
            status: Md5ResolutionStatus::Resolved,
            beatmapset_id: Some(0),
            beatmap_id: Some(111),
            checked_at: 30,
        },
    );
    if invalid_res.is_ok() {
        let status: String = conn
            .query_row(
                "SELECT status FROM md5_resolution_cache WHERE md5 = '00000000000000000000000000000bad'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "not_found");
    }

    // Disambiguation: pre-existing "Favorites (stable)" + colliding Stable/Lazer "Favorites" + legacy duplicate None
    let disambiguated = disambiguate_collection_items(vec![
        BbakCollectionItem {
            name: "Favorites (stable)".to_string(),
            source: Some(CollectionExportSource::Stable),
            md5_list: vec!["m0".to_string()],
        },
        BbakCollectionItem {
            name: "Favorites".to_string(),
            source: Some(CollectionExportSource::Stable),
            md5_list: vec!["m1".to_string()],
        },
        BbakCollectionItem {
            name: "Favorites".to_string(),
            source: Some(CollectionExportSource::Lazer),
            md5_list: vec!["m2".to_string()],
        },
        BbakCollectionItem {
            name: "Legacy".to_string(),
            source: None,
            md5_list: vec!["m3".to_string()],
        },
        BbakCollectionItem {
            name: "Legacy".to_string(),
            source: None,
            md5_list: vec!["m4".to_string()],
        },
    ]);
    let out_names: Vec<&str> = disambiguated.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        out_names,
        vec![
            "Favorites (stable)",
            "Favorites (stable) (2)",
            "Favorites (lazer)",
            "Legacy",
            "Legacy (2)",
        ]
    );
}
