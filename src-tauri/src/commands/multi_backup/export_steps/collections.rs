use super::MultiBackupContext;
use crate::commands::backup::{
    query_grouped_collections, resolve_collection_missing_online_set_ids,
};
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{BbakSetItemV3, ClientSourceType};
use std::collections::{HashMap, HashSet};

pub(super) fn append_collection_set_ids(ctx: &mut MultiBackupContext<'_>) -> Result<(), IpcError> {
    if !ctx.request.backup_online_ids {
        return Ok(());
    }
    let (stable, lazer) = match ctx.request.source_client {
        ClientSourceType::Stable => (Some(true), Some(false)),
        ClientSourceType::Lazer => (Some(false), Some(true)),
        ClientSourceType::Hybrid => (Some(true), Some(true)),
    };
    let included: HashSet<_> = ctx.manifest_sets.iter().map(|s| i64::from(s.id)).collect();
    let ids = resolve_collection_missing_online_set_ids(
        ctx.conn,
        stable,
        lazer,
        ctx.request.selected_collection_keys.as_deref(),
        &included,
    )?;
    if ids.is_empty() {
        return Ok(());
    }

    let mut metadata_by_id: HashMap<i64, (String, String, String)> =
        HashMap::with_capacity(ids.len());
    for chunk in ids.chunks(900) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, artist, title, creator FROM beatmapsets WHERE id IN ({placeholders})"
        );
        let mut stmt = ctx
            .conn
            .prepare(&sql)
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(chunk.iter()), |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    (
                        r.get::<_, Option<String>>(1)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(2)?.unwrap_or_default(),
                        r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                    ),
                ))
            })
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        for row_res in rows {
            let (id, meta) =
                row_res.map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
            metadata_by_id.insert(id, meta);
        }
    }

    for id in ids {
        let manifest_id = i32::try_from(id)
            .map_err(|e| IpcError::new(ErrorCode::InvalidMetadata, e.to_string()))?;
        let (artist, title, creator) = metadata_by_id.remove(&id).unwrap_or_default();
        ctx.manifest_sets.push(BbakSetItemV3 {
            id: manifest_id,
            artist,
            title,
            creator,
            folder_name: None,
            bundled_osz_file: None,
            beatmaps: Vec::new(),
        });
    }
    Ok(())
}

pub(in crate::commands::multi_backup) fn export_collections_step(
    ctx: &mut MultiBackupContext<'_>,
) -> Result<(), IpcError> {
    let (stable_opt, lazer_opt) = match ctx.request.source_client {
        ClientSourceType::Stable => (Some(true), Some(false)),
        ClientSourceType::Lazer => (Some(false), Some(true)),
        ClientSourceType::Hybrid => (Some(true), Some(true)),
    };
    ctx.manifest_collections = query_grouped_collections(
        ctx.conn,
        stable_opt,
        lazer_opt,
        ctx.request.selected_collection_keys.as_deref(),
        ctx.request.merge_collection_names,
    )?;
    append_collection_set_ids(ctx)?;
    Ok(())
}
