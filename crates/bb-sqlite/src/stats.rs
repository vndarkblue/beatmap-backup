use crate::error::SqliteError;
use bb_core::models::filter::{FacetCounts, LibraryStats};
use rusqlite::{params, Connection};

/// Computes facet counts across statuses and game modes for badge displays.
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
pub fn get_facet_counts(conn: &Connection) -> Result<FacetCounts, SqliteError> {
    let total: usize = conn.query_row("SELECT COUNT(*) FROM beatmapsets", [], |r| r.get(0))?;

    let mut counts = FacetCounts {
        total,
        ranked: 0,
        approved: 0,
        qualified: 0,
        loved: 0,
        pending: 0,
        graveyard: 0,
        unranked: 0,
        osu: 0,
        taiko: 0,
        catch: 0,
        mania: 0,
    };

    // Status breakdown across sets
    let mut status_stmt =
        conn.prepare("SELECT status, COUNT(*) FROM beatmapsets GROUP BY status")?;
    let status_rows = status_stmt.query_map([], |r| {
        let st: String = r.get(0)?;
        let count: usize = r.get(1)?;
        Ok((st, count))
    })?;

    for row in status_rows {
        let (st, cnt) = row?;
        match st.as_str() {
            "ranked" => counts.ranked = cnt,
            "approved" => counts.approved = cnt,
            "qualified" => counts.qualified = cnt,
            "loved" => counts.loved = cnt,
            "pending" => counts.pending = cnt,
            "graveyard" => counts.graveyard = cnt,
            _ => counts.unranked += cnt,
        }
    }

    // Modes breakdown across individual beatmaps (difficulties)
    let mut mode_stmt = conn.prepare("SELECT mode, COUNT(*) FROM beatmaps GROUP BY mode")?;
    let mode_rows = mode_stmt.query_map([], |r| {
        let m: String = r.get(0)?;
        let count: usize = r.get(1)?;
        Ok((m, count))
    })?;

    for row in mode_rows {
        let (m, cnt) = row?;
        match m.as_str() {
            "osu" => counts.osu = cnt,
            "taiko" => counts.taiko = cnt,
            "catch" | "fruits" => counts.catch = cnt,
            "mania" => counts.mania = cnt,
            _ => {}
        }
    }

    Ok(counts)
}

/// Computes library-wide totals, modes breakdown, and sync timestamp.
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
pub fn get_library_stats(conn: &Connection) -> Result<LibraryStats, SqliteError> {
    let total_beatmapsets: usize =
        conn.query_row("SELECT COUNT(*) FROM beatmapsets", [], |r| r.get(0))?;
    let total_beatmaps: usize =
        conn.query_row("SELECT COUNT(*) FROM beatmaps", [], |r| r.get(0))?;
    let total_collections: usize = conn.query_row(
        "SELECT COUNT(DISTINCT collection_name) FROM collection_map_cache",
        [],
        |r| r.get(0),
    )?;

    let modes_breakdown = get_facet_counts(conn)?;

    let mut source_breakdown = bb_core::models::filter::SourceBreakdown {
        osu_db: 0,
        lazer_db: 0,
        local_scan: 0,
    };

    let mut source_stmt =
        conn.prepare("SELECT data_source, COUNT(*) FROM beatmaps GROUP BY data_source")?;
    let source_rows = source_stmt.query_map([], |r| {
        let src: String = r.get(0)?;
        let count: usize = r.get(1)?;
        Ok((src, count))
    })?;

    for row in source_rows {
        let (src, cnt) = row?;
        match src.as_str() {
            "osu_db" => source_breakdown.osu_db = cnt,
            "lazer_db" => source_breakdown.lazer_db = cnt,
            "local_scan" => source_breakdown.local_scan = cnt,
            _ => {}
        }
    }

    let total_skins: usize = conn
        .query_row("SELECT COUNT(*) FROM skins", [], |r| r.get(0))
        .map_or(0, |c: i64| usize::try_from(c.max(0)).unwrap_or(0));

    let (total_scores, total_replays): (usize, usize) = conn
        .query_row(
            "SELECT COUNT(*), COUNT(CASE WHEN file_path IS NOT NULL AND file_path != '' THEN 1 END) FROM scores",
            [],
            |r| {
                let s: i64 = r.get(0)?;
                let rep: i64 = r.get(1)?;
                Ok((
                    usize::try_from(s.max(0)).unwrap_or(0),
                    usize::try_from(rep.max(0)).unwrap_or(0),
                ))
            },
        )
        .unwrap_or((0, 0));

    let page_count: i64 = conn
        .query_row("PRAGMA page_count;", [], |r| r.get(0))
        .unwrap_or(0);
    let page_size: i64 = conn
        .query_row("PRAGMA page_size;", [], |r| r.get(0))
        .unwrap_or(4096);
    let database_size_bytes = u64::try_from(page_count.max(0) * page_size.max(0)).unwrap_or(0);

    let last_sync_time: Option<String> = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'last_sync_time'",
            [],
            |r| r.get(0),
        )
        .ok();

    Ok(LibraryStats {
        total_beatmapsets,
        total_beatmaps,
        total_collections,
        total_skins,
        total_scores,
        total_replays,
        modes_breakdown,
        source_breakdown,
        database_size_bytes,
        last_sync_time,
        stable_source: None,
        lazer_source: None,
    })
}

/// Identifies MD5 hashes in a collection that do not exist in the local library.
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
pub fn resolve_missing_collection_maps(
    conn: &Connection,
    collection_name: &str,
    source: &str,
) -> Result<Vec<String>, SqliteError> {
    let mut stmt = conn.prepare(
        r"
        SELECT c.md5
        FROM collection_map_cache c
        LEFT JOIN beatmaps b ON b.md5 = c.md5
        WHERE c.collection_name = ?1 AND c.collection_source = ?2 AND b.md5 IS NULL
        ORDER BY c.md5 ASC
        ",
    )?;

    let rows = stmt.query_map(params![collection_name, source], |r| r.get(0))?;
    let mut missing = Vec::new();
    for r in rows {
        missing.push(r?);
    }

    Ok(missing)
}
