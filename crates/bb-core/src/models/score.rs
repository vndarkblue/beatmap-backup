use crate::models::backup::ClientSourceType;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Local score representation extracted from scores.db or client.realm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ScoreRecord {
    pub id: String,          // Stable replay_hash / composite key or Lazer UUID
    pub beatmap_md5: String, // 32-char lowercase hex hash
    pub beatmap_online_id: i32,
    pub beatmap_set_id: i32,
    #[serde(default)]
    pub beatmap_set_uuid: Option<String>,
    pub ruleset_id: u8,
    pub player_name: String,
    pub total_score: i64,
    pub max_combo: i32,
    pub accuracy: f64,
    pub rank: String,              // "XH", "X", "SH", "S", "A", "B", "C", "D", "F"
    pub date: String,              // ISO-8601 UTC string
    pub date_ticks: i64,           // Windows .NET ticks (100ns intervals)
    pub mods: i32,                 // Bitmask
    pub mods_json: Option<String>, // Serialized Lazer mods JSON
    pub replay_hash: String,       // Replay MD5 hex
    pub has_replay_file: bool,
    pub replay_file_path: Option<String>,
    pub is_lazer_score: bool,
    pub source: ClientSourceType,
    #[serde(default)]
    pub c300: i16,
    #[serde(default)]
    pub c100: i16,
    #[serde(default)]
    pub c50: i16,
    #[serde(default)]
    pub geki: i16,
    #[serde(default)]
    pub katu: i16,
    #[serde(default)]
    pub miss: i16,
    #[serde(default)]
    pub perfect: bool,
    #[serde(default)]
    pub online_score_id: i64,
    #[serde(default)]
    pub additional_mods: Option<f64>,
    #[serde(default)]
    pub score_version: Option<i32>,
    #[serde(default)]
    pub hp_graph: Option<String>,
}

/// Lightweight replay file header parsed in <1ms without full LZMA decoding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReplayHeader {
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
    pub compressed_len: i32,
    pub online_score_id: i64,
}
