use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::BbakCollectionItem;
use std::collections::HashSet;

pub(crate) fn append_source_where_clause(
    stable: Option<bool>,
    lazer: Option<bool>,
    where_clauses: &mut Vec<String>,
) -> bool {
    match (stable, lazer) {
        (Some(true), Some(false)) => {
            where_clauses.push("s.data_source IN ('osu_db', 'local_scan')".to_string());
            true
        }
        (Some(false), Some(true)) => {
            where_clauses
                .push("(s.lazer_uuid IS NOT NULL OR s.data_source = 'lazer_db')".to_string());
            true
        }
        (Some(false), Some(false)) => false,
        _ => true,
    }
}

pub(crate) fn parse_collection_key(key: &str) -> (Option<&str>, &str) {
    if let Some(name) = key.strip_prefix("stable:") {
        (Some("stable"), name)
    } else if let Some(name) = key.strip_prefix("lazer:") {
        (Some("lazer"), name)
    } else if let Some(name) = key.strip_prefix("both:") {
        (None, name)
    } else {
        (None, key)
    }
}

pub(crate) fn append_collection_where_clause(
    keys: &[String],
    where_clauses: &mut Vec<String>,
    params_vec: &mut Vec<rusqlite::types::Value>,
) -> bool {
    if keys.is_empty() {
        return false;
    }
    let mut sub_conds = Vec::with_capacity(keys.len());
    for key in keys {
        let (src_opt, name) = parse_collection_key(key);
        if let Some(src) = src_opt {
            sub_conds.push("(c.collection_source = ? AND c.collection_name = ?)".to_string());
            params_vec.push(rusqlite::types::Value::Text(src.to_string()));
            params_vec.push(rusqlite::types::Value::Text(name.to_string()));
        } else {
            sub_conds.push("c.collection_name = ?".to_string());
            params_vec.push(rusqlite::types::Value::Text(name.to_string()));
        }
    }
    where_clauses.push(format!(
        "EXISTS (SELECT 1 FROM beatmaps b JOIN collection_map_cache c ON c.md5 = b.md5 WHERE b.beatmapset_id = s.id AND ({}))",
        sub_conds.join(" OR ")
    ));
    true
}

pub(crate) fn mode_str_to_u8(mode: &str) -> u8 {
    match mode {
        "taiko" => 1,
        "catch" => 2,
        "mania" => 3,
        _ => 0,
    }
}

pub(crate) fn query_grouped_collections(
    conn: &rusqlite::Connection,
    stable: Option<bool>,
    lazer: Option<bool>,
    selected_collections: Option<&[String]>,
    merge_by_name: bool,
) -> Result<Vec<BbakCollectionItem>, IpcError> {
    use bb_core::models::backup::{disambiguate_collection_items, CollectionExportSource};
    if selected_collections.is_some_and(<[String]>::is_empty) {
        return Ok(Vec::new());
    }
    let mut grouped: Vec<BbakCollectionItem> = Vec::new();
    for (source, enabled, export_source) in [
        ("stable", stable, CollectionExportSource::Stable),
        ("lazer", lazer, CollectionExportSource::Lazer),
    ] {
        if enabled == Some(false) {
            continue;
        }
        let cols = bb_sqlite::list_source_collections_with_counts(conn, source)
            .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
        for col in cols {
            if selected_collections.is_some_and(|keys| {
                !keys.iter().any(|key| {
                    let (src, name) = parse_collection_key(key);
                    name == col.name && src.is_none_or(|s| s == source)
                })
            }) {
                continue;
            }
            if merge_by_name {
                if let Some(existing) = grouped.iter_mut().find(|c| c.name == col.name) {
                    if existing.source != Some(export_source) {
                        existing.source = Some(CollectionExportSource::Both);
                    }
                    let mut seen: HashSet<_> = existing.md5_list.iter().cloned().collect();
                    existing
                        .md5_list
                        .extend(col.md5_list.into_iter().filter(|m| seen.insert(m.clone())));
                    continue;
                }
            }
            grouped.push(BbakCollectionItem {
                name: col.name,
                source: Some(export_source),
                md5_list: col.md5_list,
            });
        }
    }
    Ok(disambiguate_collection_items(grouped))
}

/// Resolve set IDs for the selected collections, excluding IDs already included.
pub(crate) fn resolve_collection_missing_online_set_ids(
    conn: &rusqlite::Connection,
    stable: Option<bool>,
    lazer: Option<bool>,
    selected_collections: Option<&[String]>,
    already_included_set_ids: &HashSet<i64>,
) -> Result<Vec<i64>, IpcError> {
    let cols = query_grouped_collections(conn, stable, lazer, selected_collections, false)?;
    let md5s: Vec<_> = cols.into_iter().flat_map(|c| c.md5_list).collect();
    let ids = bb_sqlite::query_resolved_set_ids_for_md5s(conn, &md5s)
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;
    Ok(ids
        .into_iter()
        .filter(|id| !already_included_set_ids.contains(id))
        .collect())
}
