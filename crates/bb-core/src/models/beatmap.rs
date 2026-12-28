use crate::status::BeatmapStatus;
use serde::{Deserialize, Serialize};
use specta::Type;

/// osu! game modes supported by the client.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum GameMode {
    Osu,
    Taiko,
    Catch,
    Mania,
}

impl GameMode {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Osu => "osu",
            Self::Taiko => "taiko",
            Self::Catch => "catch",
            Self::Mania => "mania",
        }
    }

    #[must_use]
    pub const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::Taiko,
            2 => Self::Catch,
            3 => Self::Mania,
            _ => Self::Osu,
        }
    }

    #[must_use]
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Osu => 0,
            Self::Taiko => 1,
            Self::Catch => 2,
            Self::Mania => 3,
        }
    }
}

/// Played grade achieved on a difficulty.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub enum BeatmapGrade {
    #[serde(rename = "SS+")]
    SilverSS,
    #[serde(rename = "S+")]
    SilverS,
    #[serde(rename = "SS")]
    SS,
    #[serde(rename = "S")]
    S,
    #[serde(rename = "A")]
    A,
    #[serde(rename = "B")]
    B,
    #[serde(rename = "C")]
    C,
    #[serde(rename = "D")]
    D,
    #[serde(rename = "None")]
    None,
}

impl BeatmapGrade {
    #[must_use]
    pub const fn from_stable_byte(val: u8) -> Self {
        match val {
            0 => Self::SilverSS,
            1 => Self::SilverS,
            2 => Self::SS,
            3 => Self::S,
            4 => Self::A,
            5 => Self::B,
            6 => Self::C,
            7 => Self::D,
            _ => Self::None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SilverSS => "SS+",
            Self::SilverS => "S+",
            Self::SS => "SS",
            Self::S => "S",
            Self::A => "A",
            Self::B => "B",
            Self::C => "C",
            Self::D => "D",
            Self::None => "None",
        }
    }
}

/// Source origin of the beatmap database entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BeatmapSource {
    OsuDb,
    LazerDb,
    LocalScan,
}

impl BeatmapSource {
    #[must_use]
    pub const fn priority(self) -> u8 {
        match self {
            Self::OsuDb => 3,
            Self::LazerDb => 2,
            Self::LocalScan => 1,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OsuDb => "osu_db",
            Self::LazerDb => "lazer_db",
            Self::LocalScan => "local_scan",
        }
    }
}

/// Calculated BPM statistics for a beatmap.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BpmStats {
    pub main_bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
}

/// Full record representing a beatmapset in the SQLite database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapSetRecord {
    pub id: i64,
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub source: String,
    pub tags: String,
    pub status: BeatmapStatus,
    pub bpm: f64,
    pub folder_name: String,
    pub audio_filename: String,
    pub background_file: String,
    pub preview_time: i64,
    pub has_video: bool,
    pub has_storyboard: bool,
    pub last_updated: String,
    pub added_at: i64,
    pub data_source: BeatmapSource,
    pub lazer_uuid: Option<String>,
    pub search_text: String,
    #[serde(default)]
    pub disk_size_bytes: Option<u64>,
}

/// Full record representing a single beatmap difficulty in the SQLite database.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapRecord {
    pub md5: String,
    pub id: i64,
    pub beatmapset_id: i64,
    pub version: String,
    pub mode: GameMode,
    pub stars: f64,
    pub ar: f64,
    pub cs: f64,
    pub hp: f64,
    pub od: f64,
    pub bpm: f64,
    pub min_bpm: f64,
    pub max_bpm: f64,
    pub total_length: i64,
    pub hit_length: i64,
    pub total_duration_ms: Option<i64>,
    pub playable_duration_ms: Option<i64>,
    pub drain_duration_ms: Option<i64>,
    pub circles: i32,
    pub sliders: i32,
    pub spinners: i32,
    pub max_combo: Option<i32>,
    pub osu_filename: String,
    pub status: BeatmapStatus,
    pub played: bool,
    pub last_played: i64,
    pub highest_grade: Option<String>,
    pub data_source: BeatmapSource,
    #[serde(default)]
    pub is_locally_modified: bool,
}

/// Lightweight summary of a difficulty for display in the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapSummary {
    pub md5: String,
    pub id: i64,
    pub version: String,
    pub mode: GameMode,
    pub stars: f64,
    pub ar: f64,
    pub cs: f64,
    pub hp: f64,
    pub od: f64,
    pub bpm: f64,
    pub total_length: i64,
    pub hit_length: i64,
    pub status: BeatmapStatus,
    pub played: bool,
    pub highest_grade: Option<String>,
}

/// Lightweight summary of a beatmapset for the paginated list view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BeatmapSetSummary {
    pub id: i64,
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub status: BeatmapStatus,
    pub bpm: f64,
    pub folder_name: String,
    pub audio_filename: String,
    pub background_file: String,
    pub preview_time: i64,
    pub has_video: bool,
    pub has_storyboard: bool,
    pub added_at: i64,
    pub data_source: BeatmapSource,
    pub lazer_uuid: Option<String>,
    pub beatmaps: Vec<BeatmapSummary>,
}

/// Summary returned after synchronizing local database with osu!stable or osu!lazer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SyncSummary {
    pub sets_inserted: usize,
    pub sets_updated: usize,
    pub beatmaps_inserted: usize,
    pub beatmaps_updated: usize,
    pub collections_synced: usize,
}
