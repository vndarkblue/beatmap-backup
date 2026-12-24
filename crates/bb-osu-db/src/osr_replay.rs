use crate::binary_reader::read_osu_string;
use crate::error::OsuDbError;
use bb_core::models::score::ReplayHeader;
use byteorder::{LittleEndian, ReadBytesExt};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

/// High-level replay structure containing metadata, compressed frame bytes,
/// and optional osu!lazer extension data.
#[derive(Debug, Clone, PartialEq)]
pub struct Replay {
    pub header: ReplayHeader,
    pub raw_replay_data: Vec<u8>,
    pub solo_score_info: Option<SoloScoreInfo>,
    pub additional_mods: Option<f64>,
}

/// osu!lazer modern replay extension (`LegacyReplaySoloScoreInfo`) deserialized from LZMA JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SoloScoreInfo {
    #[serde(default)]
    pub online_id: Option<i64>,
    #[serde(default)]
    pub mods: Option<serde_json::Value>,
    #[serde(default)]
    pub statistics: Option<HashMap<String, i32>>,
    #[serde(default)]
    pub maximum_statistics: Option<HashMap<String, i32>>,
    #[serde(default)]
    pub rank: Option<String>,
    #[serde(default)]
    pub user_id: Option<i64>,
    #[serde(default)]
    pub total_score_without_mods: Option<i64>,
    #[serde(default)]
    pub client_version: Option<String>,
}

/// Enforces an upper bound on decompressed bytes written to prevent memory exhaustion / decompression bombs.
struct BoundedWriter<'a, W> {
    inner: &'a mut W,
    limit: usize,
    written: usize,
}

impl<W: Write> Write for BoundedWriter<'_, W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.written >= self.limit {
            return Err(std::io::Error::other(
                "Decompression output size exceeded limit",
            ));
        }
        let available = self.limit - self.written;
        let to_write = buf.len().min(available);
        let n = self.inner.write(&buf[..to_write])?;
        self.written += n;
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}

/// High-performance replay header parser.
///
/// Skips LZMA frame decompression to parse replay metadata in <1ms.
///
/// # Errors
/// Returns `OsuDbError` if the binary stream is truncated or malformed.
#[allow(clippy::cast_sign_loss)]
pub fn read_osr_header(cursor: &mut &[u8]) -> Result<ReplayHeader, OsuDbError> {
    let play_mode = cursor.read_u8().map_err(|_| OsuDbError::UnexpectedEof)?;
    let version = cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;
    let beatmap_md5 = read_osu_string(cursor)?;
    let player_name = read_osu_string(cursor)?;
    let replay_hash = read_osu_string(cursor)?;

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
    let hp_graph = read_osu_string(cursor)?;
    let date_ticks = cursor
        .read_i64::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;

    let compressed_len = cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;

    if compressed_len < 0 {
        return Err(OsuDbError::MalformedBinary(format!(
            "Negative compressed replay length: {compressed_len}"
        )));
    }

    let skip = compressed_len as usize;
    if cursor.len() < skip {
        return Err(OsuDbError::UnexpectedEof);
    }
    *cursor = &(*cursor)[skip..];

    let online_score_id = if version >= 20_140_721 {
        if cursor.len() >= 8 {
            cursor
                .read_i64::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?
        } else {
            0
        }
    } else if version >= 20_121_008 {
        if cursor.len() >= 4 {
            i64::from(
                cursor
                    .read_i32::<LittleEndian>()
                    .map_err(|_| OsuDbError::UnexpectedEof)?,
            )
        } else {
            0
        }
    } else {
        0
    };

    Ok(ReplayHeader {
        play_mode,
        version,
        beatmap_md5,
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
        compressed_len,
        online_score_id,
    })
}

/// Reads an entire `.osr` replay file, supporting both legacy scores and osu!lazer extensions.
///
/// # Errors
/// Returns `OsuDbError` if parsing or decompressing the Lazer extension fails.
#[allow(clippy::too_many_lines, clippy::cast_sign_loss)]
pub fn read_osr_replay(bytes: &[u8]) -> Result<Replay, OsuDbError> {
    let mut cursor = bytes;

    let play_mode = cursor.read_u8().map_err(|_| OsuDbError::UnexpectedEof)?;
    let version = cursor
        .read_i32::<LittleEndian>()
        .map_err(|_| OsuDbError::UnexpectedEof)?;
    let beatmap_md5 = read_osu_string(&mut cursor)?;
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

    if compressed_len < 0 {
        return Err(OsuDbError::MalformedBinary(format!(
            "Negative compressed replay length: {compressed_len}"
        )));
    }

    let skip = compressed_len as usize;
    if cursor.len() < skip {
        return Err(OsuDbError::UnexpectedEof);
    }

    let raw_replay_data = cursor[..skip].to_vec();
    cursor = &cursor[skip..];

    let online_score_id = if version >= 20_140_721 {
        if cursor.len() >= 8 {
            cursor
                .read_i64::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?
        } else {
            0
        }
    } else if version >= 20_121_008 {
        if cursor.len() >= 4 {
            i64::from(
                cursor
                    .read_i32::<LittleEndian>()
                    .map_err(|_| OsuDbError::UnexpectedEof)?,
            )
        } else {
            0
        }
    } else {
        0
    };

    let additional_mods = if (mods & (1 << 23)) != 0 && cursor.len() >= 8 {
        Some(
            cursor
                .read_f64::<LittleEndian>()
                .map_err(|_| OsuDbError::UnexpectedEof)?,
        )
    } else {
        None
    };

    let mut solo_score_info = None;

    // Check for osu!lazer extension block (version >= 30000001)
    if version >= 30_000_001 && cursor.len() >= 4 {
        let score_info_len = cursor
            .read_i32::<LittleEndian>()
            .map_err(|_| OsuDbError::UnexpectedEof)?;

        if score_info_len > 0 {
            let s_len = score_info_len as usize;
            if cursor.len() >= s_len {
                let compressed_info = &cursor[..s_len];
                let mut decompressed_bytes = Vec::new();
                let mut bounded_writer = BoundedWriter {
                    inner: &mut decompressed_bytes,
                    limit: 2 * 1024 * 1024,
                    written: 0,
                };
                let reader = compressed_info;
                let mut reader = std::io::Read::take(reader, 2 * 1024 * 1024);
                if lzma_rs::lzma_decompress(&mut reader, &mut bounded_writer).is_ok() {
                    if let Ok(info) = serde_json::from_slice::<SoloScoreInfo>(&decompressed_bytes) {
                        solo_score_info = Some(info);
                    }
                }
            }
        }
    }

    let header = ReplayHeader {
        play_mode,
        version,
        beatmap_md5,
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
        compressed_len,
        online_score_id,
    };

    Ok(Replay {
        header,
        raw_replay_data,
        solo_score_info,
        additional_mods,
    })
}

/// Helper to read and parse the header of a `.osr` file from disk.
///
/// # Errors
/// Returns `OsuDbError` if reading from disk or parsing fails.
pub fn parse_osr_file<P: AsRef<Path>>(path: P) -> Result<ReplayHeader, OsuDbError> {
    let bytes = fs::read(path)?;
    let mut cursor = &bytes[..];
    read_osr_header(&mut cursor)
}
