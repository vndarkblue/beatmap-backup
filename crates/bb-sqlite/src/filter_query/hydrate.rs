use crate::error::SqliteError;
use bb_core::models::beatmap::{BeatmapSetSummary, BeatmapSource, BeatmapSummary, GameMode};
use bb_core::status::BeatmapStatus;
use rusqlite::{params_from_iter, Connection};
use std::collections::HashMap;

#[allow(clippy::too_many_lines)]
pub(super) fn hydrate_beatmapsets(
    conn: &Connection,
    set_ids: &[i64],
) -> Result<Vec<BeatmapSetSummary>, SqliteError> {
    if set_ids.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders = vec!["?"; set_ids.len()].join(", ");

    // Query BeatmapSet fields
    let set_sql = format!(
        r"
        SELECT
            id, title, title_unicode, artist, artist_unicode, creator, status, bpm,
            folder_name, audio_filename, background_file, preview_time, has_video,
            has_storyboard, added_at, data_source, lazer_uuid
        FROM beatmapsets
        WHERE id IN ({placeholders})
        "
    );

    let mut stmt = conn.prepare(&set_sql)?;
    let mut sets_map: HashMap<i64, BeatmapSetSummary> = stmt
        .query_map(params_from_iter(set_ids.iter()), |r| {
            let id: i64 = r.get(0)?;
            let title: String = r.get(1)?;
            let title_unicode: String = r.get(2)?;
            let artist: String = r.get(3)?;
            let artist_unicode: String = r.get(4)?;
            let creator: String = r.get(5)?;
            let status_str: String = r.get(6)?;
            let bpm: f64 = r.get(7)?;
            let folder_name: String = r.get(8)?;
            let audio_filename: String = r.get(9)?;
            let background_file: String = r.get(10)?;
            let preview_time: i64 = r.get(11)?;
            let has_video: i32 = r.get(12)?;
            let has_storyboard: i32 = r.get(13)?;
            let added_at: i64 = r.get(14)?;
            let data_source_str: String = r.get(15)?;
            let lazer_uuid: Option<String> = r.get(16)?;

            let status = match status_str.as_str() {
                "ranked" => BeatmapStatus::Ranked,
                "approved" => BeatmapStatus::Approved,
                "qualified" => BeatmapStatus::Qualified,
                "loved" => BeatmapStatus::Loved,
                "pending" => BeatmapStatus::Pending,
                "graveyard" => BeatmapStatus::Graveyard,
                _ => BeatmapStatus::Unranked,
            };

            let data_source = match data_source_str.as_str() {
                "osu_db" => BeatmapSource::OsuDb,
                "lazer_db" => BeatmapSource::LazerDb,
                _ => BeatmapSource::LocalScan,
            };

            Ok((
                id,
                BeatmapSetSummary {
                    id,
                    title,
                    title_unicode,
                    artist,
                    artist_unicode,
                    creator,
                    status,
                    bpm,
                    folder_name,
                    audio_filename,
                    background_file,
                    preview_time,
                    has_video: has_video != 0,
                    has_storyboard: has_storyboard != 0,
                    added_at,
                    data_source,
                    lazer_uuid,
                    beatmaps: Vec::new(),
                },
            ))
        })?
        .collect::<Result<HashMap<_, _>, _>>()?;

    // Query Beatmaps children
    let bm_sql = format!(
        r"
        SELECT
            beatmapset_id, md5, id, version, mode, stars, ar, cs, hp, od, bpm,
            total_length, hit_length, status, played, highest_grade
        FROM beatmaps
        WHERE beatmapset_id IN ({placeholders})
        ORDER BY stars ASC, version ASC
        "
    );

    let mut bm_stmt = conn.prepare(&bm_sql)?;
    let bm_rows = bm_stmt.query_map(params_from_iter(set_ids.iter()), |r| {
        let set_id: i64 = r.get(0)?;
        let md5: String = r.get(1)?;
        let id: i64 = r.get(2)?;
        let version: String = r.get(3)?;
        let mode_str: String = r.get(4)?;
        let stars: f64 = r.get(5)?;
        let ar: f64 = r.get(6)?;
        let cs: f64 = r.get(7)?;
        let hp: f64 = r.get(8)?;
        let od: f64 = r.get(9)?;
        let bpm: f64 = r.get(10)?;
        let total_length: i64 = r.get(11)?;
        let hit_length: i64 = r.get(12)?;
        let status_str: String = r.get(13)?;
        let played: i32 = r.get(14)?;
        let highest_grade: Option<String> = r.get(15)?;

        let mode = match mode_str.as_str() {
            "taiko" => GameMode::Taiko,
            "catch" | "fruits" => GameMode::Catch,
            "mania" => GameMode::Mania,
            _ => GameMode::Osu,
        };

        let status = match status_str.as_str() {
            "ranked" => BeatmapStatus::Ranked,
            "approved" => BeatmapStatus::Approved,
            "qualified" => BeatmapStatus::Qualified,
            "loved" => BeatmapStatus::Loved,
            "pending" => BeatmapStatus::Pending,
            "graveyard" => BeatmapStatus::Graveyard,
            _ => BeatmapStatus::Unranked,
        };

        Ok((
            set_id,
            BeatmapSummary {
                md5,
                id,
                version,
                mode,
                stars,
                ar,
                cs,
                hp,
                od,
                bpm,
                total_length,
                hit_length,
                status,
                played: played != 0,
                highest_grade,
            },
        ))
    })?;

    for row in bm_rows {
        let (set_id, summary) = row?;
        if let Some(set) = sets_map.get_mut(&set_id) {
            set.beatmaps.push(summary);
        }
    }

    // Preserve original sorting order of set_ids
    let mut ordered = Vec::with_capacity(set_ids.len());
    for id in set_ids {
        if let Some(set) = sets_map.remove(id) {
            ordered.push(set);
        }
    }

    Ok(ordered)
}
