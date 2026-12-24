use crate::error::OsuDbError;
use crate::lazer_realm::LazerBeatmapSet;
use bb_fs::path_guards::sanitize_archive_filename;
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use zip::write::{SimpleFileOptions, ZipWriter};

/// Sanitizes an internal ZIP entry path to defend against Zip-Slip vulnerabilities.
///
/// Disallows path traversal sequences (`..`), leading slashes, and Windows drive/colon identifiers.
///
/// # Errors
/// Returns `OsuDbError::ZipSlipAttempt` if traversal patterns are detected.
pub fn sanitize_zip_entry_name(name: &str) -> Result<String, OsuDbError> {
    let normalized = name.replace('\\', "/");
    let trimmed = normalized.trim_start_matches('/');

    if trimmed.contains("..") || trimmed.contains(':') {
        return Err(OsuDbError::ZipSlipAttempt(name.to_string()));
    }

    // Split components and ensure none are empty or ".."
    for component in trimmed.split('/') {
        if component == ".." {
            return Err(OsuDbError::ZipSlipAttempt(name.to_string()));
        }
    }

    Ok(trimmed.to_string())
}

/// Generates the canonical `.osz` filename for a Lazer beatmapset.
///
/// If `online_id > 0`, formats as `{online_id} {artist} - {title}.osz`.
/// For local beatmapsets (`online_id <= 0`), uses the first 8 characters of UUID:
/// `{uuid_prefix8} {artist} - {title}.osz`.
#[must_use]
pub fn format_lazer_export_filename(set: &LazerBeatmapSet) -> String {
    let (artist, title) = if let Some(first_bm) = set.beatmaps.first() {
        let a = if first_bm.artist.is_empty() {
            "Unknown Artist"
        } else {
            &first_bm.artist
        };
        let t = if first_bm.title.is_empty() {
            "Unknown Title"
        } else {
            &first_bm.title
        };
        (a, t)
    } else {
        ("Unknown Artist", "Unknown Title")
    };

    let base_name = if set.online_id > 0 {
        let online_id = set.online_id;
        format!("{online_id} {artist} - {title}.osz")
    } else {
        let prefix_len = 8.min(set.id.len());
        let uuid_prefix = &set.id[..prefix_len];
        format!("{uuid_prefix} {artist} - {title}.osz")
    };

    sanitize_archive_filename(&base_name)
}

fn write_lazer_named_files_zip(
    lazer_root: &Path,
    files: &[crate::lazer_realm::LazerNamedFile],
    target_path: &Path,
) -> Result<PathBuf, OsuDbError> {
    let resolved_root = crate::lazer_realm::resolve_lazer_storage_dir(lazer_root);
    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }

    let mut zip_buffer = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut zip_buffer);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

        for named_file in files {
            let entry_name = sanitize_zip_entry_name(&named_file.filename)?;
            if entry_name.is_empty() {
                continue;
            }

            let hash = named_file.file_hash.to_ascii_lowercase();
            if hash.len() < 3 {
                continue;
            }

            let file_on_disk = resolved_root
                .join("files")
                .join(&hash[0..1])
                .join(&hash[0..2])
                .join(&hash);

            if !file_on_disk.is_file() {
                continue;
            }

            let file_bytes = fs::read(&file_on_disk)?;
            zip.start_file(&entry_name, options)?;
            zip.write_all(&file_bytes)?;
        }

        zip.finish()?;
    }

    let archive_bytes = zip_buffer.into_inner();
    bb_fs::atomic_write_file(target_path, &archive_bytes)?;

    Ok(target_path.to_path_buf())
}

/// Reassembles sharded content-addressed files from `<lazer_root>/files/{h[0..1]}/{h[0..2]}/{h}`
/// into a standard `.osz` archive and atomically saves it to `destination_dir`.
///
/// # Errors
/// Returns `OsuDbError` on missing files, Zip-Slip attempts, I/O errors, or atomic write failure.
pub fn export_lazer_beatmapset_osz<P: AsRef<Path>, D: AsRef<Path>>(
    lazer_root: P,
    beatmapset: &LazerBeatmapSet,
    destination_dir: D,
) -> Result<PathBuf, OsuDbError> {
    let export_filename = format_lazer_export_filename(beatmapset);
    let target_osz_path = destination_dir.as_ref().join(&export_filename);
    export_lazer_beatmapset_osz_to_path(lazer_root, beatmapset, target_osz_path)
}

/// Reassembles content-addressed files for a Lazer skin into a standard `.osk` archive.
///
/// # Errors
/// Returns `OsuDbError` if files cannot be read or ZIP write fails.
pub fn export_lazer_skin_osk<P: AsRef<Path>, D: AsRef<Path>>(
    lazer_root: P,
    skin: &crate::lazer_realm::LazerSkin,
    destination_dir: D,
) -> Result<PathBuf, OsuDbError> {
    let safe_name = sanitize_archive_filename(&skin.name);
    let target_osk_path = destination_dir.as_ref().join(format!("{safe_name}.osk"));
    export_lazer_skin_osk_to_path(lazer_root, skin, target_osk_path)
}

/// Reassembles a Lazer beatmapset directly to an exact allocated `.osz` file path (`FR-03`).
///
/// # Errors
/// Returns `OsuDbError` on Zip-Slip attempts, I/O errors, or atomic write failure.
pub fn export_lazer_beatmapset_osz_to_path<P: AsRef<Path>, F: AsRef<Path>>(
    lazer_root: P,
    beatmapset: &LazerBeatmapSet,
    target_osz_path: F,
) -> Result<PathBuf, OsuDbError> {
    write_lazer_named_files_zip(
        lazer_root.as_ref(),
        &beatmapset.files,
        target_osz_path.as_ref(),
    )
}

/// Reassembles a Lazer skin directly to an exact allocated `.osk` file path (`FR-03`).
///
/// # Errors
/// Returns `OsuDbError` on Zip-Slip attempts, I/O errors, or atomic write failure.
pub fn export_lazer_skin_osk_to_path<P: AsRef<Path>, F: AsRef<Path>>(
    lazer_root: P,
    skin: &crate::lazer_realm::LazerSkin,
    target_osk_path: F,
) -> Result<PathBuf, OsuDbError> {
    write_lazer_named_files_zip(lazer_root.as_ref(), &skin.files, target_osk_path.as_ref())
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_sanitize_zip_entry_name_valid() {
        assert_eq!(sanitize_zip_entry_name("audio.mp3").unwrap(), "audio.mp3");
        assert_eq!(
            sanitize_zip_entry_name("sb/particles.png").unwrap(),
            "sb/particles.png"
        );
        assert_eq!(
            sanitize_zip_entry_name("/leading/slash.osu").unwrap(),
            "leading/slash.osu"
        );
        assert_eq!(
            sanitize_zip_entry_name("windows\\sub\\file.txt").unwrap(),
            "windows/sub/file.txt"
        );
    }

    #[test]
    fn test_sanitize_zip_entry_name_zip_slip_rejected() {
        assert!(sanitize_zip_entry_name("../secret.txt").is_err());
        assert!(sanitize_zip_entry_name("sub/../../escape.exe").is_err());
        assert!(sanitize_zip_entry_name("C:/Windows/System32").is_err());
    }

    #[test]
    fn test_format_lazer_export_filename() {
        let set_online = LazerBeatmapSet {
            id: "8896eaf0-245d-46dc-9636-5cbc8124d453".to_string(),
            online_id: 1_042_191,
            date_added: String::new(),
            date_submitted: None,
            date_ranked: None,
            status: 1,
            canonical_status: bb_core::status::BeatmapStatus::Ranked,
            status_label: "Ranked",
            delete_pending: false,
            hash: String::new(),
            protected: false,
            files: Vec::new(),
            beatmaps: vec![crate::lazer_realm::LazerBeatmap {
                id: String::new(),
                beatmap_set_id: 1_042_191,
                difficulty_name: "Insane".to_string(),
                ruleset_id: 0,
                ruleset_short_name: "osu".to_string(),
                drain_rate: 5.0,
                circle_size: 4.0,
                overall_difficulty: 8.0,
                approach_rate: 9.0,
                slider_multiplier: 1.4,
                slider_tick_rate: 1.0,
                title: "Songs Compilation".to_string(),
                title_unicode: String::new(),
                artist: "ClariS".to_string(),
                artist_unicode: String::new(),
                creator: "Stack".to_string(),
                creator_id: 0,
                source: String::new(),
                tags: String::new(),
                preview_time: 0,
                audio_file: String::new(),
                background_file: String::new(),
                status: 1,
                canonical_status: bb_core::status::BeatmapStatus::Ranked,
                status_label: "Ranked",
                online_id: 2_178_147,
                length: 454_784.0,
                bpm: 165.0,
                hash: String::new(),
                star_rating: 6.04,
                md5: String::new(),
                online_md5: String::new(),
                last_local_update: None,
                last_online_update: None,
                hidden: false,
                end_time_object_count: 0,
                total_object_count: 0,
                last_played: None,
                beat_divisor: 4,
                editor_timestamp: None,
                audio_offset: 0.0,
            }],
        };

        let fname = format_lazer_export_filename(&set_online);
        assert_eq!(fname, "1042191 ClariS - Songs Compilation.osz");

        let mut set_local = set_online.clone();
        set_local.online_id = -1;
        let fname_local = format_lazer_export_filename(&set_local);
        assert_eq!(fname_local, "8896eaf0 ClariS - Songs Compilation.osz");
    }
}
