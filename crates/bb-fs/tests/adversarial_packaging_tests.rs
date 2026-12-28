#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::similar_names,
    clippy::assert_is_empty
)]

use bb_core::models::skin::SkinClassification;
use bb_fs::{
    classify_skin_files, extract_archive_to_folder, extract_osk, extract_osz, package_beatmap_osz,
    package_folder_to_archive, package_skin_osk, parse_skin_ini_metadata, scan_stable_replays,
    scan_stable_skins,
};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::Path;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

// =========================================================================
// 1. ADVERSARIAL ZIP-SLIP AND PATH TRAVERSAL CHALLENGES
// =========================================================================

fn create_zip_with_entry(zip_path: &Path, entry_name: &str, content: &[u8]) {
    let file = File::create(zip_path).unwrap();
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default();
    zip.start_file(entry_name, options).unwrap();
    zip.write_all(content).unwrap();
    zip.finish().unwrap();
}

#[test]
fn test_zip_slip_traversal_variations_rejected() {
    let temp = tempdir().unwrap();
    let sandbox_root = temp.path().join("sandbox");
    let target_dest = sandbox_root.join("extract_target");
    let outside_canary = temp.path().join("canary.txt");
    fs::write(&outside_canary, b"unmodified").unwrap();

    // Adversarial traversal payloads
    let attack_vectors = vec![
        "../pwned.txt",
        "../../pwned.txt",
        "../../../pwned.txt",
        "sub/../../pwned.txt",
        "sub/dir/../../../pwned.txt",
        "sub/dir/../../../../pwned.txt",
        "sub/../pwned.txt",
        "..\\pwned.txt",
        "..\\..\\pwned.txt",
        "sub\\..\\..\\pwned.txt",
        "foo/./../../pwned.txt",
        " .. /pwned.txt",
        " ..\\pwned.txt",
        "....//pwned.txt",
    ];

    for (idx, attack) in attack_vectors.iter().enumerate() {
        let zip_path = temp.path().join(format!("attack_{idx}.zip"));
        create_zip_with_entry(&zip_path, attack, b"malicious_data");

        // Test with extract_archive_to_folder
        let res_archive = extract_archive_to_folder(&zip_path, &target_dest);
        assert!(
            res_archive.is_err(),
            "extract_archive_to_folder MUST reject attack vector: '{attack}'"
        );

        // Test with extract_osk
        let res_osk = extract_osk(&zip_path, &target_dest);
        assert!(
            res_osk.is_err(),
            "extract_osk MUST reject attack vector: '{attack}'"
        );

        // Test with extract_osz
        let res_osz = extract_osz(&zip_path, &target_dest);
        assert!(
            res_osz.is_err(),
            "extract_osz MUST reject attack vector: '{attack}'"
        );

        // Verify nothing leaked outside destination
        assert!(
            !sandbox_root.join("pwned.txt").exists(),
            "Attack '{attack}' leaked into sandbox_root!"
        );
        assert!(
            !temp.path().join("pwned.txt").exists(),
            "Attack '{attack}' leaked into temp root!"
        );
        assert_eq!(
            fs::read(&outside_canary).unwrap(),
            b"unmodified",
            "Outside canary was modified by attack '{attack}'!"
        );
    }
}

#[test]
fn test_zip_absolute_and_system_paths_rejected() {
    let temp = tempdir().unwrap();
    let target_dest = temp.path().join("dest");

    let attack_vectors = vec![
        "C:\\Windows\\system32\\pwned.dll",
        "C:/Windows/system32/pwned.dll",
        "D:\\escape.txt",
        "/etc/passwd",
        "/pwned.txt",
        "\\pwned.txt",
        "\\\\127.0.0.1\\c$\\pwned.txt",
        "//127.0.0.1/c$/pwned.txt",
        "pwned.txt:hidden_stream",
    ];

    for (idx, attack) in attack_vectors.iter().enumerate() {
        let zip_path = temp.path().join(format!("abs_attack_{idx}.zip"));
        create_zip_with_entry(&zip_path, attack, b"malicious_bytes");

        let res = extract_archive_to_folder(&zip_path, &target_dest);
        assert!(
            res.is_err(),
            "Archive extractor MUST reject absolute/UNC/stream path: '{attack}'"
        );
    }
}

#[test]
fn test_zip_empty_or_whitespace_entry_names_handled_safely() {
    let temp = tempdir().unwrap();
    let zip_path = temp.path().join("empty_entries.zip");
    let dest_dir = temp.path().join("dest_empty");

    {
        let file = File::create(&zip_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        // Add empty / blank entry names
        let _ = zip.start_file("", options);
        let _ = zip.write_all(b"blank");
        let _ = zip.start_file("   ", options);
        let _ = zip.write_all(b"spaces");
        let _ = zip.start_file("valid.txt", options);
        let _ = zip.write_all(b"valid content");

        zip.finish().unwrap();
    }

    // Extracting should skip blank entries and safely extract valid.txt
    let res = extract_archive_to_folder(&zip_path, &dest_dir);
    assert!(
        res.is_ok(),
        "Archive with blank entries should extract valid files safely: {:?}",
        res.err()
    );
    assert!(dest_dir.join("valid.txt").exists());
    assert_eq!(
        fs::read(dest_dir.join("valid.txt")).unwrap(),
        b"valid content"
    );
}

// =========================================================================
// 2. EMPTY FOLDERS, NESTED DIRECTORIES, PACKAGING AND EXTRACTION
// =========================================================================

#[test]
fn test_package_and_extract_empty_folder() {
    let temp = tempdir().unwrap();
    let empty_src = temp.path().join("empty_folder");
    fs::create_dir_all(&empty_src).unwrap();

    let archive_path = temp.path().join("empty.zip");
    package_folder_to_archive(&empty_src, &archive_path)
        .expect("Packaging empty directory must succeed");
    assert!(archive_path.exists());

    let dest_dir = temp.path().join("empty_dest");
    extract_archive_to_folder(&archive_path, &dest_dir).expect("Extracting empty zip must succeed");
    assert!(dest_dir.exists());
    assert_eq!(fs::read_dir(&dest_dir).unwrap().count(), 0);
}

#[test]
fn test_package_and_extract_folder_with_empty_subdirectories() {
    let temp = tempdir().unwrap();
    let src = temp.path().join("sub_empty");
    fs::create_dir_all(src.join("empty1").join("empty2")).unwrap();
    fs::write(src.join("root_file.txt"), b"root_content").unwrap();

    let archive_path = temp.path().join("sub_empty.zip");
    package_folder_to_archive(&src, &archive_path).unwrap();
    assert!(archive_path.exists());

    let dest_dir = temp.path().join("sub_empty_dest");
    extract_archive_to_folder(&archive_path, &dest_dir).unwrap();
    assert!(dest_dir.join("root_file.txt").exists());
    assert_eq!(
        fs::read(dest_dir.join("root_file.txt")).unwrap(),
        b"root_content"
    );
}

#[test]
fn test_package_and_extract_deeply_nested_subdirectories() {
    let temp = tempdir().unwrap();
    let mut current = temp.path().join("deep_src");
    for i in 0..10 {
        current = current.join(format!("level_{i}"));
    }
    fs::create_dir_all(&current).unwrap();
    fs::write(current.join("deep_file.dat"), b"deep_payload").unwrap();

    let archive_path = temp.path().join("deep.osz");
    package_beatmap_osz(&temp.path().join("deep_src"), &archive_path).unwrap();

    let dest_dir = temp.path().join("deep_dest");
    extract_osz(&archive_path, &dest_dir).unwrap();

    let mut dest_current = dest_dir;
    for i in 0..10 {
        dest_current = dest_current.join(format!("level_{i}"));
    }
    let extracted_file = dest_current.join("deep_file.dat");
    assert!(extracted_file.exists());
    assert_eq!(fs::read(extracted_file).unwrap(), b"deep_payload");
}

#[test]
fn test_package_and_extract_special_characters_in_filenames() {
    let temp = tempdir().unwrap();
    let src = temp.path().join("special_src");
    fs::create_dir_all(&src).unwrap();

    let files = vec![
        "Artist - Title (Mapper) [Insane].osu",
        "01. Track #1 & Special @!$.mp3",
        "Tiếng Việt & 日本語.txt",
        "spaces and   multiple   spaces.png",
    ];

    for name in &files {
        fs::write(src.join(name), format!("content of {name}").as_bytes()).unwrap();
    }

    let archive_path = temp.path().join("special.osz");
    package_beatmap_osz(&src, &archive_path).unwrap();

    let dest_dir = temp.path().join("special_dest");
    extract_osz(&archive_path, &dest_dir).unwrap();

    for name in &files {
        let p = dest_dir.join(name);
        assert!(p.exists(), "Extracted file must exist: {name}");
        assert_eq!(fs::read_to_string(p).unwrap(), format!("content of {name}"));
    }
}

#[test]
fn test_package_skin_osk_roundtrip() {
    let temp = tempdir().unwrap();
    let skin_dir = temp.path().join("TestSkin");
    fs::create_dir_all(skin_dir.join("sub")).unwrap();
    fs::write(skin_dir.join("skin.ini"), b"[General]\nName: TestSkin\n").unwrap();
    fs::write(skin_dir.join("sub").join("hitcircle.png"), b"hitcircle").unwrap();

    let osk_path = temp.path().join("TestSkin.osk");
    let _ = package_skin_osk(&skin_dir, &osk_path).expect("package_skin_osk failed");
    assert!(osk_path.exists());

    let extract_dir = temp.path().join("ExtractedSkin");
    extract_osk(&osk_path, &extract_dir).expect("extract_osk failed");
    assert!(extract_dir.join("skin.ini").exists());
    assert!(extract_dir.join("sub").join("hitcircle.png").exists());
}

// =========================================================================
// 3. SKIN CLASSIFIER & METADATA PARSING RIGOROUS TESTS
// =========================================================================

#[test]
fn test_skin_classifier_comprehensive_matrix() {
    // Universal: skin.ini present, skin.json absent
    assert_eq!(
        classify_skin_files(&["skin.ini"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["SKIN.INI"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["sKiN.InI"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["subfolder/skin.ini", "cursor.png"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["sub\\folder\\skin.ini", "cursor.png"]),
        SkinClassification::Universal
    );

    // PartialStable: both skin.ini and skin.json present
    assert_eq!(
        classify_skin_files(&["skin.ini", "skin.json"]),
        SkinClassification::PartialStable
    );
    assert_eq!(
        classify_skin_files(&["SKIN.INI", "SKIN.JSON"]),
        SkinClassification::PartialStable
    );
    assert_eq!(
        classify_skin_files(&["elements/skin.ini", "layout/skin.json"]),
        SkinClassification::Universal
    );

    // LazerOnly: root skin.json present, root skin.ini absent
    assert_eq!(
        classify_skin_files(&["skin.json"]),
        SkinClassification::LazerOnly
    );
    assert_eq!(
        classify_skin_files(&["SKIN.JSON", "hitcircle.png"]),
        SkinClassification::LazerOnly
    );
    assert_eq!(
        classify_skin_files(&["sub/skin.json"]),
        SkinClassification::Universal
    );

    // Neither present -> fallback to Universal
    assert_eq!(classify_skin_files(&[]), SkinClassification::Universal);
    assert_eq!(
        classify_skin_files(&["cursor.png", "hitcircle.png", "audio.wav"]),
        SkinClassification::Universal
    );

    // Substring / false positive defenses: these should NOT count as skin.ini or skin.json
    assert_eq!(
        classify_skin_files(&["notskin.ini", "my_skin.ini", "skin.ini.bak"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["notskin.json", "skin.json.bak", "skin.json.txt"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["notskin.ini", "skin.json"]),
        SkinClassification::LazerOnly
    );
    assert_eq!(
        classify_skin_files(&["skin.ini", "notskin.json"]),
        SkinClassification::Universal
    );
    assert_eq!(
        classify_skin_files(&["skin.ini", "SongSelect.json", "Playfield.json"]),
        SkinClassification::PartialStable
    );
    assert_eq!(
        classify_skin_files(&["skininfo.json", "MainHUDComponents.json"]),
        SkinClassification::LazerOnly
    );
}

#[test]
fn test_parse_skin_ini_metadata_edge_cases() {
    // 1. Standard
    let ini1 = "[General]\nName: My Skin\nAuthor: Cool Mapper\n";
    let (n1, a1) = parse_skin_ini_metadata(ini1);
    assert_eq!(n1.as_deref(), Some("My Skin"));
    assert_eq!(a1.as_deref(), Some("Cool Mapper"));

    // 2. Case-insensitive keys and extra whitespace
    let ini2 = "name   :   Spaced Skin   \nauthor:Spaced Author\n";
    let (n2, a2) = parse_skin_ini_metadata(ini2);
    assert_eq!(n2.as_deref(), Some("Spaced Skin"));
    assert_eq!(a2.as_deref(), Some("Spaced Author"));

    // 3. Trailing comments on the same line
    let ini3 = "Name: Comment Skin // this is a comment\nAuthor: Author // author comment\n";
    let (n3, a3) = parse_skin_ini_metadata(ini3);
    assert_eq!(n3.as_deref(), Some("Comment Skin"));
    assert_eq!(a3.as_deref(), Some("Author"));

    // 4. Commented-out lines
    let ini4 = "// Name: Fake Name\n# Name: Another Fake\n; Name: Semi Fake\nName: Real Name\n";
    let (n4, a4) = parse_skin_ini_metadata(ini4);
    assert_eq!(n4.as_deref(), Some("Real Name"));
    assert_eq!(a4, None);

    // 5. Multiple Name definitions (takes first)
    let ini5 = "Name: First Name\nName: Second Name\n";
    let (n5, _) = parse_skin_ini_metadata(ini5);
    assert_eq!(n5.as_deref(), Some("First Name"));

    // 6. Empty values
    let ini6 = "Name: \nAuthor:  \n";
    let (n6, a6) = parse_skin_ini_metadata(ini6);
    assert_eq!(n6, None);
    assert_eq!(a6, None);

    // 7. Empty content
    let (n7, a7) = parse_skin_ini_metadata("");
    assert_eq!(n7, None);
    assert_eq!(a7, None);

    // 8. UTF-8 BOM before [General]
    let ini8 = "\u{feff}[General]\nName: BOM Skin\nAuthor: BOM Author\n";
    let (n8, a8) = parse_skin_ini_metadata(ini8);
    assert_eq!(n8.as_deref(), Some("BOM Skin"));
    assert_eq!(a8.as_deref(), Some("BOM Author"));
}

#[test]
fn test_scan_stable_skins_robustness() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("osu!");
    let skins_dir = stable_root.join("Skins");
    fs::create_dir_all(&skins_dir).unwrap();

    // 1. Valid skin with skin.ini and UTF-8 BOM
    let skin1 = skins_dir.join("SkinWithBOM");
    fs::create_dir_all(&skin1).unwrap();
    fs::write(
        skin1.join("skin.ini"),
        "\u{feff}[General]\nName: BOM Skin\nAuthor: AuthorBOM\n",
    )
    .unwrap();
    fs::write(skin1.join("cursor.png"), b"data").unwrap();

    // 2. Skin without any ini or json (fallback to folder name and Universal)
    let skin2 = skins_dir.join("NoConfigSkin");
    fs::create_dir_all(&skin2).unwrap();
    fs::write(skin2.join("hitcircle.png"), b"data").unwrap();

    // 3. Non-directory file in Skins/ (should be ignored)
    fs::write(skins_dir.join("desktop.ini"), b"ignore me").unwrap();
    fs::write(skins_dir.join("thumbs.db"), b"ignore me").unwrap();

    let scanned = scan_stable_skins(&stable_root).expect("scan_stable_skins failed");
    assert_eq!(
        scanned.len(),
        2,
        "Only actual directories in Skins/ should be scanned"
    );

    let map: HashMap<_, _> = scanned.into_iter().map(|s| (s.name.clone(), s)).collect();
    let s1 = &map["BOM Skin"];
    assert_eq!(s1.name, "BOM Skin");
    assert_eq!(s1.creator, "AuthorBOM");
    assert_eq!(s1.classification, SkinClassification::Universal);
    assert!(s1.id.starts_with("stable:"));
    assert!(s1.id.ends_with(":SkinWithBOM"));

    let s2 = &map["NoConfigSkin"];
    assert_eq!(s2.name, "NoConfigSkin");
    assert_eq!(s2.creator, "Unknown");
    assert_eq!(s2.classification, SkinClassification::Universal);
    assert!(s2.id.starts_with("stable:"));
    assert!(s2.id.ends_with(":NoConfigSkin"));
}

// =========================================================================
// 4. WINDOWS HIDDEN ATTRIBUTE ON Data/r/ SCANNING CHALLENGE
// =========================================================================

#[test]
fn test_scan_stable_replays_with_windows_hidden_attributes() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("osu!");
    let replays_dir = root.join("Replays");
    let data_r_dir = root.join("Data").join("r");

    fs::create_dir_all(&replays_dir).unwrap();
    fs::create_dir_all(&data_r_dir).unwrap();

    let manual_replay = replays_dir.join("player - test (2025).osr");
    let auto_replay_1 = data_r_dir.join("c793369325f55467241d306eedbdf6fd.osr");
    let auto_replay_2 = data_r_dir.join("8a1be45fa14ed87ae8a014ec484d484a.OSR");
    let non_replay = data_r_dir.join("cache.dat");

    fs::write(&manual_replay, b"osr_bytes_1").unwrap();
    fs::write(&auto_replay_1, b"osr_bytes_2").unwrap();
    fs::write(&auto_replay_2, b"osr_bytes_3").unwrap();
    fs::write(&non_replay, b"ignore_me").unwrap();

    // On Windows, explicitly apply the FILE_ATTRIBUTE_HIDDEN and SYSTEM attributes using attrib
    #[cfg(windows)]
    {
        let data_dir = root.join("Data");

        // Mark Data directory as hidden (+h)
        let _ = std::process::Command::new("attrib")
            .args(["+h", &data_dir.to_string_lossy()])
            .status();

        // Mark Data/r directory as hidden (+h +s)
        let _ = std::process::Command::new("attrib")
            .args(["+h", "+s", &data_r_dir.to_string_lossy()])
            .status();

        // Mark auto_replay_1 file as hidden
        let _ = std::process::Command::new("attrib")
            .args(["+h", &auto_replay_1.to_string_lossy()])
            .status();
    }

    let found = scan_stable_replays(&root).expect("scan_stable_replays must succeed");

    assert_eq!(
        found.len(),
        3,
        "Must discover all 3 replays even when Data/r or Data or files have Windows HIDDEN/SYSTEM attributes"
    );

    let found_names: Vec<String> = found
        .iter()
        .filter_map(|p| p.file_name().and_then(|n| n.to_str()).map(String::from))
        .collect();

    assert!(found_names.contains(&"player - test (2025).osr".to_string()));
    assert!(found_names.contains(&"c793369325f55467241d306eedbdf6fd.osr".to_string()));
    assert!(found_names.contains(&"8a1be45fa14ed87ae8a014ec484d484a.OSR".to_string()));
}

#[test]
fn test_scan_stable_replays_missing_or_empty_directories() {
    let temp = tempdir().unwrap();
    let root = temp.path().join("empty_osu");
    fs::create_dir_all(&root).unwrap();

    // No Replays, no Data/r
    let empty_res = scan_stable_replays(&root).expect("Must return Ok(vec![]) for missing dirs");
    assert!(empty_res.is_empty());

    // Only empty Replays
    fs::create_dir_all(root.join("Replays")).unwrap();
    let res2 = scan_stable_replays(&root).unwrap();
    assert!(res2.is_empty());

    // Only empty Data/r
    fs::create_dir_all(root.join("Data").join("r")).unwrap();
    let res3 = scan_stable_replays(&root).unwrap();
    assert!(res3.is_empty());
}
