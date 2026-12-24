use crate::error::FsError;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use zip::ZipArchive;

/// Standard ZIP signatures (Little-Endian)
const LOCAL_FILE_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x03, 0x04]; // PK\x03\x04
const EOCD_HEADER_SIG: [u8; 4] = [0x50, 0x4B, 0x05, 0x06]; // PK\x05\x06
const MAX_EOCD_SEARCH_BYTES: u64 = 65_557; // 22 bytes min EOCD + 65,535 max comment

/// Verification summary returned when an .osz file passes integrity checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZipIntegrityResult {
    pub entry_count: usize,
    pub has_osu_files: bool,
    pub total_uncompressed_bytes: u64,
}

/// Verifies that a target file is a structurally valid, non-truncated ZIP archive (.osz).
///
/// Steps:
/// 1. Length check (> 0 bytes)
/// 2. First 4 bytes must match Local File Header signature (`PK\x03\x04`)
/// 3. End of Central Directory (EOCD) signature (`PK\x05\x06`) must exist in the tail 65KB
/// 4. `zip::ZipArchive` successfully opens and iterates through all central directory entries
///
/// # Errors
/// Returns `FsError` on missing signatures, truncation, corruption, or 0-byte file.
pub fn verify_osz_integrity(path: &Path) -> Result<ZipIntegrityResult, FsError> {
    verify_osz_with_expected_len(path, None)
}

/// Verifies that a target file is a valid ZIP archive and optionally checks that its byte count
/// matches the expected `Content-Length`.
///
/// # Errors
/// Returns `FsError::ZipTruncated` if byte count mismatches expected length, or other `FsError`.
pub fn verify_osz_with_expected_len(
    path: &Path,
    expected_len: Option<u64>,
) -> Result<ZipIntegrityResult, FsError> {
    let mut file = File::open(path)?;
    let metadata = file.metadata()?;
    let file_len = metadata.len();

    if file_len == 0 {
        return Err(FsError::ZipEmpty);
    }

    if let Some(expected) = expected_len {
        if file_len != expected {
            return Err(FsError::ZipTruncated);
        }
    }

    if file_len < 22 {
        // A minimum valid ZIP file is at least 22 bytes (an empty archive with only EOCD)
        return Err(FsError::ZipTruncated);
    }

    // Step 1: Check Local File Header signature
    let mut header_buf = [0u8; 4];
    file.read_exact(&mut header_buf)?;
    if header_buf != LOCAL_FILE_HEADER_SIG {
        return Err(FsError::ZipInvalidSignature);
    }

    // Step 2: Check EOCD signature in tail buffer
    let search_bytes = file_len.min(MAX_EOCD_SEARCH_BYTES);
    let seek_offset = file_len - search_bytes;
    file.seek(SeekFrom::Start(seek_offset))?;

    let mut tail_buf = vec![0u8; search_bytes as usize];
    file.read_exact(&mut tail_buf)?;

    let has_eocd = tail_buf.windows(4).any(|window| window == EOCD_HEADER_SIG);

    if !has_eocd {
        return Err(FsError::ZipTruncated);
    }

    // Step 3: Parse Central Directory entries using ZipArchive
    file.seek(SeekFrom::Start(0))?;
    let mut archive = ZipArchive::new(file).map_err(|err| FsError::ZipCorrupted {
        reason: err.to_string(),
    })?;

    let entry_count = archive.len();
    if entry_count == 0 {
        return Err(FsError::ZipCorrupted {
            reason: "Archive contains no entries".to_string(),
        });
    }

    let mut has_osu_files = false;
    let mut total_uncompressed_bytes: u64 = 0;

    for i in 0..entry_count {
        let entry = archive.by_index(i).map_err(|err| FsError::ZipCorrupted {
            reason: format!("Corrupt entry {i}: {err}"),
        })?;

        total_uncompressed_bytes = total_uncompressed_bytes.saturating_add(entry.size());
        if Path::new(entry.name())
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("osu"))
        {
            has_osu_files = true;
        }
    }

    Ok(ZipIntegrityResult {
        entry_count,
        has_osu_files,
        total_uncompressed_bytes,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use zip::write::{SimpleFileOptions, ZipWriter};

    #[test]
    fn test_verify_empty_file() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("empty.osz");
        fs::write(&path, b"").unwrap();

        assert!(matches!(
            verify_osz_integrity(&path),
            Err(FsError::ZipEmpty)
        ));
    }

    #[test]
    fn test_verify_invalid_signature() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("fake.osz");
        fs::write(&path, b"<html>Not a zip file</html>").unwrap();

        assert!(matches!(
            verify_osz_integrity(&path),
            Err(FsError::ZipInvalidSignature)
        ));
    }

    #[test]
    fn test_verify_truncated_zip() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("truncated.osz");

        // Write PK signature but truncate before EOCD
        let mut data = vec![0x50, 0x4B, 0x03, 0x04];
        data.extend_from_slice(&[0u8; 100]);
        fs::write(&path, &data).unwrap();

        assert!(matches!(
            verify_osz_integrity(&path),
            Err(FsError::ZipTruncated)
        ));
    }

    #[test]
    fn test_verify_valid_osz() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("valid.osz");

        let file = File::create(&path).unwrap();
        let mut zip = ZipWriter::new(file);

        let options = SimpleFileOptions::default();
        zip.start_file("beatmap.osu", options).unwrap();
        zip.write_all(b"[General]\nAudioFilename: audio.mp3\n")
            .unwrap();

        zip.start_file("audio.mp3", options).unwrap();
        zip.write_all(b"audio-bytes").unwrap();

        zip.finish().unwrap();

        let result = verify_osz_integrity(&path).unwrap();
        assert_eq!(result.entry_count, 2);
        assert!(result.has_osu_files);
        assert!(result.total_uncompressed_bytes > 0);
    }
}
