#![allow(clippy::unwrap_used)]

use bb_fs::{atomic::atomic_copy_file, FsError};
use std::fs;

#[test]
fn copies_replay_bytes_and_replaces_only_after_success() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.osr");
    let target = dir.path().join("target.osr");
    fs::write(&source, [0, 255, 1, 2]).unwrap();
    fs::write(&target, b"old").unwrap();
    assert_eq!(atomic_copy_file(&source, &target).unwrap(), 4);
    assert_eq!(fs::read(&target).unwrap(), [0, 255, 1, 2]);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn distinguishes_source_failure_from_destination_failure() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.osr");
    let target = dir.path().join("target.osr");
    assert!(matches!(
        atomic_copy_file(&source, &target),
        Err(FsError::UnreadableSourceAsset { .. })
    ));
    fs::write(&source, b"replay").unwrap();
    let blocked_parent = dir.path().join("not-a-directory");
    fs::write(&blocked_parent, b"file").unwrap();
    assert!(matches!(
        atomic_copy_file(&source, &blocked_parent.join("target.osr")),
        Err(FsError::DestinationIo { .. })
    ));
    assert!(!target.exists());
}

#[test]
fn failed_rename_preserves_destination_and_removes_temporary_file() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.osr");
    let target = dir.path().join("target.osr");
    fs::write(&source, b"replay").unwrap();
    fs::create_dir(&target).unwrap();
    assert!(matches!(
        atomic_copy_file(&source, &target),
        Err(FsError::DestinationIo { .. })
    ));
    assert!(target.is_dir());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
