use super::mods::format_mods_bitmask;
use crate::lazer_realm::{resolve_lazer_storage_dir, LazerDatabaseReader, SidecarRealmReader};
use crate::osr_replay::parse_osr_file;
use crate::restore::manifest::UnifiedManifest;
use crate::stable_db::read_stable_db;
use bb_core::dependency::OrphanedReplayEntry;
use bb_core::models::backup::DependencyPinReason;
use bb_core::models::restore::{InspectProgressPayload, OrphanedReplayDetail};
use bb_fs::path_guards::resolve_safe_child_path;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn emit_progress(
    on_progress: &mut Option<&mut dyn FnMut(InspectProgressPayload)>,
    stage: &str,
    current: usize,
    total: usize,
    message: String,
) {
    if let Some(ref mut cb) = on_progress {
        cb(InspectProgressPayload {
            stage: stage.to_string(),
            current,
            total,
            message,
        });
    }
}

pub(super) fn scan_installed_stable(
    target_path: &Path,
    target_installed_md5s: &mut HashSet<String>,
    target_installed_set_ids: &mut HashSet<i64>,
    on_progress: &mut Option<&mut dyn FnMut(InspectProgressPayload)>,
) {
    emit_progress(
        on_progress,
        "installed_scan",
        5,
        100,
        "Reading osu!.db...".to_string(),
    );

    let stable_dir = Some(target_path).filter(|p| !p.as_os_str().is_empty());
    let osu_not_running = bb_fs::ensure_osu_client_not_running(
        bb_core::models::backup::ClientSourceType::Stable,
        stable_dir,
        None,
    )
    .is_ok();
    let osu_db = target_path.join("osu!.db");
    if osu_not_running && osu_db.is_file() {
        if let Ok(db) = read_stable_db(&osu_db, true) {
            for bm in db.beatmaps {
                target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
                target_installed_set_ids.insert(i64::from(bm.mapset_id));
            }
        }
    }

    let songs_dir = target_path.join("Songs");
    if !songs_dir.is_dir() {
        return;
    }

    if target_installed_md5s.is_empty() {
        if let Ok(entries) = fs::read_dir(&songs_dir) {
            let song_folders: Vec<_> = entries.flatten().filter(|e| e.path().is_dir()).collect();
            let total_folders = song_folders.len();
            for (idx, entry) in song_folders.into_iter().enumerate() {
                if idx % 50 == 0 || idx + 1 == total_folders {
                    emit_progress(
                        on_progress,
                        "installed_scan",
                        idx + 1,
                        total_folders,
                        format!("Scanning Songs ({}/{})", idx + 1, total_folders),
                    );
                }
                if let Ok(Some(set)) = crate::local_scan::scan_folder(&entry.path()) {
                    if set.set_id > 0 {
                        target_installed_set_ids.insert(i64::from(set.set_id));
                    }
                    for bm in set.beatmaps {
                        target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
                    }
                }
            }
        }
    } else {
        if let Ok(entries) = fs::read_dir(&songs_dir) {
            for entry in entries.flatten() {
                if entry.path().is_dir() {
                    if let Some(name) = entry.file_name().to_str() {
                        if let Some(first_word) = name.split_whitespace().next() {
                            if let Ok(id) = first_word.parse::<i64>() {
                                if id > 0 {
                                    target_installed_set_ids.insert(id);
                                }
                            }
                        }
                    }
                }
            }
        }
        emit_progress(
            on_progress,
            "installed_scan",
            100,
            100,
            format!(
                "Indexed {} installed beatmaps from osu!.db",
                target_installed_md5s.len()
            ),
        );
    }
}

pub(super) fn scan_installed_lazer(
    target_path: &Path,
    target_installed_md5s: &mut HashSet<String>,
    target_installed_set_ids: &mut HashSet<i64>,
    on_progress: &mut Option<&mut dyn FnMut(InspectProgressPayload)>,
) {
    emit_progress(
        on_progress,
        "installed_scan",
        10,
        100,
        "Reading osu!lazer client.realm...".to_string(),
    );

    let lazer_root = resolve_lazer_storage_dir(target_path);
    let realm_file = lazer_root.join("client.realm");
    let lazer_dir = Some(target_path).filter(|p| !p.as_os_str().is_empty());
    let osu_not_running = bb_fs::ensure_osu_client_not_running(
        bb_core::models::backup::ClientSourceType::Lazer,
        None,
        lazer_dir,
    )
    .is_ok();
    if osu_not_running && realm_file.is_file() {
        if let Ok(sets) = SidecarRealmReader::new(&realm_file).read_beatmapsets() {
            for set in sets {
                if set.delete_pending {
                    continue;
                }
                if set.online_id > 0 {
                    target_installed_set_ids.insert(i64::from(set.online_id));
                }
                for bm in set.beatmaps {
                    if !bm.md5.is_empty() {
                        target_installed_md5s.insert(bm.md5.to_ascii_lowercase());
                    }
                    if !bm.online_md5.is_empty() {
                        target_installed_md5s.insert(bm.online_md5.to_ascii_lowercase());
                    }
                }
            }
        }
    }

    emit_progress(
        on_progress,
        "installed_scan",
        100,
        100,
        format!(
            "Indexed {} installed osu!lazer beatmaps",
            target_installed_md5s.len()
        ),
    );
}

pub(super) fn resolve_bundled_osz_path(
    structured_bundle: bool,
    bundle_dir: &Path,
    rel_osz: &str,
) -> Option<PathBuf> {
    if !structured_bundle {
        return None;
    }
    resolve_safe_child_path(bundle_dir, rel_osz)
        .ok()
        .filter(|p| p.is_file())
        .or_else(|| {
            resolve_safe_child_path(&bundle_dir.join("beatmaps"), rel_osz)
                .ok()
                .filter(|p| p.is_file())
        })
}

pub(super) fn has_bundled_osz(structured_bundle: bool, bundle_dir: &Path, rel_osz: &str) -> bool {
    resolve_bundled_osz_path(structured_bundle, bundle_dir, rel_osz).is_some()
}

enum BundledOszMd5s<'a> {
    NotBundled,
    DummyNonZip,
    ZipMd5s(&'a HashSet<String>),
}

fn load_bundled_osz_md5s<'a>(
    cache: &'a mut HashMap<String, Option<HashSet<String>>>,
    structured_bundle: bool,
    bundle_dir: &Path,
    rel_osz: &str,
) -> BundledOszMd5s<'a> {
    let Some(osz_path) = resolve_bundled_osz_path(structured_bundle, bundle_dir, rel_osz) else {
        return BundledOszMd5s::NotBundled;
    };
    if !cache.contains_key(rel_osz) {
        let parsed = crate::osz_metadata::collect_osz_osu_md5s(&osz_path).ok();
        cache.insert(rel_osz.to_string(), parsed);
    }
    match cache.get(rel_osz).and_then(Option::as_ref) {
        Some(md5s) => BundledOszMd5s::ZipMd5s(md5s),
        None => BundledOszMd5s::DummyNonZip,
    }
}

pub(super) fn build_post_step1_md5s(
    manifest: &UnifiedManifest,
    target_installed_md5s: &HashSet<String>,
    structured_bundle: bool,
    bundle_dir: &Path,
) -> HashSet<String> {
    let mut post_step1_md5s = target_installed_md5s.clone();

    let mut non_online_md5s = HashSet::new();
    let mut unbundled_non_online_md5s = HashSet::new();
    for pin in &manifest.pinned_dependencies {
        if pin.reason != DependencyPinReason::CleanOnline && !pin.beatmap_md5.is_empty() {
            let md5_lower = pin.beatmap_md5.to_ascii_lowercase();
            non_online_md5s.insert(md5_lower.clone());
            if pin.bundled_osz_file.is_none() {
                unbundled_non_online_md5s.insert(md5_lower);
            }
        }
    }

    let mut osz_md5_cache: HashMap<String, Option<HashSet<String>>> = HashMap::new();

    for set in &manifest.sets {
        let bundled = set
            .bundled_osz_file
            .as_deref()
            .map_or(BundledOszMd5s::NotBundled, |rel| {
                load_bundled_osz_md5s(&mut osz_md5_cache, structured_bundle, bundle_dir, rel)
            });
        match bundled {
            BundledOszMd5s::ZipMd5s(real_md5s) => {
                for md5 in real_md5s {
                    post_step1_md5s.insert(md5.to_ascii_lowercase());
                }
            }
            BundledOszMd5s::DummyNonZip => {
                for bm in &set.beatmaps {
                    if !bm.md5.is_empty() {
                        let md5_lower = bm.md5.to_ascii_lowercase();
                        if !unbundled_non_online_md5s.contains(&md5_lower) {
                            post_step1_md5s.insert(md5_lower);
                        }
                    }
                }
            }
            BundledOszMd5s::NotBundled if set.id > 0 => {
                for bm in &set.beatmaps {
                    if !bm.md5.is_empty() {
                        let md5_lower = bm.md5.to_ascii_lowercase();
                        if !non_online_md5s.contains(&md5_lower) {
                            post_step1_md5s.insert(md5_lower);
                        }
                    }
                }
            }
            BundledOszMd5s::NotBundled => {}
        }
    }

    for pin in &manifest.pinned_dependencies {
        if pin.beatmap_md5.is_empty() {
            continue;
        }
        let md5_lower = pin.beatmap_md5.to_ascii_lowercase();
        let bundled = pin
            .bundled_osz_file
            .as_deref()
            .map_or(BundledOszMd5s::NotBundled, |rel| {
                load_bundled_osz_md5s(&mut osz_md5_cache, structured_bundle, bundle_dir, rel)
            });
        match pin.reason {
            DependencyPinReason::CleanOnline => {
                let covered_online = pin.beatmap_set_id > 0
                    && manifest.sets.iter().any(|s| s.id == pin.beatmap_set_id);
                if !matches!(bundled, BundledOszMd5s::NotBundled) || covered_online {
                    post_step1_md5s.insert(md5_lower);
                }
            }
            DependencyPinReason::TrainerDiff
            | DependencyPinReason::LocallyEdited
            | DependencyPinReason::OutdatedOnline => match bundled {
                BundledOszMd5s::ZipMd5s(real_md5s) if real_md5s.contains(&md5_lower) => {
                    post_step1_md5s.insert(md5_lower);
                }
                BundledOszMd5s::DummyNonZip => {
                    post_step1_md5s.insert(md5_lower);
                }
                _ => {}
            },
            DependencyPinReason::OrphanedLocal => {}
        }
    }

    post_step1_md5s
}

pub(super) fn format_orphaned_replay_detail(
    q: &OrphanedReplayEntry,
    bundle_dir: &Path,
) -> OrphanedReplayDetail {
    let mut player = q.player_name.clone();
    let mut date = q.date.clone();
    let mut md5 = q.missing_beatmap_md5.clone();
    let mut mods = q.mods;

    if (md5.is_empty() || player.is_empty()) && q.replay_file.is_some() {
        if let Some(rel) = &q.replay_file {
            let osr_candidates = [bundle_dir.join(rel), bundle_dir.join("replays").join(rel)];
            for cand in &osr_candidates {
                if cand.is_file() {
                    if let Ok(hdr) = parse_osr_file(cand) {
                        if md5.is_empty() {
                            md5 = hdr.beatmap_md5;
                        }
                        if player.is_empty() {
                            player = hdr.player_name;
                        }
                        if date.is_empty() && hdr.date_ticks > 621_355_968_000_000_000 {
                            let secs = (hdr.date_ticks - 621_355_968_000_000_000) / 10_000_000;
                            date = chrono::DateTime::from_timestamp(secs, 0)
                                .map_or_else(String::new, |dt| dt.format("%Y-%m-%d").to_string());
                        }
                        if mods == 0 && hdr.mods != 0 {
                            mods = hdr.mods;
                        }
                    }
                    break;
                }
            }
        }
    }

    let mods_str = format_mods_bitmask(mods);
    let title_display = match (&q.beatmap_title, &q.diff_name) {
        (Some(t), Some(d)) => Some(format!("{t} [{d}]")),
        (Some(t), None) => Some(t.clone()),
        (None, Some(d)) => Some(format!("[{d}]")),
        (None, None) => None,
    };

    let fallback_name = q.replay_file.as_deref().unwrap_or("Unknown");
    let clean_player = if player.is_empty() {
        fallback_name
            .strip_prefix("replays/")
            .unwrap_or(fallback_name)
            .to_string()
    } else {
        player
    };

    OrphanedReplayDetail {
        replay_file: q.replay_file.clone(),
        beatmap_title: title_display,
        player_name: clean_player,
        date: if date.is_empty() {
            "—".to_string()
        } else {
            date
        },
        beatmap_md5: if md5.is_empty() {
            "Unknown MD5".to_string()
        } else {
            md5
        },
        mods_str,
        reason: q.reason.clone(),
    }
}
