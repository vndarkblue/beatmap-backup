pub mod beatmaps;
pub mod collections;
pub mod scores_replays;
pub mod skins;

pub(super) use beatmaps::export_beatmaps_step;
pub(super) use collections::export_collections_step;
pub(super) use scores_replays::export_scores_and_replays_step;
pub(super) use skins::export_skins_step;

use super::export_pipeline::ProcessGuardFn;
use crate::events::MultiBackupProgressPayload;
use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::{
    BackupSkippedItem, BbakCollectionItem, BbakScoreItem, BbakSetItemV3, BbakSkinItem,
    ClientSourceType, PinnedDependencyItem, UnifiedBackupRequest,
};
use bb_core::models::download::QueueItem;
use bb_core::models::settings::AppSettings;
use bb_fs::BundlePathAllocator;
use bb_osu_db::lazer_realm::{LazerBeatmapSet, LazerScore, LazerSkin};
use bb_osu_db::LazerDatabaseReader;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Debug, Default)]
pub(in crate::commands::multi_backup) struct LazerRunCache {
    pub resolved_dir: Option<PathBuf>,
    pub beatmap_sets: Option<Arc<HashMap<String, LazerBeatmapSet>>>,
    pub skins: Option<Vec<LazerSkin>>,
    pub scores: Option<Vec<LazerScore>>,
}

pub(super) struct MultiBackupContext<'a> {
    pub conn: &'a mut rusqlite::Connection,
    pub settings: &'a AppSettings,
    pub request: &'a UnifiedBackupRequest,
    pub partial_root: Option<&'a Path>,
    pub allocator: &'a mut BundlePathAllocator,
    pub queue_items: &'a [QueueItem],
    pub cancel_flag: &'a AtomicBool,
    pub on_progress: &'a mut dyn FnMut(MultiBackupProgressPayload),
    pub lazer_reader_override: Option<&'a dyn LazerDatabaseReader>,
    pub process_guard_fn: &'a ProcessGuardFn,
    pub lazer_cache: LazerRunCache,
    pub warnings: Vec<BackupSkippedItem>,
    pub total_archive_bytes: u64,
    pub manifest_sets: Vec<BbakSetItemV3>,
    pub total_beatmaps: usize,
    pub manifest_skins: Vec<BbakSkinItem>,
    pub manifest_scores: Vec<BbakScoreItem>,
    pub manifest_collections: Vec<BbakCollectionItem>,
    pub pinned_dependencies: Vec<PinnedDependencyItem>,
    pub packaged_set_paths: HashMap<(ClientSourceType, i64), String>,
}

impl MultiBackupContext<'_> {
    pub(super) fn check_cancelled(&self) -> Result<(), IpcError> {
        if self.cancel_flag.load(Ordering::SeqCst) {
            return Err(IpcError::new(
                ErrorCode::Cancelled,
                "Backup cancelled by user".to_string(),
            ));
        }
        Ok(())
    }

    pub(super) fn emit_progress_and_check_cancel(
        &mut self,
        payload: MultiBackupProgressPayload,
    ) -> Result<(), IpcError> {
        self.check_cancelled()?;
        (self.on_progress)(payload);
        self.check_cancelled()
    }
}
