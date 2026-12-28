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
