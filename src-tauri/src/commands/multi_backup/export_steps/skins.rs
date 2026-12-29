use super::MultiBackupContext;
use crate::error::IntoIpcError;
use crate::events::MultiBackupProgressPayload;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    BackupObjectKind, BackupSkippedItem, BbakSkinItem, ClientSourceType,
};
use bb_core::models::skin::SkinRecord;
use bb_fs::packaging::package_skin_osk;
use bb_fs::BundleAssetCategory;
use bb_osu_db::lazer_export::export_lazer_skin_osk_to_path;
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, LazerSkin, SidecarRealmReader};
use bb_osu_db::LazerDatabaseReader;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Authoritative backend 1-to-1 cross-source skin export planner (`FR-02`, `FR-04`, `TC-11`).
#[must_use]
pub fn resolve_export_skin_plan(
    all_live_skins: Vec<SkinRecord>,
    requested_skin_ids: &[String],
    source_client: ClientSourceType,
    merge_duplicate_skins: bool,
) -> Vec<SkinRecord> {
    let requested_set: HashSet<&str> = requested_skin_ids.iter().map(String::as_str).collect();

    if source_client != ClientSourceType::Hybrid || !merge_duplicate_skins {
        let mut seen = HashSet::new();
        let mut out: Vec<SkinRecord> = all_live_skins
            .into_iter()
            .filter(|s| {
                let source_ok =
                    source_client == ClientSourceType::Hybrid || s.source == source_client;
                source_ok && requested_set.contains(s.id.as_str()) && seen.insert(s.id.clone())
            })
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        return out;
    }

    // Group live skins with Some(content_fingerprint) by (normalized_name, content_fingerprint)
    let mut groups: HashMap<(String, String), (Vec<SkinRecord>, Vec<SkinRecord>)> = HashMap::new();
    for skin in &all_live_skins {
        if let Some(ref fp) = skin.content_fingerprint {
            let entry = groups
                .entry((skin.normalized_name.clone(), fp.clone()))
                .or_default();
            match skin.source {
                ClientSourceType::Lazer => entry.0.push(skin.clone()),
                ClientSourceType::Stable => entry.1.push(skin.clone()),
                ClientSourceType::Hybrid => {}
            }
        }
    }

    let mut paired_stable_to_lazer: HashMap<String, String> = HashMap::new();
    for (_key, (mut lazer_list, mut stable_list)) in groups {
        lazer_list.sort_by(|a, b| {
            (Reverse(a.total_bytes), Reverse(a.file_count), &a.id).cmp(&(
                Reverse(b.total_bytes),
                Reverse(b.file_count),
                &b.id,
            ))
        });
        stable_list.sort_by(|a, b| {
            (Reverse(a.total_bytes), Reverse(a.file_count), &a.id).cmp(&(
                Reverse(b.total_bytes),
                Reverse(b.file_count),
                &b.id,
            ))
        });

        for (lazer_skin, stable_skin) in lazer_list.iter().zip(stable_list.iter()) {
            paired_stable_to_lazer.insert(stable_skin.id.clone(), lazer_skin.id.clone());
        }
    }

    let mut selected_output_ids: HashSet<String> = HashSet::new();
    for skin in &all_live_skins {
        if let Some(paired_lazer_id) = paired_stable_to_lazer.get(&skin.id) {
            if requested_set.contains(skin.id.as_str())
                || requested_set.contains(paired_lazer_id.as_str())
            {
                selected_output_ids.insert(paired_lazer_id.clone());
            }
        } else if requested_set.contains(skin.id.as_str()) {
            selected_output_ids.insert(skin.id.clone());
        }
    }

    let mut seen = HashSet::new();
    let mut out: Vec<SkinRecord> = all_live_skins
        .into_iter()
        .filter(|s| selected_output_ids.contains(&s.id) && seen.insert(s.id.clone()))
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out
}

#[allow(clippy::too_many_lines)]
pub(in crate::commands::multi_backup) fn export_skins_step(
    ctx: &mut MultiBackupContext<'_>,
    skin_ids: &[String],
) -> Result<(), IpcError> {
    let Some(partial_root) = ctx.partial_root else {
        return Ok(());
    };

    let stable_dir_path = ctx.settings.osu_stable_dir.as_deref().map(Path::new);
    let lazer_dir_path = ctx.settings.osu_lazer_dir.as_deref().map(Path::new);

    (ctx.process_guard_fn)(ctx.request.source_client, stable_dir_path, lazer_dir_path)
        .map_err(|e| e.into_ipc_error())?;

    let mut live_skins: Vec<SkinRecord> = Vec::new();

    if ctx.request.source_client == ClientSourceType::Stable
        || ctx.request.source_client == ClientSourceType::Hybrid
    {
        if let Some(dir) = stable_dir_path {
            if dir.exists() {
                let stable_live = bb_fs::scan_stable_skins(dir).map_err(|e| e.into_ipc_error())?;
                live_skins.extend(stable_live);
            } else if ctx.request.source_client == ClientSourceType::Stable {
                return Err(IpcError::new(
                    ErrorCode::FileNotFound,
                    format!("osu!stable directory not found: {}", dir.display()),
                ));
            }
        } else if ctx.request.source_client == ClientSourceType::Stable {
            return Err(IpcError::new(
                ErrorCode::FileNotFound,
                "osu!stable directory is not configured".to_string(),
            ));
        }
    }

    let (lazer_resolved_dir, lazer_skins_map): (Option<PathBuf>, HashMap<String, LazerSkin>) =
        if ctx.request.source_client == ClientSourceType::Lazer
            || ctx.request.source_client == ClientSourceType::Hybrid
        {
            if let Some(dir) = lazer_dir_path {
                let resolved = ctx
                    .lazer_cache
                    .resolved_dir
                    .clone()
                    .unwrap_or_else(|| resolve_lazer_storage_dir(dir));
                let raw_skins = if let Some(reader) = ctx.lazer_reader_override {
                    reader.read_skins().map_err(|e| e.into_ipc_error())?
                } else if let Some(cached_skins) = ctx.lazer_cache.skins.take() {
                    cached_skins
                } else {
                    let realm_path =
                        bb_fs::resolve_case_insensitive_child(&resolved, "client.realm")
                            .map_err(|e| e.into_ipc_error())?;
                    if !realm_path.is_file() {
                        return Err(IpcError::new(
                            ErrorCode::FileNotFound,
                            format!(
                                "osu!lazer client.realm not found at {}",
                                realm_path.display()
                            ),
                        ));
                    }
                    let reader = SidecarRealmReader::new(&realm_path);
                    reader.read_skins().map_err(|e| e.into_ipc_error())?
                };
                let map: HashMap<String, LazerSkin> = raw_skins
                    .iter()
                    .map(|s| (bb_fs::build_lazer_skin_id(&s.id), s.clone()))
                    .collect();
                let lazer_live = bb_osu_db::build_lazer_skin_records(&resolved, raw_skins)
                    .map_err(|e| e.into_ipc_error())?;
                live_skins.extend(lazer_live);
                (Some(resolved), map)
            } else if ctx.request.source_client == ClientSourceType::Lazer {
                return Err(IpcError::new(
                    ErrorCode::FileNotFound,
                    "osu!lazer directory is not configured".to_string(),
                ));
            } else {
                (None, HashMap::new())
            }
        } else {
            (None, HashMap::new())
        };

    // Detect requested skins that vanished since scan (Tier-2 warning)
    let live_ids: HashSet<&str> = live_skins.iter().map(|s| s.id.as_str()).collect();
    if let Ok(cached_skins) = bb_sqlite::get_all_skins(ctx.conn) {
        let cached_map: HashMap<String, SkinRecord> = cached_skins
            .into_iter()
            .map(|s| (s.id.clone(), s))
            .collect();
        for req_id in skin_ids {
            if !live_ids.contains(req_id.as_str()) {
                if let Some(cached) = cached_map.get(req_id) {
                    let source_ok = ctx.request.source_client == ClientSourceType::Hybrid
                        || cached.source == ctx.request.source_client;
                    if source_ok {
                        ctx.warnings.push(BackupSkippedItem {
                            kind: BackupObjectKind::Skin,
                            source: cached.source,
                            display_name: cached.name.clone(),
                            reason: "Skin no longer exists on disk or has no exportable files"
                                .to_string(),
                        });
                    }
                }
            }
        }
    }

    let selected_skins = resolve_export_skin_plan(
        live_skins,
        skin_ids,
        ctx.request.source_client,
        ctx.request.merge_duplicate_skins,
    );

    let total_skins = selected_skins.len();
    tracing::info!(
        "Starting skin export: {} skins planned to {}",
        total_skins,
        partial_root.display()
    );

    for (idx, skin) in selected_skins.into_iter().enumerate() {
        ctx.check_cancelled()?;

        let raw_filename = format!("{}.osk", skin.name);
        let mut exported = false;
        let mut file_bytes = 0u64;
        let mut packaged_file_count = skin.file_count;
        let mut bundled_rel = String::new();
        let mut skip_reason: Option<String> = None;

        if skin.source == ClientSourceType::Stable {
            if let Some(stable_root) = stable_dir_path {
                match bb_fs::validate_authorized_stable_skin_dir(
                    stable_root,
                    Path::new(&skin.folder_or_hash_path),
                ) {
                    Ok(src_folder) => {
                        let (osk_dest, manifest_rel) = ctx
                            .allocator
                            .allocate(
                                partial_root,
                                BundleAssetCategory::Skins,
                                ClientSourceType::Stable,
                                &raw_filename,
                            )
                            .map_err(|e| e.into_ipc_error())?;
                        if let Some(parent) = osk_dest.parent() {
                            std::fs::create_dir_all(parent)
                                .map_err(|e| IpcError::new(ErrorCode::IoError, e.to_string()))?;
                        }
                        match package_skin_osk(&src_folder, &osk_dest) {
                            Ok(stats) => {
                                file_bytes = stats.archive_bytes;
                                packaged_file_count = stats.packaged_file_count;
                                ctx.total_archive_bytes += file_bytes;
                                bundled_rel = manifest_rel;
                                exported = true;
                            }
                            Err(err @ bb_fs::FsError::DestinationIo { .. }) => {
                                return Err(err.into_ipc_error());
                            }
                            Err(err) => {
                                skip_reason = Some(format!("Failed to package .osk: {err}"));
                            }
                        }
                    }
                    Err(err) => {
                        skip_reason = Some(format!("Skin directory rejected: {err}"));
                    }
                }
            } else {
                skip_reason = Some("osu!stable directory is not configured".to_string());
            }
        } else if skin.source == ClientSourceType::Lazer {
            if let (Some(lazer_skin), Some(ref lazer_root)) =
                (lazer_skins_map.get(&skin.id), lazer_resolved_dir.as_ref())
            {
                let (osk_dest, manifest_rel) = ctx
                    .allocator
                    .allocate(
                        partial_root,
                        BundleAssetCategory::Skins,
                        ClientSourceType::Lazer,
                        &raw_filename,
                    )
                    .map_err(|e| e.into_ipc_error())?;
                match export_lazer_skin_osk_to_path(lazer_root, lazer_skin, &osk_dest) {
                    Ok((_p, stats)) => {
                        file_bytes = stats.archive_bytes;
                        packaged_file_count = stats.packaged_file_count;
                        ctx.total_archive_bytes += file_bytes;
                        bundled_rel = manifest_rel;
                        exported = true;
                    }
                    Err(err @ bb_osu_db::OsuDbError::DestinationIo { .. }) => {
                        return Err(err.into_ipc_error());
                    }
                    Err(err) => {
                        skip_reason = Some(format!("Failed to export Lazer .osk: {err}"));
                    }
                }
            } else {
                skip_reason = Some("Lazer skin record not found in client.realm".to_string());
            }
        }

        if exported {
            ctx.manifest_skins.push(BbakSkinItem {
                id: skin.id,
                name: skin.name.clone(),
                creator: skin.creator,
                classification: skin.classification,
                bundled_osk_file: bundled_rel,
                file_count: packaged_file_count,
                total_bytes: file_bytes,
                source: Some(skin.source),
            });
        } else {
            ctx.warnings.push(BackupSkippedItem {
                kind: BackupObjectKind::Skin,
                source: skin.source,
                display_name: skin.name.clone(),
                reason: skip_reason.unwrap_or_else(|| "Skin assets not found on disk".to_string()),
            });
        }

        ctx.emit_progress_and_check_cancel(MultiBackupProgressPayload {
            stage: "skins".to_string(),
            current: idx + 1,
            total: total_skins,
            item_name: format!("Skin: {}", skin.name),
            bytes_written: file_bytes,
        })?;
    }

    Ok(())
}
