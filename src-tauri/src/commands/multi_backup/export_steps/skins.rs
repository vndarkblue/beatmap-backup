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
use bb_osu_db::lazer_realm::{resolve_lazer_storage_dir, SidecarRealmReader};
use bb_osu_db::LazerDatabaseReader;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[allow(clippy::too_many_lines)]
pub(in crate::commands::multi_backup) fn export_skins_step(
    ctx: &mut MultiBackupContext<'_>,
    skin_ids: &[String],
) -> Result<(), IpcError> {
    let Some(partial_root) = ctx.partial_root else {
        return Ok(());
    };

    let all_cached = bb_sqlite::get_all_skins(ctx.conn).map_err(|e| e.into_ipc_error())?;
    let selected_skins: Vec<SkinRecord> = all_cached
        .into_iter()
        .filter(|s| skin_ids.contains(&s.id))
        .collect();

    let total_skins = selected_skins.len();
    tracing::info!(
        "Starting skin export: {} skins selected to {}",
        total_skins,
        partial_root.display()
    );

    let (lazer_resolved_dir, lazer_skins_map): (Option<PathBuf>, HashMap<String, _>) =
        if ctx.request.source_client == ClientSourceType::Lazer
            || ctx.request.source_client == ClientSourceType::Hybrid
        {
            if let Some(ref dir) = ctx.settings.osu_lazer_dir {
                let resolved = resolve_lazer_storage_dir(Path::new(dir));
                let realm_path = resolved.join("client.realm");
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
                let skins = reader.read_skins().map_err(|e| e.into_ipc_error())?;
                (
                    Some(resolved),
                    skins.into_iter().map(|s| (s.id.clone(), s)).collect(),
                )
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

    for (idx, skin) in selected_skins.into_iter().enumerate() {
        ctx.check_cancelled()?;

        let raw_filename = format!("{}.osk", skin.name);
        let mut exported = false;
        let mut file_bytes = 0u64;
        let mut bundled_rel = String::new();
        let mut skip_reason: Option<String> = None;

        if skin.source == ClientSourceType::Stable {
            if let Some(ref stable_dir) = ctx.settings.osu_stable_dir {
                let src_folder = PathBuf::from(stable_dir)
                    .join("Skins")
                    .join(&skin.folder_or_hash_path);
                if src_folder.is_dir() {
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
                        Ok(()) => {
                            if let Ok(meta) = osk_dest.metadata() {
                                file_bytes = meta.len();
                                ctx.total_archive_bytes += file_bytes;
                                bundled_rel = manifest_rel;
                                exported = true;
                            }
                        }
                        Err(err) => {
                            skip_reason = Some(format!("Failed to package .osk: {err}"));
                        }
                    }
                } else {
                    skip_reason = Some(format!(
                        "Skin directory not found on disk: {}",
                        src_folder.display()
                    ));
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
                    Ok(p) => {
                        if let Ok(meta) = p.metadata() {
                            file_bytes = meta.len();
                            ctx.total_archive_bytes += file_bytes;
                            bundled_rel = manifest_rel;
                            exported = true;
                        }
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
                file_count: skin.file_count,
                total_bytes: file_bytes,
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
