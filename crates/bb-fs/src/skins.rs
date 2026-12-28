use crate::error::FsError;
use crate::path_guards::resolve_safe_child_path;
use bb_core::models::backup::ClientSourceType;
use bb_core::models::skin::{SkinClassification, SkinRecord};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Outcome of inspecting `skininfo.json` or Realm `instantiation_info` (`FR-01`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkinInfoParseOutcome {
    NotPresent,
    LegacyCompatible,
    ModernLazerOnly,
    Malformed,
}

fn is_path_symlink_or_reparse(path: &Path, is_symlink_hint: bool) -> std::io::Result<bool> {
    if is_symlink_hint {
        return Ok(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        let meta = fs::symlink_metadata(path)?;
        Ok((meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
    }
    #[cfg(not(windows))]
    {
        Ok(fs::symlink_metadata(path)?.file_type().is_symlink())
    }
}

/// Checks without following symlinks whether `entry` is a symlink or Windows NTFS reparse point (`FR-04`).
///
/// # Errors
/// Returns `std::io::Error` if metadata cannot be queried.
pub fn is_symlink_or_reparse_point(entry: &std::fs::DirEntry) -> std::io::Result<bool> {
    let ft = entry.file_type()?;
    is_path_symlink_or_reparse(&entry.path(), ft.is_symlink())
}

/// Shared `skin.ini` byte decoder for Stable & Lazer (UTF-8 BOM strip + lossy fallback) (`FR-02`).
#[must_use]
pub fn decode_skin_ini_bytes(bytes: &[u8]) -> String {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    String::from_utf8_lossy(stripped).into_owned()
}

/// Parses root `skininfo.json` bytes according to the `FR-01` decision table.
#[must_use]
pub fn parse_skininfo_json_bytes(bytes: &[u8]) -> SkinInfoParseOutcome {
    let stripped = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    let Ok(val) = serde_json::from_slice::<serde_json::Value>(stripped) else {
        tracing::warn!("Malformed skininfo.json: invalid JSON syntax");
        return SkinInfoParseOutcome::Malformed;
    };
    let Some(obj) = val.as_object() else {
        tracing::warn!("Malformed skininfo.json: root is not a JSON object");
        return SkinInfoParseOutcome::Malformed;
    };

    let inst_val = obj
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("InstantiationInfo"))
        .map(|(_, v)| v);

    match inst_val {
        None | Some(serde_json::Value::Null) => SkinInfoParseOutcome::LegacyCompatible,
        Some(serde_json::Value::String(s)) => classify_instantiation_str_inner(s),
        Some(_) => {
            tracing::warn!("Malformed skininfo.json: InstantiationInfo is not a string");
            SkinInfoParseOutcome::Malformed
        }
    }
}

fn classify_instantiation_str_inner(raw: &str) -> SkinInfoParseOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return SkinInfoParseOutcome::LegacyCompatible;
    }
    let type_name = trimmed.split(',').next().unwrap_or(trimmed).trim();
    if type_name.eq_ignore_ascii_case("osu.Game.Skinning.LegacySkin")
        || type_name.eq_ignore_ascii_case("LegacySkin")
    {
        SkinInfoParseOutcome::LegacyCompatible
    } else {
        SkinInfoParseOutcome::ModernLazerOnly
    }
}

fn normalize_rel_posix(rel_path: &str) -> String {
    rel_path
        .replace('\\', "/")
        .trim_start_matches('/')
        .to_string()
}

/// Returns `true` if `rel_path` is an OS junk file (`Thumbs.db`, `.DS_Store`, `Desktop.ini`, `__MACOSX`) (`FR-05`).
#[must_use]
pub fn is_os_junk_entry(rel_path: &str) -> bool {
    let norm = normalize_rel_posix(rel_path);
    if norm.is_empty() {
        return true;
    }
    for segment in norm.split('/') {
        if segment.eq_ignore_ascii_case("__macosx") {
            return true;
        }
    }
    let base = norm.rsplit('/').next().unwrap_or(&norm);
    base.eq_ignore_ascii_case("thumbs.db")
        || base.eq_ignore_ascii_case("ehthumbs.db")
        || base.eq_ignore_ascii_case("desktop.ini")
        || base.eq_ignore_ascii_case(".ds_store")
}

/// Returns `true` if `rel_path` is one of the 4 root-level Lazer layout JSONs (`FR-01`).
#[must_use]
pub fn is_root_lazer_layout_json(rel_path: &str) -> bool {
    let norm = normalize_rel_posix(rel_path);
    if norm.contains('/') {
        return false;
    }
    norm.eq_ignore_ascii_case("mainhudcomponents.json")
        || norm.eq_ignore_ascii_case("songselect.json")
        || norm.eq_ignore_ascii_case("playfield.json")
        || norm.eq_ignore_ascii_case("skin.json")
}

/// Returns `true` if `rel_path` is root-level `skin.ini` (case-insensitive) (`FR-01`).
#[must_use]
pub fn is_root_skin_ini(rel_path: &str) -> bool {
    let norm = normalize_rel_posix(rel_path);
    !norm.contains('/') && norm.eq_ignore_ascii_case("skin.ini")
}

/// Returns `true` if `rel_path` is root-level `skininfo.json` (case-insensitive) (`FR-01`).
#[must_use]
pub fn is_root_skininfo_json(rel_path: &str) -> bool {
    let norm = normalize_rel_posix(rel_path);
    !norm.contains('/') && norm.eq_ignore_ascii_case("skininfo.json")
}

/// Classifies skin compatibility using root entries and `SkinInfoParseOutcome` (`FR-01`).
#[must_use]
pub fn classify_skin_entries(
    rel_paths: &[&str],
    instantiation: SkinInfoParseOutcome,
) -> SkinClassification {
    let mut has_ini = false;
    let mut has_layout_json = false;
    let mut has_skininfo_json = false;

    for &raw in rel_paths {
        if is_root_skin_ini(raw) {
            has_ini = true;
        } else if is_root_lazer_layout_json(raw) {
            has_layout_json = true;
        } else if is_root_skininfo_json(raw) {
            has_skininfo_json = true;
        }
    }

    match instantiation {
        SkinInfoParseOutcome::ModernLazerOnly => SkinClassification::LazerOnly,
        SkinInfoParseOutcome::Malformed => {
            if has_ini {
                SkinClassification::PartialStable
            } else {
                SkinClassification::LazerOnly
            }
        }
        SkinInfoParseOutcome::NotPresent | SkinInfoParseOutcome::LegacyCompatible => {
            match (has_ini, has_layout_json, has_skininfo_json) {
                (true, true, _) => SkinClassification::PartialStable,
                (true, false, _) | (false, false, false) => SkinClassification::Universal,
                (false, true, _) | (false, false, true) => SkinClassification::LazerOnly,
            }
        }
    }
}

/// Normalizes a skin display name (`trim -> Unicode NFC -> Unicode lowercase`) (`FR-02`).
#[must_use]
pub fn normalize_skin_name(raw: &str) -> String {
    raw.trim().nfc().collect::<String>().to_lowercase()
}

/// Canonicalizes `skin.ini` gameplay semantics (excluding comments, whitespace, `Name`, `Author`) (`FR-02`).
#[must_use]
pub fn canonicalize_skin_ini_semantics(content: &str) -> String {
    let mut lines = Vec::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("//")
            || trimmed.starts_with('#')
            || trimmed.starts_with(';')
        {
            continue;
        }
        let clean = trimmed
            .split_once("//")
            .map_or(trimmed, |(before, _)| before.trim());
        if clean.is_empty() {
            continue;
        }
        if clean.starts_with('[') && clean.ends_with(']') {
            lines.push(clean.to_ascii_lowercase());
        } else if let Some((k, v)) = clean.split_once(':') {
            let key = k.trim();
            if key.eq_ignore_ascii_case("Name") || key.eq_ignore_ascii_case("Author") {
                continue;
            }
            lines.push(format!("{}:{}", key.to_ascii_lowercase(), v.trim()));
        } else {
            lines.push(clean.to_string());
        }
    }
    lines.join("\n")
}

/// Computes deterministic SHA-256 `content_fingerprint` across non-config assets and required root `skin.ini` (`FR-02`).
#[must_use]
pub fn compute_skin_content_fingerprint(
    non_config_assets: &[(String, String)],
    skin_ini_content: Option<&str>,
) -> Option<String> {
    let ini = skin_ini_content?;
    let mut normalized: Vec<(String, String)> = Vec::new();
    for (raw_rel, hash) in non_config_assets {
        let posix = normalize_rel_posix(raw_rel);
        if posix.is_empty()
            || is_os_junk_entry(&posix)
            || is_root_skin_ini(&posix)
            || is_root_skininfo_json(&posix)
            || is_root_lazer_layout_json(&posix)
        {
            continue;
        }
        let lower_nfc = posix.nfc().collect::<String>().to_lowercase();
        normalized.push((lower_nfc, hash.trim().to_ascii_lowercase()));
    }

    if normalized.is_empty() {
        return None;
    }

    normalized.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut hasher = Sha256::new();
    hasher.update(b"osu!backup:skin_fp:v1\n");
    for (lower_nfc, sha_hex) in normalized {
        hasher.update(lower_nfc.as_bytes());
        hasher.update(b"\0");
        hasher.update(sha_hex.as_bytes());
        hasher.update(b"\n");
    }
    hasher.update(b"skin.ini\0");
    hasher.update(canonicalize_skin_ini_semantics(ini).as_bytes());
    Some(format!("{:x}", hasher.finalize()))
}

/// Builds uniform Stable skin ID: `"stable:<sha256_prefix16(canonical_parent_root)>:<folder_name>"` (`FR-03`).
#[must_use]
pub fn build_stable_skin_id(canonical_parent_root: &Path, folder_name: &str) -> String {
    let mut hasher = Sha256::new();
    let root_norm = canonical_parent_root.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let root_key = root_norm.to_lowercase();
    #[cfg(not(windows))]
    let root_key = root_norm;
    hasher.update(root_key.as_bytes());
    let hex = format!("{:x}", hasher.finalize());
    format!("stable:{}:{folder_name}", &hex[..16])
}

/// Builds uniform Lazer skin ID: `"lazer:<uuid_lowercase>"` (`FR-03`).
#[must_use]
pub fn build_lazer_skin_id(uuid: &str) -> String {
    format!("lazer:{}", uuid.trim().to_ascii_lowercase())
}

fn find_region1_default_skins_dir(stable_root: &Path) -> Option<PathBuf> {
    let exact = stable_root.join("Skins");
    if exact.is_dir() {
        return Some(exact);
    }
    let entries = fs::read_dir(stable_root).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let p = e.path();
            (name.eq_ignore_ascii_case("skins") && p.is_dir()).then_some(p)
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Region 1: resolves authorized canonical Stable skin roots (`<stable_root>/skins` + `SkinDir`s) (`FR-04`).
#[must_use]
pub fn resolve_authorized_stable_skin_roots(stable_root: &Path) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut seen: HashSet<PathBuf> = HashSet::new();

    if let Some(default_dir) = find_region1_default_skins_dir(stable_root) {
        let canon = dunce::canonicalize(&default_dir).unwrap_or(default_dir);
        if seen.insert(canon.clone()) {
            roots.push(canon);
        }
    }

    for custom_dir in parse_osu_cfg_skin_dirs(stable_root) {
        let canon = dunce::canonicalize(&custom_dir).unwrap_or(custom_dir);
        if seen.insert(canon.clone()) {
            roots.push(canon);
        }
    }

    roots
}

/// Region 2: validates `candidate_skin_dir` is a direct non-symlink child of an authorized root (`FR-04`).
///
/// # Errors
/// Returns `FsError` if containment or symlink checks fail.
pub fn validate_authorized_stable_skin_dir(
    stable_root: &Path,
    candidate_skin_dir: &Path,
) -> Result<PathBuf, FsError> {
    if !candidate_skin_dir.exists() {
        return Err(FsError::UnreadableSourceAsset {
            path: candidate_skin_dir.to_path_buf(),
            reason: "Skin directory not found on disk".to_string(),
        });
    }
    if is_path_symlink_or_reparse(candidate_skin_dir, false)? {
        return Err(FsError::SymlinkRejected(candidate_skin_dir.to_path_buf()));
    }
    if !candidate_skin_dir.is_dir() {
        return Err(FsError::UnreadableSourceAsset {
            path: candidate_skin_dir.to_path_buf(),
            reason: "Skin path is not a directory".to_string(),
        });
    }

    let canon_dir = dunce::canonicalize(candidate_skin_dir)?;
    let Some(canon_parent) = canon_dir.parent() else {
        return Err(FsError::PathGuard(
            crate::error::PathGuardError::PathTraversalAttempt,
        ));
    };

    let authorized_roots = resolve_authorized_stable_skin_roots(stable_root);
    if authorized_roots.iter().any(|r| r == canon_parent) {
        Ok(canon_dir)
    } else {
        Err(FsError::PathGuard(
            crate::error::PathGuardError::PathTraversalAttempt,
        ))
    }
}

/// Classifies skin compatibility based on the presence of root configuration files.
#[must_use]
pub fn classify_skin_files(filenames: &[&str]) -> SkinClassification {
    classify_skin_entries(filenames, SkinInfoParseOutcome::NotPresent)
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

fn hash_file_sha256(path: &Path) -> std::io::Result<String> {
    let mut file = fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 8192];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

struct ScannedSkinFiles {
    rel_files: Vec<String>,
    non_config_hashes: Vec<(String, String)>,
    total_bytes: u64,
    has_nested_symlink_or_unreadable: bool,
    root_skin_ini_candidates: Vec<(String, PathBuf)>,
    root_skininfo_candidates: Vec<(String, PathBuf)>,
}

fn scan_folder_contents(
    dir: &Path,
    root: &Path,
    out: &mut ScannedSkinFiles,
) -> std::io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        if is_symlink_or_reparse_point(&entry)? {
            out.has_nested_symlink_or_unreadable = true;
            continue;
        }
        let ft = entry.file_type()?;
        let path = entry.path();
        if ft.is_dir() {
            scan_folder_contents(&path, root, out)?;
        } else if ft.is_file() {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel_posix = rel.to_string_lossy().replace('\\', "/");
            if is_os_junk_entry(&rel_posix) {
                continue;
            }
            if let Ok(meta) = entry.metadata() {
                out.total_bytes = out.total_bytes.saturating_add(meta.len());
            } else {
                out.has_nested_symlink_or_unreadable = true;
                continue;
            }
            if is_root_skin_ini(&rel_posix) {
                out.root_skin_ini_candidates
                    .push((rel_posix.clone(), path.clone()));
            } else if is_root_skininfo_json(&rel_posix) {
                out.root_skininfo_candidates
                    .push((rel_posix.clone(), path.clone()));
            } else if !is_root_lazer_layout_json(&rel_posix) {
                match hash_file_sha256(&path) {
                    Ok(h) => out.non_config_hashes.push((rel_posix.clone(), h)),
                    Err(_) => out.has_nested_symlink_or_unreadable = true,
                }
            }
            out.rel_files.push(rel_posix);
        }
    }
    Ok(())
}

fn scan_single_skin_dir(
    canonical_parent_root: &Path,
    skin_path: &Path,
    folder_name: &str,
) -> Option<SkinRecord> {
    let mut scanned = ScannedSkinFiles {
        rel_files: Vec::new(),
        non_config_hashes: Vec::new(),
        total_bytes: 0,
        has_nested_symlink_or_unreadable: false,
        root_skin_ini_candidates: Vec::new(),
        root_skininfo_candidates: Vec::new(),
    };

    if let Err(err) = scan_folder_contents(skin_path, skin_path, &mut scanned) {
        tracing::warn!(
            "Failed to scan skin folder {}: {}",
            skin_path.display(),
            err
        );
        return None;
    }

    if scanned.rel_files.is_empty() {
        return None;
    }

    scanned
        .root_skin_ini_candidates
        .sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    scanned
        .root_skininfo_candidates
        .sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));

    let mut skin_ini_unreadable = false;
    let skin_ini_text = if let Some((_, ini_path)) = scanned.root_skin_ini_candidates.first() {
        if let Ok(bytes) = fs::read(ini_path) {
            Some(decode_skin_ini_bytes(&bytes))
        } else {
            skin_ini_unreadable = true;
            None
        }
    } else {
        None
    };

    let instantiation = if let Some((_, info_path)) = scanned.root_skininfo_candidates.first() {
        fs::read(info_path).map_or(SkinInfoParseOutcome::Malformed, |bytes| {
            parse_skininfo_json_bytes(&bytes)
        })
    } else {
        SkinInfoParseOutcome::NotPresent
    };

    let str_refs: Vec<&str> = scanned.rel_files.iter().map(String::as_str).collect();
    let classification = classify_skin_entries(&str_refs, instantiation);

    let (name_opt, author_opt) = skin_ini_text
        .as_deref()
        .map_or((None, None), parse_skin_ini_metadata);

    let name = name_opt.unwrap_or_else(|| folder_name.to_string());
    let creator = author_opt.unwrap_or_else(|| "Unknown".to_string());
    let normalized_name = normalize_skin_name(&name);
    let content_fingerprint = if scanned.has_nested_symlink_or_unreadable || skin_ini_unreadable {
        None
    } else {
        compute_skin_content_fingerprint(&scanned.non_config_hashes, skin_ini_text.as_deref())
    };

    Some(SkinRecord {
        id: build_stable_skin_id(canonical_parent_root, folder_name),
        name,
        creator,
        source: ClientSourceType::Stable,
        classification,
        file_count: scanned.rel_files.len(),
        total_bytes: scanned.total_bytes,
        folder_or_hash_path: skin_path.to_string_lossy().to_string(),
        is_protected: false,
        delete_pending: false,
        normalized_name,
        content_fingerprint,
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
    if !stable_root.is_dir() {
        return Err(FsError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "osu!stable root directory not found: {}",
                stable_root.display()
            ),
        )));
    }

    let search_dirs = resolve_authorized_stable_skin_roots(stable_root);
    if search_dirs.is_empty() {
        return Ok(Vec::new());
    }

    let mut records = Vec::new();
    let mut seen_canonical_dirs = HashSet::new();

    for dir in search_dirs {
        let entries = fs::read_dir(&dir)?;
        for entry in entries {
            let entry = entry?;
            if is_symlink_or_reparse_point(&entry)? {
                tracing::warn!(
                    "Skipping symlink/junction skin folder: {}",
                    entry.path().display()
                );
                continue;
            }
            if !entry.file_type()?.is_dir() {
                continue;
            }

            let skin_path = entry.path();
            let canon_skin = dunce::canonicalize(&skin_path).unwrap_or_else(|_| skin_path.clone());
            if !seen_canonical_dirs.insert(canon_skin) {
                continue;
            }

            let folder_name = entry.file_name().to_string_lossy().to_string();
            if let Some(record) = scan_single_skin_dir(&dir, &skin_path, &folder_name) {
                records.push(record);
            }
        }
    }

    records.sort_by(|a, b| {
        a.normalized_name
            .cmp(&b.normalized_name)
            .then_with(|| a.id.cmp(&b.id))
    });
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

        // Test scan_stable_skins: should discover all 4 distinct directories (Skin A, Skin A dup, Skin B, Skin C) under Spec 004 A6
        let skins = scan_stable_skins(stable_root).expect("scan_stable_skins should succeed");
        assert_eq!(skins.len(), 4);
        let names: Vec<&str> = skins.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["Skin A", "Skin A", "Skin B", "Skin C"]);
        // Verify both Skin A creators are preserved across distinct directories
        let creators: Vec<&str> = skins
            .iter()
            .filter(|s| s.name == "Skin A")
            .map(|s| s.creator.as_str())
            .collect();
        assert!(creators.contains(&"Mapper1"));
        assert!(creators.contains(&"Copycat"));
    }
}
