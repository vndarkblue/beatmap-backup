use crate::error::SqliteError;
use bb_core::models::backup::{ClientSourceType, DependencyPinReason};
use bb_core::models::score::ScoreRecord;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Row returned by queries against `view_replay_dependencies`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayDependencyRow {
    pub score_id: String,
    pub beatmap_md5: String,
    pub beatmap_online_id: i32,
    pub beatmap_set_id: i32,
    pub ruleset_id: u8,
    pub player_name: String,
    pub total_score: i64,
    pub max_combo: i32,
    pub accuracy: f64,
    pub rank: String,
    pub date: String,
    pub mods: i32,
    pub mods_json: Option<String>,
    pub replay_hash: String,
    pub file_path: Option<String>,
    pub is_lazer_score: bool,
    pub local_beatmap_id: Option<i32>,
    pub local_set_id: Option<i64>,
    pub diff_name: Option<String>,
    pub local_status: Option<String>,
    pub beatmap_title: Option<String>,
    pub beatmap_artist: Option<String>,
    pub beatmap_creator: Option<String>,
    pub set_folder_name: Option<String>,
    pub pin_reason: DependencyPinReason,
    pub source_client: ClientSourceType,
    pub date_ticks: i64,
    pub c300: i16,
    pub c100: i16,
    pub c50: i16,
    pub geki: i16,
    pub katu: i16,
    pub miss: i16,
    pub perfect: bool,
    pub online_score_id: i64,
    pub additional_mods: Option<f64>,
    pub score_version: Option<i32>,
    pub hp_graph: Option<String>,
    pub is_locally_modified: bool,
    pub lazer_uuid: Option<String>,
}

impl From<ReplayDependencyRow> for bb_core::dependency::ReplayDependencyCandidate {
    fn from(row: ReplayDependencyRow) -> Self {
        Self {
            score_id: row.score_id,
            beatmap_md5: row.beatmap_md5,
            beatmap_online_id: row.beatmap_online_id,
            beatmap_set_id: row.beatmap_set_id,
            player_name: row.player_name,
            replay_file_path: row.file_path,
            local_beatmap_id: row.local_beatmap_id,
            local_set_id: row.local_set_id,
            diff_name: row.diff_name,
            local_status: row.local_status,
            beatmap_title: row.beatmap_title,
            beatmap_artist: row.beatmap_artist,
            beatmap_creator: row.beatmap_creator,
            set_folder_name: row.set_folder_name,
            pin_reason: row.pin_reason,
            source_client: row.source_client,
            lazer_uuid: row.lazer_uuid,
            is_locally_modified: row.is_locally_modified,
        }
    }
}

fn parse_pin_reason(reason_str: &str) -> DependencyPinReason {
    match reason_str {
        "trainer_diff" => DependencyPinReason::TrainerDiff,
        "locally_edited" => DependencyPinReason::LocallyEdited,
        "outdated_online" => DependencyPinReason::OutdatedOnline,
        "clean_online" => DependencyPinReason::CleanOnline,
        _ => DependencyPinReason::OrphanedLocal,
    }
}

fn parse_client_source_type(source_str: &str, is_lazer: bool) -> ClientSourceType {
    match source_str {
        "lazer" => ClientSourceType::Lazer,
        "stable" => ClientSourceType::Stable,
        _ if is_lazer => ClientSourceType::Lazer,
        _ => ClientSourceType::Stable,
    }
}

const fn client_source_type_str(source: ClientSourceType, is_lazer: bool) -> &'static str {
    match source {
        ClientSourceType::Stable => "stable",
        ClientSourceType::Lazer => "lazer",
        ClientSourceType::Hybrid => {
            if is_lazer {
                "lazer"
            } else {
                "stable"
            }
        }
    }
}

fn i32_to_i16_clamped(val: i32) -> i16 {
    i16::try_from(val.clamp(i32::from(i16::MIN), i32::from(i16::MAX))).unwrap_or(0)
}

fn map_score_row(row: &rusqlite::Row<'_>) -> Result<ScoreRecord, rusqlite::Error> {
    let id: String = row.get(0)?;
    let beatmap_md5: String = row.get(1)?;
    let beatmap_online_id: i64 = row.get(2)?;
    let beatmap_set_id: i64 = row.get(3)?;
    let ruleset_id: i32 = row.get(4)?;
    let player_name: String = row.get(5)?;
    let total_score: i64 = row.get(6)?;
    let max_combo: i32 = row.get(7)?;
    let accuracy: f64 = row.get(8)?;
    let rank: String = row.get(9)?;
    let date: String = row.get(10)?;
    let mods: i32 = row.get(11)?;
    let mods_json: Option<String> = row.get(12)?;
    let replay_hash: String = row.get(13)?;
    let file_path: Option<String> = row.get(14)?;
    let is_lazer_score: i32 = row.get(15)?;
    let source_client_str: String = row.get(16)?;
    let date_ticks: i64 = row.get(17)?;
    let c300: i32 = row.get(18)?;
    let c100: i32 = row.get(19)?;
    let c50: i32 = row.get(20)?;
    let geki: i32 = row.get(21)?;
    let katu: i32 = row.get(22)?;
    let miss: i32 = row.get(23)?;
    let perfect: i32 = row.get(24)?;
    let online_score_id: i64 = row.get(25)?;
    let additional_mods: Option<f64> = row.get(26)?;
    let score_version: Option<i32> = row.get(27)?;
    let hp_graph: Option<String> = row.get(28)?;
    let beatmap_set_uuid: Option<String> = row.get(29)?;

    let is_lazer = is_lazer_score != 0;
    let has_replay = file_path.as_ref().is_some_and(|p| !p.is_empty());
    let source = parse_client_source_type(&source_client_str, is_lazer);

    Ok(ScoreRecord {
        id,
        beatmap_md5,
        beatmap_online_id: i32::try_from(beatmap_online_id).unwrap_or(0),
        beatmap_set_id: i32::try_from(beatmap_set_id).unwrap_or(0),
        beatmap_set_uuid,
        ruleset_id: u8::try_from(ruleset_id.clamp(0, 255)).unwrap_or(0),
        player_name,
        total_score,
        max_combo,
        accuracy,
        rank,
        date,
        date_ticks,
        mods,
        mods_json,
        replay_hash,
        has_replay_file: has_replay,
        replay_file_path: file_path,
        is_lazer_score: is_lazer,
        source,
        c300: i32_to_i16_clamped(c300),
        c100: i32_to_i16_clamped(c100),
        c50: i32_to_i16_clamped(c50),
        geki: i32_to_i16_clamped(geki),
        katu: i32_to_i16_clamped(katu),
        miss: i32_to_i16_clamped(miss),
        perfect: perfect != 0,
        online_score_id,
        additional_mods,
        score_version,
        hp_graph,
    })
}

fn map_replay_dependency_row(
    row: &rusqlite::Row<'_>,
) -> Result<ReplayDependencyRow, rusqlite::Error> {
    let score_id: String = row.get(0)?;
    let beatmap_md5: String = row.get(1)?;
    let beatmap_online_id: i64 = row.get(2)?;
    let beatmap_set_id: i64 = row.get(3)?;
    let ruleset_id: i32 = row.get(4)?;
    let player_name: String = row.get(5)?;
    let total_score: i64 = row.get(6)?;
    let max_combo: i32 = row.get(7)?;
    let accuracy: f64 = row.get(8)?;
    let rank: String = row.get(9)?;
    let date: String = row.get(10)?;
    let mods: i32 = row.get(11)?;
    let mods_json: Option<String> = row.get(12)?;
    let replay_hash: String = row.get(13)?;
    let file_path: Option<String> = row.get(14)?;
    let is_lazer_score: i32 = row.get(15)?;
    let local_beatmap_id: Option<i64> = row.get(16)?;
    let local_set_id: Option<i64> = row.get(17)?;
    let diff_name: Option<String> = row.get(18)?;
    let local_status: Option<String> = row.get(19)?;
    let beatmap_title: Option<String> = row.get(20)?;
    let beatmap_artist: Option<String> = row.get(21)?;
    let beatmap_creator: Option<String> = row.get(22)?;
    let set_folder_name: Option<String> = row.get(23)?;
    let pin_reason_str: String = row.get(24)?;
    let source_client_str: String = row.get(25)?;
    let date_ticks: i64 = row.get(26)?;
    let c300: i32 = row.get(27)?;
    let c100: i32 = row.get(28)?;
    let c50: i32 = row.get(29)?;
    let geki: i32 = row.get(30)?;
    let katu: i32 = row.get(31)?;
    let miss: i32 = row.get(32)?;
    let perfect: i32 = row.get(33)?;
    let online_score_id: i64 = row.get(34)?;
    let additional_mods: Option<f64> = row.get(35)?;
    let score_version: Option<i32> = row.get(36)?;
    let hp_graph: Option<String> = row.get(37)?;
    let is_locally_modified: i32 = row.get(38)?;
    let lazer_uuid: Option<String> = row.get(39)?;

    let is_lazer = is_lazer_score != 0;

    Ok(ReplayDependencyRow {
        score_id,
        beatmap_md5,
        beatmap_online_id: i32::try_from(beatmap_online_id).unwrap_or(0),
        beatmap_set_id: i32::try_from(beatmap_set_id).unwrap_or(0),
        ruleset_id: u8::try_from(ruleset_id.clamp(0, 255)).unwrap_or(0),
        player_name,
        total_score,
        max_combo,
        accuracy,
        rank,
        date,
        mods,
        mods_json,
        replay_hash,
        file_path,
        is_lazer_score: is_lazer,
        local_beatmap_id: local_beatmap_id.map(|v| i32::try_from(v).unwrap_or(0)),
        local_set_id,
        diff_name,
        local_status,
        beatmap_title,
        beatmap_artist,
        beatmap_creator,
        set_folder_name,
        pin_reason: parse_pin_reason(&pin_reason_str),
        source_client: parse_client_source_type(&source_client_str, is_lazer),
        date_ticks,
        c300: i32_to_i16_clamped(c300),
        c100: i32_to_i16_clamped(c100),
        c50: i32_to_i16_clamped(c50),
        geki: i32_to_i16_clamped(geki),
        katu: i32_to_i16_clamped(katu),
        miss: i32_to_i16_clamped(miss),
        perfect: perfect != 0,
        online_score_id,
        additional_mods,
        score_version,
        hp_graph,
        is_locally_modified: is_locally_modified != 0,
        lazer_uuid,
    })
}

const SCORE_UPSERT_SQL: &str = r"
    INSERT INTO scores (
        id, beatmap_md5, beatmap_online_id, beatmap_set_id, ruleset_id,
        player_name, total_score, max_combo, accuracy, rank,
        date, mods, mods_json, replay_hash, file_path, is_lazer_score,
        source_client, date_ticks, c300, c100, c50, geki, katu, miss,
        perfect, online_score_id, additional_mods, score_version, hp_graph,
        beatmap_set_uuid
    ) VALUES (
        ?1, ?2, ?3, ?4, ?5,
        ?6, ?7, ?8, ?9, ?10,
        ?11, ?12, ?13, ?14, ?15, ?16,
        ?17, ?18, ?19, ?20, ?21, ?22, ?23, ?24,
        ?25, ?26, ?27, ?28, ?29,
        ?30
    )
    ON CONFLICT(id) DO UPDATE SET
        beatmap_md5 = excluded.beatmap_md5,
        beatmap_online_id = excluded.beatmap_online_id,
        beatmap_set_id = excluded.beatmap_set_id,
        ruleset_id = excluded.ruleset_id,
        player_name = excluded.player_name,
        total_score = excluded.total_score,
        max_combo = excluded.max_combo,
        accuracy = excluded.accuracy,
        rank = excluded.rank,
        date = excluded.date,
        mods = excluded.mods,
        mods_json = excluded.mods_json,
        replay_hash = excluded.replay_hash,
        file_path = excluded.file_path,
        is_lazer_score = excluded.is_lazer_score,
        source_client = excluded.source_client,
        date_ticks = excluded.date_ticks,
        c300 = excluded.c300,
        c100 = excluded.c100,
        c50 = excluded.c50,
        geki = excluded.geki,
        katu = excluded.katu,
        miss = excluded.miss,
        perfect = excluded.perfect,
        online_score_id = excluded.online_score_id,
        additional_mods = excluded.additional_mods,
        score_version = excluded.score_version,
        hp_graph = excluded.hp_graph,
        beatmap_set_uuid = excluded.beatmap_set_uuid
";

fn execute_score_upsert(
    stmt: &mut rusqlite::Statement<'_>,
    score: &ScoreRecord,
    source_override: Option<&str>,
) -> Result<usize, rusqlite::Error> {
    let source_str = source_override
        .unwrap_or_else(|| client_source_type_str(score.source, score.is_lazer_score));
    stmt.execute(params![
        score.id,
        score.beatmap_md5,
        score.beatmap_online_id,
        score.beatmap_set_id,
        i32::from(score.ruleset_id),
        score.player_name,
        score.total_score,
        score.max_combo,
        score.accuracy,
        score.rank,
        score.date,
        score.mods,
        score.mods_json,
        score.replay_hash,
        score.replay_file_path,
        i32::from(score.is_lazer_score),
        source_str,
        score.date_ticks,
        i32::from(score.c300),
        i32::from(score.c100),
        i32::from(score.c50),
        i32::from(score.geki),
        i32::from(score.katu),
        i32::from(score.miss),
        i32::from(score.perfect),
        score.online_score_id,
        score.additional_mods,
        score.score_version,
        score.hp_graph,
        score.beatmap_set_uuid,
    ])
}

/// Upserts a batch of scores into the `scores` table.
///
/// # Errors
/// Returns `SqliteError` if database query or transaction fails.
pub fn upsert_scores(conn: &mut Connection, scores: &[ScoreRecord]) -> Result<usize, SqliteError> {
    let tx = conn.transaction()?;
    let affected = {
        let mut stmt = tx.prepare(SCORE_UPSERT_SQL)?;
        let mut count = 0usize;
        for score in scores {
            count += execute_score_upsert(&mut stmt, score, None)?;
        }
        count
    };
    tx.commit()?;
    Ok(affected)
}

const SCORE_SELECT_COLS: &str = r"
    id, beatmap_md5, beatmap_online_id, beatmap_set_id, ruleset_id,
    player_name, total_score, max_combo, accuracy, rank,
    date, mods, mods_json, replay_hash, file_path, is_lazer_score,
    source_client, date_ticks, c300, c100, c50, geki, katu, miss,
    perfect, online_score_id, additional_mods, score_version, hp_graph,
    beatmap_set_uuid
";

/// Retrieves all scores from the `scores` table.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn get_all_scores(conn: &Connection) -> Result<Vec<ScoreRecord>, SqliteError> {
    let query = format!("SELECT {SCORE_SELECT_COLS} FROM scores ORDER BY date DESC");
    let mut stmt = conn.prepare(&query)?;

    let rows = stmt.query_map([], map_score_row)?;
    let mut scores = Vec::new();
    for r in rows {
        scores.push(r?);
    }
    Ok(scores)
}

/// Retrieves scores for a specific beatmap MD5.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn get_scores_by_beatmap_md5(
    conn: &Connection,
    md5: &str,
) -> Result<Vec<ScoreRecord>, SqliteError> {
    let query = format!(
        "SELECT {SCORE_SELECT_COLS} FROM scores WHERE beatmap_md5 = ?1 ORDER BY total_score DESC"
    );
    let mut stmt = conn.prepare(&query)?;

    let rows = stmt.query_map(params![md5], map_score_row)?;
    let mut scores = Vec::new();
    for r in rows {
        scores.push(r?);
    }
    Ok(scores)
}

/// Retrieves a single score by replay hash.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn get_score_by_replay_hash(
    conn: &Connection,
    replay_hash: &str,
) -> Result<Option<ScoreRecord>, SqliteError> {
    let query = format!("SELECT {SCORE_SELECT_COLS} FROM scores WHERE replay_hash = ?1 LIMIT 1");
    let mut stmt = conn.prepare(&query)?;

    let mut rows = stmt.query_map(params![replay_hash], map_score_row)?;
    if let Some(r) = rows.next() {
        Ok(Some(r?))
    } else {
        Ok(None)
    }
}

/// Counts total scores stored in the database.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn count_scores(conn: &Connection) -> Result<usize, SqliteError> {
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM scores", [], |r| r.get(0))?;
    Ok(usize::try_from(count.max(0)).unwrap_or(0))
}

const VIEW_DEPENDENCY_SELECT: &str = r"
    SELECT
        score_id, beatmap_md5, beatmap_online_id, beatmap_set_id, ruleset_id,
        player_name, total_score, max_combo, accuracy, rank,
        date, mods, mods_json, replay_hash, file_path, is_lazer_score,
        local_beatmap_id, local_set_id, diff_name, local_status,
        beatmap_title, beatmap_artist, beatmap_creator, set_folder_name,
        pin_reason,
        source_client, date_ticks, c300, c100, c50, geki, katu, miss,
        perfect, online_score_id, additional_mods, score_version, hp_graph,
        is_locally_modified, lazer_uuid
    FROM view_replay_dependencies
";

/// Queries all replay dependencies joined with local beatmaps.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn query_all_replay_dependencies(
    conn: &Connection,
) -> Result<Vec<ReplayDependencyRow>, SqliteError> {
    let query = format!("{VIEW_DEPENDENCY_SELECT} ORDER BY date DESC");
    let mut stmt = conn.prepare(&query)?;
    let rows = stmt.query_map([], map_replay_dependency_row)?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

/// Queries replay dependencies filtered by `DependencyPinReason`.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn query_replay_dependencies_by_reason(
    conn: &Connection,
    reason: DependencyPinReason,
) -> Result<Vec<ReplayDependencyRow>, SqliteError> {
    let reason_str = match reason {
        DependencyPinReason::TrainerDiff => "trainer_diff",
        DependencyPinReason::LocallyEdited => "locally_edited",
        DependencyPinReason::OutdatedOnline => "outdated_online",
        DependencyPinReason::CleanOnline => "clean_online",
        DependencyPinReason::OrphanedLocal => "orphaned_local",
    };

    let query = format!("{VIEW_DEPENDENCY_SELECT} WHERE pin_reason = ?1 ORDER BY date DESC");
    let mut stmt = conn.prepare(&query)?;
    let rows = stmt.query_map(params![reason_str], map_replay_dependency_row)?;

    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

/// Counts total replay dependencies grouped by pin reason.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn count_replay_dependencies_by_reason(
    conn: &Connection,
) -> Result<HashMap<DependencyPinReason, usize>, SqliteError> {
    let mut stmt = conn.prepare(
        r"
        SELECT pin_reason, COUNT(*)
        FROM view_replay_dependencies
        GROUP BY pin_reason
        ",
    )?;

    let rows = stmt.query_map([], |row| {
        let reason_str: String = row.get(0)?;
        let count: i64 = row.get(1)?;
        Ok((
            parse_pin_reason(&reason_str),
            usize::try_from(count.max(0)).unwrap_or(0),
        ))
    })?;

    let mut map = HashMap::new();
    for r in rows {
        let (reason, count) = r?;
        map.insert(reason, count);
    }
    Ok(map)
}

/// Queries replay dependencies for a specific list of beatmap MD5s.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn query_replay_dependencies_by_md5s(
    conn: &Connection,
    md5s: &[String],
) -> Result<Vec<ReplayDependencyRow>, SqliteError> {
    if md5s.is_empty() {
        return Ok(Vec::new());
    }

    let placeholders = vec!["?"; md5s.len()].join(",");
    let query = format!(
        "{VIEW_DEPENDENCY_SELECT} WHERE beatmap_md5 IN ({placeholders}) ORDER BY date DESC"
    );

    let mut stmt = conn.prepare(&query)?;
    let params_vec: Vec<&dyn rusqlite::ToSql> =
        md5s.iter().map(|m| m as &dyn rusqlite::ToSql).collect();

    let rows = stmt.query_map(&params_vec[..], map_replay_dependency_row)?;
    let mut list = Vec::new();
    for r in rows {
        list.push(r?);
    }
    Ok(list)
}

/// Queries unresolvable orphaned replay records (where beatmap is not installed locally).
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn query_unresolvable_orphans(
    conn: &Connection,
) -> Result<Vec<ReplayDependencyRow>, SqliteError> {
    query_replay_dependencies_by_reason(conn, DependencyPinReason::OrphanedLocal)
}

/// Atomically replaces all cached scores belonging to `source` (`Stable` or `Lazer`).
///
/// # Errors
/// Returns `SqliteError` on invalid source (`Hybrid`) or SQL transaction failure.
pub fn replace_scores_by_source(
    conn: &mut Connection,
    source: ClientSourceType,
    scores: &[ScoreRecord],
) -> Result<usize, SqliteError> {
    let source_str = match source {
        ClientSourceType::Stable => "stable",
        ClientSourceType::Lazer => "lazer",
        ClientSourceType::Hybrid => {
            return Err(SqliteError::InvalidQuery(
                "replace_scores_by_source requires Stable or Lazer source, not Hybrid".to_string(),
            ));
        }
    };

    let tx = conn.transaction()?;
    tx.execute(
        "DELETE FROM scores WHERE source_client = ?1",
        params![source_str],
    )?;

    let affected = {
        let mut stmt = tx.prepare(SCORE_UPSERT_SQL)?;
        let mut count = 0usize;
        for score in scores {
            count += execute_score_upsert(&mut stmt, score, Some(source_str))?;
        }
        count
    };

    tx.commit()?;
    Ok(affected)
}

/// Queries `view_replay_dependencies` scoped to `source_client`, optional `selected_set_ids`,
/// and `include_orphaned`.
///
/// # Errors
/// Returns `SqliteError` on query failure.
pub fn query_replay_dependencies_for_backup(
    conn: &Connection,
    source_client: ClientSourceType,
    selected_set_ids: Option<&[i64]>,
    include_orphaned: bool,
) -> Result<Vec<ReplayDependencyRow>, SqliteError> {
    let source_clause = match source_client {
        ClientSourceType::Stable => Some("source_client = 'stable'"),
        ClientSourceType::Lazer => Some("source_client = 'lazer'"),
        ClientSourceType::Hybrid => None,
    };

    let mut conditions: Vec<String> = Vec::new();
    if let Some(clause) = source_clause {
        conditions.push(clause.to_string());
    }

    let mut param_values: Vec<i64> = Vec::new();
    let mut filter_ids_in_rust: Option<HashSet<i64>> = None;

    match selected_set_ids {
        Some([]) => {
            if !include_orphaned {
                return Ok(Vec::new());
            }
            conditions.push("local_beatmap_id IS NULL".to_string());
        }
        Some(ids) => {
            if ids.len() <= 900 {
                let placeholders = vec!["?"; ids.len()].join(",");
                if include_orphaned {
                    conditions.push(format!(
                        "(local_set_id IN ({placeholders}) OR local_beatmap_id IS NULL)"
                    ));
                } else {
                    conditions.push(format!("local_set_id IN ({placeholders})"));
                }
                param_values.extend_from_slice(ids);
            } else {
                if !include_orphaned {
                    conditions.push("local_beatmap_id IS NOT NULL".to_string());
                }
                filter_ids_in_rust = Some(ids.iter().copied().collect());
            }
        }
        None => {
            if !include_orphaned {
                conditions.push("local_beatmap_id IS NOT NULL".to_string());
            }
        }
    }

    let where_sql = if conditions.is_empty() {
        String::new()
    } else {
        format!(" WHERE {}", conditions.join(" AND "))
    };
    let query = format!("{VIEW_DEPENDENCY_SELECT}{where_sql} ORDER BY date DESC, score_id ASC");

    let mut stmt = conn.prepare(&query)?;
    let params_refs: Vec<&dyn rusqlite::ToSql> = param_values
        .iter()
        .map(|id| id as &dyn rusqlite::ToSql)
        .collect();
    let rows = stmt.query_map(&params_refs[..], map_replay_dependency_row)?;

    let mut list = Vec::new();
    for r in rows {
        let row = r?;
        if let Some(ref allowed_ids) = filter_ids_in_rust {
            let matches_set = row
                .local_set_id
                .is_some_and(|set_id| allowed_ids.contains(&set_id));
            let matches_orphan = include_orphaned && row.local_beatmap_id.is_none();
            if !matches_set && !matches_orphan {
                continue;
            }
        }
        list.push(row);
    }
    Ok(list)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use crate::schema::init_database;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn test_scores_repository_and_view_dependencies() {
        let mut conn = Connection::open_in_memory().unwrap();
        init_database(&conn).unwrap();

        // 1. Insert a beatmapset and beatmap
        conn.execute(
            r"
            INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
            VALUES (100, 'Clean Set', 'Clean Artist', 'Clean Creator', 'ranked', '100 Clean Set')
            ",
            [],
        )
        .unwrap();

        conn.execute(
            r"
            INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
            VALUES ('md5_clean', 1001, 100, 'Insane', 'ranked')
            ",
            [],
        )
        .unwrap();

        // 2. Insert trainer beatmapset and beatmap
        conn.execute(
            r"
            INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
            VALUES (200, 'Trainer Set', 'Trainer Artist', 'Trainer Creator', 'ranked', '200 Trainer Set')
            ",
            [],
        )
        .unwrap();

        conn.execute(
            r"
            INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
            VALUES ('md5_trainer', 2001, 200, 'Extra [1.2x 200bpm]', 'ranked')
            ",
            [],
        )
        .unwrap();

        // 3. Insert custom local beatmap (set_id <= 0)
        conn.execute(
            r"
            INSERT INTO beatmapsets (id, title, artist, creator, status, folder_name)
            VALUES (0, 'Local Map', 'Local Artist', 'Local Creator', 'unranked', '0 Local Map')
            ",
            [],
        )
        .unwrap();

        conn.execute(
            r"
            INSERT INTO beatmaps (md5, id, beatmapset_id, version, status)
            VALUES ('md5_local', 0, 0, 'Normal', 'unranked')
            ",
            [],
        )
        .unwrap();

        // 4. Insert scores
        let scores = vec![
            ScoreRecord {
                id: "score-1".to_string(),
                beatmap_md5: "md5_clean".to_string(),
                beatmap_online_id: 1001,
                beatmap_set_id: 100,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "Player1".to_string(),
                total_score: 10_000_000,
                max_combo: 1000,
                accuracy: 0.995,
                rank: "S".to_string(),
                date: "2026-01-01T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 8,
                mods_json: None,
                replay_hash: "rep_hash_1".to_string(),
                has_replay_file: true,
                replay_file_path: Some("Data/r/rep_hash_1.osr".to_string()),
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
            ScoreRecord {
                id: "score-2".to_string(),
                beatmap_md5: "md5_trainer".to_string(),
                beatmap_online_id: 2001,
                beatmap_set_id: 200,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "Player1".to_string(),
                total_score: 9_000_000,
                max_combo: 950,
                accuracy: 0.985,
                rank: "A".to_string(),
                date: "2026-01-02T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: "rep_hash_2".to_string(),
                has_replay_file: true,
                replay_file_path: Some("Data/r/rep_hash_2.osr".to_string()),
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
            ScoreRecord {
                id: "score-3".to_string(),
                beatmap_md5: "md5_local".to_string(),
                beatmap_online_id: 0,
                beatmap_set_id: 0,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "Player1".to_string(),
                total_score: 5_000_000,
                max_combo: 500,
                accuracy: 0.95,
                rank: "B".to_string(),
                date: "2026-01-03T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: "rep_hash_3".to_string(),
                has_replay_file: true,
                replay_file_path: Some("Data/r/rep_hash_3.osr".to_string()),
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
            ScoreRecord {
                id: "score-4".to_string(),
                beatmap_md5: "md5_orphan".to_string(),
                beatmap_online_id: 9999,
                beatmap_set_id: 999,
                beatmap_set_uuid: None,
                ruleset_id: 0,
                player_name: "Player2".to_string(),
                total_score: 8_000_000,
                max_combo: 800,
                accuracy: 0.97,
                rank: "A".to_string(),
                date: "2026-01-04T00:00:00Z".to_string(),
                date_ticks: 0,
                mods: 0,
                mods_json: None,
                replay_hash: "rep_hash_4".to_string(),
                has_replay_file: true,
                replay_file_path: Some("Data/r/rep_hash_4.osr".to_string()),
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

        let inserted = upsert_scores(&mut conn, &scores).unwrap();
        assert_eq!(inserted, 4);
        assert_eq!(count_scores(&conn).unwrap(), 4);

        // Verify dependencies
        let all_deps = query_all_replay_dependencies(&conn).unwrap();
        assert_eq!(all_deps.len(), 4);

        let clean_deps =
            query_replay_dependencies_by_reason(&conn, DependencyPinReason::CleanOnline).unwrap();
        assert_eq!(clean_deps.len(), 1);
        assert_eq!(clean_deps[0].beatmap_md5, "md5_clean");
        assert_eq!(clean_deps[0].pin_reason, DependencyPinReason::CleanOnline);

        let trainer_deps =
            query_replay_dependencies_by_reason(&conn, DependencyPinReason::TrainerDiff).unwrap();
        assert_eq!(trainer_deps.len(), 1);
        assert_eq!(trainer_deps[0].beatmap_md5, "md5_trainer");
        assert_eq!(trainer_deps[0].pin_reason, DependencyPinReason::TrainerDiff);

        let local_deps =
            query_replay_dependencies_by_reason(&conn, DependencyPinReason::LocallyEdited).unwrap();
        assert_eq!(local_deps.len(), 1);
        assert_eq!(local_deps[0].beatmap_md5, "md5_local");
        assert_eq!(local_deps[0].pin_reason, DependencyPinReason::LocallyEdited);

        let orphan_deps = query_unresolvable_orphans(&conn).unwrap();
        assert_eq!(orphan_deps.len(), 1);
        assert_eq!(orphan_deps[0].beatmap_md5, "md5_orphan");
        assert_eq!(
            orphan_deps[0].pin_reason,
            DependencyPinReason::OrphanedLocal
        );

        let counts = count_replay_dependencies_by_reason(&conn).unwrap();
        assert_eq!(
            counts.get(&DependencyPinReason::CleanOnline).copied(),
            Some(1)
        );
        assert_eq!(
            counts.get(&DependencyPinReason::TrainerDiff).copied(),
            Some(1)
        );
        assert_eq!(
            counts.get(&DependencyPinReason::LocallyEdited).copied(),
            Some(1)
        );
        assert_eq!(
            counts.get(&DependencyPinReason::OrphanedLocal).copied(),
            Some(1)
        );
    }
}
