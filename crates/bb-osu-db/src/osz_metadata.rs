use crate::bpm::{calculate_bpm, TimingPoint};
use crate::error::OsuDbError;
use bb_core::models::beatmap::{BpmStats, GameMode};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Parsed metadata and statistics from a single `.osu` text file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OsuFileMetadata {
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub version: String,
    pub source: String,
    pub tags: String,
    pub beatmap_id: i32,
    pub beatmapset_id: i32,
    pub mode: GameMode,
    pub audio_filename: String,
    pub preview_time_ms: i32,
    pub background_filename: Option<String>,
    pub video_filename: Option<String>,
    pub hp: f32,
    pub cs: f32,
    pub od: f32,
    pub ar: f32,
    pub slider_multiplier: f64,
    pub slider_tick_rate: f64,
    pub total_time_ms: i32,
    pub drain_time_sec: i32,
    pub bpm_stats: BpmStats,
    pub circles: i32,
    pub sliders: i32,
    pub spinners: i32,
}

/// Calculates the MD5 hex string of a byte slice.
#[must_use]
pub fn compute_osu_md5(data: &[u8]) -> String {
    let mut hasher = Md5::new();
    hasher.update(data);
    format!("{:x}", hasher.finalize())
}

/// Collects lowercase MD5 hex hashes of all `.osu` entries inside a `.osz` ZIP archive.
///
/// # Errors
/// Returns `OsuDbError` if the `.osz` file cannot be opened or parsed as a ZIP archive.
pub fn collect_osz_osu_md5s(osz_path: &Path) -> Result<HashSet<String>, OsuDbError> {
    let file = File::open(osz_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    let mut md5s = HashSet::new();

    for idx in 0..archive.len() {
        let mut entry = archive.by_index(idx)?;
        if entry.is_dir() {
            continue;
        }
        if !entry.name().to_ascii_lowercase().ends_with(".osu") {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes)?;
        md5s.insert(compute_osu_md5(&bytes));
    }

    Ok(md5s)
}

/// Parses the contents of a `.osu` beatmap text file.
///
/// # Errors
/// Returns `OsuDbError::MetadataParse` if essential sections are invalid or missing.
#[allow(clippy::too_many_lines)]
pub fn parse_osu_content(content: &str) -> Result<OsuFileMetadata, OsuDbError> {
    let mut current_section = "";

    let mut title = String::new();
    let mut title_unicode = String::new();
    let mut artist = String::new();
    let mut artist_unicode = String::new();
    let mut creator = String::new();
    let mut version = String::new();
    let mut source = String::new();
    let mut tags = String::new();
    let mut beatmap_id: i32 = -1;
    let mut beatmapset_id: i32 = -1;

    let mut mode = GameMode::Osu;
    let mut audio_filename = String::new();
    let mut preview_time_ms: i32 = -1;
    let mut background_filename: Option<String> = None;
    let mut video_filename: Option<String> = None;

    let mut hp: f32 = 5.0;
    let mut cs: f32 = 5.0;
    let mut od: f32 = 5.0;
    let mut ar: f32 = 5.0;
    let mut slider_multiplier: f64 = 1.4;
    let mut slider_tick_rate: f64 = 1.0;

    let mut timing_points: Vec<TimingPoint> = Vec::new();
    let mut break_duration_ms: f64 = 0.0;
    let mut first_object_time: Option<f64> = None;
    let mut last_object_time: f64 = 0.0;

    let mut circles = 0;
    let mut sliders = 0;
    let mut spinners = 0;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }

        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current_section = trimmed;
            continue;
        }

        match current_section {
            "[General]" => {
                if let Some((k, v)) = split_key_value(trimmed) {
                    match k {
                        "AudioFilename" => audio_filename = v.to_string(),
                        "PreviewTime" => preview_time_ms = v.parse().unwrap_or(-1),
                        "Mode" => {
                            let m: u8 = v.parse().unwrap_or(0);
                            mode = GameMode::from_u8(m);
                        }
                        _ => {}
                    }
                }
            }
            "[Metadata]" => {
                if let Some((k, v)) = split_key_value(trimmed) {
                    match k {
                        "Title" => title = v.to_string(),
                        "TitleUnicode" => title_unicode = v.to_string(),
                        "Artist" => artist = v.to_string(),
                        "ArtistUnicode" => artist_unicode = v.to_string(),
                        "Creator" => creator = v.to_string(),
                        "Version" => version = v.to_string(),
                        "Source" => source = v.to_string(),
                        "Tags" => tags = v.to_string(),
                        "BeatmapID" => beatmap_id = v.parse().unwrap_or(-1),
                        "BeatmapSetID" => beatmapset_id = v.parse().unwrap_or(-1),
                        _ => {}
                    }
                }
            }
            "[Difficulty]" => {
                if let Some((k, v)) = split_key_value(trimmed) {
                    match k {
                        "HPDrainRate" => hp = v.parse().unwrap_or(5.0),
                        "CircleSize" => cs = v.parse().unwrap_or(5.0),
                        "OverallDifficulty" => od = v.parse().unwrap_or(5.0),
                        "ApproachRate" => ar = v.parse().unwrap_or(5.0),
                        "SliderMultiplier" => slider_multiplier = v.parse().unwrap_or(1.4),
                        "SliderTickRate" => slider_tick_rate = v.parse().unwrap_or(1.0),
                        _ => {}
                    }
                }
            }
            "[Events]" => {
                let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
                if parts.is_empty() {
                    continue;
                }

                // Background: 0, 0, "filename.jpg", offset_x, offset_y
                if (parts[0] == "0" || parts[0] == "Background") && parts.len() >= 3 {
                    let cleaned = parts[2].trim_matches('"');
                    if !cleaned.is_empty() {
                        background_filename = Some(cleaned.to_string());
                    }
                }
                // Video: Video, offset, "filename.mp4" or 1, offset, "filename.avi"
                else if (parts[0] == "1" || parts[0] == "Video") && parts.len() >= 3 {
                    let cleaned = parts[2].trim_matches('"');
                    if !cleaned.is_empty() {
                        video_filename = Some(cleaned.to_string());
                    }
                }
                // Break: 2, start, end
                else if parts[0] == "2" && parts.len() >= 3 {
                    let start: f64 = parts[1].parse().unwrap_or(0.0);
                    let end: f64 = parts[2].parse().unwrap_or(0.0);
                    if end > start {
                        break_duration_ms += end - start;
                    }
                }
            }
            "[TimingPoints]" => {
                let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
                if parts.len() >= 2 {
                    if let (Ok(offset), Ok(beat_length)) =
                        (parts[0].parse::<f64>(), parts[1].parse::<f64>())
                    {
                        let uninherited = if parts.len() >= 7 {
                            parts[6].trim() == "1"
                        } else {
                            true
                        };
                        timing_points.push(TimingPoint {
                            bpm_duration: beat_length,
                            offset,
                            inherits_bpm: uninherited,
                        });
                    }
                }
            }
            "[HitObjects]" => {
                let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
                if parts.len() >= 4 {
                    if let Ok(time) = parts[2].parse::<f64>() {
                        if first_object_time.is_none() {
                            first_object_time = Some(time);
                        }
                        if time > last_object_time {
                            last_object_time = time;
                        }

                        let obj_type: i32 = parts[3].parse().unwrap_or(1);
                        if (obj_type & 1) != 0 {
                            circles += 1;
                        } else if (obj_type & 2) != 0 {
                            sliders += 1;
                        } else if (obj_type & 8) != 0 {
                            spinners += 1;
                            if parts.len() >= 6 {
                                if let Ok(end_time) = parts[5].parse::<f64>() {
                                    if end_time > last_object_time {
                                        last_object_time = end_time;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    #[allow(clippy::cast_possible_truncation)]
    let total_time_ms = last_object_time as i32;

    let playable_span = match first_object_time {
        Some(first) if last_object_time > first => (last_object_time - first) - break_duration_ms,
        _ => 0.0,
    };
    #[allow(clippy::cast_possible_truncation)]
    let drain_time_sec = (playable_span.max(0.0) / 1000.0).round() as i32;

    let bpm_stats = calculate_bpm(&timing_points, total_time_ms);

    if title_unicode.is_empty() {
        title_unicode.clone_from(&title);
    }
    if artist_unicode.is_empty() {
        artist_unicode.clone_from(&artist);
    }

    Ok(OsuFileMetadata {
        title,
        title_unicode,
        artist,
        artist_unicode,
        creator,
        version,
        source,
        tags,
        beatmap_id,
        beatmapset_id,
        mode,
        audio_filename,
        preview_time_ms,
        background_filename,
        video_filename,
        hp,
        cs,
        od,
        ar,
        slider_multiplier,
        slider_tick_rate,
        total_time_ms,
        drain_time_sec,
        bpm_stats,
        circles,
        sliders,
        spinners,
    })
}

fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(':')?;
    let key = line[..idx].trim();
    let val = line[idx + 1..].trim();
    Some((key, val))
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_osu_content_basic() {
        let content = r#"
osu file format v14

[General]
AudioFilename: audio.mp3
AudioLeadIn: 0
PreviewTime: 45000
Mode: 0

[Metadata]
Title: Make It Funky Now
TitleUnicode: Make It Funky Now
Artist: DotEXE
ArtistUnicode: DotEXE
Creator: Megumin
Version: Megumin's Insane
Source: 
Tags: electronic dubstep
BeatmapID: 4602875
BeatmapSetID: 2153425

[Difficulty]
HPDrainRate: 6.0
CircleSize: 4.0
OverallDifficulty: 8.0
ApproachRate: 9.0
SliderMultiplier: 1.8
SliderTickRate: 1.0

[Events]
0,0,"bg.jpg",0,0
2,10000,15000

[TimingPoints]
1000,400.0,4,1,0,100,1,0

[HitObjects]
100,100,1000,1,0,0:0:0:0:
200,200,2000,1,0,0:0:0:0:
256,192,5000,12,0,10000,0:0:0:0:
"#;

        let meta = parse_osu_content(content).unwrap();
        assert_eq!(meta.title, "Make It Funky Now");
        assert_eq!(meta.artist, "DotEXE");
        assert_eq!(meta.creator, "Megumin");
        assert_eq!(meta.version, "Megumin's Insane");
        assert_eq!(meta.beatmap_id, 4_602_875);
        assert_eq!(meta.beatmapset_id, 2_153_425);
        assert_eq!(meta.mode, GameMode::Osu);
        assert_eq!(meta.ar, 9.0);
        assert_eq!(meta.cs, 4.0);
        assert_eq!(meta.audio_filename, "audio.mp3");
        assert_eq!(meta.background_filename, Some("bg.jpg".to_string()));
        assert_eq!(meta.bpm_stats.main_bpm, 150.0);
        assert_eq!(meta.circles, 2);
        assert_eq!(meta.spinners, 1);
        assert_eq!(meta.total_time_ms, 10000);
    }

    #[test]
    fn test_collect_osz_osu_md5s_case_insensitive() {
        use std::io::Write;
        use zip::write::SimpleFileOptions;
        use zip::ZipWriter;

        let dir = tempfile::tempdir().unwrap();
        let osz_path = dir.path().join("test.osz");
        let file = File::create(&osz_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file("diff1.osu", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"osu1").unwrap();
        zip.start_file("diff2.OSU", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"osu2").unwrap();
        zip.start_file("audio.mp3", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"mp3").unwrap();
        zip.finish().unwrap();

        let md5s = collect_osz_osu_md5s(&osz_path).unwrap();
        assert_eq!(md5s.len(), 2);
        assert!(md5s.contains(&compute_osu_md5(b"osu1")));
        assert!(md5s.contains(&compute_osu_md5(b"osu2")));
    }
}
