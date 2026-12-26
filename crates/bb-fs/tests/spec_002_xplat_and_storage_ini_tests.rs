//! Spec `002-backup-beatmaps-and-estimate` — Locked Test Suite (Group A: `TC-01` → `TC-04`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use bb_fs::{
    check_directory_writable, parse_lazer_storage_ini_content, resolve_case_insensitive_child,
    resolve_lazer_storage_dir, sum_directory_files_bytes, PathGuardError,
};
use std::fs;
use std::path::Path;

fn create_dir_escape_link(target_outside: &Path, link_inside: &Path) {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target_outside, link_inside).unwrap();
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(target_outside, link_inside).is_err() {
            let output = std::process::Command::new("cmd")
                .args([
                    "/C",
                    "mklink",
                    "/J",
                    &link_inside.to_string_lossy(),
                    &target_outside.to_string_lossy(),
                ])
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "Failed to create NTFS junction: stdout={} stderr={}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        }
    }
    assert!(link_inside.exists(), "Escape link must exist on disk");
}

// TC-01 (`FR-01`): `storage.ini` parses UTF-8 BOM, comments, `[Storage]`, case-insensitive
// `fullpath`, and quoted values; falls back to `lazer_dir` when target does not exist.
#[test]
fn tc01_storage_ini_parses_bom_quotes_case_insensitive_and_falls_back_safely() {
    let temp = tempfile::tempdir().unwrap();
    let lazer_dir = temp.path().join("lazer_config");
    let custom_storage = temp.path().join("custom_lazer_files");
    fs::create_dir_all(&lazer_dir).unwrap();
    fs::create_dir_all(&custom_storage).unwrap();

    // 1. UTF-8 BOM + comments + section + lowercase key + surrounding quotes
    let ini_content = format!(
        "\u{feff}# osu!lazer storage config\n; semicolon comment\n[Storage]\n  fullpath = \"{}\"  \nSaveFormat = Realm\n",
        custom_storage.display()
    );
    assert_eq!(
        parse_lazer_storage_ini_content(&ini_content),
        Some(custom_storage.clone())
    );

    fs::write(lazer_dir.join("storage.ini"), ini_content.as_bytes()).unwrap();
    assert_eq!(resolve_lazer_storage_dir(&lazer_dir), custom_storage);

    // 2. Single quotes also supported
    let single_quoted = format!("FullPath = '{}'\n", custom_storage.display());
    assert_eq!(
        parse_lazer_storage_ini_content(&single_quoted),
        Some(custom_storage.clone())
    );

    // 3. Empty / comment-only / missing value returns None
    assert_eq!(
        parse_lazer_storage_ini_content("\u{feff}# empty\nFullPath = \"\"\n"),
        None
    );
    assert_eq!(
        parse_lazer_storage_ini_content("[Storage]\nSaveFormat = Realm\n"),
        None
    );

    // 4. Non-existent FullPath target falls back safely to original `lazer_dir`
    let missing_target = temp.path().join("does_not_exist_anywhere");
    let missing_ini = format!("FullPath = \"{}\"\n", missing_target.display());
    fs::write(lazer_dir.join("storage.ini"), missing_ini.as_bytes()).unwrap();
    assert_eq!(resolve_lazer_storage_dir(&lazer_dir), lazer_dir);

    // 5. Missing storage.ini returns original `lazer_dir`
    let plain_dir = temp.path().join("plain_lazer");
    fs::create_dir_all(&plain_dir).unwrap();
    assert_eq!(resolve_lazer_storage_dir(&plain_dir), plain_dir);
}

// TC-02 (`FR-06`, `NOTE-XPLAT`): `resolve_case_insensitive_child` resolves nested mixed-case
// segments (simulating Linux `ext4` running Wine/`osu-winello`) and falls back when absent.
#[test]
fn tc02_resolve_case_insensitive_child_matches_mixed_case_nested_segments() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path();

    let real_song_dir = base.join("songs").join("local My Song");
    let real_replays_dir = base.join("data").join("R");
    fs::create_dir_all(&real_song_dir).unwrap();
    fs::create_dir_all(&real_replays_dir).unwrap();

    let resolved_song = resolve_case_insensitive_child(base, "Songs/Local My Song").unwrap();
    assert!(resolved_song.is_dir());
    assert_eq!(
        dunce::canonicalize(&resolved_song).unwrap(),
        dunce::canonicalize(&real_song_dir).unwrap()
    );

    let resolved_replays = resolve_case_insensitive_child(base, "Data/r").unwrap();
    assert!(resolved_replays.is_dir());
    assert_eq!(
        dunce::canonicalize(&resolved_replays).unwrap(),
        dunce::canonicalize(&real_replays_dir).unwrap()
    );

    // Backslash separators also normalized cleanly
    let resolved_win_sep = resolve_case_insensitive_child(base, r"SONGS\local my song").unwrap();
    assert_eq!(
        dunce::canonicalize(&resolved_win_sep).unwrap(),
        dunce::canonicalize(&real_song_dir).unwrap()
    );

    // Non-existent child still resolves safely inside `base_dir` without error
    let fallback = resolve_case_insensitive_child(base, "Songs/Missing Folder").unwrap();
    assert!(fallback.starts_with(base));
    assert!(!fallback.exists());
}

// TC-03 (`FR-06`, Red Line #3): `resolve_case_insensitive_child` blocks traversal, drive letters,
// UNC prefixes, null bytes, empty paths, and symlinks/NTFS junctions escaping `base_dir`.
#[test]
fn tc03_resolve_case_insensitive_child_blocks_traversal_and_unsafe_prefixes() {
    let temp = tempfile::tempdir().unwrap();
    let base = temp.path().join("osu_root");
    let outside = temp.path().join("outside_secret");
    fs::create_dir_all(base.join("songs")).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), vec![0x77_u8; 999]).unwrap();

    // Create symlink / NTFS junction inside `base/songs/` pointing outside `base`
    let escape_link = base.join("songs").join("escape_link");
    create_dir_escape_link(&outside, &escape_link);

    assert!(matches!(
        resolve_case_insensitive_child(&base, "../secret"),
        Err(PathGuardError::PathTraversalAttempt)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, "Songs/../../etc/passwd"),
        Err(PathGuardError::PathTraversalAttempt)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, r"C:\Windows"),
        Err(PathGuardError::DriveLetterNotAllowed)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, r"\\server\share"),
        Err(PathGuardError::UncPathNotAllowed)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, "Songs\0evil"),
        Err(PathGuardError::NullByte)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, ""),
        Err(PathGuardError::EmptyPath)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, "   "),
        Err(PathGuardError::EmptyPath)
    ));

    // Symlink / NTFS junction escaping `base_dir` must be blocked (case-insensitively too!)
    assert!(matches!(
        resolve_case_insensitive_child(&base, "Songs/ESCAPE_LINK"),
        Err(PathGuardError::PathTraversalAttempt)
    ));
    assert!(matches!(
        resolve_case_insensitive_child(&base, "Songs/escape_link/secret.txt"),
        Err(PathGuardError::PathTraversalAttempt)
    ));

    // `sum_directory_files_bytes` must skip symlinks/junctions so external bytes are never counted
    fs::write(base.join("songs").join("inside.osu"), vec![0x11_u8; 100]).unwrap();
    assert_eq!(sum_directory_files_bytes(&base), 100);
}

// TC-04 (`FR-04`, `FR-06`, `NOTE-XPLAT`): `check_directory_writable` writes & cleans up its probe
// file leaving zero artifacts (errors on missing dir or regular file); `sum_directory_files_bytes`
// sums regular file sizes recursively and returns 0 for missing directories.
#[test]
fn tc04_check_directory_writable_cleans_up_probe_and_sums_directory_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("writable_dir");
    let sub = dir.join("sb");
    fs::create_dir_all(&sub).unwrap();

    // Writable check must succeed and leave ZERO leftover probe files
    check_directory_writable(&dir).unwrap();
    let entries: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        entries,
        vec!["sb".to_string()],
        "Probe file must be deleted immediately after write check"
    );

    // Missing directory & regular file must return Err
    assert!(check_directory_writable(&temp.path().join("nonexistent")).is_err());
    let regular_file = dir.join("plain.txt");
    fs::write(&regular_file, vec![0x41_u8; 123]).unwrap();
    assert!(check_directory_writable(&regular_file).is_err());

    // Recursive byte summation
    fs::write(sub.join("sprite.png"), vec![0x42_u8; 456]).unwrap();
    fs::write(dir.join("map.osu"), vec![0x43_u8; 789]).unwrap();
    assert_eq!(sum_directory_files_bytes(&dir), 123 + 456 + 789);
    assert_eq!(sum_directory_files_bytes(&temp.path().join("missing")), 0);
}
