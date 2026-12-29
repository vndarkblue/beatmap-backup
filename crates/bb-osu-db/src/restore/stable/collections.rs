use crate::collection_db::{
    read_stable_collections, write_stable_collections, StableCollection, StableCollectionDatabase,
};
use crate::error::OsuDbError;
use crate::restore::manifest::UnifiedManifest;
use bb_core::models::restore::{CollectionMergeMode, RestoreExecutionOptions};
use std::collections::HashSet;
use std::path::Path;

pub(super) fn merge_collections_db_step(
    stable_root: &Path,
    manifest: &UnifiedManifest,
    options: &RestoreExecutionOptions,
) -> Result<(usize, String), OsuDbError> {
    bb_fs::ensure_osu_client_not_running(
        bb_core::models::backup::ClientSourceType::Stable,
        Some(stable_root).filter(|p| !p.as_os_str().is_empty()),
        None,
    )?;
    let coll_db_path = stable_root.join("collection.db");
    let mut target_coll_db = if coll_db_path.is_file() {
        read_stable_collections(&coll_db_path, false)?
    } else {
        StableCollectionDatabase {
            version: 20_250_108,
            collections: Vec::new(),
        }
    };

    let mut collections_restored = 0;

    let collections =
        bb_core::models::backup::disambiguate_collection_items(manifest.collections.clone());
    for src_coll in &collections {
        let trimmed_src_name = src_coll.name.trim();
        let normalized_src_md5s: Vec<String> = src_coll
            .md5_list
            .iter()
            .map(|m| m.trim().to_ascii_lowercase())
            .filter(|m| !m.is_empty())
            .collect();

        let existing_idx = target_coll_db
            .collections
            .iter()
            .position(|c| c.name.trim().eq_ignore_ascii_case(trimmed_src_name));

        match options.collection_merge_mode {
            CollectionMergeMode::Union => {
                if let Some(idx) = existing_idx {
                    let existing = &mut target_coll_db.collections[idx];
                    let mut md5_set: HashSet<String> = existing
                        .beatmap_md5s
                        .iter()
                        .map(|m| m.trim().to_ascii_lowercase())
                        .collect();
                    let mut added_any = false;
                    for md5 in &normalized_src_md5s {
                        if md5_set.insert(md5.clone()) {
                            existing.beatmap_md5s.push(md5.clone());
                            added_any = true;
                        }
                    }
                    if added_any || !normalized_src_md5s.is_empty() {
                        collections_restored += 1;
                    }
                } else {
                    target_coll_db.collections.push(StableCollection {
                        name: src_coll.name.clone(),
                        beatmap_md5s: normalized_src_md5s,
                    });
                    collections_restored += 1;
                }
            }
            CollectionMergeMode::SourceOnly => {
                if let Some(idx) = existing_idx {
                    target_coll_db.collections[idx].beatmap_md5s = normalized_src_md5s;
                    collections_restored += 1;
                } else {
                    target_coll_db.collections.push(StableCollection {
                        name: src_coll.name.clone(),
                        beatmap_md5s: normalized_src_md5s,
                    });
                    collections_restored += 1;
                }
            }
            CollectionMergeMode::TargetOverride => {
                if existing_idx.is_none() {
                    target_coll_db.collections.push(StableCollection {
                        name: src_coll.name.clone(),
                        beatmap_md5s: normalized_src_md5s,
                    });
                    collections_restored += 1;
                }
            }
        }
    }

    if !coll_db_path.exists() {
        // Preserve the empty pre-restore state when creating a new database.
        let empty = StableCollectionDatabase {
            version: target_coll_db.version,
            collections: Vec::new(),
        };
        let bytes = crate::collection_db::serialize_collection_db(&empty)?;
        let backup_path = coll_db_path.with_extension("db.bak");
        if !backup_path.exists() {
            bb_fs::atomic_write_file(&backup_path, &bytes)?;
        }
    }
    write_stable_collections(&coll_db_path, &target_coll_db, true)?;
    let bak_path = coll_db_path
        .with_extension("db.bak")
        .to_string_lossy()
        .to_string();

    Ok((collections_restored, bak_path))
}
