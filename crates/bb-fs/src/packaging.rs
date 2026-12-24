use crate::atomic::atomic_rename_file;
use crate::error::FsError;
use crate::path_guards::resolve_safe_child_path;
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::{SimpleFileOptions, ZipWriter};
use zip::ZipArchive;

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
        fs::create_dir_all(parent_dir)?;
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
            let temp_file = File::create(&temp_path)?;
            let buf_writer = BufWriter::new(temp_file);
            let mut zip = ZipWriter::new(buf_writer);
            let options =
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

            let mut read_buf = Vec::new();
            for (abs_path, rel_name) in files {
                zip.start_file(&rel_name, options)?;
                let mut f = File::open(&abs_path)?;
                read_buf.clear();
                f.read_to_end(&mut read_buf)?;
                zip.write_all(&read_buf)?;
            }

            let mut writer = zip.finish()?;
            writer.flush()?;
        } // Handles flushed and closed

        atomic_rename_file(&temp_path, archive_dest)
    })();

    if package_res.is_err() {
        let _ = fs::remove_file(&temp_path);
    }

    package_res
}

/// Packages a skin directory into a standard osu! `.osk` skin archive.
///
/// # Errors
/// Returns `FsError` if packaging fails.
pub fn package_skin_osk(skin_folder: &Path, osk_dest: &Path) -> Result<(), FsError> {
    package_folder_to_archive(skin_folder, osk_dest)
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
        package_skin_osk(&src_dir, &osk_dest).unwrap();
        assert!(osk_dest.exists());

        let extract_dir = temp.path().join("extracted_skin");
        extract_osk(&osk_dest, &extract_dir).unwrap();
        assert!(extract_dir.join("skin.ini").exists());
        assert!(extract_dir.join("sub").join("cursor.png").exists());

        let content = fs::read(extract_dir.join("sub").join("cursor.png")).unwrap();
        assert_eq!(content, b"fake_png_data");
    }
}
