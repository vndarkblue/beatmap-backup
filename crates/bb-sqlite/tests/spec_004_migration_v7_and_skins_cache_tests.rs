#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::similar_names,
    clippy::too_many_lines
)]

use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use bb_sqlite::{
    get_all_skins, get_meta, get_skin_by_id, init_database, replace_skins_by_source, set_meta,
    CURRENT_SCHEMA_VERSION,
};
use rusqlite::{params, Connection};

fn build_schema_v4_db() -> Connection {
    let conn = Connection::open_in_memory().unwrap();
    conn.execute_batch(
        r"
        CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
        INSERT INTO meta (key, value) VALUES ('schema_version', '4');
        CREATE TABLE beatmapsets (
            id INTEGER PRIMARY KEY,
            title TEXT NOT NULL,
            title_unicode TEXT DEFAULT '',
            artist TEXT NOT NULL,
            artist_unicode TEXT DEFAULT '',
            creator TEXT NOT NULL,
            source TEXT DEFAULT '',
            tags TEXT DEFAULT '',
            status TEXT DEFAULT 'unknown',
            bpm REAL DEFAULT 0,
            folder_name TEXT DEFAULT '',
            audio_filename TEXT DEFAULT '',
            background_file TEXT DEFAULT '',
            preview_time INTEGER DEFAULT -1,
            has_video INTEGER DEFAULT 0,
            has_storyboard INTEGER DEFAULT 0,
            last_updated TEXT DEFAULT '',
            added_at INTEGER DEFAULT 0,
            data_source TEXT DEFAULT 'osu_db',
            lazer_uuid TEXT DEFAULT NULL,
            search_text TEXT DEFAULT ''
        );
        CREATE TABLE beatmaps (
            md5 TEXT PRIMARY KEY,
            id INTEGER NOT NULL,
            beatmapset_id INTEGER NOT NULL
        );
        CREATE TABLE collection_map_cache (
            collection_name TEXT NOT NULL,
            collection_source TEXT NOT NULL,
            md5 TEXT NOT NULL,
            PRIMARY KEY (collection_name, collection_source, md5)
        );
        CREATE TABLE skins (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            creator TEXT NOT NULL,
            classification TEXT NOT NULL,
            file_count INTEGER NOT NULL,
            total_bytes INTEGER NOT NULL,
            source_client TEXT NOT NULL,
            folder_name TEXT
        );
        ",
    )
    .unwrap();
    conn
}

fn build_schema_v5_db() -> Connection {
    let conn = build_schema_v4_db();
    conn.execute_batch(
        r"
        ALTER TABLE beatmapsets ADD COLUMN disk_size_bytes INTEGER DEFAULT NULL;
        UPDATE meta SET value = '5' WHERE key = 'schema_version';
        ",
    )
    .unwrap();
    conn
}

fn build_schema_v6_db() -> Connection {
    let conn = build_schema_v5_db();
    conn.execute_batch(
        r"
        CREATE TABLE collection_catalog (
            collection_name TEXT NOT NULL,
            collection_source TEXT NOT NULL,
            PRIMARY KEY (collection_name, collection_source)
        );
        CREATE TABLE md5_resolution_cache (
            md5 TEXT PRIMARY KEY,
            status TEXT NOT NULL,
            beatmapset_id INTEGER,
            beatmap_id INTEGER,
            checked_at INTEGER NOT NULL
        );
        UPDATE meta SET value = '6' WHERE key = 'schema_version';
        ",
    )
    .unwrap();
    conn
}

fn skin_columns(conn: &Connection) -> Vec<String> {
    let mut stmt = conn.prepare("PRAGMA table_info('skins')").unwrap();
    stmt.query_map([], |r| r.get::<_, String>(1))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

fn make_skin(id: &str, name: &str, source: ClientSourceType, fp: Option<&str>) -> SkinRecord {
    SkinRecord {
        id: id.to_string(),
        name: name.to_string(),
        creator: "Author".to_string(),
        source,
        classification: SkinClassification::Universal,
        file_count: 10,
        total_bytes: 2048,
        folder_or_hash_path: format!("D:/osu/Skins/{name}"),
        is_protected: false,
        delete_pending: false,
        normalized_name: name.trim().to_lowercase(),
        content_fingerprint: fp.map(str::to_string),
    }
}

// TC-01 (`FR-03`): Legacy DBs at v4 and v5 upgrade directly to v7 in a single `init_database` call.
#[test]
fn tc01_migration_from_v4_and_v5_upgrades_directly_to_v7_in_single_open() {
    assert_eq!(CURRENT_SCHEMA_VERSION, 8);

    for (label, conn) in [("v4", build_schema_v4_db()), ("v5", build_schema_v5_db())] {
        init_database(&conn).unwrap_or_else(|e| panic!("init_database failed for {label}: {e}"));
        assert_eq!(
            get_meta(&conn, "schema_version").unwrap().as_deref(),
            Some("8"),
            "{label} DB must upgrade directly to schema_version 8 in one open"
        );
        let cols = skin_columns(&conn);
        assert!(
            cols.iter().any(|c| c == "normalized_name"),
            "{label} -> v7 must add skins.normalized_name"
        );
        assert!(
            cols.iter().any(|c| c == "content_fingerprint"),
            "{label} -> v7 must add skins.content_fingerprint"
        );
    }
}

// TC-02 (`FR-03`): v6 -> v7 preserves other tables, invalidates pre-v7 skins & sync fingerprints,
// and reads NULL/empty `normalized_name` safely via fallback.
#[test]
fn tc02_migration_v6_to_v7_invalidates_legacy_skins_preserves_other_tables_and_reads_null_safely() {
    let conn = build_schema_v6_db();
    conn.execute(
        "INSERT INTO beatmapsets (id, title, artist, creator) VALUES (1001, 'MapA', 'ArtA', 'CreA')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO collection_catalog (collection_name, collection_source) VALUES ('Fav', 'stable')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO md5_resolution_cache (md5, status, beatmapset_id, beatmap_id, checked_at) VALUES ('deadbeef', 'resolved', 2002, 20021, 123)",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO skins (id, name, creator, classification, file_count, total_bytes, source_client, folder_name) VALUES ('OldBareId', 'Legacy Skin', 'OldAuthor', 'universal', 5, 500, 'stable', 'D:/osu/Skins/OldBareId')",
        [],
    )
    .unwrap();
    for key in [
        "stable_synced_mtime_ms",
        "stable_synced_size_bytes",
        "lazer_synced_mtime_ms",
        "lazer_synced_size_bytes",
    ] {
        set_meta(&conn, key, "99999").unwrap();
    }

    init_database(&conn).unwrap();

    assert_eq!(
        get_meta(&conn, "schema_version").unwrap().as_deref(),
        Some("8")
    );
    // Legacy pre-v7 skins and sync fingerprints invalidated
    assert_eq!(get_all_skins(&conn).unwrap().len(), 0);
    for key in [
        "stable_synced_mtime_ms",
        "stable_synced_size_bytes",
        "lazer_synced_mtime_ms",
        "lazer_synced_size_bytes",
    ] {
        assert_eq!(
            get_meta(&conn, key).unwrap(),
            None,
            "sync fingerprint key {key} must be cleared on v6 -> v7 upgrade"
        );
    }

    // Other tables preserved 100%
    let set_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM beatmapsets", [], |r| r.get(0))
        .unwrap();
    let col_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM collection_catalog", [], |r| r.get(0))
        .unwrap();
    let md5_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM md5_resolution_cache", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(set_count, 1);
    assert_eq!(col_count, 1);
    assert_eq!(md5_count, 1);

    // Defensive read of NULL normalized_name falls back cleanly via normalize_skin_name(&name)
    conn.execute(
        "INSERT INTO skins (id, name, creator, classification, file_count, total_bytes, source_client, folder_name, normalized_name, content_fingerprint) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL, '')",
        params![
            "legacy_null_id",
            "  WhiteCat  ",
            "WC",
            "universal",
            3,
            300,
            "stable",
            "D:/osu/Skins/WhiteCat"
        ],
    )
    .unwrap();
    let all = get_all_skins(&conn).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].normalized_name, "whitecat");
    assert_eq!(all[0].content_fingerprint, None);

    let single = get_skin_by_id(&conn, "legacy_null_id").unwrap().unwrap();
    assert_eq!(single.normalized_name, "whitecat");
    assert_eq!(single.content_fingerprint, None);
}

// TC-03 (`FR-03`): Re-opening an already-v7 DB is a no-op (no ALTER TABLE, preserves v7 cache);
// a simulated failure inside migration_v7 rolls back SAVEPOINT so schema and version stay in sync.
#[test]
fn tc03_reopening_v7_is_noop_and_failed_migration_rolls_back_savepoint() {
    // (a) Already-v7 reopen preserves rows & meta without re-running migration
    let mut v7_conn = Connection::open_in_memory().unwrap();
    init_database(&v7_conn).unwrap();
    let s = make_skin(
        "stable:0123456789abcdef:WhiteCat",
        "WhiteCat",
        ClientSourceType::Stable,
        Some("fp_v7_1"),
    );
    replace_skins_by_source(&mut v7_conn, ClientSourceType::Stable, &[s]).unwrap();
    set_meta(&v7_conn, "stable_synced_mtime_ms", "123456").unwrap();

    init_database(&v7_conn).unwrap();
    assert_eq!(get_all_skins(&v7_conn).unwrap().len(), 1);
    assert_eq!(
        get_meta(&v7_conn, "stable_synced_mtime_ms")
            .unwrap()
            .as_deref(),
        Some("123456")
    );

    // (b) Forced failure during migration_v7 rolls back SAVEPOINT cleanly
    let failing_v6 = build_schema_v6_db();
    failing_v6
        .execute_batch(
            "INSERT INTO skins (id, name, creator, classification, file_count, total_bytes, source_client, folder_name)
             VALUES ('legacy', 'Legacy', 'Author', 'universal', 2, 42, 'stable', 'Legacy');",
        )
        .unwrap();
    set_meta(&failing_v6, "stable_synced_mtime_ms", "123456").unwrap();
    set_meta(&failing_v6, "lazer_synced_size_bytes", "789").unwrap();
    failing_v6
        .execute_batch(
            r"
            CREATE TRIGGER abort_v7_meta_update
            BEFORE INSERT ON meta
            WHEN NEW.key = 'schema_version' AND NEW.value = '7'
            BEGIN
                SELECT RAISE(ABORT, 'simulated v7 failure');
            END;
            ",
        )
        .unwrap();

    let err = init_database(&failing_v6);
    assert!(err.is_err(), "migration_v7 must propagate SQL error");
    assert_eq!(
        get_meta(&failing_v6, "schema_version").unwrap().as_deref(),
        Some("6"),
        "schema_version must remain 6 after rollback"
    );
    let cols = skin_columns(&failing_v6);
    assert!(
        !cols.iter().any(|c| c == "normalized_name"),
        "ALTER TABLE must roll back with SAVEPOINT migration_v7"
    );
    assert!(
        !cols.iter().any(|c| c == "content_fingerprint"),
        "ALTER TABLE must roll back with SAVEPOINT migration_v7"
    );
    let legacy_name: String = failing_v6
        .query_row("SELECT name FROM skins WHERE id = 'legacy'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(legacy_name, "Legacy", "Cache deletion must roll back");
    assert_eq!(
        get_meta(&failing_v6, "stable_synced_mtime_ms")
            .unwrap()
            .as_deref(),
        Some("123456")
    );
    assert_eq!(
        get_meta(&failing_v6, "lazer_synced_size_bytes")
            .unwrap()
            .as_deref(),
        Some("789")
    );
}

// TC-04 (`FR-03`): `replace_skins_by_source` atomically prunes removed skins of target source,
// preserves other source, and rolls back cleanly on mid-transaction DB error.
#[test]
fn tc04_replace_skins_by_source_is_atomic_prunes_zombies_and_rolls_back_on_error() {
    let mut conn = Connection::open_in_memory().unwrap();
    init_database(&conn).unwrap();

    let s_old = make_skin(
        "stable:1111111111111111:OldSkin",
        "OldSkin",
        ClientSourceType::Stable,
        Some("fp_old"),
    );
    let s_keep = make_skin(
        "stable:1111111111111111:KeepSkin",
        "KeepSkin",
        ClientSourceType::Stable,
        Some("fp_keep"),
    );
    let l_keep = make_skin(
        "lazer:aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee",
        "LazerSkin",
        ClientSourceType::Lazer,
        Some("fp_lazer"),
    );

    replace_skins_by_source(
        &mut conn,
        ClientSourceType::Stable,
        &[s_old, s_keep.clone()],
    )
    .unwrap();
    replace_skins_by_source(
        &mut conn,
        ClientSourceType::Lazer,
        std::slice::from_ref(&l_keep),
    )
    .unwrap();

    // (a) Replace Stable with updated set (OldSkin removed, NewSkin added) -> Lazer untouched
    let s_new = make_skin(
        "stable:1111111111111111:NewSkin",
        "NewSkin",
        ClientSourceType::Stable,
        Some("fp_new"),
    );
    replace_skins_by_source(
        &mut conn,
        ClientSourceType::Stable,
        &[s_keep.clone(), s_new.clone()],
    )
    .unwrap();

    let all = get_all_skins(&conn).unwrap();
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|s| s.name != "OldSkin"));
    assert!(all.iter().any(|s| s.id == l_keep.id));
    assert!(all.iter().any(|s| s.id == s_new.id));

    // (b) Mid-transaction insert abort rolls back DELETE, preserving previous Stable cache
    conn.execute_batch(
        r"
        CREATE TRIGGER abort_bad_skin
        BEFORE INSERT ON skins
        WHEN NEW.name = 'PoisonSkin'
        BEGIN
            SELECT RAISE(ABORT, 'simulated insert failure');
        END;
        ",
    )
    .unwrap();

    let poison = make_skin(
        "stable:1111111111111111:PoisonSkin",
        "PoisonSkin",
        ClientSourceType::Stable,
        Some("fp_poison"),
    );
    let res = replace_skins_by_source(&mut conn, ClientSourceType::Stable, &[s_keep, poison]);
    assert!(res.is_err(), "PoisonSkin trigger must fail transaction");

    let after_rollback = get_all_skins(&conn).unwrap();
    assert_eq!(
        after_rollback.len(),
        3,
        "Previous Stable & Lazer cache must remain intact after rollback"
    );
    assert!(after_rollback.iter().any(|s| s.id == s_new.id));
    assert!(after_rollback.iter().any(|s| s.id == l_keep.id));
}
