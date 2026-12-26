//! Repository for collection catalog, mappings and online MD5 resolutions.
use crate::error::SqliteError;
use rusqlite::{params, Connection};
use std::collections::{BTreeSet, HashMap};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Md5ResolutionStatus {
    Resolved,
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Md5ResolutionEntry {
    pub md5: String,
    pub status: Md5ResolutionStatus,
    pub beatmapset_id: Option<i64>,
    pub beatmap_id: Option<i64>,
    pub checked_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredCollectionWithCounts {
    pub name: String,
    pub source: String,
    pub md5_list: Vec<String>,
    pub local_count: usize,
    pub resolved_online_count: usize,
    pub not_found_count: usize,
    pub pending_count: usize,
    pub beatmapset_count: usize,
    pub resolved_online_md5s: Vec<String>,
    pub not_found_md5s: Vec<String>,
    pub pending_md5s: Vec<String>,
}

fn normalized(md5: &str) -> String {
    md5.trim().to_ascii_lowercase()
}

/// Atomically replace one source, including collections with no maps.
///
/// # Errors
/// Returns an error for an invalid source or a failed SQLite transaction.
pub fn replace_source_collections(
    conn: &mut Connection,
    source: &str,
    collections: &[(String, Vec<String>)],
) -> Result<usize, SqliteError> {
    if !matches!(source, "stable" | "lazer") {
        return Err(SqliteError::InvalidQuery(
            "Invalid collection source".into(),
        ));
    }
    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM collection_map_cache WHERE collection_source = ?1",
        [source],
    )?;
    tx.execute(
        "DELETE FROM collection_catalog WHERE collection_source = ?1",
        [source],
    )?;
    {
        let mut catalog = tx.prepare("INSERT OR IGNORE INTO collection_catalog VALUES (?1, ?2)")?;
        let mut mapping = tx.prepare("INSERT OR IGNORE INTO collection_map_cache (collection_name, collection_source, md5) VALUES (?1, ?2, ?3)")?;
        for (name, md5s) in collections {
            catalog.execute(params![name, source])?;
            for md5 in md5s {
                let md5 = normalized(md5);
                if !md5.is_empty() {
                    mapping.execute(params![name, source, md5])?;
                }
            }
        }
    }
    tx.commit()?;
    Ok(collections.len())
}

/// Read collections and classify each MD5, including empty collections.
///
/// # Errors
/// Returns an error if the database query fails.
pub fn list_source_collections_with_counts(
    conn: &Connection,
    source: &str,
) -> Result<Vec<StoredCollectionWithCounts>, SqliteError> {
    let mut stmt = conn.prepare(
         "SELECT c.collection_name, m.md5, b.beatmapset_id, r.status, r.beatmapset_id
          FROM collection_catalog c
          LEFT JOIN collection_map_cache m ON m.collection_name = c.collection_name AND m.collection_source = c.collection_source
          LEFT JOIN beatmaps b ON b.md5 = m.md5
          LEFT JOIN md5_resolution_cache r ON r.md5 = m.md5
          WHERE c.collection_source = ?1 ORDER BY c.collection_name, m.md5"
     )?;
    let mut rows = stmt.query([source])?;
    let mut result: Vec<StoredCollectionWithCounts> = Vec::new();
    let mut sets: HashMap<String, BTreeSet<i64>> = HashMap::new();
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        if result.last().is_none_or(|c| c.name != name) {
            result.push(StoredCollectionWithCounts {
                name: name.clone(),
                source: source.into(),
                md5_list: vec![],
                local_count: 0,
                resolved_online_count: 0,
                not_found_count: 0,
                pending_count: 0,
                beatmapset_count: 0,
                resolved_online_md5s: vec![],
                not_found_md5s: vec![],
                pending_md5s: vec![],
            });
        }
        let Some(md5) = row.get::<_, Option<String>>(1)? else {
            continue;
        };
        let Some(col) = result.last_mut() else {
            continue;
        };
        let local: Option<i64> = row.get(2)?;
        let status: Option<String> = row.get(3)?;
        let online: Option<i64> = row.get(4)?;
        col.md5_list.push(md5.clone());
        if let Some(id) = local {
            col.local_count += 1;
            if id > 0 {
                sets.entry(name).or_default().insert(id);
            }
        } else if status.as_deref() == Some("resolved") {
            col.resolved_online_count += 1;
            col.resolved_online_md5s.push(md5);
            if let Some(id) = online.filter(|id| *id > 0) {
                sets.entry(name).or_default().insert(id);
            }
        } else if status.as_deref() == Some("not_found") {
            col.not_found_count += 1;
            col.not_found_md5s.push(md5);
        } else {
            col.pending_count += 1;
            col.pending_md5s.push(md5);
        }
    }
    for col in &mut result {
        col.beatmapset_count = sets.get(&col.name).map_or(0, BTreeSet::len);
    }
    Ok(result)
}

/// Upsert a normalized resolution. Invalid resolved IDs become not-found entries.
///
/// # Errors
/// Returns an error for an empty MD5 or a failed database write.
pub fn upsert_md5_resolution(
    conn: &Connection,
    entry: &Md5ResolutionEntry,
) -> Result<(), SqliteError> {
    let md5 = normalized(&entry.md5);
    if md5.is_empty() {
        return Err(SqliteError::InvalidQuery("Empty MD5".into()));
    }
    let set_id = if entry.status == Md5ResolutionStatus::Resolved {
        entry.beatmapset_id.filter(|id| *id > 0)
    } else {
        None
    };
    let status = if set_id.is_some() {
        "resolved"
    } else {
        "not_found"
    };
    conn.execute(
        "INSERT INTO md5_resolution_cache (md5, status, beatmapset_id, beatmap_id, checked_at)
          VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(md5) DO UPDATE SET
          status=excluded.status, beatmapset_id=excluded.beatmapset_id,
          beatmap_id=excluded.beatmap_id, checked_at=excluded.checked_at",
        params![md5, status, set_id, entry.beatmap_id, entry.checked_at],
    )?;
    Ok(())
}

/// Clear negative cache entries in the requested scope.
///
/// # Errors
/// Returns an error if the database deletion fails.
pub fn clear_not_found_md5_resolutions(
    conn: &Connection,
    scoped_md5s: Option<&[String]>,
) -> Result<usize, SqliteError> {
    let Some(md5s) = scoped_md5s else {
        return Ok(conn.execute(
            "DELETE FROM md5_resolution_cache WHERE status = 'not_found'",
            [],
        )?);
    };
    let mut stmt =
        conn.prepare("DELETE FROM md5_resolution_cache WHERE status = 'not_found' AND md5 = ?1")?;
    let mut count = 0;
    for md5 in md5s {
        count += stmt.execute([normalized(md5)])?;
    }
    Ok(count)
}

/// Resolve positive set IDs from all local clients and the online cache.
///
/// # Errors
/// Returns an error if the database query fails.
pub fn query_resolved_set_ids_for_md5s(
    conn: &Connection,
    md5s: &[String],
) -> Result<Vec<i64>, SqliteError> {
    let mut stmt = conn.prepare(
         "SELECT beatmapset_id FROM beatmaps WHERE md5 = ?1 AND beatmapset_id > 0
          UNION SELECT beatmapset_id FROM md5_resolution_cache WHERE md5 = ?1 AND status = 'resolved' AND beatmapset_id > 0"
     )?;
    let mut ids = BTreeSet::new();
    for md5 in md5s {
        for id in stmt.query_map([normalized(md5)], |r| r.get::<_, i64>(0))? {
            ids.insert(id?);
        }
    }
    Ok(ids.into_iter().collect())
}
