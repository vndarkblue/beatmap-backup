use crate::error::OsuDbError;
use crate::lazer_realm::LazerBeatmapSet;
use bb_fs::path_guards::sanitize_archive_filename;
use std::fs::{self, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::{SimpleFileOptions, ZipWriter};

static LAZER_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn create_unique_lazer_temp_file(target_path: &Path) -> Result<(PathBuf, fs::File), OsuDbError> {
    let parent = target_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let base = target_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skin.osk");
    let pid = std::process::id();

    for _ in 0..64 {
        let seq = LAZER_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".{base}.{pid}.{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(source) if source.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(source) => {
                return Err(OsuDbError::DestinationIo {
                    path: candidate,
                    source,
                });
            }
        }
    }

    Err(OsuDbError::DestinationIo {
        path: parent.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "Unable to allocate unique temporary Lazer archive file",
        ),
    })
}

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
        (first_bm.artist.as_str(), first_bm.title.as_str())
    } else {
        ("", "")
    };

    format_beatmapset_osz_filename(
        bb_core::models::backup::ClientSourceType::Lazer,
        i64::from(set.online_id),
        Some(&set.id),
        artist,
        title,
    )
}

fn is_meta_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        meta.file_type().is_symlink()
            || (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

#[allow(clippy::too_many_lines)]
fn open_lazer_blob_no_follow(
    resolved_root: &Path,
    blob_path: &Path,
    entry_name: &str,
    asset_prefix: &str,
    #[cfg(test)] before_open: &mut dyn FnMut(&Path),
) -> Result<fs::File, OsuDbError> {
    if let Ok(rel) = blob_path.strip_prefix(resolved_root) {
        let mut cur = resolved_root.to_path_buf();
        let components: Vec<_> = rel.components().collect();
        for comp in components.iter().take(components.len().saturating_sub(1)) {
            cur.push(comp.as_os_str());
            let meta = fs::symlink_metadata(&cur).map_err(|_| OsuDbError::MissingSourceAsset {
                context: format!("{asset_prefix}missing blob shard directory for '{entry_name}'"),
            })?;
            if is_meta_symlink_or_reparse(&meta) {
                return Err(OsuDbError::Fs(bb_fs::FsError::SymlinkRejected(cur)));
            }
            if !meta.is_dir() {
                return Err(OsuDbError::MissingSourceAsset {
                    context: format!("{asset_prefix}invalid blob shard path for '{entry_name}'"),
                });
            }
        }
    }

    let leaf_meta =
        fs::symlink_metadata(blob_path).map_err(|_| OsuDbError::MissingSourceAsset {
            context: format!("{asset_prefix}missing blob for '{entry_name}'"),
        })?;
    if is_meta_symlink_or_reparse(&leaf_meta) {
        return Err(OsuDbError::Fs(bb_fs::FsError::SymlinkRejected(
            blob_path.to_path_buf(),
        )));
    }
    if !leaf_meta.is_file() {
        return Err(OsuDbError::MissingSourceAsset {
            context: format!("{asset_prefix}non-file blob for '{entry_name}'"),
        });
    }

    #[cfg(test)]
    before_open(blob_path);

    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(blob_path)
            .map_err(|_| OsuDbError::MissingSourceAsset {
                context: format!("{asset_prefix}unreadable blob for '{entry_name}'"),
            })?;
        let opened_meta = f.metadata().map_err(|_| OsuDbError::MissingSourceAsset {
            context: format!("{asset_prefix}unreadable blob metadata for '{entry_name}'"),
        })?;
        if is_meta_symlink_or_reparse(&opened_meta) {
            return Err(OsuDbError::Fs(bb_fs::FsError::SymlinkRejected(
                blob_path.to_path_buf(),
            )));
        }
        if !opened_meta.is_file() {
            return Err(OsuDbError::MissingSourceAsset {
                context: format!("{asset_prefix}non-file blob for '{entry_name}'"),
            });
        }
        f
    };

    #[cfg(unix)]
    let file = {
        use std::os::unix::fs::OpenOptionsExt;
        #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
        const O_NOFOLLOW: i32 = 0x0001_0000;
        #[cfg(all(
            target_os = "linux",
            not(any(target_arch = "aarch64", target_arch = "arm"))
        ))]
        const O_NOFOLLOW: i32 = 0x0002_0000;
        #[cfg(target_os = "macos")]
        const O_NOFOLLOW: i32 = 0x0100;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        const O_NOFOLLOW: i32 = 0;

        let mut opts = OpenOptions::new();
        opts.read(true);
        if O_NOFOLLOW != 0 {
            opts.custom_flags(O_NOFOLLOW);
        }
        let f = opts.open(blob_path).map_err(|e| {
            if e.raw_os_error() == Some(40) || e.raw_os_error() == Some(62) {
                OsuDbError::Fs(bb_fs::FsError::SymlinkRejected(blob_path.to_path_buf()))
            } else {
                OsuDbError::MissingSourceAsset {
                    context: format!("{asset_prefix}unreadable blob for '{entry_name}'"),
                }
            }
        })?;
        let opened_meta = f.metadata().map_err(|_| OsuDbError::MissingSourceAsset {
            context: format!("{asset_prefix}unreadable blob metadata for '{entry_name}'"),
        })?;
        if !opened_meta.is_file() {
            return Err(OsuDbError::MissingSourceAsset {
                context: format!("{asset_prefix}non-file blob for '{entry_name}'"),
            });
        }
        f
    };

    Ok(file)
}

#[allow(clippy::too_many_lines)]
fn write_lazer_named_files_zip_inner(
    lazer_root: &Path,
    files: &[crate::lazer_realm::LazerNamedFile],
    target_path: &Path,
    skip_os_junk: bool,
    empty_context: &str,
    asset_prefix: &str,
    #[cfg(test)] before_open: &mut dyn FnMut(&Path),
) -> Result<(PathBuf, bb_fs::PackagedSkinStats), OsuDbError> {
    let resolved_root = crate::lazer_realm::resolve_lazer_storage_dir(lazer_root);

    if let Some(parent) = target_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|source| OsuDbError::DestinationIo {
                path: parent.to_path_buf(),
                source,
            })?;
        }
    }

    let (tmp_path, tmp_file) = create_unique_lazer_temp_file(target_path)?;

    let write_res: Result<(usize, u64), OsuDbError> = (|| {
        let mut zip = ZipWriter::new(BufWriter::new(tmp_file));
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        let mut copy_buf = vec![0u8; 65_536];
        let mut written_entries = 0usize;
        let mut uncompressed_bytes = 0u64;

        for named_file in files {
            let entry_name = sanitize_zip_entry_name(&named_file.filename)?;
            if entry_name.is_empty() || (skip_os_junk && bb_fs::is_os_junk_entry(&entry_name)) {
                continue;
            }

            let blob_path =
                crate::lazer_realm::resolve_lazer_blob_path(&resolved_root, &named_file.file_hash)
                    .ok_or_else(|| OsuDbError::MissingSourceAsset {
                        context: format!("{asset_prefix}invalid blob hash for '{entry_name}'"),
                    })?;

            let mut blob_file = open_lazer_blob_no_follow(
                &resolved_root,
                &blob_path,
                &entry_name,
                asset_prefix,
                #[cfg(test)]
                before_open,
            )?;

            zip.start_file(&entry_name, options)
                .map_err(|e| OsuDbError::DestinationIo {
                    path: tmp_path.clone(),
                    source: std::io::Error::other(e.to_string()),
                })?;

            loop {
                let n = blob_file.read(&mut copy_buf).map_err(|source| {
                    OsuDbError::MissingSourceAsset {
                        context: format!(
                            "{asset_prefix}unreadable blob for '{entry_name}': {source}"
                        ),
                    }
                })?;
                if n == 0 {
                    break;
                }
                uncompressed_bytes = uncompressed_bytes.saturating_add(n as u64);
                zip.write_all(&copy_buf[..n])
                    .map_err(|source| OsuDbError::DestinationIo {
                        path: tmp_path.clone(),
                        source,
                    })?;
            }

            written_entries += 1;
        }

        if written_entries == 0 {
            return Err(OsuDbError::EmptyArchive {
                context: empty_context.to_string(),
            });
        }

        let mut inner = zip.finish().map_err(|e| OsuDbError::DestinationIo {
            path: tmp_path.clone(),
            source: std::io::Error::other(e.to_string()),
        })?;
        inner.flush().map_err(|source| OsuDbError::DestinationIo {
            path: tmp_path.clone(),
            source,
        })?;

        Ok((written_entries, uncompressed_bytes))
    })();

    let (packaged_file_count, uncompressed_bytes) = match write_res {
        Ok(res) => res,
        Err(err) => {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }
    };

    let archive_bytes = fs::metadata(&tmp_path).map(|m| m.len()).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        OsuDbError::DestinationIo {
            path: tmp_path.clone(),
            source,
        }
    })?;

    if let Err(err) = bb_fs::atomic::atomic_rename_file(&tmp_path, target_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(OsuDbError::DestinationIo {
            path: target_path.to_path_buf(),
            source: std::io::Error::other(err.to_string()),
        });
    }

    Ok((
        target_path.to_path_buf(),
        bb_fs::PackagedSkinStats {
            packaged_file_count,
            uncompressed_bytes,
            archive_bytes,
        },
    ))
}

fn write_lazer_named_files_zip(
    lazer_root: &Path,
    files: &[crate::lazer_realm::LazerNamedFile],
    target_path: &Path,
) -> Result<PathBuf, OsuDbError> {
    let empty_ctx = target_path.display().to_string();
    write_lazer_named_files_zip_inner(
        lazer_root,
        files,
        target_path,
        false,
        &empty_ctx,
        "",
        #[cfg(test)]
        &mut |_| {},
    )
    .map(|(path, _)| path)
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
    export_lazer_skin_osk_to_path(lazer_root, skin, target_osk_path).map(|(p, _)| p)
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

/// Reassembles a Lazer skin directly to an exact allocated `.osk` file path (`FR-04`, `FR-05`).
///
/// # Errors
/// Returns `OsuDbError` on missing blobs (`MissingSourceAsset`), `EmptyArchive`, Zip-Slip, or `DestinationIo`.
#[allow(clippy::too_many_lines)]
pub fn export_lazer_skin_osk_to_path<P: AsRef<Path>, F: AsRef<Path>>(
    lazer_root: P,
    skin: &crate::lazer_realm::LazerSkin,
    target_osk_path: F,
) -> Result<(PathBuf, bb_fs::PackagedSkinStats), OsuDbError> {
    #[cfg(test)]
    {
        export_lazer_skin_osk_inner(
            lazer_root.as_ref(),
            skin,
            target_osk_path.as_ref(),
            &mut |_| {},
        )
    }
    #[cfg(not(test))]
    {
        export_lazer_skin_osk_inner(lazer_root.as_ref(), skin, target_osk_path.as_ref())
    }
}

fn export_lazer_skin_osk_inner(
    lazer_root: &Path,
    skin: &crate::lazer_realm::LazerSkin,
    target_path: &Path,
    #[cfg(test)] before_open: &mut dyn FnMut(&Path),
) -> Result<(PathBuf, bb_fs::PackagedSkinStats), OsuDbError> {
    let asset_prefix = format!("skin '{}' ", skin.id);
    write_lazer_named_files_zip_inner(
        lazer_root,
        &skin.files,
        target_path,
        true,
        &skin.name,
        &asset_prefix,
        #[cfg(test)]
        before_open,
    )
}

/// Formats the canonical `.osz` filename per client convention (`FR-01` / Q3):
/// - Online (`online_id > 0`): `"{online_id} {artist} - {title}.osz"`
/// - Lazer local (`online_id <= 0`): `"{uuid_prefix8} {artist} - {title}.osz"` (UTF-8 safe via `.chars().take(8)`)
/// - Stable local (`online_id <= 0`): `"local {artist} - {title}.osz"`
#[must_use]
pub fn format_beatmapset_osz_filename(
    source: bb_core::models::backup::ClientSourceType,
    online_id: i64,
    lazer_uuid: Option<&str>,
    artist: &str,
    title: &str,
) -> String {
    let display_artist = if artist.trim().is_empty() {
        "Unknown Artist"
    } else {
        artist
    };
    let display_title = if title.trim().is_empty() {
        "Unknown Title"
    } else {
        title
    };

    let raw_name = if online_id > 0 {
        format!("{online_id} {display_artist} - {display_title}.osz")
    } else if source == bb_core::models::backup::ClientSourceType::Lazer {
        let prefix: String = lazer_uuid
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(
                || "local".to_string(),
                |uuid| uuid.chars().take(8).collect::<String>(),
            );
        format!("{prefix} {display_artist} - {display_title}.osz")
    } else {
        format!("local {display_artist} - {display_title}.osz")
    };

    sanitize_archive_filename(&raw_name)
}

/// Sums the byte sizes of all existing content-addressed Lazer files under `<resolved_root>/files/` (`FR-04`).
#[must_use]
pub fn sum_lazer_named_files_bytes(
    lazer_root: &Path,
    files: &[crate::lazer_realm::LazerNamedFile],
) -> u64 {
    let resolved_root = crate::lazer_realm::resolve_lazer_storage_dir(lazer_root);
    let files_dir = resolved_root.join("files");
    let mut total = 0u64;

    for named_file in files {
        let Ok(entry_name) = sanitize_zip_entry_name(&named_file.filename) else {
            continue;
        };
        if entry_name.is_empty() {
            continue;
        }

        let hash = named_file.file_hash.to_ascii_lowercase();
        if hash.len() < 3 {
            continue;
        }

        let file_on_disk = files_dir.join(&hash[0..1]).join(&hash[0..2]).join(&hash);
        if let Ok(meta) = fs::metadata(&file_on_disk) {
            if meta.is_file() {
                total = total.saturating_add(meta.len());
            }
        }
    }

    total
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "tests.rs"]
mod spec_004_tests;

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
