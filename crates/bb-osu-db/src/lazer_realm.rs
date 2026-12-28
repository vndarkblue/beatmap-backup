use crate::error::OsuDbError;
use bb_core::status::{lazer_status_label, status_from_lazer_int, BeatmapStatus};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Content-addressed named file entry within a Lazer beatmapset.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LazerNamedFile {
    pub filename: String,
    pub file_hash: String,
}

/// Metadata and difficulty parameters for a Lazer beatmap difficulty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LazerBeatmap {
    pub id: String,
    pub beatmap_set_id: i32,
    pub difficulty_name: String,
    pub ruleset_id: i32,
    pub ruleset_short_name: String,
    pub drain_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    pub approach_rate: f32,
    pub slider_multiplier: f64,
    pub slider_tick_rate: f64,
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    pub creator_id: i32,
    pub source: String,
    pub tags: String,
    pub preview_time: i32,
    pub audio_file: String,
    pub background_file: String,
    pub status: i32,
    #[serde(skip)]
    pub canonical_status: BeatmapStatus,
    #[serde(skip)]
    pub status_label: &'static str,
    pub online_id: i32,
    pub length: f64,
    pub bpm: f64,
    pub hash: String,
    pub star_rating: f64,
    pub md5: String,
    pub online_md5: String,
    pub last_local_update: Option<String>,
    pub last_online_update: Option<String>,
    pub hidden: bool,
    pub end_time_object_count: i32,
    pub total_object_count: i32,
    pub last_played: Option<String>,
    pub beat_divisor: i32,
    pub editor_timestamp: Option<f64>,
    pub audio_offset: f64,
}

/// Full record of a Lazer beatmapset containing difficulties and content-addressed files.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LazerBeatmapSet {
    pub id: String,
    pub online_id: i32,
    pub date_added: String,
    pub date_submitted: Option<String>,
    pub date_ranked: Option<String>,
    pub status: i32,
    #[serde(skip)]
    pub canonical_status: BeatmapStatus,
    #[serde(skip)]
    pub status_label: &'static str,
    pub delete_pending: bool,
    pub hash: String,
    pub protected: bool,
    pub files: Vec<LazerNamedFile>,
    pub beatmaps: Vec<LazerBeatmap>,
}

/// Collection of beatmaps from osu!lazer `client.realm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LazerCollection {
    pub id: String,
    pub name: String,
    pub last_modified: String,
    pub beatmap_md5_hashes: Vec<String>,
}

/// User skin record extracted from osu!lazer `client.realm`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LazerSkin {
    pub id: String,
    pub name: String,
    pub creator: String,
    pub instantiation_info: String,
    pub hash: String,
    pub protected: bool,
    pub delete_pending: bool,
    #[serde(default)]
    pub files: Vec<LazerNamedFile>,
}

/// Local score record extracted from osu!lazer `client.realm`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LazerScore {
    pub id: String,
    pub online_id: i64,
    #[serde(default)]
    pub legacy_online_id: i64,
    pub beatmap_md5: String,
    pub beatmap_online_id: i32,
    #[serde(default)]
    pub beatmap_set_id: i32,
    #[serde(default)]
    pub beatmap_set_uuid: String,
    #[serde(default)]
    pub beatmap_hash: String,
    pub ruleset_id: i32,
    pub ruleset_short_name: String,
    pub user_name: String,
    pub user_online_id: i32,
    pub total_score: i64,
    pub max_combo: i32,
    pub accuracy: f64,
    pub rank: String,
    #[serde(default)]
    pub rank_int: i32,
    pub date: String,
    #[serde(default)]
    pub pp: Option<f64>,
    pub mods_json: String,
    pub hash: String,
    pub delete_pending: bool,
    #[serde(default)]
    pub files: Vec<LazerNamedFile>,
}

/// Raw payload returned by the sidecar reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct LazerData {
    #[serde(default)]
    pub beatmap_sets: Vec<LazerBeatmapSet>,
    #[serde(default)]
    pub collections: Vec<LazerCollection>,
    #[serde(default)]
    pub skins: Vec<LazerSkin>,
    #[serde(default)]
    pub scores: Vec<LazerScore>,
}

/// Trait defining the contract for reading osu!lazer database records.
pub trait LazerDatabaseReader: Send + Sync {
    /// Reads both beatmapsets and collections (as well as skins and scores if present).
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_all(&self) -> Result<LazerData, OsuDbError>;

    /// Reads only beatmapsets.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError>;

    /// Reads only collections.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError>;

    /// Reads beatmaps filtered by a list of MD5 hashes.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_beatmaps_by_md5s(&self, md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError>;

    /// Reads skins from the database.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError>;

    /// Reads user skins from the database, filtering out the 6 protected built-in skins and delete-pending skins.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_user_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        let skins = self.read_skins()?;
        Ok(filter_user_skins(skins))
    }

    /// Reads scores from the database.
    ///
    /// # Errors
    /// Returns `OsuDbError` on process failure or parse error.
    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError>;
}

/// The 6 static GUIDs of protected built-in default skins in osu!lazer.
pub const PROTECTED_SKIN_IDS: [&str; 6] = [
    "2991cfd8-2140-469a-bcb9-2ec23fbce4ad", // TRIANGLES_SKIN
    "cffa69de-b3e3-4dee-8563-3c4f425c05d0", // ARGON_SKIN
    "9fc9cf5d-0f16-4c71-8256-98868321ac43", // ARGON_PRO_SKIN
    "81f02cd3-eec6-4865-ac23-fae26a386187", // CLASSIC_SKIN
    "0555c76a-cc6b-4bb4-9548-df76ba72ef25", // RETRO_SKIN
    "d39dfefb-477c-4372-b1ea-2bcea5fb8908", // RANDOM_SKIN
];

/// Returns true if the skin is one of the built-in protected default skins.
#[must_use]
pub fn is_protected_skin(skin: &LazerSkin) -> bool {
    skin.protected
        || skin.files.is_empty()
        || PROTECTED_SKIN_IDS
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&skin.id))
}

/// Filters out protected and delete-pending skins.
#[must_use]
pub fn filter_user_skins(skins: impl IntoIterator<Item = LazerSkin>) -> Vec<LazerSkin> {
    skins
        .into_iter()
        .filter(|s| !is_protected_skin(s) && !s.delete_pending)
        .collect()
}

/// Resolves the actual Lazer storage directory by inspecting `<lazer_dir>/storage.ini`.
///
/// Delegates to the shared cross-crate parser in `bb_fs::auto_detect`.
#[must_use]
pub fn resolve_lazer_storage_dir(lazer_dir: &Path) -> PathBuf {
    bb_fs::resolve_lazer_storage_dir(lazer_dir)
}

/// Resolves a Lazer content-addressed blob path under `<resolved_lazer_root>/files/{h[0..1]}/{h[0..2]}/{h}` (`FR-02`).
#[must_use]
pub fn resolve_lazer_blob_path(resolved_lazer_root: &Path, file_hash: &str) -> Option<PathBuf> {
    let hash = file_hash.trim().to_ascii_lowercase();
    if hash.len() < 3 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        resolved_lazer_root
            .join("files")
            .join(&hash[0..1])
            .join(&hash[0..2])
            .join(&hash),
    )
}

/// Classifies a Realm `InstantiationInfo` string into `SkinInfoParseOutcome` (`FR-01`).
#[must_use]
pub fn classify_instantiation_info_str(raw: &str) -> bb_fs::SkinInfoParseOutcome {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return bb_fs::SkinInfoParseOutcome::LegacyCompatible;
    }
    let type_name = trimmed.split(',').next().unwrap_or(trimmed).trim();
    if type_name.eq_ignore_ascii_case("osu.Game.Skinning.LegacySkin")
        || type_name.eq_ignore_ascii_case("LegacySkin")
    {
        bb_fs::SkinInfoParseOutcome::LegacyCompatible
    } else {
        bb_fs::SkinInfoParseOutcome::ModernLazerOnly
    }
}

/// Reads user skins via an injected `LazerDatabaseReader`, respecting `storage.ini` (`FR-03`).
///
/// # Errors
/// Returns `OsuDbError` on missing `client.realm` or sidecar failure.
pub fn scan_lazer_skins_with_reader(
    lazer_dir: &Path,
    reader: &dyn LazerDatabaseReader,
) -> Result<Vec<bb_core::models::skin::SkinRecord>, OsuDbError> {
    let resolved = resolve_lazer_storage_dir(lazer_dir);
    let raw_skins = reader.read_skins()?;
    build_lazer_skin_records(&resolved, raw_skins)
}

/// Builds `SkinRecord` entries from filtered `LazerSkin` records, reading `skin.ini` & `skininfo.json` blobs (`FR-02`).
///
/// # Errors
/// Returns `OsuDbError` on fatal storage errors.
pub fn build_lazer_skin_records(
    resolved_lazer_root: &Path,
    skins: Vec<LazerSkin>,
) -> Result<Vec<bb_core::models::skin::SkinRecord>, OsuDbError> {
    let user_skins = filter_user_skins(skins);
    let mut records = Vec::with_capacity(user_skins.len());

    for s in user_skins {
        let mut valid_entries: Vec<String> = Vec::new();
        let mut non_config_assets: Vec<(String, String)> = Vec::new();
        let mut total_bytes: u64 = 0;
        let mut all_blobs_exist = true;
        let mut skin_ini_text: Option<String> = None;
        let mut skininfo_outcome: Option<bb_fs::SkinInfoParseOutcome> = None;

        for f in &s.files {
            let Ok(rel_path) = crate::lazer_export::sanitize_zip_entry_name(&f.filename) else {
                all_blobs_exist = false;
                continue;
            };
            if rel_path.is_empty() || bb_fs::is_os_junk_entry(&rel_path) {
                continue;
            }

            valid_entries.push(rel_path.clone());

            let blob_path = resolve_lazer_blob_path(resolved_lazer_root, &f.file_hash);
            let Some(ref bp) = blob_path else {
                all_blobs_exist = false;
                continue;
            };

            let Ok(meta) = std::fs::metadata(bp) else {
                all_blobs_exist = false;
                continue;
            };
            if !meta.is_file() {
                all_blobs_exist = false;
                continue;
            }
            total_bytes = total_bytes.saturating_add(meta.len());

            if bb_fs::is_root_skin_ini(&rel_path) {
                match std::fs::read(bp) {
                    Ok(bytes) => skin_ini_text = Some(bb_fs::decode_skin_ini_bytes(&bytes)),
                    Err(_) => all_blobs_exist = false,
                }
            } else if bb_fs::is_root_skininfo_json(&rel_path) {
                if let Ok(bytes) = std::fs::read(bp) {
                    skininfo_outcome = Some(bb_fs::parse_skininfo_json_bytes(&bytes));
                }
            } else if !bb_fs::is_root_lazer_layout_json(&rel_path) {
                non_config_assets.push((rel_path, f.file_hash.trim().to_ascii_lowercase()));
            }
        }

        if valid_entries.is_empty() {
            continue;
        }

        let effective_instantiation = if s.instantiation_info.trim().is_empty() {
            skininfo_outcome.unwrap_or(bb_fs::SkinInfoParseOutcome::NotPresent)
        } else {
            classify_instantiation_info_str(&s.instantiation_info)
        };

        let entry_refs: Vec<&str> = valid_entries.iter().map(String::as_str).collect();
        let classification = bb_fs::classify_skin_entries(&entry_refs, effective_instantiation);

        let content_fingerprint = if all_blobs_exist && !non_config_assets.is_empty() {
            bb_fs::compute_skin_content_fingerprint(&non_config_assets, skin_ini_text.as_deref())
        } else {
            None
        };

        let normalized_name = bb_fs::normalize_skin_name(&s.name);
        let id = bb_fs::build_lazer_skin_id(&s.id);

        records.push(bb_core::models::skin::SkinRecord {
            id,
            name: s.name,
            creator: s.creator,
            source: bb_core::models::backup::ClientSourceType::Lazer,
            classification,
            file_count: valid_entries.len(),
            total_bytes,
            folder_or_hash_path: s.hash,
            is_protected: s.protected,
            delete_pending: s.delete_pending,
            normalized_name,
            content_fingerprint,
        });
    }

    Ok(records)
}

/// Sidecar-based implementation of `LazerDatabaseReader` invoking `lazer-realm-reader`.
#[derive(Debug, Clone)]
pub struct SidecarRealmReader {
    pub realm_path: PathBuf,
    pub sidecar_path: Option<PathBuf>,
}

impl SidecarRealmReader {
    #[must_use]
    pub fn new<P: AsRef<Path>>(realm_path: P) -> Self {
        Self {
            realm_path: realm_path.as_ref().to_path_buf(),
            sidecar_path: find_sidecar_executable(),
        }
    }

    #[must_use]
    pub fn with_sidecar_path<P: AsRef<Path>, S: AsRef<Path>>(
        realm_path: P,
        sidecar_path: S,
    ) -> Self {
        Self {
            realm_path: realm_path.as_ref().to_path_buf(),
            sidecar_path: Some(sidecar_path.as_ref().to_path_buf()),
        }
    }

    fn build_command(&self, args: &[&str]) -> Result<Command, OsuDbError> {
        let mut cmd = if let Some(ref exe) = self.sidecar_path {
            let mut c = Command::new(exe);
            c.arg(&self.realm_path);
            c.args(args);
            c
        } else {
            // Fallback: try finding sidecars/lazer-realm-reader project to run via dotnet
            let project_path = find_sidecar_csproj();
            if let Some(csproj) = project_path {
                let mut c = Command::new("dotnet");
                c.args(["run", "--project"]);
                c.arg(csproj);
                c.args(["-c", "Release", "--"]);
                c.arg(&self.realm_path);
                c.args(args);
                c
            } else {
                return Err(OsuDbError::Sidecar(
                    "lazer-realm-reader executable not found. Please build sidecars/lazer-realm-reader or ensure dotnet is installed.".to_string(),
                ));
            }
        };

        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }

        cmd.stdout(std::process::Stdio::piped());
        cmd.stderr(std::process::Stdio::piped());

        Ok(cmd)
    }

    fn run_sidecar(&self, args: &[&str]) -> Result<Vec<u8>, OsuDbError> {
        self.run_sidecar_with_stdin(args, None)
    }

    fn run_sidecar_with_stdin(
        &self,
        args: &[&str],
        stdin_data: Option<&[u8]>,
    ) -> Result<Vec<u8>, OsuDbError> {
        let mut cmd = self.build_command(args)?;

        if stdin_data.is_some() {
            cmd.stdin(std::process::Stdio::piped());
        }

        let mut child = cmd
            .spawn()
            .map_err(|e| OsuDbError::Sidecar(format!("Failed to spawn lazer-realm-reader: {e}")))?;

        if let Some(data) = stdin_data {
            if let Some(mut stdin) = child.stdin.take() {
                use std::io::Write;
                stdin.write_all(data).map_err(|e| {
                    OsuDbError::Sidecar(format!("Failed to write to sidecar stdin: {e}"))
                })?;
            }
        }

        let output = child.wait_with_output().map_err(|e| {
            OsuDbError::Sidecar(format!("Failed to wait for lazer-realm-reader: {e}"))
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(OsuDbError::Sidecar(format!(
                "lazer-realm-reader exited with code {:?}: {}",
                output.status.code(),
                stderr.trim()
            )));
        }

        Ok(output.stdout)
    }

    fn enrich_lazer_data(mut data: LazerData) -> LazerData {
        for s in &mut data.beatmap_sets {
            s.canonical_status = status_from_lazer_int(s.status);
            s.status_label = lazer_status_label(s.status);

            for b in &mut s.beatmaps {
                b.canonical_status = status_from_lazer_int(b.status);
                b.status_label = lazer_status_label(b.status);
            }
        }
        data
    }
}

impl LazerDatabaseReader for SidecarRealmReader {
    fn read_all(&self) -> Result<LazerData, OsuDbError> {
        let stdout = self.run_sidecar(&["--mode", "all"])?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        Ok(Self::enrich_lazer_data(data))
    }

    fn read_beatmapsets(&self) -> Result<Vec<LazerBeatmapSet>, OsuDbError> {
        let stdout = self.run_sidecar(&["--mode", "beatmaps"])?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        let enriched = Self::enrich_lazer_data(data);
        Ok(enriched.beatmap_sets)
    }

    fn read_collections(&self) -> Result<Vec<LazerCollection>, OsuDbError> {
        let stdout = self.run_sidecar(&["--mode", "collections"])?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        Ok(data.collections)
    }

    fn read_beatmaps_by_md5s(&self, md5s: &[&str]) -> Result<Vec<LazerBeatmap>, OsuDbError> {
        if md5s.is_empty() {
            return Ok(Vec::new());
        }
        let payload = md5s.join("\n");
        let stdout = self.run_sidecar_with_stdin(
            &["--mode", "beatmaps", "--filter-md5s-stdin"],
            Some(payload.as_bytes()),
        )?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        let enriched = Self::enrich_lazer_data(data);

        let filter_set: std::collections::HashSet<String> =
            md5s.iter().map(|m| m.to_ascii_lowercase()).collect();

        let mut result = Vec::new();
        for set in enriched.beatmap_sets {
            for b in set.beatmaps {
                if filter_set.contains(&b.md5.to_ascii_lowercase())
                    || filter_set.contains(&b.online_md5.to_ascii_lowercase())
                {
                    result.push(b);
                }
            }
        }
        Ok(result)
    }

    fn read_skins(&self) -> Result<Vec<LazerSkin>, OsuDbError> {
        let stdout = self.run_sidecar(&["--mode", "skins"])?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        Ok(data.skins)
    }

    fn read_scores(&self) -> Result<Vec<LazerScore>, OsuDbError> {
        let stdout = self.run_sidecar(&["--mode", "scores"])?;
        let data: LazerData = serde_json::from_slice(&stdout)?;
        Ok(data.scores)
    }
}

fn find_sidecar_executable() -> Option<PathBuf> {
    if let Ok(env_path) = std::env::var("LAZER_REALM_READER_PATH") {
        let p = PathBuf::from(env_path);
        if p.is_file() {
            return Some(p);
        }
    }

    let current_exe = std::env::current_exe().ok();
    let exe_dir = current_exe.as_deref().and_then(Path::parent);
    build_sidecar_candidate_paths(exe_dir, std::env::consts::EXE_EXTENSION)
        .into_iter()
        .find(|candidate| candidate.is_file())
}

fn find_sidecar_csproj() -> Option<PathBuf> {
    let candidates = [
        "sidecars/lazer-realm-reader/lazer-realm-reader.csproj",
        "../../sidecars/lazer-realm-reader/lazer-realm-reader.csproj",
        "../sidecars/lazer-realm-reader/lazer-realm-reader.csproj",
    ];

    for candidate in candidates {
        let p = PathBuf::from(candidate);
        if p.is_file() {
            return Some(p);
        }
    }

    None
}

/// Builds cross-platform candidate paths for `lazer-realm-reader` using the given executable extension (`""` or `"exe"`) (`FR-07`).
#[must_use]
pub fn build_sidecar_candidate_paths(exe_dir: Option<&Path>, exe_extension: &str) -> Vec<PathBuf> {
    let ext = exe_extension.trim_start_matches('.');
    let bin_name = if ext.is_empty() {
        "lazer-realm-reader".to_string()
    } else {
        format!("lazer-realm-reader.{ext}")
    };

    let mut candidates = Vec::new();
    let prefixes = [
        "sidecars/lazer-realm-reader",
        "../../sidecars/lazer-realm-reader",
        "../sidecars/lazer-realm-reader",
    ];
    let configs = ["Release", "Debug"];
    let rids = ["win-x64", "linux-x64", "osx-x64", "osx-arm64"];

    for prefix in prefixes {
        for cfg in configs {
            for rid in rids {
                candidates.push(
                    PathBuf::from(prefix)
                        .join("bin")
                        .join(cfg)
                        .join("net8.0")
                        .join(rid)
                        .join("publish")
                        .join(&bin_name),
                );
            }
            candidates.push(
                PathBuf::from(prefix)
                    .join("bin")
                    .join(cfg)
                    .join("net8.0")
                    .join(&bin_name),
            );
        }
    }

    candidates.push(PathBuf::from(&bin_name));

    if let Some(dir) = exe_dir {
        candidates.push(dir.join(&bin_name));
        candidates.push(dir.join("resources").join(&bin_name));
        candidates.push(dir.join("resources").join("bin").join(&bin_name));
        candidates.push(dir.join("sidecars").join(&bin_name));
    }

    candidates
}
