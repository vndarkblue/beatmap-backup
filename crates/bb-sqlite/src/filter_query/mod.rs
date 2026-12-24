mod hydrate;
mod order_by;
mod where_builder;

use crate::error::SqliteError;
use bb_core::models::filter::{
    BeatmapFilterItem, BeatmapFilterQuery, PaginatedBeatmapSets, PaginatedBeatmaps,
};
use bb_core::status::BeatmapStatus;
use hydrate::hydrate_beatmapsets;
use order_by::{build_beatmap_order_by, build_order_by};
use rusqlite::{params_from_iter, Connection, ToSql};
use where_builder::build_where_clause;

/// Executes a paginated filter query across beatmapsets and difficulties.
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
pub fn filter_beatmapsets(
    conn: &Connection,
    query: &BeatmapFilterQuery,
) -> Result<PaginatedBeatmapSets, SqliteError> {
    let filter = build_where_clause(query);
    let (order_by_sql, order_params) = build_order_by(query);

    // 1. Total matching beatmapsets count and beatmaps count
    let count_sql = format!(
        "SELECT COUNT(DISTINCT s.id), COUNT(b.md5) FROM beatmapsets s INNER JOIN beatmaps b ON b.beatmapset_id = s.id {}",
        filter.where_sql
    );
    let (total, total_beatmaps): (usize, usize) =
        conn.query_row(&count_sql, params_from_iter(filter.params.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;

    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(50).clamp(1, 100);

    if total == 0 || offset >= total {
        return Ok(PaginatedBeatmapSets {
            items: Vec::new(),
            total,
            total_beatmaps,
            offset,
            limit,
            has_more: false,
        });
    }

    // 2. Fetch paginated beatmapset IDs
    let fetch_ids_sql = format!(
        r"
        SELECT s.id
        FROM beatmapsets s
        INNER JOIN beatmaps b ON b.beatmapset_id = s.id
        {}
        GROUP BY s.id
        {}
        LIMIT ? OFFSET ?
        ",
        filter.where_sql, order_by_sql
    );

    let mut query_params: Vec<Box<dyn ToSql>> = Vec::new();
    for p in &filter.params {
        query_params.push(Box::new(p.clone()));
    }
    for p in &order_params {
        query_params.push(Box::new(p.clone()));
    }
    let limit_i64 = i64::try_from(limit).unwrap_or(50);
    let offset_i64 = i64::try_from(offset).unwrap_or(0);
    query_params.push(Box::new(limit_i64));
    query_params.push(Box::new(offset_i64));

    let mut stmt = conn.prepare(&fetch_ids_sql)?;
    let set_ids: Vec<i64> = stmt
        .query_map(
            params_from_iter(query_params.iter().map(AsRef::as_ref)),
            |r| r.get(0),
        )?
        .collect::<Result<Vec<i64>, _>>()?;

    if set_ids.is_empty() {
        return Ok(PaginatedBeatmapSets {
            items: Vec::new(),
            total,
            total_beatmaps,
            offset,
            limit,
            has_more: false,
        });
    }

    // 3. Hydrate BeatmapSetSummary and children
    let items = hydrate_beatmapsets(conn, &set_ids)?;
    let has_more = offset + items.len() < total;

    Ok(PaginatedBeatmapSets {
        items,
        total,
        total_beatmaps,
        offset,
        limit,
        has_more,
    })
}

/// Executes a paginated filter query across individual beatmaps (difficulties).
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
#[allow(clippy::too_many_lines)]
pub fn filter_beatmaps(
    conn: &Connection,
    query: &BeatmapFilterQuery,
) -> Result<PaginatedBeatmaps, SqliteError> {
    let filter = build_where_clause(query);

    // 1. Total matching beatmaps count and distinct beatmapsets count
    let count_sql = format!(
        "SELECT COUNT(b.md5), COUNT(DISTINCT s.id) FROM beatmaps b INNER JOIN beatmapsets s ON s.id = b.beatmapset_id {}",
        filter.where_sql
    );
    let (total_beatmaps, total_beatmapsets): (usize, usize) =
        conn.query_row(&count_sql, params_from_iter(filter.params.iter()), |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;

    let offset = query.offset.unwrap_or(0);
    let limit = query.limit.unwrap_or(25).clamp(1, 100);

    if total_beatmaps == 0 || offset >= total_beatmaps {
        return Ok(PaginatedBeatmaps {
            items: Vec::new(),
            total_beatmaps,
            total_beatmapsets,
            offset,
            limit,
            has_more: false,
        });
    }

    // 2. Build order by clause
    let (order_by_sql, order_params) = build_beatmap_order_by(query);

    // 3. Fetch paginated beatmaps
    let fetch_sql = format!(
        r"
        SELECT
            b.md5,
            b.id,
            s.id,
            s.artist,
            s.artist_unicode,
            s.title,
            s.title_unicode,
            s.creator,
            b.version,
            b.mode,
            b.stars,
            b.bpm,
            b.cs,
            b.ar,
            b.hp,
            b.od,
            b.total_length,
            b.status
        FROM beatmaps b
        INNER JOIN beatmapsets s ON s.id = b.beatmapset_id
        {}
        {}
        LIMIT ? OFFSET ?
        ",
        filter.where_sql, order_by_sql
    );

    let mut query_params: Vec<Box<dyn ToSql>> = Vec::new();
    for p in &filter.params {
        query_params.push(Box::new(p.clone()));
    }
    for p in &order_params {
        query_params.push(Box::new(p.clone()));
    }
    let limit_i64 = i64::try_from(limit).unwrap_or(25);
    let offset_i64 = i64::try_from(offset).unwrap_or(0);
    query_params.push(Box::new(limit_i64));
    query_params.push(Box::new(offset_i64));

    let mut stmt = conn.prepare(&fetch_sql)?;
    let items = stmt
        .query_map(
            params_from_iter(query_params.iter().map(AsRef::as_ref)),
            |r| {
                let md5: String = r.get(0)?;
                let beatmap_id: i64 = r.get(1)?;
                let beatmapset_id: i64 = r.get(2)?;
                let artist: String = r.get(3)?;
                let artist_unicode: String = r.get(4)?;
                let title: String = r.get(5)?;
                let title_unicode: String = r.get(6)?;
                let creator: String = r.get(7)?;
                let version: String = r.get(8)?;
                let mode: String = r.get(9)?;
                let stars: f64 = r.get(10)?;
                let bpm: f64 = r.get(11)?;
                let cs: f64 = r.get(12)?;
                let ar: f64 = r.get(13)?;
                let hp: f64 = r.get(14)?;
                let od: f64 = r.get(15)?;
                let total_length: i64 = r.get(16)?;
                let status_str: String = r.get(17)?;

                let status = match status_str.as_str() {
                    "ranked" => BeatmapStatus::Ranked,
                    "approved" => BeatmapStatus::Approved,
                    "qualified" => BeatmapStatus::Qualified,
                    "loved" => BeatmapStatus::Loved,
                    "pending" => BeatmapStatus::Pending,
                    "graveyard" => BeatmapStatus::Graveyard,
                    _ => BeatmapStatus::Unranked,
                };

                Ok(BeatmapFilterItem {
                    md5,
                    beatmap_id,
                    beatmapset_id,
                    artist,
                    artist_unicode,
                    title,
                    title_unicode,
                    creator,
                    version,
                    mode,
                    stars,
                    bpm,
                    cs,
                    ar,
                    hp,
                    od,
                    total_length,
                    status,
                })
            },
        )?
        .collect::<Result<Vec<_>, _>>()?;

    let has_more = offset + items.len() < total_beatmaps;

    Ok(PaginatedBeatmaps {
        items,
        total_beatmaps,
        total_beatmapsets,
        offset,
        limit,
        has_more,
    })
}

/// Returns all filtered unique beatmapset IDs without pagination limits (used for bulk download/export).
///
/// # Errors
/// Returns `SqliteError` on query execution failure.
pub fn get_filtered_beatmapset_ids(
    conn: &Connection,
    query: &BeatmapFilterQuery,
) -> Result<Vec<i64>, SqliteError> {
    let filter = build_where_clause(query);
    let sql = format!(
        r"
        SELECT DISTINCT s.id
        FROM beatmapsets s
        INNER JOIN beatmaps b ON b.beatmapset_id = s.id
        {}
        ORDER BY s.id ASC
        ",
        filter.where_sql
    );

    let mut stmt = conn.prepare(&sql)?;
    let ids: Vec<i64> = stmt
        .query_map(params_from_iter(filter.params.iter()), |r| r.get(0))?
        .collect::<Result<Vec<i64>, _>>()?;

    Ok(ids)
}
