use bb_core::models::beatmap::{BeatmapSource, GameMode};
use bb_core::models::filter::BeatmapFilterQuery;
use rusqlite::types::Value;

pub(super) struct FilterClause {
    pub where_sql: String,
    pub params: Vec<Value>,
}

pub(super) fn escape_wildcards(raw: &str) -> String {
    raw.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

#[allow(clippy::too_many_lines)]
fn build_mode_stat_clause(query: &BeatmapFilterQuery) -> FilterClause {
    let effective_modes = query
        .modes
        .as_ref()
        .filter(|m| !m.is_empty())
        .cloned()
        .unwrap_or_else(|| {
            vec![
                GameMode::Osu,
                GameMode::Taiko,
                GameMode::Catch,
                GameMode::Mania,
            ]
        });

    let mut mode_parts = Vec::new();
    let mut params = Vec::new();

    for mode in effective_modes {
        let mut sub_parts = vec!["b.mode = ?".to_string()];
        params.push(Value::Text(mode.as_str().to_string()));

        // Stars (all modes)
        if let Some(range) = query.stars {
            if let Some(min) = range.min {
                sub_parts.push("b.stars >= ?".to_string());
                params.push(Value::Real(min));
            }
            if let Some(max) = range.max {
                sub_parts.push("b.stars <= ?".to_string());
                params.push(Value::Real(max));
            }
        }

        // BPM (all modes)
        if let Some(range) = query.bpm {
            if let Some(min) = range.min {
                sub_parts.push("b.bpm >= ?".to_string());
                params.push(Value::Real(min));
            }
            if let Some(max) = range.max {
                sub_parts.push("b.bpm <= ?".to_string());
                params.push(Value::Real(max));
            }
        }

        // Length (all modes)
        if let Some(range) = query.length {
            if let Some(min) = range.min {
                #[allow(clippy::cast_possible_truncation)]
                let val = min as i64;
                sub_parts.push("b.total_length >= ?".to_string());
                params.push(Value::Integer(val));
            }
            if let Some(max) = range.max {
                #[allow(clippy::cast_possible_truncation)]
                let val = max as i64;
                sub_parts.push("b.total_length <= ?".to_string());
                params.push(Value::Integer(val));
            }
        }

        // HP (all modes)
        if let Some(range) = query.hp {
            if let Some(min) = range.min {
                sub_parts.push("b.hp >= ?".to_string());
                params.push(Value::Real(min));
            }
            if let Some(max) = range.max {
                sub_parts.push("b.hp <= ?".to_string());
                params.push(Value::Real(max));
            }
        }

        // OD (all modes)
        if let Some(range) = query.od {
            if let Some(min) = range.min {
                sub_parts.push("b.od >= ?".to_string());
                params.push(Value::Real(min));
            }
            if let Some(max) = range.max {
                sub_parts.push("b.od <= ?".to_string());
                params.push(Value::Real(max));
            }
        }

        // CS: Only for osu, catch, mania (NOT taiko)
        if matches!(mode, GameMode::Osu | GameMode::Catch | GameMode::Mania) {
            if let Some(range) = query.cs {
                if let Some(min) = range.min {
                    sub_parts.push("b.cs >= ?".to_string());
                    params.push(Value::Real(min));
                }
                if let Some(max) = range.max {
                    sub_parts.push("b.cs <= ?".to_string());
                    params.push(Value::Real(max));
                }
            }
        }

        // AR: Only for osu, catch (NOT taiko or mania)
        if matches!(mode, GameMode::Osu | GameMode::Catch) {
            if let Some(range) = query.ar {
                if let Some(min) = range.min {
                    sub_parts.push("b.ar >= ?".to_string());
                    params.push(Value::Real(min));
                }
                if let Some(max) = range.max {
                    sub_parts.push("b.ar <= ?".to_string());
                    params.push(Value::Real(max));
                }
            }
        }

        mode_parts.push(format!("({})", sub_parts.join(" AND ")));
    }

    if mode_parts.is_empty() {
        FilterClause {
            where_sql: "(1=1)".to_string(),
            params: Vec::new(),
        }
    } else {
        FilterClause {
            where_sql: format!("({})", mode_parts.join(" OR ")),
            params,
        }
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_where_clause(query: &BeatmapFilterQuery) -> FilterClause {
    let mut where_parts = Vec::new();
    let mut params = Vec::new();

    // Mode and Difficulty stats
    let mode_clause = build_mode_stat_clause(query);
    where_parts.push(mode_clause.where_sql);
    params.extend(mode_clause.params);

    // Statuses
    if let Some(ref statuses) = query.statuses {
        if !statuses.is_empty() {
            let placeholders = vec!["?"; statuses.len()].join(", ");
            where_parts.push(format!("b.status IN ({placeholders})"));
            for s in statuses {
                params.push(Value::Text(s.as_str().to_string()));
            }
        }
    }

    // Collections
    if let Some(ref collections) = query.collections {
        if !collections.is_empty() {
            let placeholders = vec!["?"; collections.len()].join(", ");
            where_parts.push(format!(
                "EXISTS (SELECT 1 FROM collection_map_cache c WHERE c.md5 = b.md5 AND c.collection_name IN ({placeholders}))"
            ));
            for col in collections {
                params.push(Value::Text(col.clone()));
            }
        }
    }

    // Played status: "all", "played", "unplayed"
    if let Some(ref played) = query.played_filter {
        match played.to_ascii_lowercase().as_str() {
            "played" => where_parts.push("b.played = 1".to_string()),
            "unplayed" => where_parts.push("b.played = 0".to_string()),
            _ => {}
        }
    }

    // Has video / storyboard
    if let Some(has_video) = query.has_video {
        where_parts.push("s.has_video = ?".to_string());
        params.push(Value::Integer(i64::from(has_video)));
    }
    if let Some(has_sb) = query.has_storyboard {
        where_parts.push("s.has_storyboard = ?".to_string());
        params.push(Value::Integer(i64::from(has_sb)));
    }

    // Data source filter
    if let Some(ref sources) = query.data_sources {
        if sources.is_empty() {
            where_parts.push("1 = 0".to_string());
        } else {
            let has_lazer = sources.iter().any(|s| matches!(s, BeatmapSource::LazerDb));
            let stable_sources: Vec<&BeatmapSource> = sources
                .iter()
                .filter(|s| matches!(s, BeatmapSource::OsuDb | BeatmapSource::LocalScan))
                .collect();

            let mut source_clauses = Vec::new();

            if !stable_sources.is_empty() {
                let placeholders = vec!["?"; stable_sources.len()].join(", ");
                source_clauses.push(format!("s.data_source IN ({placeholders})"));
                for src in stable_sources {
                    params.push(Value::Text(src.as_str().to_string()));
                }
            }

            if has_lazer {
                source_clauses
                    .push("(s.data_source = 'lazer_db' OR s.lazer_uuid IS NOT NULL)".to_string());
            }

            if source_clauses.len() == 1 {
                where_parts.push(source_clauses.remove(0));
            } else {
                where_parts.push(format!("({})", source_clauses.join(" OR ")));
            }
        }
    }

    // General search tokens
    if let Some(ref search_str) = query.search {
        let tokens: Vec<&str> = search_str.split_whitespace().collect();
        if !tokens.is_empty() {
            let mut token_clauses = Vec::new();
            for tok in tokens {
                let escaped = escape_wildcards(tok);
                let mut tok_parts = vec![
                    "(NORMALIZE_TEXT(s.artist) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.artist_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\')".to_string(),
                    "(NORMALIZE_TEXT(s.title) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.title_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\')".to_string(),
                    "NORMALIZE_TEXT(s.creator) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\'".to_string(),
                    "NORMALIZE_TEXT(s.source) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\'".to_string(),
                    "NORMALIZE_TEXT(s.tags) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\'".to_string(),
                    "NORMALIZE_TEXT(b.version) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\'".to_string(),
                ];

                for _ in 0..8 {
                    params.push(Value::Text(escaped.clone()));
                }

                // Numeric ID catch-all
                if let Ok(id_val) = tok.parse::<i64>() {
                    if id_val > 0 {
                        tok_parts.push("(b.id = ? OR s.id = ?)".to_string());
                        params.push(Value::Integer(id_val));
                        params.push(Value::Integer(id_val));
                    }
                }

                token_clauses.push(format!("({})", tok_parts.join(" OR ")));
            }

            where_parts.push(format!("({})", token_clauses.join(" AND ")));
        }
    }

    let where_sql = if where_parts.is_empty() {
        "WHERE 1=1".to_string()
    } else {
        format!("WHERE {}", where_parts.join(" AND "))
    };

    FilterClause { where_sql, params }
}
