use super::MultiBackupContext;
use crate::commands::backup::query_grouped_collections;
use bb_core::error::IpcError;
use bb_core::models::backup::ClientSourceType;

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
    Ok(())
}
