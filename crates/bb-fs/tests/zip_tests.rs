#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args
)]

use bb_fs::error::FsError;
use bb_fs::zip_verify::verify_osz_integrity;
use std::fs::{self, File};
use std::io::Write;
use zip::write::{SimpleFileOptions, ZipWriter};

#[test]
fn test_zero_byte_archive_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let empty_path = temp.path().join("zero_bytes.osz");
    fs::write(&empty_path, b"").unwrap();

    let res = verify_osz_integrity(&empty_path);
    assert!(
        matches!(res, Err(FsError::ZipEmpty)),
        "Expected ZipEmpty, got {:?}",
        res
    );
}

#[test]
fn test_fake_html_response_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let html_path = temp.path().join("fake_cloudflare.osz");
    let html_body = b"<!DOCTYPE html><html><head><title>503 Service Unavailable</title></head><body>Cloudflare DDoS Protection</body></html>";
    fs::write(&html_path, html_body).unwrap();

    let res = verify_osz_integrity(&html_path);
    assert!(
        matches!(res, Err(FsError::ZipInvalidSignature)),
        "Expected ZipInvalidSignature, got {:?}",
        res
    );
}

#[test]
fn test_truncated_zip_missing_eocd_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let valid_path = temp.path().join("valid_temp.osz");

    // Create a real zip first
    {
        let file = File::create(&valid_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        zip.start_file("beatmap.osu", options).unwrap();
        zip.write_all(b"[General]\nAudioFilename: test.mp3\n")
            .unwrap();
        zip.finish().unwrap();
    }

    let full_bytes = fs::read(&valid_path).unwrap();
    assert!(full_bytes.len() > 30);

    // Truncate the file so that the EOCD (last ~22 bytes) is cut off
    let truncated_bytes = &full_bytes[..full_bytes.len() - 25];
    let truncated_path = temp.path().join("truncated.osz");
    fs::write(&truncated_path, truncated_bytes).unwrap();

    let res = verify_osz_integrity(&truncated_path);
    assert!(
        matches!(res, Err(FsError::ZipTruncated)),
        "Expected ZipTruncated, got {:?}",
        res
    );
}

#[test]
fn test_corrupt_central_directory_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let valid_path = temp.path().join("base_valid.osz");

    // Create a real zip first
    {
        let file = File::create(&valid_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();
        zip.start_file("beatmap.osu", options).unwrap();
        zip.write_all(b"[General]\nAudioFilename: test.mp3\n")
            .unwrap();
        zip.finish().unwrap();
    }

    let mut bytes = fs::read(&valid_path).unwrap();
    // Corrupt the central directory header bytes in the middle of the file
    let corrupt_idx = bytes.len().saturating_sub(40);
    for b in &mut bytes[corrupt_idx..corrupt_idx + 10] {
        *b = 0xFF;
    }

    let corrupt_path = temp.path().join("corrupted.osz");
    fs::write(&corrupt_path, &bytes).unwrap();

    let res = verify_osz_integrity(&corrupt_path);
    assert!(
        matches!(res, Err(FsError::ZipCorrupted { .. })),
        "Expected ZipCorrupted, got {:?}",
        res
    );
}

#[test]
fn test_valid_osz_archive_with_osu_files_succeeds() {
    let temp = tempfile::tempdir().unwrap();
    let osz_path = temp.path().join("2153425 Artist - Title.osz");

    let file = File::create(&osz_path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();

    zip.start_file("Artist - Title (Creator) [Insane].osu", options)
        .unwrap();
    zip.write_all(b"osu file format v14\n[General]\nAudioFilename: audio.mp3\nMode: 0\n")
        .unwrap();

    zip.start_file("Artist - Title (Creator) [Hard].osu", options)
        .unwrap();
    zip.write_all(b"osu file format v14\n[General]\nAudioFilename: audio.mp3\nMode: 0\n")
        .unwrap();

    zip.start_file("audio.mp3", options).unwrap();
    zip.write_all(b"mock audio bytes MP3 1234567890").unwrap();

    zip.start_file("bg.jpg", options).unwrap();
    zip.write_all(b"mock image bytes JPG 1234567890").unwrap();

    zip.finish().unwrap();

    let result = verify_osz_integrity(&osz_path).unwrap();
    assert_eq!(result.entry_count, 4);
    assert!(result.has_osu_files);
    assert!(result.total_uncompressed_bytes > 50);
}
