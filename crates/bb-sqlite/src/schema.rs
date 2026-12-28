use crate::error::SqliteError;
use crate::normalize::register_normalize_function;
use rusqlite::Connection;

/// Current database schema version.
pub const CURRENT_SCHEMA_VERSION: i32 = 8;

/// Initializes SQLite database settings, registers scalar functions, and runs schema migrations.
///
/// # Errors
/// Returns `SqliteError` on SQL initialization or migration failure.
pub fn init_database(conn: &Connection) -> Result<(), SqliteError> {
    // 1. Configure pragmas
    conn.execute_batch(
        r"
        PRAGMA journal_mode = WAL;
        PRAGMA foreign_keys = ON;
        PRAGMA synchronous = NORMAL;
        PRAGMA temp_store = MEMORY;
        ",
    )?;

    // 2. Register custom scalar functions
    register_normalize_function(conn)?;

    // 3. Ensure meta table exists
    conn.execute_batch(
        r"
        CREATE TABLE IF NOT EXISTS meta (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        ",
    )?;

    // 4. Check current version and migrate
    let current_version: i32 = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'schema_version'",
            [],
            |r| {
                let s: String = r.get(0)?;
                Ok(s.parse::<i32>().unwrap_or(0))
            },
        )
        .unwrap_or(0);

    if current_version < CURRENT_SCHEMA_VERSION {
        run_migrations(conn, current_version)?;
    }

    Ok(())
}

/// Retrieves a metadata value by key from the `meta` table.
///
/// # Errors
/// Returns `SqliteError` if the query fails.
pub fn get_meta(conn: &Connection, key: &str) -> Result<Option<String>, SqliteError> {
    match conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0)) {
        Ok(v) => Ok(Some(v)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(SqliteError::Rusqlite(e)),
    }
}

/// Sets or updates a metadata key-value pair in the `meta` table.
///
/// # Errors
/// Returns `SqliteError` if execution fails.
pub fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<(), SqliteError> {
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        rusqlite::params![key, value],
    )?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn run_migrations(conn: &Connection, current_version: i32) -> Result<(), SqliteError> {
    if current_version < 1 {
        conn.execute_batch(
            r"
            CREATE TABLE IF NOT EXISTS beatmapsets (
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
                search_text        TEXT NOT NULL DEFAULT '',
                disk_size_bytes    INTEGER DEFAULT NULL
            );

            CREATE TABLE IF NOT EXISTS beatmaps (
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

            CREATE INDEX IF NOT EXISTS idx_beatmaps_set_id ON beatmaps(beatmapset_id);
            CREATE INDEX IF NOT EXISTS idx_beatmaps_mode ON beatmaps(mode);
            CREATE INDEX IF NOT EXISTS idx_beatmaps_status ON beatmaps(status);
            CREATE INDEX IF NOT EXISTS idx_beatmaps_stars ON beatmaps(stars);
            CREATE INDEX IF NOT EXISTS idx_beatmaps_bpm ON beatmaps(bpm);
            CREATE INDEX IF NOT EXISTS idx_beatmaps_online_id ON beatmaps(id);
            CREATE INDEX IF NOT EXISTS idx_beatmapsets_status ON beatmapsets(status);
            CREATE INDEX IF NOT EXISTS idx_beatmapsets_artist ON beatmapsets(artist);
            CREATE INDEX IF NOT EXISTS idx_beatmapsets_title ON beatmapsets(title);
            ",
        )?;
    }

    if current_version < 2 {
        conn.execute_batch(
            r"
            CREATE TABLE IF NOT EXISTS collection_map_cache (
                collection_name    TEXT NOT NULL,
                collection_source  TEXT NOT NULL,
                md5                TEXT NOT NULL,
                PRIMARY KEY (collection_name, collection_source, md5)
            );

            CREATE INDEX IF NOT EXISTS idx_collection_cache_name
                ON collection_map_cache(collection_name, collection_source);
            CREATE INDEX IF NOT EXISTS idx_collection_cache_md5
                ON collection_map_cache(md5);
            ",
        )?;
    }

    if current_version < 3 {
        // Migration 3: Add standardized duration fields if missing
        let has_total_duration: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('beatmaps') WHERE name = 'total_duration_ms'",
                [],
                |r| r.get::<_, i64>(0).map(|c| c > 0),
            )
            .unwrap_or(false);

        if !has_total_duration {
            conn.execute_batch(
                r"
                ALTER TABLE beatmaps ADD COLUMN total_duration_ms INTEGER DEFAULT NULL;
                ALTER TABLE beatmaps ADD COLUMN playable_duration_ms INTEGER DEFAULT NULL;
                ALTER TABLE beatmaps ADD COLUMN drain_duration_ms INTEGER DEFAULT NULL;
                ",
            )?;
        }
    }

    if current_version < 4 {
        conn.execute_batch(
            r"
            CREATE TABLE IF NOT EXISTS skins (
                id             TEXT PRIMARY KEY,
                name           TEXT NOT NULL,
                creator        TEXT NOT NULL,
                classification TEXT NOT NULL,
                file_count     INTEGER NOT NULL,
                total_bytes    INTEGER NOT NULL,
                source_client  TEXT NOT NULL,
                folder_name    TEXT
            );

            CREATE INDEX IF NOT EXISTS idx_skins_name ON skins(name);
            CREATE INDEX IF NOT EXISTS idx_skins_classification ON skins(classification);
            CREATE INDEX IF NOT EXISTS idx_skins_source_client ON skins(source_client);

            CREATE TABLE IF NOT EXISTS scores (
                id                TEXT PRIMARY KEY,
                beatmap_md5       TEXT NOT NULL,
                beatmap_online_id INTEGER NOT NULL,
                beatmap_set_id    INTEGER NOT NULL,
                ruleset_id        INTEGER NOT NULL,
                player_name       TEXT NOT NULL,
                total_score       INTEGER NOT NULL,
                max_combo         INTEGER NOT NULL,
                accuracy          REAL NOT NULL,
                rank              TEXT NOT NULL,
                date              TEXT NOT NULL,
                mods              INTEGER NOT NULL,
                mods_json         TEXT,
                replay_hash       TEXT NOT NULL,
                file_path         TEXT,
                is_lazer_score    INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_scores_beatmap_md5 ON scores(beatmap_md5);
            CREATE INDEX IF NOT EXISTS idx_scores_replay_hash ON scores(replay_hash);
            CREATE INDEX IF NOT EXISTS idx_scores_beatmap_set_id ON scores(beatmap_set_id);
            CREATE INDEX IF NOT EXISTS idx_scores_player_name ON scores(player_name);

            CREATE VIEW IF NOT EXISTS view_replay_dependencies AS
            SELECT
                s.id AS score_id,
                s.beatmap_md5,
                s.beatmap_online_id,
                s.beatmap_set_id,
                s.ruleset_id,
                s.player_name,
                s.total_score,
                s.max_combo,
                s.accuracy,
                s.rank,
                s.date,
                s.mods,
                s.mods_json,
                s.replay_hash,
                s.file_path,
                s.is_lazer_score,
                b.id AS local_beatmap_id,
                b.beatmapset_id AS local_set_id,
                b.version AS diff_name,
                b.status AS local_status,
                bs.title AS beatmap_title,
                bs.artist AS beatmap_artist,
                bs.creator AS beatmap_creator,
                bs.folder_name AS set_folder_name,
                CASE
                    WHEN b.md5 IS NULL THEN 'orphaned_local'
                    WHEN (
                        b.version LIKE '%[%.%x%'
                        OR b.version LIKE '%[%x]%'
                        OR b.version LIKE '%[1.%'
                        OR b.version LIKE '%[0.%'
                        OR b.version LIKE '%[2.%'
                        OR b.version LIKE '%bpm]%'
                        OR b.version LIKE '%BPM]%'
                        OR b.version LIKE '%[200bpm]%'
                        OR b.version LIKE '%[1.2x%'
                        OR b.version LIKE '%1.2x%'
                        OR b.version LIKE '%200bpm%'
                        OR LOWER(b.version) LIKE '%trainer%'
                        OR LOWER(b.version) LIKE '%speed%'
                        OR LOWER(b.version) LIKE '%pitch%'
                    ) THEN 'trainer_diff'
                    WHEN (
                        LOWER(b.status) = 'locallymodified'
                        OR b.status = '0'
                        OR b.beatmapset_id <= 0
                        OR s.beatmap_set_id <= 0
                    ) THEN 'locally_edited'
                    WHEN (
                        b.beatmapset_id > 0
                        AND b.id > 0
                        AND LOWER(b.status) IN ('ranked', 'approved', 'qualified', 'loved', 'pending', 'graveyard')
                    ) THEN 'clean_online'
                    ELSE 'outdated_online'
                END AS pin_reason
            FROM scores s
            LEFT JOIN beatmaps b ON s.beatmap_md5 = b.md5
            LEFT JOIN beatmapsets bs ON b.beatmapset_id = bs.id;
            ",
        )?;
    }

    if current_version < 5 {
        let has_disk_size: bool = conn
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('beatmapsets') WHERE name = 'disk_size_bytes'",
                [],
                |r| r.get::<_, i64>(0).map(|c| c > 0),
            )
            .unwrap_or(false);

        if !has_disk_size {
            conn.execute_batch(
                "ALTER TABLE beatmapsets ADD COLUMN disk_size_bytes INTEGER DEFAULT NULL;",
            )?;
        }
    }

    if current_version < 6 {
        conn.execute_batch("SAVEPOINT migration_v6")?;
        let migration = (|| -> Result<(), SqliteError> {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS collection_catalog (
                    collection_name TEXT NOT NULL, collection_source TEXT NOT NULL,
                    PRIMARY KEY (collection_name, collection_source));
                 CREATE TABLE IF NOT EXISTS collection_map_cache (
                    collection_name TEXT NOT NULL, collection_source TEXT NOT NULL,
                    md5 TEXT NOT NULL, PRIMARY KEY (collection_name, collection_source, md5));
                 INSERT OR IGNORE INTO collection_catalog
                    SELECT DISTINCT collection_name, collection_source FROM collection_map_cache;
                 CREATE TABLE IF NOT EXISTS md5_resolution_cache (
                    md5 TEXT PRIMARY KEY, status TEXT NOT NULL, beatmapset_id INTEGER,
                    beatmap_id INTEGER, checked_at INTEGER NOT NULL,
                    CHECK ((status = 'resolved' AND beatmapset_id IS NOT NULL AND beatmapset_id > 0)
                        OR (status = 'not_found' AND beatmapset_id IS NULL)));
                 CREATE INDEX IF NOT EXISTS idx_md5_resolution_status ON md5_resolution_cache(status);",
            )?;
            set_meta(conn, "schema_version", "6")?;
            Ok(())
        })();
        if let Err(error) = migration {
            conn.execute_batch("ROLLBACK TO migration_v6; RELEASE migration_v6")?;
            return Err(error);
        }
        conn.execute_batch("RELEASE migration_v6")?;
    }

    if current_version < 7 {
        conn.execute_batch("SAVEPOINT migration_v7")?;
        let migration = (|| -> Result<(), SqliteError> {
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS skins (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL DEFAULT '',
                    creator TEXT NOT NULL DEFAULT '',
                    source TEXT NOT NULL DEFAULT 'stable',
                    classification TEXT NOT NULL DEFAULT 'universal',
                    file_count INTEGER NOT NULL DEFAULT 0,
                    total_bytes INTEGER NOT NULL DEFAULT 0,
                    folder_or_hash_path TEXT NOT NULL DEFAULT '',
                    is_protected INTEGER NOT NULL DEFAULT 0,
                    delete_pending INTEGER NOT NULL DEFAULT 0,
                    normalized_name TEXT DEFAULT NULL,
                    content_fingerprint TEXT DEFAULT NULL
                );",
            )?;
            let has_norm: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('skins') WHERE name = 'normalized_name'",
                    [],
                    |r| r.get::<_, i64>(0).map(|c| c > 0),
                )
                .unwrap_or(false);
            if !has_norm {
                conn.execute_batch(
                    "ALTER TABLE skins ADD COLUMN normalized_name TEXT DEFAULT NULL;",
                )?;
            }

            let has_fp: bool = conn
                .query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('skins') WHERE name = 'content_fingerprint'",
                    [],
                    |r| r.get::<_, i64>(0).map(|c| c > 0),
                )
                .unwrap_or(false);
            if !has_fp {
                conn.execute_batch(
                    "ALTER TABLE skins ADD COLUMN content_fingerprint TEXT DEFAULT NULL;",
                )?;
            }

            conn.execute_batch(
                "DELETE FROM skins;
                 DELETE FROM meta WHERE key IN (
                     'stable_synced_mtime_ms',
                     'stable_synced_size_bytes',
                     'lazer_synced_mtime_ms',
                     'lazer_synced_size_bytes'
                 );",
            )?;
            set_meta(conn, "schema_version", "7")?;
            Ok(())
        })();
        if let Err(error) = migration {
            conn.execute_batch("ROLLBACK TO migration_v7; RELEASE migration_v7")?;
            return Err(error);
        }
        conn.execute_batch("RELEASE migration_v7")?;
    }

    if current_version < 8 {
        conn.execute_batch("SAVEPOINT migration_v8")?;
        let migration = (|| -> Result<(), SqliteError> {
            conn.execute_batch(
                r"
                CREATE TABLE IF NOT EXISTS beatmaps (
                    md5                  TEXT PRIMARY KEY,
                    id                   INTEGER NOT NULL DEFAULT 0,
                    beatmapset_id        INTEGER NOT NULL REFERENCES beatmapsets(id) ON DELETE CASCADE,
                    version              TEXT NOT NULL DEFAULT '',
                    mode                 TEXT NOT NULL DEFAULT 'osu',
                    stars                REAL NOT NULL DEFAULT 0,
                    ar                   REAL NOT NULL DEFAULT 0,
                    cs                   REAL NOT NULL DEFAULT 0,
                    hp                   REAL NOT NULL DEFAULT 0,
                    od                   REAL NOT NULL DEFAULT 0,
                    bpm                  REAL NOT NULL DEFAULT 0,
                    min_bpm              REAL NOT NULL DEFAULT 0,
                    max_bpm              REAL NOT NULL DEFAULT 0,
                    total_length         INTEGER NOT NULL DEFAULT 0,
                    hit_length           INTEGER NOT NULL DEFAULT 0,
                    circles              INTEGER NOT NULL DEFAULT 0,
                    sliders              INTEGER NOT NULL DEFAULT 0,
                    spinners             INTEGER NOT NULL DEFAULT 0,
                    max_combo            INTEGER DEFAULT NULL,
                    osu_filename         TEXT NOT NULL DEFAULT '',
                    status               TEXT NOT NULL DEFAULT 'unranked',
                    played               INTEGER NOT NULL DEFAULT 0,
                    last_played          INTEGER NOT NULL DEFAULT 0,
                    highest_grade        TEXT DEFAULT NULL,
                    data_source          TEXT NOT NULL DEFAULT 'local_scan',
                    total_duration_ms    INTEGER DEFAULT NULL,
                    playable_duration_ms INTEGER DEFAULT NULL,
                    drain_duration_ms    INTEGER DEFAULT NULL,
                    is_locally_modified  INTEGER NOT NULL DEFAULT 0
                );
                ",
            )?;

            let has_locally_modified: i64 = conn.query_row(
                "SELECT COUNT(*) FROM pragma_table_info('beatmaps') WHERE name = 'is_locally_modified'",
                [],
                |r| r.get(0),
            )?;
            if has_locally_modified == 0 {
                conn.execute_batch(
                    "ALTER TABLE beatmaps ADD COLUMN is_locally_modified INTEGER NOT NULL DEFAULT 0;",
                )?;
            }

            conn.execute_batch(
                r"
                CREATE TABLE IF NOT EXISTS scores (
                    id                TEXT PRIMARY KEY,
                    beatmap_md5       TEXT NOT NULL,
                    beatmap_online_id INTEGER NOT NULL,
                    beatmap_set_id    INTEGER NOT NULL,
                    ruleset_id        INTEGER NOT NULL,
                    player_name       TEXT NOT NULL,
                    total_score       INTEGER NOT NULL,
                    max_combo         INTEGER NOT NULL,
                    accuracy          REAL NOT NULL,
                    rank              TEXT NOT NULL,
                    date              TEXT NOT NULL,
                    mods              INTEGER NOT NULL,
                    mods_json         TEXT,
                    replay_hash       TEXT NOT NULL,
                    file_path         TEXT,
                    is_lazer_score    INTEGER NOT NULL,
                    source_client     TEXT NOT NULL DEFAULT 'stable',
                    date_ticks        INTEGER NOT NULL DEFAULT 0,
                    c300              INTEGER NOT NULL DEFAULT 0,
                    c100              INTEGER NOT NULL DEFAULT 0,
                    c50               INTEGER NOT NULL DEFAULT 0,
                    geki              INTEGER NOT NULL DEFAULT 0,
                    katu              INTEGER NOT NULL DEFAULT 0,
                    miss              INTEGER NOT NULL DEFAULT 0,
                    perfect           INTEGER NOT NULL DEFAULT 0,
                    online_score_id   INTEGER NOT NULL DEFAULT 0,
                    additional_mods   REAL DEFAULT NULL,
                    score_version     INTEGER DEFAULT NULL,
                    hp_graph          TEXT DEFAULT NULL,
                    beatmap_set_uuid  TEXT DEFAULT NULL
                );
                ",
            )?;

            let score_columns: [(&str, &str); 14] = [
                ("source_client", "TEXT NOT NULL DEFAULT 'stable'"),
                ("date_ticks", "INTEGER NOT NULL DEFAULT 0"),
                ("c300", "INTEGER NOT NULL DEFAULT 0"),
                ("c100", "INTEGER NOT NULL DEFAULT 0"),
                ("c50", "INTEGER NOT NULL DEFAULT 0"),
                ("geki", "INTEGER NOT NULL DEFAULT 0"),
                ("katu", "INTEGER NOT NULL DEFAULT 0"),
                ("miss", "INTEGER NOT NULL DEFAULT 0"),
                ("perfect", "INTEGER NOT NULL DEFAULT 0"),
                ("online_score_id", "INTEGER NOT NULL DEFAULT 0"),
                ("additional_mods", "REAL DEFAULT NULL"),
                ("score_version", "INTEGER DEFAULT NULL"),
                ("hp_graph", "TEXT DEFAULT NULL"),
                ("beatmap_set_uuid", "TEXT DEFAULT NULL"),
            ];
            for (col_name, col_def) in score_columns {
                let count: i64 = conn.query_row(
                    "SELECT COUNT(*) FROM pragma_table_info('scores') WHERE name = ?1",
                    [col_name],
                    |r| r.get(0),
                )?;
                if count == 0 {
                    conn.execute_batch(&format!(
                        "ALTER TABLE scores ADD COLUMN {col_name} {col_def};"
                    ))?;
                }
            }

            conn.execute_batch(
                r"
                UPDATE scores
                SET source_client = CASE WHEN is_lazer_score != 0 THEN 'lazer' ELSE 'stable' END;

                CREATE INDEX IF NOT EXISTS idx_scores_beatmap_md5 ON scores(beatmap_md5);
                CREATE INDEX IF NOT EXISTS idx_scores_replay_hash ON scores(replay_hash);
                CREATE INDEX IF NOT EXISTS idx_scores_beatmap_set_id ON scores(beatmap_set_id);
                CREATE INDEX IF NOT EXISTS idx_scores_player_name ON scores(player_name);
                CREATE INDEX IF NOT EXISTS idx_scores_source_client ON scores(source_client);

                DELETE FROM meta WHERE key IN (
                    'stable_synced_mtime_ms',
                    'stable_synced_size_bytes',
                    'lazer_synced_mtime_ms',
                    'lazer_synced_size_bytes'
                );

                DROP VIEW IF EXISTS view_replay_dependencies;
                CREATE VIEW view_replay_dependencies AS
                SELECT
                    s.id AS score_id,
                    s.beatmap_md5,
                    s.beatmap_online_id,
                    s.beatmap_set_id,
                    s.ruleset_id,
                    s.player_name,
                    s.total_score,
                    s.max_combo,
                    s.accuracy,
                    s.rank,
                    s.date,
                    s.mods,
                    s.mods_json,
                    s.replay_hash,
                    s.file_path,
                    s.is_lazer_score,
                    b.id AS local_beatmap_id,
                    b.beatmapset_id AS local_set_id,
                    b.version AS diff_name,
                    b.status AS local_status,
                    bs.title AS beatmap_title,
                    bs.artist AS beatmap_artist,
                    bs.creator AS beatmap_creator,
                    bs.folder_name AS set_folder_name,
                    CASE
                        WHEN b.md5 IS NULL THEN 'orphaned_local'
                        WHEN (
                            b.version LIKE '%[%.%x%'
                            OR b.version LIKE '%[%x]%'
                            OR b.version LIKE '%[1.%'
                            OR b.version LIKE '%[0.%'
                            OR b.version LIKE '%[2.%'
                            OR b.version LIKE '%bpm]%'
                            OR b.version LIKE '%BPM]%'
                            OR b.version LIKE '%[200bpm]%'
                            OR b.version LIKE '%[1.2x%'
                            OR b.version LIKE '%1.2x%'
                            OR b.version LIKE '%200bpm%'
                            OR LOWER(b.version) LIKE '%trainer%'
                            OR LOWER(b.version) LIKE '%speed%'
                            OR LOWER(b.version) LIKE '%pitch%'
                        ) THEN 'trainer_diff'
                        WHEN (
                            COALESCE(b.is_locally_modified, 0) = 1
                            OR LOWER(b.status) = 'locallymodified'
                            OR b.status = '0'
                            OR b.beatmapset_id <= 0
                            OR s.beatmap_set_id < 0
                        ) THEN 'locally_edited'
                        WHEN (
                            b.beatmapset_id > 0
                            AND b.id > 0
                            AND LOWER(b.status) IN ('ranked', 'approved', 'qualified', 'loved', 'pending', 'graveyard')
                        ) THEN 'clean_online'
                        ELSE 'outdated_online'
                    END AS pin_reason,
                    s.source_client,
                    s.date_ticks,
                    s.c300,
                    s.c100,
                    s.c50,
                    s.geki,
                    s.katu,
                    s.miss,
                    s.perfect,
                    s.online_score_id,
                    s.additional_mods,
                    s.score_version,
                    s.hp_graph,
                    COALESCE(b.is_locally_modified, 0) AS is_locally_modified,
                    COALESCE(NULLIF(s.beatmap_set_uuid, ''), bs.lazer_uuid) AS lazer_uuid
                FROM scores s
                LEFT JOIN beatmaps b ON s.beatmap_md5 = b.md5
                LEFT JOIN beatmapsets bs ON b.beatmapset_id = bs.id;
                ",
            )?;

            set_meta(conn, "schema_version", "8")?;
            Ok(())
        })();
        if let Err(error) = migration {
            conn.execute_batch("ROLLBACK TO migration_v8; RELEASE migration_v8")?;
            return Err(error);
        }
        conn.execute_batch("RELEASE migration_v8")?;
    }

    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_init_database_schema_and_version() {
        let conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();

        let version: String = conn
            .query_row(
                "SELECT value FROM meta WHERE key = 'schema_version'",
                [],
                |r| r.get(0),
            )
            .unwrap();

        assert_eq!(version, CURRENT_SCHEMA_VERSION.to_string());

        // Test idempotency
        init_database(&conn).unwrap();
    }
}
