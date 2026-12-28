use crate::error::SqliteError;
use crate::normalize::normalize_text;
use bb_core::models::beatmap::{BeatmapRecord, BeatmapSetRecord};
use rusqlite::{params, Connection, Statement};

/// Result summary of an upsert operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UpsertSummary {
    pub sets_inserted: usize,
    pub sets_updated: usize,
    pub beatmaps_inserted: usize,
    pub beatmaps_updated: usize,
}

fn source_priority(source_str: &str) -> u8 {
    match source_str {
        "osu_db" => 3,
        "lazer_db" => 2,
        _ => 1,
    }
}

struct SetStatements<'a> {
    check: Statement<'a>,
    insert: Statement<'a>,
    update_full: Statement<'a>,
    update_partial: Statement<'a>,
}

struct BeatmapStatements<'a> {
    check: Statement<'a>,
    insert: Statement<'a>,
    update_full: Statement<'a>,
    update_partial: Statement<'a>,
}

/// Transactional batch upsert for beatmapsets and individual beatmaps.
///
/// Enforces source priority rules: `osu_db (3) > lazer_db (2) > local_scan (1)`.
/// Lower priority scans will never overwrite star ratings, BPM, or ranked status
/// from higher priority sources.
///
/// # Errors
/// Returns `SqliteError` if SQLite query or transaction fails.
#[allow(clippy::too_many_lines)]
pub fn upsert_beatmapsets(
    conn: &mut Connection,
    sets: &[BeatmapSetRecord],
    beatmaps: &[BeatmapRecord],
) -> Result<UpsertSummary, SqliteError> {
    let tx = conn.transaction()?;
    let mut summary = UpsertSummary::default();

    {
        let mut set_stmts = SetStatements {
            check: tx.prepare("SELECT data_source FROM beatmapsets WHERE id = ?")?,
            insert: tx.prepare(
                r"
                INSERT INTO beatmapsets (
                    id, title, title_unicode, artist, artist_unicode, creator, source, tags,
                    status, bpm, folder_name, audio_filename, background_file, preview_time,
                    has_video, has_storyboard, last_updated, added_at, data_source, lazer_uuid,
                    search_text, disk_size_bytes
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8,
                    ?9, ?10, ?11, ?12, ?13, ?14,
                    ?15, ?16, ?17, ?18, ?19, ?20,
                    ?21, ?22
                )
                ",
            )?,
            update_full: tx.prepare(
                r"
                UPDATE beatmapsets SET
                    title = ?2,
                    title_unicode = ?3,
                    artist = ?4,
                    artist_unicode = ?5,
                    creator = ?6,
                    source = ?7,
                    tags = ?8,
                    status = ?9,
                    bpm = ?10,
                    folder_name = ?11,
                    audio_filename = ?12,
                    background_file = ?13,
                    preview_time = ?14,
                    has_video = ?15,
                    has_storyboard = ?16,
                    last_updated = ?17,
                    added_at = ?18,
                    data_source = ?19,
                    lazer_uuid = COALESCE(?20, lazer_uuid),
                    search_text = ?21,
                    disk_size_bytes = COALESCE(?22, disk_size_bytes)
                WHERE id = ?1
                ",
            )?,
            update_partial: tx.prepare(
                r"
                UPDATE beatmapsets SET
                    folder_name = CASE WHEN folder_name = '' THEN ?2 ELSE folder_name END,
                    audio_filename = CASE WHEN audio_filename = '' THEN ?3 ELSE audio_filename END,
                    background_file = CASE WHEN background_file = '' THEN ?4 ELSE background_file END,
                    lazer_uuid = COALESCE(lazer_uuid, ?5),
                    disk_size_bytes = COALESCE(disk_size_bytes, ?6)
                WHERE id = ?1
                ",
            )?,
        };

        for set in sets {
            let (inserted, updated) = upsert_single_set(&mut set_stmts, set)?;
            summary.sets_inserted += inserted;
            summary.sets_updated += updated;
        }

        let mut bm_stmts = BeatmapStatements {
            check: tx.prepare("SELECT data_source FROM beatmaps WHERE md5 = ?")?,
            insert: tx.prepare(
                r"
                INSERT INTO beatmaps (
                    md5, id, beatmapset_id, version, mode, stars, ar, cs, hp, od,
                    bpm, min_bpm, max_bpm, total_length, hit_length,
                    total_duration_ms, playable_duration_ms, drain_duration_ms,
                    circles, sliders, spinners, max_combo, osu_filename,
                    status, played, last_played, highest_grade, data_source, is_locally_modified
                ) VALUES (
                    ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10,
                    ?11, ?12, ?13, ?14, ?15,
                    ?16, ?17, ?18,
                    ?19, ?20, ?21, ?22, ?23,
                    ?24, ?25, ?26, ?27, ?28, ?29
                )
                ",
            )?,
            update_full: tx.prepare(
                r"
                UPDATE beatmaps SET
                    id = CASE WHEN ?2 > 0 THEN ?2 ELSE id END,
                    beatmapset_id = ?3,
                    version = ?4,
                    mode = ?5,
                    stars = ?6,
                    ar = ?7,
                    cs = ?8,
                    hp = ?9,
                    od = ?10,
                    bpm = ?11,
                    min_bpm = ?12,
                    max_bpm = ?13,
                    total_length = ?14,
                    hit_length = ?15,
                    total_duration_ms = COALESCE(?16, total_duration_ms),
                    playable_duration_ms = COALESCE(?17, playable_duration_ms),
                    drain_duration_ms = COALESCE(?18, drain_duration_ms),
                    circles = ?19,
                    sliders = ?20,
                    spinners = ?21,
                    max_combo = COALESCE(?22, max_combo),
                    osu_filename = ?23,
                    status = ?24,
                    played = ?25,
                    last_played = ?26,
                    highest_grade = COALESCE(?27, highest_grade),
                    data_source = ?28,
                    is_locally_modified = ?29
                WHERE md5 = ?1
                ",
            )?,
            update_partial: tx.prepare(
                r"
                UPDATE beatmaps SET
                    osu_filename = CASE WHEN osu_filename = '' THEN ?2 ELSE osu_filename END
                WHERE md5 = ?1
                ",
            )?,
        };

        for bm in beatmaps {
            let (inserted, updated) = upsert_single_beatmap(&mut bm_stmts, bm)?;
            summary.beatmaps_inserted += inserted;
            summary.beatmaps_updated += updated;
        }
    }

    tx.commit()?;
    Ok(summary)
}

#[allow(clippy::too_many_lines)]
fn upsert_single_set(
    stmts: &mut SetStatements<'_>,
    set: &BeatmapSetRecord,
) -> Result<(usize, usize), SqliteError> {
    let existing_source: Option<String> = stmts.check.query_row([set.id], |r| r.get(0)).ok();

    let search_text = if set.search_text.is_empty() {
        normalize_text(&format!(
            "{} {} {} {} {} {} {}",
            set.title,
            set.title_unicode,
            set.artist,
            set.artist_unicode,
            set.creator,
            set.source,
            set.tags
        ))
    } else {
        set.search_text.clone()
    };

    let disk_size_i64 = set.disk_size_bytes.and_then(|v| i64::try_from(v).ok());

    match existing_source {
        None => {
            // New set insert
            stmts.insert.execute(params![
                set.id,
                set.title,
                set.title_unicode,
                set.artist,
                set.artist_unicode,
                set.creator,
                set.source,
                set.tags,
                set.status.as_str(),
                set.bpm,
                set.folder_name,
                set.audio_filename,
                set.background_file,
                set.preview_time,
                i32::from(set.has_video),
                i32::from(set.has_storyboard),
                set.last_updated,
                set.added_at,
                set.data_source.as_str(),
                set.lazer_uuid,
                search_text,
                disk_size_i64,
            ])?;
            Ok((1, 0))
        }
        Some(existing) => {
            let incoming_prio = set.data_source.priority();
            let existing_prio = source_priority(&existing);

            if incoming_prio >= existing_prio {
                // Higher or equal priority: overwrite all fields (preserving known disk_size_bytes)
                stmts.update_full.execute(params![
                    set.id,
                    set.title,
                    set.title_unicode,
                    set.artist,
                    set.artist_unicode,
                    set.creator,
                    set.source,
                    set.tags,
                    set.status.as_str(),
                    set.bpm,
                    set.folder_name,
                    set.audio_filename,
                    set.background_file,
                    set.preview_time,
                    i32::from(set.has_video),
                    i32::from(set.has_storyboard),
                    set.last_updated,
                    set.added_at,
                    set.data_source.as_str(),
                    set.lazer_uuid,
                    search_text,
                    disk_size_i64,
                ])?;
            } else {
                // Lower priority: only update missing/empty fields, preserve status & bpm & disk_size_bytes
                stmts.update_partial.execute(params![
                    set.id,
                    set.folder_name,
                    set.audio_filename,
                    set.background_file,
                    set.lazer_uuid,
                    disk_size_i64,
                ])?;
            }
            Ok((0, 1))
        }
    }
}

#[allow(clippy::too_many_lines)]
fn upsert_single_beatmap(
    stmts: &mut BeatmapStatements<'_>,
    bm: &BeatmapRecord,
) -> Result<(usize, usize), SqliteError> {
    let existing_source: Option<String> = stmts.check.query_row([&bm.md5], |r| r.get(0)).ok();

    match existing_source {
        None => {
            // New beatmap insert
            stmts.insert.execute(params![
                bm.md5,
                bm.id,
                bm.beatmapset_id,
                bm.version,
                bm.mode.as_str(),
                bm.stars,
                bm.ar,
                bm.cs,
                bm.hp,
                bm.od,
                bm.bpm,
                bm.min_bpm,
                bm.max_bpm,
                bm.total_length,
                bm.hit_length,
                bm.total_duration_ms,
                bm.playable_duration_ms,
                bm.drain_duration_ms,
                bm.circles,
                bm.sliders,
                bm.spinners,
                bm.max_combo,
                bm.osu_filename,
                bm.status.as_str(),
                i32::from(bm.played),
                bm.last_played,
                bm.highest_grade,
                bm.data_source.as_str(),
                i32::from(bm.is_locally_modified),
            ])?;
            Ok((1, 0))
        }
        Some(existing) => {
            let incoming_prio = bm.data_source.priority();
            let existing_prio = source_priority(&existing);

            if incoming_prio >= existing_prio {
                // Higher or equal priority: overwrite all fields
                stmts.update_full.execute(params![
                    bm.md5,
                    bm.id,
                    bm.beatmapset_id,
                    bm.version,
                    bm.mode.as_str(),
                    bm.stars,
                    bm.ar,
                    bm.cs,
                    bm.hp,
                    bm.od,
                    bm.bpm,
                    bm.min_bpm,
                    bm.max_bpm,
                    bm.total_length,
                    bm.hit_length,
                    bm.total_duration_ms,
                    bm.playable_duration_ms,
                    bm.drain_duration_ms,
                    bm.circles,
                    bm.sliders,
                    bm.spinners,
                    bm.max_combo,
                    bm.osu_filename,
                    bm.status.as_str(),
                    i32::from(bm.played),
                    bm.last_played,
                    bm.highest_grade,
                    bm.data_source.as_str(),
                    i32::from(bm.is_locally_modified),
                ])?;
            } else {
                // Lower priority: never overwrite existing stars, ar/cs/hp/od, bpm, or status
                stmts
                    .update_partial
                    .execute(params![bm.md5, bm.osu_filename])?;
            }
            Ok((0, 1))
        }
    }
}

/// Populates or replaces collections in `collection_map_cache` for a given collection and source.
///
/// # Errors
/// Returns `SqliteError` on transaction or query failure.
pub fn sync_collection_cache(
    conn: &mut Connection,
    collection_name: &str,
    source: &str,
    md5s: &[String],
) -> Result<usize, SqliteError> {
    let tx = conn.transaction()?;

    tx.execute(
        "INSERT OR IGNORE INTO collection_catalog (collection_name, collection_source) VALUES (?1, ?2)",
        params![collection_name, source],
    )?;

    tx.execute(
        "DELETE FROM collection_map_cache WHERE collection_name = ? AND collection_source = ?",
        params![collection_name, source],
    )?;

    let mut insert_stmt = tx.prepare(
        r"
        INSERT OR IGNORE INTO collection_map_cache (collection_name, collection_source, md5)
        VALUES (?, ?, ?)
        ",
    )?;

    let mut count = 0;
    for md5 in md5s {
        let clean = md5.trim().to_ascii_lowercase();
        if !clean.is_empty() {
            insert_stmt.execute(params![collection_name, source, clean])?;
            count += 1;
        }
    }

    drop(insert_stmt);
    tx.commit()?;
    Ok(count)
}
