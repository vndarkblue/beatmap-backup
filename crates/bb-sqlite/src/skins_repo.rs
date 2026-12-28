use crate::error::SqliteError;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use rusqlite::{params, Connection};

fn insert_skin_in_tx(
    tx: &rusqlite::Transaction<'_>,
    skin: &SkinRecord,
) -> Result<usize, SqliteError> {
    let classification_str = match skin.classification {
        SkinClassification::Universal => "universal",
        SkinClassification::PartialStable => "partial_stable",
        SkinClassification::LazerOnly => "lazer_only",
    };
    let source_str = match skin.source {
        ClientSourceType::Stable => "stable",
        ClientSourceType::Lazer => "lazer",
        ClientSourceType::Hybrid => "hybrid",
    };

    let file_count_i64 = i64::try_from(skin.file_count).unwrap_or(i64::MAX);
    let total_bytes_i64 = i64::try_from(skin.total_bytes).unwrap_or(i64::MAX);
    let normalized_name = if skin.normalized_name.trim().is_empty() {
        bb_fs::normalize_skin_name(&skin.name)
    } else {
        skin.normalized_name.clone()
    };
    let content_fp = skin
        .content_fingerprint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let n = tx.execute(
        r"
        INSERT INTO skins (
            id, name, creator, classification, file_count, total_bytes, source_client, folder_name,
            normalized_name, content_fingerprint
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
        ON CONFLICT(id) DO UPDATE SET
            name = excluded.name,
            creator = excluded.creator,
            classification = excluded.classification,
            file_count = excluded.file_count,
            total_bytes = excluded.total_bytes,
            source_client = excluded.source_client,
            folder_name = excluded.folder_name,
            normalized_name = excluded.normalized_name,
            content_fingerprint = excluded.content_fingerprint
        ",
        params![
            skin.id,
            skin.name,
            skin.creator,
            classification_str,
            file_count_i64,
            total_bytes_i64,
            source_str,
            skin.folder_or_hash_path,
            normalized_name,
            content_fp,
        ],
    )?;
    Ok(n)
}

fn map_skin_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkinRecord> {
    let id: String = row.get(0)?;
    let name: String = row.get(1)?;
    let creator: String = row.get(2)?;
    let class_str: String = row.get(3)?;
    let file_count: i64 = row.get(4)?;
    let total_bytes: i64 = row.get(5)?;
    let source_str: String = row.get(6)?;
    let folder_name: Option<String> = row.get(7)?;
    let normalized_raw: Option<String> = row.get(8)?;
    let fp_raw: Option<String> = row.get(9)?;

    let classification = match class_str.as_str() {
        "partial_stable" => SkinClassification::PartialStable,
        "lazer_only" => SkinClassification::LazerOnly,
        _ => SkinClassification::Universal,
    };

    let source = match source_str.as_str() {
        "lazer" => ClientSourceType::Lazer,
        "hybrid" => ClientSourceType::Hybrid,
        _ => ClientSourceType::Stable,
    };

    let normalized_name = normalized_raw
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| bb_fs::normalize_skin_name(&name), str::to_string);
    let content_fingerprint = fp_raw
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    Ok(SkinRecord {
        id,
        name,
        creator,
        source,
        classification,
        file_count: usize::try_from(file_count.max(0)).unwrap_or(0),
        total_bytes: u64::try_from(total_bytes.max(0)).unwrap_or(0),
        folder_or_hash_path: folder_name.unwrap_or_default(),
        is_protected: false,
        delete_pending: false,
        normalized_name,
        content_fingerprint,
    })
}

/// Upserts a batch of skin records into the `skins` table.
///
/// # Errors
/// Returns `SqliteError` if execution or transaction fails.
pub fn upsert_skins(conn: &mut Connection, skins: &[SkinRecord]) -> Result<usize, SqliteError> {
    let tx = conn.transaction()?;
    let mut affected = 0;
    for skin in skins {
        affected += insert_skin_in_tx(&tx, skin)?;
    }
    tx.commit()?;
    Ok(affected)
}

/// Retrieves all skin records stored in the `skins` table.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn get_all_skins(conn: &Connection) -> Result<Vec<SkinRecord>, SqliteError> {
    let mut stmt = conn.prepare(
        r"
        SELECT id, name, creator, classification, file_count, total_bytes, source_client, folder_name,
               normalized_name, content_fingerprint
        FROM skins
        ORDER BY name COLLATE NOCASE ASC
        ",
    )?;

    let rows = stmt.query_map([], map_skin_row)?;
    let mut skins = Vec::new();
    for r in rows {
        skins.push(r?);
    }
    Ok(skins)
}

/// Retrieves a skin by its ID.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn get_skin_by_id(conn: &Connection, id: &str) -> Result<Option<SkinRecord>, SqliteError> {
    let mut stmt = conn.prepare(
        r"
        SELECT id, name, creator, classification, file_count, total_bytes, source_client, folder_name,
               normalized_name, content_fingerprint
        FROM skins
        WHERE id = ?1
        ",
    )?;

    let mut rows = stmt.query_map(params![id], map_skin_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

/// Deletes a skin by ID.
///
/// # Errors
/// Returns `SqliteError` on execution failure.
pub fn delete_skin(conn: &Connection, id: &str) -> Result<bool, SqliteError> {
    let affected = conn.execute("DELETE FROM skins WHERE id = ?1", params![id])?;
    Ok(affected > 0)
}

/// Deletes all skins matching a specific client source from the database.
///
/// # Errors
/// Returns `SqliteError` on execution failure.
pub fn clear_skins_by_source(
    conn: &Connection,
    source: ClientSourceType,
) -> Result<usize, SqliteError> {
    let source_str = match source {
        ClientSourceType::Stable => "stable",
        ClientSourceType::Lazer => "lazer",
        ClientSourceType::Hybrid => "hybrid",
    };
    let affected = conn.execute(
        "DELETE FROM skins WHERE source_client = ?1",
        params![source_str],
    )?;
    Ok(affected)
}

/// Atomically replaces all cached skins of `source` in a single SQLite transaction (`FR-03`).
///
/// # Errors
/// Returns `SqliteError` and rolls back the transaction on failure, preserving prior cache.
pub fn replace_skins_by_source(
    conn: &mut Connection,
    source: ClientSourceType,
    skins: &[SkinRecord],
) -> Result<usize, SqliteError> {
    let source_str = match source {
        ClientSourceType::Stable => "stable",
        ClientSourceType::Lazer => "lazer",
        ClientSourceType::Hybrid => "hybrid",
    };
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM skins WHERE source_client = ?1",
        params![source_str],
    )?;
    let mut inserted = 0;
    for skin in skins {
        inserted += insert_skin_in_tx(&tx, skin)?;
    }
    tx.commit()?;
    Ok(inserted)
}

/// Counts the total number of skins stored in the database.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn count_skins(conn: &Connection) -> Result<usize, SqliteError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM skins", [], |r| r.get(0))?;
    Ok(usize::try_from(count.max(0)).unwrap_or(0))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::schema::init_database;

    #[test]
    fn test_skins_repository_lifecycle() {
        let mut conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();

        assert_eq!(count_skins(&conn).unwrap(), 0);

        let skins = vec![
            SkinRecord {
                id: "skin-1".to_string(),
                name: "Aristia".to_string(),
                creator: "Aristia Dev".to_string(),
                source: ClientSourceType::Stable,
                classification: SkinClassification::Universal,
                file_count: 50,
                total_bytes: 10_000_000,
                folder_or_hash_path: "D:/osu/Skins/Aristia".to_string(),
                is_protected: false,
                delete_pending: false,
                normalized_name: String::new(),
                content_fingerprint: None,
            },
            SkinRecord {
                id: "skin-2".to_string(),
                name: "ModernLazer".to_string(),
                creator: "ppy".to_string(),
                source: ClientSourceType::Lazer,
                classification: SkinClassification::LazerOnly,
                file_count: 30,
                total_bytes: 5_000_000,
                folder_or_hash_path: "d39dfefb".to_string(),
                is_protected: false,
                delete_pending: false,
                normalized_name: String::new(),
                content_fingerprint: None,
            },
        ];

        let inserted = upsert_skins(&mut conn, &skins).unwrap();
        assert_eq!(inserted, 2);
        assert_eq!(count_skins(&conn).unwrap(), 2);

        let all = get_all_skins(&conn).unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "Aristia");
        assert_eq!(all[0].classification, SkinClassification::Universal);
        assert_eq!(all[1].name, "ModernLazer");
        assert_eq!(all[1].classification, SkinClassification::LazerOnly);

        let fetched = get_skin_by_id(&conn, "skin-1").unwrap();
        assert!(fetched.is_some());
        let s = fetched.unwrap();
        assert_eq!(s.name, "Aristia");
        assert_eq!(s.folder_or_hash_path, "D:/osu/Skins/Aristia");

        let deleted = delete_skin(&conn, "skin-1").unwrap();
        assert!(deleted);
        assert_eq!(count_skins(&conn).unwrap(), 1);

        let cleared = clear_skins_by_source(&conn, ClientSourceType::Lazer).unwrap();
        assert_eq!(cleared, 1);
        assert_eq!(count_skins(&conn).unwrap(), 0);
    }
}
