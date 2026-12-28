use crate::atomic::atomic_rename_file;
use crate::error::{FsError, PathGuardError};
use crate::path_guards::resolve_safe_child_path;
use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::ZipArchive;

static TEMP_ARCHIVE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn is_meta_symlink_or_reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || (meta.file_attributes() & 0x0400) != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}

fn validate_archive_entry_rel_path(rel_str: &str) -> Result<(), FsError> {
    if rel_str.is_empty()
        || rel_str.starts_with('/')
        || rel_str.contains(':')
        || rel_str
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return Err(FsError::PathGuard(PathGuardError::PathTraversalAttempt));
    }
    Ok(())
}

fn create_unique_temp_archive(
    parent_dir: &Path,
    file_stem: &str,
) -> Result<(PathBuf, File), FsError> {
    let pid = std::process::id();
    for _ in 0..64 {
        let seq = TEMP_ARCHIVE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = parent_dir.join(format!(".{file_stem}.{pid}.{seq}.tmp"));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                return Err(FsError::DestinationIo {
                    path: candidate,
                    source: e,
                });
            }
        }
    }
    Err(FsError::DestinationIo {
        path: parent_dir.to_path_buf(),
        source: std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "Unable to allocate unique temporary archive file",
        ),
    })
}

#[allow(clippy::too_many_lines)]
fn open_skin_entry_no_follow(skin_folder: &Path, abs_path: &Path) -> Result<File, FsError> {
    let rel = abs_path
        .strip_prefix(skin_folder)
        .map_err(|_| FsError::PathGuard(PathGuardError::PathTraversalAttempt))?;

    let root_meta =
        fs::symlink_metadata(skin_folder).map_err(|e| FsError::UnreadableSourceAsset {
            path: skin_folder.to_path_buf(),
            reason: e.to_string(),
        })?;
    if is_meta_symlink_or_reparse(&root_meta) {
        return Err(FsError::SymlinkRejected(skin_folder.to_path_buf()));
    }

    let mut cur = skin_folder.to_path_buf();
    let components: Vec<_> = rel.components().collect();
    if components.is_empty() {
        return Err(FsError::UnreadableSourceAsset {
            path: abs_path.to_path_buf(),
            reason: "Empty relative entry path".to_string(),
        });
    }

    for comp in &components[..components.len() - 1] {
        cur.push(comp.as_os_str());
        let meta = fs::symlink_metadata(&cur).map_err(|e| FsError::UnreadableSourceAsset {
            path: cur.clone(),
            reason: e.to_string(),
        })?;
        if is_meta_symlink_or_reparse(&meta) {
            return Err(FsError::SymlinkRejected(cur));
        }
        if !meta.is_dir() {
            return Err(FsError::UnreadableSourceAsset {
                path: cur,
                reason: "Ancestor component is not a directory".to_string(),
            });
        }
    }

    let leaf_meta = fs::symlink_metadata(abs_path).map_err(|e| FsError::UnreadableSourceAsset {
        path: abs_path.to_path_buf(),
        reason: e.to_string(),
    })?;
    if is_meta_symlink_or_reparse(&leaf_meta) {
        return Err(FsError::SymlinkRejected(abs_path.to_path_buf()));
    }
    if !leaf_meta.is_file() {
        return Err(FsError::UnreadableSourceAsset {
            path: abs_path.to_path_buf(),
            reason: "Entry is not a regular file".to_string(),
        });
    }

    #[cfg(windows)]
    let file = {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        let f = OpenOptions::new()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(abs_path)
            .map_err(|e| FsError::UnreadableSourceAsset {
                path: abs_path.to_path_buf(),
                reason: e.to_string(),
            })?;
        let opened_meta = f.metadata().map_err(|e| FsError::UnreadableSourceAsset {
            path: abs_path.to_path_buf(),
            reason: e.to_string(),
        })?;
        if is_meta_symlink_or_reparse(&opened_meta) {
            return Err(FsError::SymlinkRejected(abs_path.to_path_buf()));
        }
        if !opened_meta.is_file() {
            return Err(FsError::UnreadableSourceAsset {
                path: abs_path.to_path_buf(),
                reason: "Opened entry is not a regular file".to_string(),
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
        let f = opts.open(abs_path).map_err(|e| {
            if e.raw_os_error() == Some(40) || e.raw_os_error() == Some(62) {
                FsError::SymlinkRejected(abs_path.to_path_buf())
            } else {
                FsError::UnreadableSourceAsset {
                    path: abs_path.to_path_buf(),
                    reason: e.to_string(),
                }
            }
        })?;
        let opened_meta = f.metadata().map_err(|e| FsError::UnreadableSourceAsset {
            path: abs_path.to_path_buf(),
            reason: e.to_string(),
        })?;
        if !opened_meta.is_file() {
            return Err(FsError::UnreadableSourceAsset {
                path: abs_path.to_path_buf(),
                reason: "Opened entry is not a regular file".to_string(),
            });
        }
        f
    };

    Ok(file)
}

/// Live stats returned after atomically packaging a `.osk` archive (`FR-04`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackagedSkinStats {
    pub packaged_file_count: usize,
    pub uncompressed_bytes: u64,
    pub archive_bytes: u64,
}

/// Recursively collects all files inside `dir`, relative to `root`.
fn collect_files_recursive(
    dir: &Path,
    root: &Path,
    collected: &mut Vec<(PathBuf, String)>,
) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_files_recursive(&path, root, collected)?;
        } else if path.is_file() {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                collected.push((path, rel_str));
            }
        }
    }

    Ok(())
}

/// Packages an entire directory into a compressed `.zip` archive.
///
/// Uses an atomic write workflow: writes to a temporary sibling file and renames it upon completion.
///
/// # Errors
/// Returns `FsError` if reading, compressing, or atomic renaming fails.
pub fn package_folder_to_archive(source_dir: &Path, archive_dest: &Path) -> Result<(), FsError> {
    if !source_dir.is_dir() {
        return Err(FsError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Source directory does not exist: {}", source_dir.display()),
        )));
    }

    let parent_dir = archive_dest.parent().unwrap_or_else(|| Path::new("."));
    if !parent_dir.exists() {
        fs::create_dir_all(parent_dir).map_err(|source| FsError::DestinationIo {
            path: parent_dir.to_path_buf(),
            source,
        })?;
    }

    let file_stem = archive_dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("archive");

    let random_id = format!(
        "{:x}{:x}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    let temp_path = parent_dir.join(format!("{file_stem}.{random_id}.tmp"));

    let package_res = (|| -> Result<(), FsError> {
        let mut files = Vec::new();
        collect_files_recursive(source_dir, source_dir, &mut files)?;
        files.sort_by(|a, b| a.1.cmp(&b.1));

        {
            let temp_file = File::create(&temp_path).map_err(|source| FsError::DestinationIo {
                path: temp_path.clone(),
                source,
            })?;
            let buf_writer = BufWriter::new(temp_file);
            let mut zip = ZipWriter::new(buf_writer);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

            let mut read_buf = Vec::new();
            for (abs_path, rel_name) in files {
                let mut f = File::open(&abs_path).map_err(|e| FsError::UnreadableSourceAsset {
                    path: abs_path.clone(),
                    reason: e.to_string(),
                })?;
                read_buf.clear();
                f.read_to_end(&mut read_buf)
                    .map_err(|e| FsError::UnreadableSourceAsset {
                        path: abs_path.clone(),
                        reason: e.to_string(),
                    })?;
                zip.start_file(&rel_name, options)
                    .map_err(|e| FsError::DestinationIo {
                        path: temp_path.clone(),
                        source: std::io::Error::other(e.to_string()),
                    })?;
                zip.write_all(&read_buf)
                    .map_err(|source| FsError::DestinationIo {
                        path: temp_path.clone(),
                        source,
                    })?;
            }

            let mut writer = zip.finish().map_err(|e| FsError::DestinationIo {
                path: temp_path.clone(),
                source: std::io::Error::other(e.to_string()),
            })?;
            writer.flush().map_err(|source| FsError::DestinationIo {
                path: temp_path.clone(),
                source,
            })?;
        } // Handles flushed and closed

        atomic_rename_file(&temp_path, archive_dest).map_err(|e| FsError::DestinationIo {
            path: archive_dest.to_path_buf(),
            source: std::io::Error::other(e.to_string()),
        })
    })();

    if package_res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    package_res
}

fn collect_skin_files_strict(
    dir: &Path,
    root: &Path,
    collected: &mut Vec<(PathBuf, String)>,
) -> Result<(), FsError> {
    let entries = fs::read_dir(dir).map_err(|e| FsError::UnreadableSourceAsset {
        path: dir.to_path_buf(),
        reason: e.to_string(),
    })?;

    for entry in entries {
        let entry = entry.map_err(|e| FsError::UnreadableSourceAsset {
            path: dir.to_path_buf(),
            reason: e.to_string(),
        })?;
        let path = entry.path();
        if crate::skins::is_symlink_or_reparse_point(&entry).map_err(|e| {
            FsError::UnreadableSourceAsset {
                path: path.clone(),
                reason: e.to_string(),
            }
        })? {
            return Err(FsError::SymlinkRejected(path));
        }
        let ft = entry
            .file_type()
            .map_err(|e| FsError::UnreadableSourceAsset {
                path: path.clone(),
                reason: e.to_string(),
            })?;
        if ft.is_dir() {
            collect_skin_files_strict(&path, root, collected)?;
        } else if ft.is_file() {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_str = rel.to_string_lossy().replace('\\', "/");
            validate_archive_entry_rel_path(&rel_str)?;
            if !crate::skins::is_os_junk_entry(&rel_str) {
                collected.push((path, rel_str));
            }
        }
    }
    Ok(())
}

/// Packages a skin directory into a standard osu! `.osk` skin archive.
///
/// # Errors
/// Returns `FsError` if packaging fails (`DestinationIo` for Tier-1, `EmptyArchive`/`SymlinkRejected`/`UnreadableSourceAsset` for Tier-2).
#[allow(clippy::too_many_lines)]
pub fn package_skin_osk(skin_folder: &Path, osk_dest: &Path) -> Result<PackagedSkinStats, FsError> {
    #[cfg(test)]
    {
        package_skin_osk_inner(skin_folder, osk_dest, &mut |_| {}, &mut |_| {})
    }
    #[cfg(not(test))]
    {
        package_skin_osk_inner(skin_folder, osk_dest)
    }
}

#[allow(clippy::too_many_lines)]
fn package_skin_osk_inner(
    skin_folder: &Path,
    osk_dest: &Path,
    #[cfg(test)] before_open: &mut dyn FnMut(&Path),
    #[cfg(test)] before_read: &mut dyn FnMut(&Path),
) -> Result<PackagedSkinStats, FsError> {
    if !skin_folder.exists() {
        return Err(FsError::UnreadableSourceAsset {
            path: skin_folder.to_path_buf(),
            reason: "Skin directory does not exist".to_string(),
        });
    }
    let meta = fs::symlink_metadata(skin_folder).map_err(|e| FsError::UnreadableSourceAsset {
        path: skin_folder.to_path_buf(),
        reason: e.to_string(),
    })?;
    #[cfg(windows)]
    let is_link = {
        use std::os::windows::fs::MetadataExt;
        meta.file_type().is_symlink() || (meta.file_attributes() & 0x0400) != 0
    };
    #[cfg(not(windows))]
    let is_link = meta.file_type().is_symlink();
    if is_link {
        return Err(FsError::SymlinkRejected(skin_folder.to_path_buf()));
    }
    if !meta.is_dir() {
        return Err(FsError::UnreadableSourceAsset {
            path: skin_folder.to_path_buf(),
            reason: "Skin path is not a directory".to_string(),
        });
    }

    let mut files = Vec::new();
    collect_skin_files_strict(skin_folder, skin_folder, &mut files)?;
    if files.is_empty() {
        return Err(FsError::EmptyArchive {
            context: skin_folder.display().to_string(),
        });
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));

    let parent_dir = osk_dest.parent().unwrap_or_else(|| Path::new("."));
    if !parent_dir.as_os_str().is_empty() {
        fs::create_dir_all(parent_dir).map_err(|e| FsError::DestinationIo {
            path: parent_dir.to_path_buf(),
            source: e,
        })?;
    }

    let file_stem = osk_dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skin");
    let (temp_path, temp_file) = create_unique_temp_archive(parent_dir, file_stem)?;

    let res = (|| -> Result<PackagedSkinStats, FsError> {
        let mut uncompressed_bytes = 0u64;
        let packaged_file_count = files.len();

        {
            let mut zip = ZipWriter::new(BufWriter::new(temp_file));
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
            let mut read_buf = Vec::new();

            for (abs_path, rel_name) in files {
                read_buf.clear();
                #[cfg(test)]
                before_open(&abs_path);
                let mut f = open_skin_entry_no_follow(skin_folder, &abs_path)?;
                #[cfg(test)]
                before_read(&abs_path);
                f.read_to_end(&mut read_buf)
                    .map_err(|e| FsError::UnreadableSourceAsset {
                        path: abs_path.clone(),
                        reason: e.to_string(),
                    })?;
                uncompressed_bytes = uncompressed_bytes.saturating_add(read_buf.len() as u64);

                zip.start_file(&rel_name, options)
                    .map_err(|e| FsError::DestinationIo {
                        path: temp_path.clone(),
                        source: std::io::Error::other(e.to_string()),
                    })?;
                zip.write_all(&read_buf)
                    .map_err(|e| FsError::DestinationIo {
                        path: temp_path.clone(),
                        source: e,
                    })?;
            }

            let mut writer = zip.finish().map_err(|e| FsError::DestinationIo {
                path: temp_path.clone(),
                source: std::io::Error::other(e.to_string()),
            })?;
            writer.flush().map_err(|e| FsError::DestinationIo {
                path: temp_path.clone(),
                source: e,
            })?;
        }

        atomic_rename_file(&temp_path, osk_dest).map_err(|e| FsError::DestinationIo {
            path: osk_dest.to_path_buf(),
            source: std::io::Error::other(e.to_string()),
        })?;
        let archive_bytes = fs::metadata(osk_dest)
            .map_err(|e| FsError::DestinationIo {
                path: osk_dest.to_path_buf(),
                source: e,
            })?
            .len();

        Ok(PackagedSkinStats {
            packaged_file_count,
            uncompressed_bytes,
            archive_bytes,
        })
    })();

    if res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    res
}

/// Packages a beatmap directory into a standard osu! `.osz` archive.
///
/// # Errors
/// Returns `FsError` if packaging fails.
pub fn package_beatmap_osz(set_folder: &Path, osz_dest: &Path) -> Result<(), FsError> {
    package_folder_to_archive(set_folder, osz_dest)
}

/// Extracts a `.zip` archive into `dest_dir` with Zip-Slip path traversal defense.
///
/// # Errors
/// Returns `FsError` if the archive is corrupted, contains Zip-Slip paths, or I/O fails.
pub fn extract_archive_to_folder(archive_path: &Path, dest_dir: &Path) -> Result<(), FsError> {
    if !archive_path.is_file() {
        return Err(FsError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("Archive file not found: {}", archive_path.display()),
        )));
    }

    let file = File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;

    fs::create_dir_all(dest_dir)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let raw_name = entry.name().to_string();
        if raw_name.trim().is_empty() {
            continue;
        }

        let target_path = resolve_safe_child_path(dest_dir, &raw_name)?;

        if entry.is_dir() {
            fs::create_dir_all(&target_path)?;
        } else {
            if let Some(parent) = target_path.parent() {
                if !parent.exists() {
                    fs::create_dir_all(parent)?;
                }
            }

            let mut out = File::create(&target_path)?;
            std::io::copy(&mut entry, &mut out)?;
            out.sync_all()?;
        }
    }

    Ok(())
}

/// Extracts an `.osk` archive into `dest_dir`.
///
/// # Errors
/// Returns `FsError` on extraction or security error.
pub fn extract_osk(osk_path: &Path, dest_dir: &Path) -> Result<(), FsError> {
    extract_archive_to_folder(osk_path, dest_dir)
}

/// Extracts an `.osz` archive into `dest_dir`.
///
/// # Errors
/// Returns `FsError` on extraction or security error.
pub fn extract_osz(osz_path: &Path, dest_dir: &Path) -> Result<(), FsError> {
    extract_archive_to_folder(osz_path, dest_dir)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
#[path = "tests.rs"]
mod spec_004_tests;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn test_package_and_extract_roundtrip() {
        let temp = tempdir().unwrap();
        let src_dir = temp.path().join("source_skin");
        fs::create_dir_all(src_dir.join("sub")).unwrap();
        fs::write(src_dir.join("skin.ini"), b"// skin config").unwrap();
        fs::write(src_dir.join("sub").join("cursor.png"), b"fake_png_data").unwrap();

        let osk_dest = temp.path().join("my_skin.osk");
        let _ = package_skin_osk(&src_dir, &osk_dest).unwrap();
        assert!(osk_dest.exists());

        let extract_dir = temp.path().join("extracted_skin");
        extract_osk(&osk_dest, &extract_dir).unwrap();
        assert!(extract_dir.join("skin.ini").exists());
        assert!(extract_dir.join("sub").join("cursor.png").exists());

        let content = fs::read(extract_dir.join("sub").join("cursor.png")).unwrap();
        assert_eq!(content, b"fake_png_data");
    }
}
