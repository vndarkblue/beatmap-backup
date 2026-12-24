use crate::error::OsuDbError;
use crate::osz_metadata::{compute_osu_md5, parse_osu_content, OsuFileMetadata};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Individual difficulty discovered in a local `Songs/` folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedBeatmap {
    pub md5: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub metadata: OsuFileMetadata,
}

/// Discovered beatmap folder in osu! `Songs/` directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScannedBeatmapSet {
    pub folder_name: String,
    pub folder_path: PathBuf,
    pub set_id: i32,
    pub beatmaps: Vec<ScannedBeatmap>,
}

/// Recursively scans an osu! `Songs/` directory for beatmapset folders and `.osu` files.
///
/// # Errors
/// Returns `OsuDbError::Io` on read directory failure.
pub fn scan_songs_dir<P: AsRef<Path>>(songs_dir: P) -> Result<Vec<ScannedBeatmapSet>, OsuDbError> {
    let p = songs_dir.as_ref();
    if !p.is_dir() {
        return Ok(Vec::new());
    }

    let mut sets = Vec::new();

    let entries = fs::read_dir(p)?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(set) = scan_folder(&path)? {
                sets.push(set);
            }
        }
    }

    Ok(sets)
}

pub(crate) fn scan_folder(folder_path: &Path) -> Result<Option<ScannedBeatmapSet>, OsuDbError> {
    let folder_name = folder_path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().to_string());

    let mut beatmaps = Vec::new();
    let mut detected_set_id: i32 = -1;

    let entries = fs::read_dir(folder_path)?;
    for entry in entries.flatten() {
        let file_path = entry.path();
        if file_path.is_file() {
            let is_osu = file_path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("osu"));

            if is_osu {
                let filename = file_path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().to_string());

                if let Ok(bytes) = fs::read(&file_path) {
                    let md5 = compute_osu_md5(&bytes);
                    let content = String::from_utf8_lossy(&bytes);
                    if let Ok(metadata) = parse_osu_content(&content) {
                        if detected_set_id <= 0 && metadata.beatmapset_id > 0 {
                            detected_set_id = metadata.beatmapset_id;
                        }
                        beatmaps.push(ScannedBeatmap {
                            md5,
                            filename,
                            file_path,
                            metadata,
                        });
                    }
                }
            }
        }
    }

    if beatmaps.is_empty() {
        return Ok(None);
    }

    if detected_set_id <= 0 {
        // Try extracting leading digits from folder name (e.g., "2153425 Artist - Title")
        if let Some(first_word) = folder_name.split_whitespace().next() {
            if let Ok(id) = first_word.parse::<i32>() {
                detected_set_id = id;
            }
        }
    }

    Ok(Some(ScannedBeatmapSet {
        folder_name,
        folder_path: folder_path.to_path_buf(),
        set_id: detected_set_id,
        beatmaps,
    }))
}
