use super::{export_lazer_skin_osk_inner, export_lazer_skin_osk_to_path, OsuDbError};
use crate::lazer_realm::{LazerNamedFile, LazerSkin};
use std::fs;
use tempfile::tempdir;

// TC-29: A blob removed after validation must abort the whole archive.
#[test]
fn tc29_missing_lazer_blob_during_packaging() {
    for existing in [false, true] {
        let temp = tempdir().unwrap();
        let root = temp.path().join("lazer");
        let output = temp.path().join("output");
        fs::create_dir_all(&output).unwrap();
        let hash = "a".repeat(64);
        let blob = root.join("files/a/aa").join(&hash);
        fs::create_dir_all(blob.parent().unwrap()).unwrap();
        fs::write(&blob, b"cursor").unwrap();
        let skin = LazerSkin {
            id: "test".into(),
            name: "Test".into(),
            creator: "Author".into(),
            instantiation_info: "LegacySkin".into(),
            hash: "test".into(),
            protected: false,
            delete_pending: false,
            files: vec![LazerNamedFile {
                filename: "cursor.png".into(),
                file_hash: hash,
            }],
        };
        let dest = output.join("skin.osk");
        let (_, stats) = export_lazer_skin_osk_to_path(&root, &skin, &dest).unwrap();
        assert_eq!(stats.packaged_file_count, 1);
        assert_eq!(stats.uncompressed_bytes, 6);
        let mut zip = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
        assert_eq!(zip.by_index(0).unwrap().name(), "cursor.png");
        drop(zip);
        if existing {
            fs::write(&dest, b"previous archive").unwrap();
        } else {
            fs::remove_file(&dest).unwrap();
        }

        let mut calls = 0;
        let result = export_lazer_skin_osk_inner(&root, &skin, &dest, &mut |path| {
            calls += 1;
            assert_eq!(path, blob);
            fs::remove_file(path).unwrap();
        });
        assert_eq!(calls, 1);
        assert!(matches!(result, Err(OsuDbError::MissingSourceAsset { .. })));
        if existing {
            assert_eq!(fs::read(&dest).unwrap(), b"previous archive");
        } else {
            assert!(!dest.exists());
        }
        let entries: Vec<_> = fs::read_dir(&output)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        assert_eq!(entries, if existing { vec![dest] } else { vec![] });
    }
}

#[test]
fn f07a_write_lazer_named_files_zip_streams_multi_chunk_and_cleans_tmp_on_failure() {
    use super::write_lazer_named_files_zip;
    use std::io::Read;

    let temp = tempdir().unwrap();
    let root = temp.path().join("lazer");
    let output = temp.path().join("output");
    fs::create_dir_all(&output).unwrap();

    // 160 KiB payload > 65_536-byte fixed copy buffer to exercise multi-chunk streaming.
    let large_payload: Vec<u8> = (0..163_840)
        .map(|i| u8::try_from(i % 251).unwrap())
        .collect();
    let hash_a = "a".repeat(64);
    let blob_a = root.join("files/a/aa").join(&hash_a);
    fs::create_dir_all(blob_a.parent().unwrap()).unwrap();
    fs::write(&blob_a, &large_payload).unwrap();

    let files = vec![LazerNamedFile {
        filename: "audio.bin".into(),
        file_hash: hash_a.clone(),
    }];

    let dest = output.join("streamed.osz");
    write_lazer_named_files_zip(&root, &files, &dest).unwrap();

    let mut archive = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
    let mut extracted = Vec::new();
    archive
        .by_name("audio.bin")
        .unwrap()
        .read_to_end(&mut extracted)
        .unwrap();
    assert_eq!(extracted, large_payload);
    drop(archive);

    // Destination rename failure (target is an existing directory) -> DestinationIo & no `.tmp` left behind.
    let blocker_dir = output.join("dir_blocker.osz");
    fs::create_dir_all(&blocker_dir).unwrap();
    let err = write_lazer_named_files_zip(&root, &files, &blocker_dir).unwrap_err();
    assert!(matches!(err, OsuDbError::DestinationIo { .. }));

    // Missing second blob preserves existing `dest` and leaves zero `.tmp` files.
    let files_with_missing = vec![
        LazerNamedFile {
            filename: "audio.bin".into(),
            file_hash: hash_a,
        },
        LazerNamedFile {
            filename: "missing.osu".into(),
            file_hash: "b".repeat(64),
        },
    ];
    fs::write(&dest, b"prior archive").unwrap();
    let missing_err = write_lazer_named_files_zip(&root, &files_with_missing, &dest).unwrap_err();
    assert!(matches!(missing_err, OsuDbError::MissingSourceAsset { .. }));
    assert_eq!(fs::read(&dest).unwrap(), b"prior archive");

    let entries: Vec<_> = fs::read_dir(&output)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(entries.len(), 2);
    assert!(entries.contains(&dest));
    assert!(entries.contains(&blocker_dir));
}

#[test]
fn f07b_write_lazer_named_files_zip_rejects_invalid_hash_nonfile_and_symlink() {
    use super::write_lazer_named_files_zip;

    let temp = tempdir().unwrap();
    let root = temp.path().join("lazer");
    let output = temp.path().join("output");
    fs::create_dir_all(&output).unwrap();

    // 1. Invalid hash (< 3 chars / non-hex) -> MissingSourceAsset
    let invalid_files = vec![LazerNamedFile {
        filename: "bad.osu".into(),
        file_hash: "ab".into(),
    }];
    let bad_dest = output.join("bad_hash.osz");
    let err_hash = write_lazer_named_files_zip(&root, &invalid_files, &bad_dest).unwrap_err();
    assert!(matches!(err_hash, OsuDbError::MissingSourceAsset { .. }));
    assert!(!bad_dest.exists());

    // 2. Directory masquerading as blob -> MissingSourceAsset
    let dir_hash = "c".repeat(64);
    let dir_blob = root.join("files/c/cc").join(&dir_hash);
    fs::create_dir_all(&dir_blob).unwrap();
    let dir_files = vec![LazerNamedFile {
        filename: "dir.osu".into(),
        file_hash: dir_hash,
    }];
    let dir_dest = output.join("dir_blob.osz");
    let err_dir = write_lazer_named_files_zip(&root, &dir_files, &dir_dest).unwrap_err();
    assert!(matches!(err_dir, OsuDbError::MissingSourceAsset { .. }));
    assert!(!dir_dest.exists());

    // 3. Symlink / NTFS junction shard directory -> SymlinkRejected
    let outside_dir = temp.path().join("outside");
    fs::create_dir_all(&outside_dir).unwrap();
    let link_hash = "d".repeat(64);
    fs::write(outside_dir.join(&link_hash), b"secret").unwrap();
    let shard_parent = root.join("files").join("d");
    fs::create_dir_all(&shard_parent).unwrap();
    let linked_shard = shard_parent.join("dd");

    #[cfg(windows)]
    {
        let status = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &linked_shard.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .status()
            .unwrap();
        assert!(status.success());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&outside_dir, &linked_shard).unwrap();
    }

    let symlink_files = vec![LazerNamedFile {
        filename: "secret.osu".into(),
        file_hash: link_hash,
    }];
    let sym_dest = output.join("symlink_blob.osz");
    let err_sym = write_lazer_named_files_zip(&root, &symlink_files, &sym_dest).unwrap_err();
    assert!(
        matches!(err_sym, OsuDbError::Fs(bb_fs::FsError::SymlinkRejected(_))),
        "Expected SymlinkRejected error, got: {err_sym:?}"
    );
    assert!(!sym_dest.exists());

    assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
}
