use crate::binary_reader::{read_osu_string, write_osu_string};
use crate::error::OsuDbError;
use byteorder::{LittleEndian, ReadBytesExt, WriteBytesExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// Single score entry inside `scores.db`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StableScoreEntry {
    pub play_mode: u8,
    pub version: i32,
    pub beatmap_md5: String,
    pub player_name: String,
    pub replay_hash: String,
    pub c300: i16,
    pub c100: i16,
    pub c50: i16,
    pub geki: i16,
    pub katu: i16,
    pub miss: i16,
    pub total_score: i32,
    pub max_combo: i16,
    pub perfect: bool,
    pub mods: i32,
    pub hp_graph: String,
    pub date_ticks: i64,
    pub online_score_id: i64,
    pub additional_mods: Option<f64>,
}

/// In-memory representation of osu!stable `scores.db`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct StableScoresDatabase {
    pub version: i32,
    pub scores_by_beatmap: HashMap<String, Vec<StableScoreEntry>>,
}

impl StableScoresDatabase {
    /// Returns the total number of scores across all beatmaps.
    #[must_use]
    pub fn total_scores_count(&self) -> usize {
        self.scores_by_beatmap.values().map(Vec::len).sum()
    }
}

/// Reads and parses an osu!stable `scores.db` file from disk.
///
/// If `check_process` is true, verifies that osu! is not running before opening the file.
///
/// # Errors
/// Returns `OsuDbError` if osu! is running, the file cannot be read, or the binary is malformed.
pub fn read_stable_scores_db<P: AsRef<Path>>(
    path: P,
    check_process: bool,
) -> Result<StableScoresDatabase, OsuDbError> {
    let path = path.as_ref();
    if check_process {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    let bytes = fs::read(path)?;
    parse_scores_db_bytes(&bytes)
}

/// Parses an in-memory byte slice representing a `scores.db` binary stream.
///
/// # Errors
/// Returns `OsuDbError` if the binary payload is truncated or invalid.
#[allow(clippy::too_many_lines, clippy::cast_sign_loss)]
pub fn parse_scores_db_bytes(bytes: &[u8]) -> Result<StableScoresDatabase, OsuDbError> {
    let mut cursor = bytes;

    let version = cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;
    let number_of_beatmaps = cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;

    if number_of_beatmaps < 0 {
        return Err(OsuDbError::MalformedBinary(format!(
            "Negative beatmap count: {number_of_beatmaps}"
        )));
    }

    let mut scores_by_beatmap = HashMap::with_capacity(number_of_beatmaps as usize);

    for _ in 0..number_of_beatmaps {
        let beatmap_md5 = read_osu_string(&mut cursor)?;
        let scores_count = cursor
            .read_i32::<LittleEndian>()
            .map_err(|_| OsuDbError::UnexpectedEof)?;

        if scores_count < 0 {
            return Err(OsuDbError::MalformedBinary(format!(
                "Negative scores count for beatmap {beatmap_md5}: {scores_count}"
            )));
        }

        let mut scores = Vec::with_capacity(scores_count as usize);

        for _ in 0..scores_count {
            let play_mode = cursor.read_u8().map_err(|_| OsuDbError::UnexpectedEof)?;
            let score_version = cursor
                .read_i32::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let map_md5 = read_osu_string(&mut cursor)?;
            let player_name = read_osu_string(&mut cursor)?;
            let replay_hash = read_osu_string(&mut cursor)?;
            let c300 = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let c100 = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let c50 = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let geki = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let katu = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let miss = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let total_score = cursor
                .read_i32::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let max_combo = cursor
                .read_i16::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let perfect = cursor.read_u8().map_err(|_| OsuDbError::UnexpectedEof)? != 0;
            let mods = cursor
                .read_i32::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;
            let hp_graph = read_osu_string(&mut cursor)?;
            let date_ticks = cursor
                .read_i64::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;

            let compressed_len = cursor
                .read_i32::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?;

            // In scores.db, compressed_len is always -1 with 0 bytes following.
            // If positive, advance cursor safely without decompression.
            if compressed_len > 0 {
                let skip = compressed_len as usize;
                if cursor.len() < skip {
                    return Err(OsuDbError::UnexpectedEof);
                }
                cursor = &cursor[skip..];
            }

            let online_score_id = if version >= 20_140_721 {
                cursor
                    .read_i64::<LittleEndian>()
                    .map_err(|_| OsuDbError::UnexpectedEof)?
            } else if version >= 20_121_008 {
                i64::from(
                    cursor
                        .read_i32::<LittleEndian>()
                        .map_err(|_| OsuDbError::UnexpectedEof)?,
                )
            } else {
                0
            };

            let additional_mods = if (mods & (1 << 23)) != 0 {
                Some(
                    cursor
                        .read_f64::<LittleEndian>()
                        .map_err(|_| OsuDbError::UnexpectedEof)?,
                )
            } else {
                None
            };

            scores.push(StableScoreEntry {
                play_mode,
                version: score_version,
                beatmap_md5: map_md5,
                player_name,
                replay_hash,
                c300,
                c100,
                c50,
                geki,
                katu,
                miss,
                total_score,
                max_combo,
                perfect,
                mods,
                hp_graph,
                date_ticks,
                online_score_id,
                additional_mods,
            });
        }

        scores_by_beatmap.insert(beatmap_md5, scores);
    }

    Ok(StableScoresDatabase {
        version,
        scores_by_beatmap,
    })
}

/// Serializes a `StableScoresDatabase` into little-endian binary bytes.
///
/// **Critical Invariant**:
/// All scores are serialized with `compressed_replay_length = -1` (0xFFFFFFFF) and 0 replay payload bytes.
///
/// # Errors
/// Returns `OsuDbError` on serialization error.
#[allow(
    clippy::too_many_lines,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap
)]
pub fn serialize_scores_db(db: &StableScoresDatabase) -> Result<Vec<u8>, OsuDbError> {
    let mut buffer = Vec::new();

    buffer
        .write_i32::<LittleEndian>(db.version)
        .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
    buffer
        .write_i32::<LittleEndian>(db.scores_by_beatmap.len() as i32)
        .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;

    // Sort beatmap keys for deterministic binary generation
    let mut keys: Vec<&String> = db.scores_by_beatmap.keys().collect();
    keys.sort();

    for md5 in keys {
        if let Some(scores) = db.scores_by_beatmap.get(md5) {
            write_osu_string(&mut buffer, md5);
            buffer
                .write_i32::<LittleEndian>(scores.len() as i32)
                .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;

            for score in scores {
                buffer
                    .write_u8(score.play_mode)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i32::<LittleEndian>(score.version)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                write_osu_string(&mut buffer, &score.beatmap_md5);
                write_osu_string(&mut buffer, &score.player_name);
                write_osu_string(&mut buffer, &score.replay_hash);
                buffer
                    .write_i16::<LittleEndian>(score.c300)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.c100)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.c50)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.geki)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.katu)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.miss)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i32::<LittleEndian>(score.total_score)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i16::<LittleEndian>(score.max_combo)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_u8(u8::from(score.perfect))
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                buffer
                    .write_i32::<LittleEndian>(score.mods)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;

                write_osu_string(&mut buffer, &score.hp_graph);

                buffer
                    .write_i64::<LittleEndian>(score.date_ticks)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;

                // CRITICAL INVARIANT: ALWAYS -1 (0xFFFFFFFF) in scores.db
                buffer
                    .write_i32::<LittleEndian>(-1)
                    .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;

                if db.version >= 20_140_721 {
                    buffer
                        .write_i64::<LittleEndian>(score.online_score_id)
                        .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                } else if db.version >= 20_121_008 {
                    buffer
                        .write_i32::<LittleEndian>(score.online_score_id as i32)
                        .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                }

                if (score.mods & (1 << 23)) != 0 {
                    buffer
                        .write_f64::<LittleEndian>(score.additional_mods.unwrap_or(0.0))
                        .map_err(|e| OsuDbError::MalformedBinary(e.to_string()))?;
                }
            }
        }
    }

    Ok(buffer)
}

/// Atomically writes a `StableScoresDatabase` to disk, creating a `.bak` backup first.
///
/// # Errors
/// Returns `OsuDbError` if osu! is running, `.bak` backup fails, or writing fails.
pub fn write_stable_scores_db<P: AsRef<Path>>(
    path: P,
    db: &StableScoresDatabase,
    check_process: bool,
) -> Result<(), OsuDbError> {
    let path = path.as_ref();
    if check_process {
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    if path.exists() {
        let bak_path = path.with_extension("db.bak");
        fs::copy(path, &bak_path)?;
    }

    let bytes = serialize_scores_db(db)?;
    bb_fs::atomic_write_file(path, &bytes)?;

    Ok(())
}
