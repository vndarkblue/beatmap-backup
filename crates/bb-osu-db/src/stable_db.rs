use crate::binary_reader::{
    read_bool, read_conditional_value, read_f32, read_f64, read_i16, read_i32, read_i64,
    read_osu_string, read_u8,
};
use crate::bpm::{calculate_bpm, TimingPoint};
use crate::error::OsuDbError;
use bb_core::models::beatmap::BpmStats;
use bb_core::status::{stable_status_label, status_from_stable_byte, BeatmapStatus};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Fully parsed record of a beatmap in `osu!.db`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StableBeatmap {
    pub artist_roman: String,
    pub artist_unicode: String,
    pub title_roman: String,
    pub title_unicode: String,
    pub creator: String,
    pub diff_name: String,
    pub audio_file_name: String,
    pub md5: String,
    pub osu_file_name: String,
    pub submission_status: u8,
    pub canonical_status: BeatmapStatus,
    #[serde(skip)]
    pub status_label: &'static str,
    pub circles: i16,
    pub sliders: i16,
    pub spinners: i16,
    pub last_edit_time: i64,
    pub ar: f32,
    pub cs: f32,
    pub hp: f32,
    pub od: f32,
    pub slider_velocity: f64,
    pub stars_by_mode: [HashMap<i32, f64>; 4],
    pub star_rating: f64,
    pub drain_time_sec: i32,
    pub total_time_ms: i32,
    pub preview_time_ms: i32,
    pub timing_points: Vec<TimingPoint>,
    pub bpm_stats: BpmStats,
    pub map_id: i32,
    pub mapset_id: i32,
    pub thread_id: i32,
    pub osu_grade: u8,
    pub taiko_grade: u8,
    pub catch_grade: u8,
    pub mania_grade: u8,
    pub local_offset: i16,
    pub stack_leniency: f32,
    pub play_mode: u8,
    pub source: String,
    pub tags: String,
    pub online_offset: i16,
    pub title_font: String,
    pub unplayed: bool,
    pub last_played: i64,
    pub is_osz2: bool,
    pub folder_name: String,
    pub last_checked_repo: i64,
    pub ignore_hit_sounds: bool,
    pub ignore_skin: bool,
    pub disable_storyboard: bool,
    pub disable_video: bool,
    pub visual_override: bool,
    pub last_modification_time: i32,
    pub mania_scroll_speed: u8,
}

/// Fully parsed contents of `osu!.db`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StableDatabase {
    pub version: i32,
    pub folder_count: i32,
    pub account_unlocked: bool,
    pub unlock_date: i64,
    pub username: String,
    pub beatmaps: Vec<StableBeatmap>,
    pub permissions: i32,
}

/// Header information extracted from `osu!.db` without parsing individual beatmaps.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct StableDbHeader {
    pub version: i32,
    pub folder_count: i32,
    pub account_unlocked: bool,
    pub unlock_date: i64,
    pub username: String,
    pub num_beatmaps: i32,
}

/// Reads only the header of an `osu!.db` binary file.
///
/// If `check_process` is true, asserts that osu! is not running before opening the file.
///
/// # Errors
/// Returns `OsuDbError::OsuProcessRunning` if osu! is running, or `OsuDbError` on I/O or malformed binary.
pub fn read_stable_db_header<P: AsRef<Path>>(
    path: P,
    check_process: bool,
) -> Result<StableDbHeader, OsuDbError> {
    let p = path.as_ref();
    if check_process {
        let parent = p.parent().filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    let mut file = File::open(p)?;
    let mut buf = vec![0u8; 1024];
    let n = file.read(&mut buf)?;
    let mut cursor = &buf[..n];

    let version = read_i32(&mut cursor)?;
    if version < 20_140_609 {
        return Err(OsuDbError::UnsupportedVersion(version));
    }

    let folder_count = read_i32(&mut cursor)?;
    let account_unlocked = read_bool(&mut cursor)?;
    let unlock_date = read_i64(&mut cursor)?;
    let username = read_osu_string(&mut cursor)?;
    let num_beatmaps = read_i32(&mut cursor)?;

    Ok(StableDbHeader {
        version,
        folder_count,
        account_unlocked,
        unlock_date,
        username,
        num_beatmaps,
    })
}

/// Reads and parses an `osu!.db` binary file.
///
/// If `check_process` is true, asserts that osu! is not running before opening the file.
///
/// # Errors
/// Returns `OsuDbError::OsuProcessRunning` if osu! is running, or `OsuDbError` on I/O or malformed binary.
#[allow(clippy::too_many_lines)]
pub fn read_stable_db<P: AsRef<Path>>(
    path: P,
    check_process: bool,
) -> Result<StableDatabase, OsuDbError> {
    let p = path.as_ref();
    if check_process {
        let parent = p.parent().filter(|parent| !parent.as_os_str().is_empty());
        bb_fs::ensure_osu_client_not_running(
            bb_core::models::backup::ClientSourceType::Stable,
            parent,
            None,
        )?;
    }

    let mut file = File::open(p)?;
    let mut data = Vec::new();
    file.read_to_end(&mut data)?;

    let mut cursor = data.as_slice();

    let version = read_i32(&mut cursor)?;
    if version < 20_140_609 {
        return Err(OsuDbError::UnsupportedVersion(version));
    }

    let folder_count = read_i32(&mut cursor)?;
    let account_unlocked = read_bool(&mut cursor)?;
    let unlock_date = read_i64(&mut cursor)?;
    let username = read_osu_string(&mut cursor)?;
    let num_beatmaps = read_i32(&mut cursor)?;

    let count = usize::try_from(num_beatmaps.max(0))
        .map_err(|_| OsuDbError::MalformedBinary("Negative beatmap count".to_string()))?;
    let mut beatmaps = Vec::with_capacity(count);

    for _ in 0..count {
        if version < 20_191_106 {
            let _entry_size = read_i32(&mut cursor)?;
        }

        let artist_roman = read_osu_string(&mut cursor)?;
        let artist_unicode = read_osu_string(&mut cursor)?;
        let title_roman = read_osu_string(&mut cursor)?;
        let title_unicode = read_osu_string(&mut cursor)?;
        let creator = read_osu_string(&mut cursor)?;
        let diff_name = read_osu_string(&mut cursor)?;
        let audio_file_name = read_osu_string(&mut cursor)?;
        let md5 = read_osu_string(&mut cursor)?.trim().to_ascii_lowercase();
        let osu_file_name = read_osu_string(&mut cursor)?;
        let submission_status = read_u8(&mut cursor)?;
        let circles = read_i16(&mut cursor)?;
        let sliders = read_i16(&mut cursor)?;
        let spinners = read_i16(&mut cursor)?;
        let last_edit_time = read_i64(&mut cursor)?;

        let ar = read_f32(&mut cursor)?;
        let cs = read_f32(&mut cursor)?;
        let hp = read_f32(&mut cursor)?;
        let od = read_f32(&mut cursor)?;
        let slider_velocity = read_f64(&mut cursor)?;

        let mut stars_by_mode: [HashMap<i32, f64>; 4] = [
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        ];

        for mode_stars in &mut stars_by_mode {
            let combo_count = read_i32(&mut cursor)?;
            if combo_count > 0 {
                let n = usize::try_from(combo_count).map_err(|_| {
                    OsuDbError::MalformedBinary("Negative star rating count".to_string())
                })?;
                for _ in 0..n {
                    let mod_val = read_conditional_value(&mut cursor)?.as_i32().unwrap_or(0);
                    let star_val = read_conditional_value(&mut cursor)?.as_f64().unwrap_or(0.0);
                    mode_stars.insert(mod_val, star_val);
                }
            }
        }

        let drain_time_sec = read_i32(&mut cursor)?;
        let total_time_ms = read_i32(&mut cursor)?;
        let preview_time_ms = read_i32(&mut cursor)?;

        let tp_count = read_i32(&mut cursor)?;
        let mut timing_points = Vec::new();
        if tp_count > 0 {
            let n = usize::try_from(tp_count).map_err(|_| {
                OsuDbError::MalformedBinary("Negative timing point count".to_string())
            })?;
            timing_points.reserve(n);
            for _ in 0..n {
                let bpm_duration = read_f64(&mut cursor)?;
                let offset = read_f64(&mut cursor)?;
                let inherits_bpm = read_bool(&mut cursor)?;
                timing_points.push(TimingPoint {
                    bpm_duration,
                    offset,
                    inherits_bpm,
                });
            }
        }

        let map_id = read_i32(&mut cursor)?;
        let mapset_id = read_i32(&mut cursor)?;
        let thread_id = read_i32(&mut cursor)?;

        let osu_grade = read_u8(&mut cursor)?;
        let taiko_grade = read_u8(&mut cursor)?;
        let catch_grade = read_u8(&mut cursor)?;
        let mania_grade = read_u8(&mut cursor)?;

        let local_offset = read_i16(&mut cursor)?;
        let stack_leniency = read_f32(&mut cursor)?;
        let play_mode = read_u8(&mut cursor)?;
        let source = read_osu_string(&mut cursor)?;
        let tags = read_osu_string(&mut cursor)?;
        let online_offset = read_i16(&mut cursor)?;
        let title_font = read_osu_string(&mut cursor)?;
        let unplayed = read_bool(&mut cursor)?;
        let last_played = read_i64(&mut cursor)?;
        let is_osz2 = read_bool(&mut cursor)?;
        let folder_name = read_osu_string(&mut cursor)?;
        let last_checked_repo = read_i64(&mut cursor)?;

        let ignore_hit_sounds = read_bool(&mut cursor)?;
        let ignore_skin = read_bool(&mut cursor)?;
        let disable_storyboard = read_bool(&mut cursor)?;
        let disable_video = read_bool(&mut cursor)?;
        let visual_override = read_bool(&mut cursor)?;
        let last_modification_time = read_i32(&mut cursor)?;
        let mania_scroll_speed = read_u8(&mut cursor)?;

        let bpm_stats = calculate_bpm(&timing_points, total_time_ms);
        let star_rating = stars_by_mode
            .get(usize::from(play_mode.min(3)))
            .and_then(|dict| dict.get(&0).copied())
            .unwrap_or(0.0);

        let canonical_status = status_from_stable_byte(submission_status);
        let status_label = stable_status_label(submission_status);

        beatmaps.push(StableBeatmap {
            artist_roman,
            artist_unicode,
            title_roman,
            title_unicode,
            creator,
            diff_name,
            audio_file_name,
            md5,
            osu_file_name,
            submission_status,
            canonical_status,
            status_label,
            circles,
            sliders,
            spinners,
            last_edit_time,
            ar,
            cs,
            hp,
            od,
            slider_velocity,
            stars_by_mode,
            star_rating,
            drain_time_sec,
            total_time_ms,
            preview_time_ms,
            timing_points,
            bpm_stats,
            map_id,
            mapset_id,
            thread_id,
            osu_grade,
            taiko_grade,
            catch_grade,
            mania_grade,
            local_offset,
            stack_leniency,
            play_mode,
            source,
            tags,
            online_offset,
            title_font,
            unplayed,
            last_played,
            is_osz2,
            folder_name,
            last_checked_repo,
            ignore_hit_sounds,
            ignore_skin,
            disable_storyboard,
            disable_video,
            visual_override,
            last_modification_time,
            mania_scroll_speed,
        });
    }

    let permissions = if cursor.is_empty() {
        0
    } else {
        read_i32(&mut cursor)?
    };

    Ok(StableDatabase {
        version,
        folder_count,
        account_unlocked,
        unlock_date,
        username,
        beatmaps,
        permissions,
    })
}
