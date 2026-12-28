use super::{package_skin_osk, package_skin_osk_inner, FsError};
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{tempdir, TempDir};

fn fixture() -> (TempDir, PathBuf, PathBuf, PathBuf) {
    let temp = tempdir().unwrap();
    let skin = temp.path().join("skin");
    let output = temp.path().join("output");
    fs::create_dir_all(skin.join("sub")).unwrap();
    fs::create_dir_all(&output).unwrap();
    fs::write(skin.join("sub/cursor.png"), b"cursor").unwrap();
    let dest = output.join("skin.osk");
    (temp, skin, output, dest)
}

fn assert_output_unchanged(output: &Path, dest: &Path, old: Option<&[u8]>) {
    if let Some(bytes) = old {
        assert_eq!(fs::read(dest).unwrap(), bytes);
    } else {
        assert!(!dest.exists());
    }
    let files: Vec<_> = fs::read_dir(output)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(
        files,
        if old.is_some() {
            vec![dest.to_path_buf()]
        } else {
            vec![]
        }
    );
}

#[test]
fn control_packages_complete_skin() {
    let (_temp, skin, _output, dest) = fixture();
    let stats = package_skin_osk(&skin, &dest).unwrap();
    let mut zip = zip::ZipArchive::new(fs::File::open(&dest).unwrap()).unwrap();
    assert_eq!(zip.len(), 1);
    assert_eq!(zip.by_index(0).unwrap().name(), "sub/cursor.png");
    assert_eq!(stats.packaged_file_count, 1);
    assert_eq!(stats.uncompressed_bytes, 6);
    assert_eq!(stats.archive_bytes, fs::metadata(dest).unwrap().len());
}

// TC-26: Delete an entry after collection, immediately before opening it.
#[test]
fn tc26_missing_entry_during_packaging() {
    for existing in [false, true] {
        let (_temp, skin, output, dest) = fixture();
        if existing {
            fs::write(&dest, b"previous archive").unwrap();
        }
        let mut calls = 0;
        let result = package_skin_osk_inner(
            &skin,
            &dest,
            &mut |path| {
                calls += 1;
                fs::remove_file(path).unwrap();
            },
            &mut |_| panic!("Deleted entry must not be read"),
        );
        assert_eq!(calls, 1);
        assert!(matches!(result, Err(FsError::UnreadableSourceAsset { .. })));
        assert_output_unchanged(
            &output,
            &dest,
            existing.then_some(b"previous archive".as_slice()),
        );
    }
}

fn create_file_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, link).unwrap();
}

fn create_directory_link(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).unwrap();
    #[cfg(windows)]
    {
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "junction creation failed: {result:?}"
        );
    }
}

// TC-27: Replace the collected file with a link to an external secret.
#[test]
#[cfg_attr(windows, ignore = "requires Windows symlink creation privilege")]
fn tc27_replaced_entry_link_is_rejected() {
    let (temp, skin, output, dest) = fixture();
    let outside = temp.path().join("secret");
    fs::write(&outside, b"outside secret").unwrap();
    fs::write(&dest, b"previous archive").unwrap();
    let mut calls = 0;
    let result = package_skin_osk_inner(
        &skin,
        &dest,
        &mut |path| {
            calls += 1;
            fs::remove_file(path).unwrap();
            create_file_link(&outside, path);
        },
        &mut |_| panic!("Replaced entry must not be read"),
    );
    assert_eq!(calls, 1);
    assert!(matches!(
        result,
        Err(FsError::SymlinkRejected(_) | FsError::UnreadableSourceAsset { .. })
    ));
    assert_output_unchanged(&output, &dest, Some(b"previous archive"));
}

// TC-28: Replace an ancestor directory after collection.
#[test]
fn tc28_replaced_parent_link_is_rejected() {
    let (temp, skin, output, dest) = fixture();
    let outside = temp.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("cursor.png"), b"outside secret").unwrap();
    let parent = skin.join("sub");
    let mut calls = 0;
    let result = package_skin_osk_inner(
        &skin,
        &dest,
        &mut |_| {
            calls += 1;
            fs::rename(&parent, temp.path().join("original")).unwrap();
            create_directory_link(&outside, &parent);
        },
        &mut |_| panic!("Entry beneath replaced parent must not be read"),
    );
    assert_eq!(calls, 1);
    assert!(matches!(
        result,
        Err(FsError::SymlinkRejected(_) | FsError::UnreadableSourceAsset { .. })
    ));
    assert_output_unchanged(&output, &dest, None);
}
