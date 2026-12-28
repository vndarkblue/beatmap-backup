#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::uninlined_format_args,
    clippy::too_many_lines,
    clippy::similar_names
)]

use bb_core::models::skin::SkinClassification;
use bb_fs::{
    extract_archive_to_folder, extract_osk, extract_osz, package_beatmap_osz, package_skin_osk,
    parse_osu_cfg_skin_dirs, scan_stable_replays, scan_stable_skins,
};
use std::fs::{self, File};
use std::io::Write;
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

#[test]
fn test_package_and_extract_skin_osk_roundtrip() {
    let temp = tempdir().unwrap();
    let src_dir = temp.path().join("MyCustomSkin");
    fs::create_dir_all(src_dir.join("elements")).unwrap();

    let skin_ini_content = "[General]\nName: Cool Skin\nAuthor: SkinMaster\n";
    fs::write(src_dir.join("skin.ini"), skin_ini_content).unwrap();
    fs::write(src_dir.join("cursor.png"), b"fake_cursor_bytes").unwrap();
    fs::write(
        src_dir.join("elements").join("hitcircle.png"),
        b"fake_hitcircle_bytes",
    )
    .unwrap();

    let osk_path = temp.path().join("CoolSkin.osk");
    let _ = package_skin_osk(&src_dir, &osk_path).expect("Packaging .osk failed");
    assert!(osk_path.exists());

    let extract_dir = temp.path().join("ExtractedSkin");
    extract_osk(&osk_path, &extract_dir).expect("Extracting .osk failed");

    assert_eq!(
        fs::read_to_string(extract_dir.join("skin.ini")).unwrap(),
        skin_ini_content
    );
    assert_eq!(
        fs::read(extract_dir.join("cursor.png")).unwrap(),
        b"fake_cursor_bytes"
    );
    assert_eq!(
        fs::read(extract_dir.join("elements").join("hitcircle.png")).unwrap(),
        b"fake_hitcircle_bytes"
    );
}

#[test]
fn test_package_and_extract_beatmap_osz_roundtrip() {
    let temp = tempdir().unwrap();
    let src_dir = temp.path().join("12345 Artist - Title");
    fs::create_dir_all(&src_dir).unwrap();

    fs::write(src_dir.join("audio.mp3"), b"mp3_data_header").unwrap();
    fs::write(src_dir.join("bg.jpg"), b"jpg_data_header").unwrap();
    fs::write(
        src_dir.join("Artist - Title (Mapper) [Hard].osu"),
        b"osu file format v14\n",
    )
    .unwrap();

    let osz_path = temp.path().join("12345 Artist - Title.osz");
    package_beatmap_osz(&src_dir, &osz_path).expect("Packaging .osz failed");
    assert!(osz_path.exists());

    let extract_dir = temp.path().join("ExtractedSet");
    extract_osz(&osz_path, &extract_dir).expect("Extracting .osz failed");

    assert_eq!(
        fs::read(extract_dir.join("audio.mp3")).unwrap(),
        b"mp3_data_header"
    );
    assert_eq!(
        fs::read(extract_dir.join("bg.jpg")).unwrap(),
        b"jpg_data_header"
    );
    assert_eq!(
        fs::read(extract_dir.join("Artist - Title (Mapper) [Hard].osu")).unwrap(),
        b"osu file format v14\n"
    );
}

#[test]
fn test_extract_zip_slip_rejection() {
    let temp = tempdir().unwrap();
    let malicious_zip_path = temp.path().join("malicious.zip");

    // Construct a ZIP with path traversal entry
    {
        let file = File::create(&malicious_zip_path).unwrap();
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        zip.start_file("../pwned.txt", options).unwrap();
        zip.write_all(b"attack payload").unwrap();

        zip.finish().unwrap();
    }

    let extract_dir = temp.path().join("extract_sandbox");
    let result = extract_archive_to_folder(&malicious_zip_path, &extract_dir);

    assert!(result.is_err(), "Zip-Slip attack must be rejected");
    assert!(
        !temp.path().join("pwned.txt").exists(),
        "Pwned file must not be written outside extraction directory"
    );
}

#[test]
fn test_scan_stable_skins_comprehensive() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("osu!");
    let skins_dir = stable_root.join("Skins");

    // 1. Universal skin
    let skin1_dir = skins_dir.join("UniversalSkin");
    fs::create_dir_all(&skin1_dir).unwrap();
    fs::write(
        skin1_dir.join("skin.ini"),
        "[General]\nName: Universal Skin\nAuthor: Author1\n",
    )
    .unwrap();
    fs::write(skin1_dir.join("cursor.png"), b"123").unwrap();

    // 2. Partial stable skin (has skin.ini AND skin.json)
    let skin2_dir = skins_dir.join("PartialSkin");
    fs::create_dir_all(&skin2_dir).unwrap();
    fs::write(
        skin2_dir.join("skin.ini"),
        "[General]\nName: Partial Skin\nAuthor: Author2\n",
    )
    .unwrap();
    fs::write(skin2_dir.join("skin.json"), b"{}").unwrap();

    // 3. Lazer only skin (has skin.json only)
    let skin3_dir = skins_dir.join("LazerSkin");
    fs::create_dir_all(&skin3_dir).unwrap();
    fs::write(skin3_dir.join("skin.json"), b"{\"layout\": \"modern\"}").unwrap();

    let skins = scan_stable_skins(&stable_root).expect("scan_stable_skins failed");
    assert_eq!(skins.len(), 3);

    let skin_map: std::collections::HashMap<_, _> =
        skins.into_iter().map(|s| (s.name.clone(), s)).collect();

    let s1 = &skin_map["Universal Skin"];
    assert_eq!(s1.name, "Universal Skin");
    assert_eq!(s1.creator, "Author1");
    assert_eq!(s1.classification, SkinClassification::Universal);
    assert_eq!(s1.file_count, 2);
    assert!(s1.id.ends_with(":UniversalSkin"));

    let s2 = &skin_map["Partial Skin"];
    assert_eq!(s2.name, "Partial Skin");
    assert_eq!(s2.creator, "Author2");
    assert_eq!(s2.classification, SkinClassification::PartialStable);
    assert!(s2.id.ends_with(":PartialSkin"));

    let s3 = &skin_map["LazerSkin"];
    assert_eq!(s3.name, "LazerSkin");
    assert_eq!(s3.creator, "Unknown");
    assert_eq!(s3.classification, SkinClassification::LazerOnly);
    assert!(s3.id.ends_with(":LazerSkin"));
}

#[test]
fn test_scan_stable_replays_comprehensive() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("osu!");
    let replays_dir = stable_root.join("Replays");
    let data_r_dir = stable_root.join("Data").join("r");

    fs::create_dir_all(&replays_dir).unwrap();
    fs::create_dir_all(&data_r_dir).unwrap();

    fs::write(replays_dir.join("manual_save.osr"), b"data1").unwrap();
    fs::write(replays_dir.join("scores.db"), b"not_a_replay").unwrap();
    fs::write(data_r_dir.join("auto_save_1.osr"), b"data2").unwrap();
    fs::write(data_r_dir.join("auto_save_2.OSR"), b"data3").unwrap();

    let replays = scan_stable_replays(&stable_root).expect("scan_stable_replays failed");
    assert_eq!(replays.len(), 3);
}

#[test]
fn test_scan_stable_skins_with_custom_cfg_skin_dirs() {
    let temp = tempdir().unwrap();
    let stable_root = temp.path().join("osu!");
    let default_skins_dir = stable_root.join("Skins");
    let custom_skins_dir = stable_root.join("MyCustomSkins");

    // 1. Create a default skin in Skins/
    let default_skin = default_skins_dir.join("DefaultSkin");
    fs::create_dir_all(&default_skin).unwrap();
    fs::write(
        default_skin.join("skin.ini"),
        "[General]\nName: Default Skin\nAuthor: DefaultMaker\n",
    )
    .unwrap();
    fs::write(default_skin.join("cursor.png"), b"cursor1").unwrap();

    // 2. Create a custom skin in MyCustomSkins/
    let custom_skin = custom_skins_dir.join("CustomSkin");
    fs::create_dir_all(&custom_skin).unwrap();
    fs::write(
        custom_skin.join("skin.ini"),
        "[General]\nName: Custom Skin\nAuthor: CustomMaker\n",
    )
    .unwrap();
    fs::write(custom_skin.join("cursor.png"), b"cursor2").unwrap();

    // 3. Create a duplicate skin in MyCustomSkins/ with same name "Default Skin"
    let dup_skin = custom_skins_dir.join("DefaultSkinDup");
    fs::create_dir_all(&dup_skin).unwrap();
    fs::write(
        dup_skin.join("skin.ini"),
        "[General]\nName: Default Skin\nAuthor: DuplicateMaker\n",
    )
    .unwrap();

    // 4. Create osu!.TestUser.cfg pointing to MyCustomSkins via SkinDir
    fs::write(
        stable_root.join("osu!.TestUser.cfg"),
        "SkinDir = MyCustomSkins\n",
    )
    .unwrap();

    // Verify parse_osu_cfg_skin_dirs finds MyCustomSkins
    let discovered = parse_osu_cfg_skin_dirs(&stable_root);
    assert_eq!(discovered.len(), 1);
    assert_eq!(
        dunce::canonicalize(&discovered[0]).unwrap(),
        dunce::canonicalize(&custom_skins_dir).unwrap()
    );

    // Verify scan_stable_skins finds all 3 distinct skin directories (no silent drop by name under Spec 004 A6)
    let skins = scan_stable_skins(&stable_root).expect("scan_stable_skins failed");
    assert_eq!(skins.len(), 3);

    let default_creators: Vec<&str> = skins
        .iter()
        .filter(|s| s.name == "Default Skin")
        .map(|s| s.creator.as_str())
        .collect();
    assert!(default_creators.contains(&"DefaultMaker"));
    assert!(default_creators.contains(&"DuplicateMaker"));
    assert!(skins
        .iter()
        .any(|s| s.name == "Custom Skin" && s.creator == "CustomMaker"));
}
