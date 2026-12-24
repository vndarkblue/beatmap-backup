use bb_core::error::{ErrorCode, IpcError};
use bb_core::models::backup::BbakCollectionItem;
use std::collections::{HashMap, HashSet};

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
    let mut coll_where = Vec::new();
    let mut coll_params: Vec<rusqlite::types::Value> = Vec::new();

    match (stable, lazer) {
        (Some(true), Some(false)) => {
            coll_where.push("c.collection_source = 'stable'".to_string());
        }
        (Some(false), Some(true)) => {
            coll_where.push("c.collection_source = 'lazer'".to_string());
        }
        _ => {}
    }

    if let Some(keys) = selected_collections {
        if keys.is_empty() {
            return Ok(Vec::new());
        }
        let mut sub_conds = Vec::with_capacity(keys.len());
        for key in keys {
            let (src_opt, name) = parse_collection_key(key);
            if let Some(src) = src_opt {
                sub_conds.push("(c.collection_source = ? AND c.collection_name = ?)".to_string());
                coll_params.push(rusqlite::types::Value::Text(src.to_string()));
                coll_params.push(rusqlite::types::Value::Text(name.to_string()));
            } else {
                sub_conds.push("c.collection_name = ?".to_string());
                coll_params.push(rusqlite::types::Value::Text(name.to_string()));
            }
        }
        coll_where.push(format!("({})", sub_conds.join(" OR ")));
    }

    let where_sql = if coll_where.is_empty() {
        String::new()
    } else {
        format!("WHERE {}", coll_where.join(" AND "))
    };
    let sql = format!(
        "SELECT c.collection_name, c.collection_source, c.md5 FROM collection_map_cache c {where_sql} ORDER BY c.collection_name ASC, c.collection_source ASC"
    );
    let mut stmt = conn
        .prepare(&sql)
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    let rows = stmt
        .query_map(rusqlite::params_from_iter(coll_params.iter()), |r| {
            let name: String = r.get(0)?;
            let src: String = r.get(1)?;
            let md5: String = r.get(2)?;
            Ok((name, src, md5))
        })
        .map_err(|e| IpcError::new(ErrorCode::DatabaseError, e.to_string()))?;

    let mut grouped: Vec<(String, Vec<String>, HashSet<String>)> = Vec::new();
    let mut key_to_idx: HashMap<String, usize> = HashMap::new();

    for row in rows.flatten() {
        let (name, src, md5) = row;
        let group_key = if merge_by_name {
            name.clone()
        } else {
            format!("{src}:{name}")
        };
        let idx = if let Some(&i) = key_to_idx.get(&group_key) {
            i
        } else {
            let i = grouped.len();
            grouped.push((name, Vec::new(), HashSet::new()));
            key_to_idx.insert(group_key, i);
            i
        };
        if grouped[idx].2.insert(md5.clone()) {
            grouped[idx].1.push(md5);
        }
    }

    Ok(grouped
        .into_iter()
        .map(|(name, md5_list, _)| BbakCollectionItem { name, md5_list })
        .collect())
}
