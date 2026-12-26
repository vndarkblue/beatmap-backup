use super::MultiBackupContext;
use crate::commands::backup::{
    query_grouped_collections, resolve_collection_missing_online_set_ids,
};
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{BbakSetItemV3, ClientSourceType};
use rusqlite::OptionalExtension;
use std::collections::HashSet;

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
    for id in ids {
        let manifest_id = i32::try_from(id)
            .map_err(|e| IpcError::new(ErrorCode::InvalidMetadata, e.to_string()))?;
        let metadata: Option<(String, String, String)> = ctx
            .conn
            .query_row(
                "SELECT artist, title, creator FROM beatmapsets WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        let (artist, title, creator) = metadata.unwrap_or_default();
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
