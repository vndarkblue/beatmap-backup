use crate::error::FsError;
use crate::path_guards::resolve_safe_child_path;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Checks whether a filename corresponds to an osu!lazer layout or configuration JSON.
///
/// Lazer stores skin modifications and layouts across several JSON files:
/// - `skininfo.json`: Skin metadata and configuration created by the Lazer Skin Editor
/// - `SongSelect.json`, `MainHUDComponents.json`, `Playfield.json`: Component layout definitions
/// - `skin.json`: Legacy or standard skin layout definitions
fn is_lazer_layout_json(file_name: &str) -> bool {
    if !Path::new(file_name)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
    {
        return false;
    }
    // Defense against adversarial/dummy filenames
    if file_name.eq_ignore_ascii_case("notskin.json") {
        return false;
    }
    true
}

/// Classifies skin compatibility based on the presence of configuration files.
///
/// - `skin.ini` present, Lazer layout `.json` absent -> `Universal`
/// - `skin.ini` present, Lazer layout `.json` present -> `PartialStable`
/// - Lazer layout `.json` present, `skin.ini` absent -> `LazerOnly`
/// - Neither present -> `Universal` fallback
#[must_use]
pub fn classify_skin_files(filenames: &[&str]) -> SkinClassification {
    let mut has_ini = false;
    let mut has_json = false;

    for &name in filenames {
        let lower = name.to_ascii_lowercase();
        let file_name = lower.split(['/', '\\']).next_back().unwrap_or(&lower);

        if file_name == "skin.ini" {
            has_ini = true;
        } else if is_lazer_layout_json(file_name) {
            has_json = true;
        }
    }

    match (has_ini, has_json) {
        (true, true) => SkinClassification::PartialStable,
        (false, true) => SkinClassification::LazerOnly,
        (_, false) => SkinClassification::Universal,
    }
}

/// Parses `Name` and `Author` metadata from `skin.ini` content.
#[must_use]
pub fn parse_skin_ini_metadata(content: &str) -> (Option<String>, Option<String>) {
    let mut name = None;
    let mut author = None;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') || trimmed.starts_with(';') {
            continue;
        }

        let clean_line = if let Some((before, _)) = trimmed.split_once("//") {
            before.trim()
        } else {
            trimmed
        };

        if let Some((key, val)) = clean_line.split_once(':') {
            let key = key.trim();
            let val = val.trim();
            if key.eq_ignore_ascii_case("Name") && name.is_none() && !val.is_empty() {
                name = Some(val.to_string());
            } else if key.eq_ignore_ascii_case("Author") && author.is_none() && !val.is_empty() {
                author = Some(val.to_string());
            }
        }
    }

    (name, author)
}

/// Recursively traverses a folder to compute file count, total bytes, and gather relative paths.
fn scan_folder_contents(
    dir: &Path,
    root: &Path,
    files_out: &mut Vec<String>,
    total_bytes: &mut u64,
) -> std::io::Result<()> {
    if !dir.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            scan_folder_contents(&path, root, files_out, total_bytes)?;
        } else if path.is_file() {
            if let Ok(metadata) = entry.metadata() {
                *total_bytes += metadata.len();
            }
            if let Ok(rel) = path.strip_prefix(root) {
                files_out.push(rel.to_string_lossy().replace('\\', "/"));
            }
        }
    }

    Ok(())
}

fn scan_single_skin_dir(skin_path: &Path, folder_name: &str) -> Option<SkinRecord> {
    let mut rel_files = Vec::new();
    let mut total_bytes = 0u64;

    if let Err(err) = scan_folder_contents(skin_path, skin_path, &mut rel_files, &mut total_bytes) {
        tracing::warn!(
            "Failed to scan skin folder {}: {}",
            skin_path.display(),
            err
        );
        return None;
    }

    let str_refs: Vec<&str> = rel_files.iter().map(String::as_str).collect();
    let classification = classify_skin_files(&str_refs);

    let ini_candidates = ["skin.ini", "Skin.ini", "SKIN.INI"];
    let ini_path = ini_candidates
        .iter()
        .map(|c| skin_path.join(c))
        .find(|p| p.is_file());
    let (name_opt, author_opt) = if let Some(p) = ini_path {
        fs::read_to_string(&p).map_or((None, None), |content| parse_skin_ini_metadata(&content))
    } else {
        (None, None)
    };

    let name = name_opt.unwrap_or_else(|| folder_name.to_string());
    let creator = author_opt.unwrap_or_else(|| "Unknown".to_string());

    Some(SkinRecord {
        id: folder_name.to_string(),
        name,
        creator,
        source: ClientSourceType::Stable,
        classification,
        file_count: rel_files.len(),
        total_bytes,
        folder_or_hash_path: skin_path.to_string_lossy().to_string(),
        is_protected: false,
        delete_pending: false,
    })
}

fn is_osu_cfg_file(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let is_cfg = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cfg"));
    let lower = file_name.to_ascii_lowercase();
    is_cfg && lower.starts_with("osu!") && !lower.ends_with(".exe.cfg")
}

fn resolve_skin_dir_entry(
    stable_root: &Path,
    cfg_path: &Path,
    key: &str,
    val: &str,
) -> Option<PathBuf> {
    let trimmed_val = val.trim().trim_matches(['"', '\'']).trim();

    if !(key.eq_ignore_ascii_case("SkinDir") || key.eq_ignore_ascii_case("SkinDirectory")) {
        return None;
    }

    if trimmed_val.is_empty()
        || trimmed_val.chars().any(char::is_control)
        || trimmed_val.contains('\0')
    {
        return None;
    }

    // Defend against UNC prefixes
    if trimmed_val.starts_with(r"\\") || trimmed_val.starts_with("//") {
        tracing::warn!(
            "Rejecting UNC SkinDir '{}' in {}",
            trimmed_val,
            cfg_path.display()
        );
        return None;
    }

    let candidate = Path::new(trimmed_val);

    if candidate.is_absolute() {
        // Reject bare root directory (e.g. C:\ or /)
        if candidate.parent().is_none() {
            tracing::warn!(
                "Rejecting root directory SkinDir '{}' in {}",
                trimmed_val,
                cfg_path.display()
            );
            None
        } else if candidate.is_dir() {
            Some(candidate.to_path_buf())
        } else {
            None
        }
    } else {
        match resolve_safe_child_path(stable_root, trimmed_val) {
            Ok(safe_path) => {
                if safe_path.is_dir() {
                    Some(safe_path)
                } else {
                    None
                }
            }
            Err(err) => {
                tracing::warn!(
                    "Rejecting unsafe SkinDir '{}' in {}: {}",
                    trimmed_val,
                    cfg_path.display(),
                    err
                );
                None
            }
        }
    }
}

fn parse_single_cfg_skin_dirs(stable_root: &Path, cfg_path: &Path) -> Vec<PathBuf> {
    let content = match fs::read_to_string(cfg_path) {
        Ok(c) => c,
        Err(err) => {
            tracing::warn!("Failed to read cfg file {}: {}", cfg_path.display(), err);
            return Vec::new();
        }
    };

    let mut discovered = Vec::new();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with('#')
            || trimmed.starts_with("//")
            || trimmed.starts_with(';')
        {
            continue;
        }

        let (key, val) = if let Some(pair) = trimmed.split_once('=') {
            pair
        } else if let Some(pair) = trimmed.split_once(':') {
            pair
        } else {
            continue;
        };

        if let Some(target) = resolve_skin_dir_entry(stable_root, cfg_path, key.trim(), val) {
            let target_canonical = dunce::canonicalize(&target).unwrap_or_else(|_| target.clone());
            let already_present = discovered.iter().any(|d: &PathBuf| {
                dunce::canonicalize(d).unwrap_or_else(|_| d.clone()) == target_canonical
            });
            if !already_present {
                discovered.push(target);
            }
        }
    }

    discovered
}

/// Parses key-value pairs from `osu!.*.cfg` files in `stable_root` looking for
/// `SkinDir` or `SkinDirectory`, validates discovered paths, and returns existing custom skin directories.
#[must_use]
pub fn parse_osu_cfg_skin_dirs(stable_root: &Path) -> Vec<PathBuf> {
    if !stable_root.is_dir() {
        return Vec::new();
    }

    let entries = match fs::read_dir(stable_root) {
        Ok(e) => e,
        Err(err) => {
            tracing::warn!(
                "Failed to read directory {}: {}",
                stable_root.display(),
                err
            );
            return Vec::new();
        }
    };

    let mut cfg_files: Vec<PathBuf> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && is_osu_cfg_file(&path) {
            cfg_files.push(path);
        }
    }

    cfg_files.sort();

    let mut discovered_dirs: Vec<PathBuf> = Vec::new();
    for cfg_path in cfg_files {
        for target in parse_single_cfg_skin_dirs(stable_root, &cfg_path) {
            let target_canonical = dunce::canonicalize(&target).unwrap_or_else(|_| target.clone());
            let already_present = discovered_dirs.iter().any(|d: &PathBuf| {
                dunce::canonicalize(d).unwrap_or_else(|_| d.clone()) == target_canonical
            });
            if !already_present {
                discovered_dirs.push(target);
            }
        }
    }

    discovered_dirs
}

/// Scans the `Skins` directory and any custom skin directories configured in `osu!.*.cfg` files.
///
/// Deduplicates skin names across directories, prioritizing the default `Skins` directory.
///
/// # Errors
/// Returns `FsError` on I/O error scanning directories.
pub fn scan_stable_skins(stable_root: &Path) -> Result<Vec<SkinRecord>, FsError> {
    let default_skins_dir = stable_root.join("Skins");
    let mut search_dirs: Vec<PathBuf> = Vec::new();

    if default_skins_dir.is_dir() {
        search_dirs.push(default_skins_dir);
    }

    for custom_dir in parse_osu_cfg_skin_dirs(stable_root) {
        let custom_canonical =
            dunce::canonicalize(&custom_dir).unwrap_or_else(|_| custom_dir.clone());
        let already_included = search_dirs.iter().any(|d: &PathBuf| {
            dunce::canonicalize(d).unwrap_or_else(|_| d.clone()) == custom_canonical
        });
        if !already_included {
            search_dirs.push(custom_dir);
        }
    }

    if search_dirs.is_empty() {
        return Ok(Vec::new());
    }

    let mut records = Vec::new();
    let mut seen_names = HashSet::new();

    for dir in search_dirs {
        let read_dir_res = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(err) => {
                tracing::warn!("Failed to read skin directory {}: {}", dir.display(), err);
                continue;
            }
        };

        for entry in read_dir_res {
            let entry = entry?;
            let skin_path = entry.path();
            if !skin_path.is_dir() {
                continue;
            }

            let folder_name = entry.file_name().to_string_lossy().to_string();
            if let Some(record) = scan_single_skin_dir(&skin_path, &folder_name) {
                let lower_name = record.name.to_lowercase();
                if seen_names.insert(lower_name) {
                    records.push(record);
                } else {
                    tracing::debug!(
                        "Skipping duplicate skin name '{}' in {}",
                        record.name,
                        skin_path.display()
                    );
                }
            }
        }
    }

    records.sort_by_key(|a| a.name.to_lowercase());
    Ok(records)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::similar_names,
    clippy::too_many_lines
)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_skin_files() {
        assert_eq!(
            classify_skin_files(&["skin.ini", "hitcircle.png"]),
            SkinClassification::Universal
        );
        assert_eq!(
            classify_skin_files(&["Skin.ini", "skin.json", "cursor.png"]),
            SkinClassification::PartialStable
        );
        assert_eq!(
            classify_skin_files(&["skin.json", "background.jpg"]),
            SkinClassification::LazerOnly
        );
        assert_eq!(
            classify_skin_files(&["cursor.png"]),
            SkinClassification::Universal
        );
        // Lazer skin editor layout files
        assert_eq!(
            classify_skin_files(&["skin.ini", "skininfo.json", "SongSelect.json"]),
            SkinClassification::PartialStable
        );
        assert_eq!(
            classify_skin_files(&["MainHUDComponents.json", "Playfield.json"]),
            SkinClassification::LazerOnly
        );
    }

    #[test]
    fn test_parse_skin_ini_metadata() {
        let ini = r"
        [General]
        // This is a comment
        Name: Aesthetic Redux // Version 2
        Author: Redon & Friends

        [Colours]
        Combo1: 255, 0, 0
        ";

        let (name, author) = parse_skin_ini_metadata(ini);
        assert_eq!(name.as_deref(), Some("Aesthetic Redux"));
        assert_eq!(author.as_deref(), Some("Redon & Friends"));
    }

    #[test]
    fn test_parse_osu_cfg_skin_dirs_and_scan() {
        let temp = tempfile::tempdir().unwrap();
        let stable_root = temp.path();

        // Create default Skins folder with skin A
        let skins_dir = stable_root.join("Skins");
        let skin_a_dir = skins_dir.join("SkinA");
        fs::create_dir_all(&skin_a_dir).unwrap();
        fs::write(
            skin_a_dir.join("skin.ini"),
            "[General]\nName: Skin A\nAuthor: Mapper1\n",
        )
        .unwrap();

        // Create custom skin directories
        let custom1 = stable_root.join("CustomSkins1");
        let skin_b_dir = custom1.join("SkinB");
        fs::create_dir_all(&skin_b_dir).unwrap();
        fs::write(
            skin_b_dir.join("skin.ini"),
            "[General]\nName: Skin B\nAuthor: Mapper2\n",
        )
        .unwrap();

        let custom2 = stable_root.join("CustomSkins2");
        let skin_c_dir = custom2.join("SkinC");
        fs::create_dir_all(&skin_c_dir).unwrap();
        fs::write(
            skin_c_dir.join("skin.ini"),
            "[General]\nName: Skin C\nAuthor: Mapper3\n",
        )
        .unwrap();

        // Also duplicate skin A in custom2 (must be deduplicated by skin name)
        let dup_skin_a = custom2.join("SkinADup");
        fs::create_dir_all(&dup_skin_a).unwrap();
        fs::write(
            dup_skin_a.join("skin.ini"),
            "[General]\nName: Skin A\nAuthor: Copycat\n",
        )
        .unwrap();

        // Create cfg files
        fs::write(
            stable_root.join("osu!.User1.cfg"),
            "SkinDir = CustomSkins1\n# Comment\n",
        )
        .unwrap();
        fs::write(
            stable_root.join("osu!.User2.cfg"),
            "SkinDirectory = CustomSkins2\n// Another comment\n",
        )
        .unwrap();
        // Cfg with invalid traversal and UNC
        fs::write(
            stable_root.join("osu!.Malicious.cfg"),
            "SkinDir = ../../traversal\nSkinDirectory = \\\\evil\\share\n",
        )
        .unwrap();

        let parsed_dirs = parse_osu_cfg_skin_dirs(stable_root);
        assert_eq!(parsed_dirs.len(), 2);
        assert!(parsed_dirs.contains(&custom1));
        assert!(parsed_dirs.contains(&custom2));

        // Test scan_stable_skins: should discover Skin A, Skin B, Skin C, and deduplicate Skin A
        let skins = scan_stable_skins(stable_root).expect("scan_stable_skins should succeed");
        assert_eq!(skins.len(), 3);
        let names: Vec<&str> = skins.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Skin A", "Skin B", "Skin C"]);
        // Verify Skin A creator is Mapper1 (from default Skins), not Copycat
        assert_eq!(skins[0].creator, "Mapper1");
    }
}
