use super::where_builder::escape_wildcards;
use bb_core::models::filter::{BeatmapFilterQuery, SortDirection, SortField};
use rusqlite::types::Value;

#[allow(clippy::too_many_lines)]
fn build_relevance_score_expr(search_raw: &str) -> (String, Vec<Value>) {
    let mut score_parts = Vec::new();
    let mut params = Vec::new();
    let escaped_phrase = escape_wildcards(search_raw);

    // 0. Numeric ID match (+200)
    if let Ok(num_val) = search_raw.parse::<i64>() {
        if num_val > 0 {
            score_parts.push("(CASE WHEN b.id = ? OR s.id = ? THEN 200 ELSE 0 END)".to_string());
            params.push(Value::Integer(num_val));
            params.push(Value::Integer(num_val));
        }
    }

    // 1. Exact match Title (+100)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.title) = NORMALIZE_TEXT(?) OR NORMALIZE_TEXT(s.title_unicode) = NORMALIZE_TEXT(?) THEN 100 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(search_raw.to_string()));
    params.push(Value::Text(search_raw.to_string()));

    // 2. Exact match Artist (+90)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.artist) = NORMALIZE_TEXT(?) OR NORMALIZE_TEXT(s.artist_unicode) = NORMALIZE_TEXT(?) THEN 90 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(search_raw.to_string()));
    params.push(Value::Text(search_raw.to_string()));

    // 3. Prefix match Title (+70)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.title) LIKE NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.title_unicode) LIKE NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 70 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase.clone()));
    params.push(Value::Text(escaped_phrase.clone()));

    // 4. Prefix match Artist (+60)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.artist) LIKE NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.artist_unicode) LIKE NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 60 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase.clone()));
    params.push(Value::Text(escaped_phrase.clone()));

    // 5. Contains Title (+50)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.title) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.title_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 50 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase.clone()));
    params.push(Value::Text(escaped_phrase.clone()));

    // 6. Contains Artist (+40)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.artist) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.artist_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 40 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase.clone()));
    params.push(Value::Text(escaped_phrase.clone()));

    // 7. Contains Creator (+30)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(s.creator) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 30 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase.clone()));

    // 8. Exact match Version / Diff (+40)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(b.version) = NORMALIZE_TEXT(?) THEN 40 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(search_raw.to_string()));

    // 9. Contains Version (+25)
    score_parts.push(
        "(CASE WHEN NORMALIZE_TEXT(b.version) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 25 ELSE 0 END)".to_string(),
    );
    params.push(Value::Text(escaped_phrase));

    // 10. Multi-token scoring
    let tokens: Vec<&str> = search_raw.split_whitespace().collect();
    if tokens.len() > 1 {
        for tok in tokens {
            let esc = escape_wildcards(tok);

            if let Ok(num_val) = tok.parse::<i64>() {
                if num_val > 0 {
                    score_parts
                        .push("(CASE WHEN b.id = ? OR s.id = ? THEN 100 ELSE 0 END)".to_string());
                    params.push(Value::Integer(num_val));
                    params.push(Value::Integer(num_val));
                }
            }

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(s.title) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.title_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 15 ELSE 0 END)".to_string(),
            );
            params.push(Value::Text(esc.clone()));
            params.push(Value::Text(esc.clone()));

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(s.artist) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.artist_unicode) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 12 ELSE 0 END)".to_string(),
            );
            params.push(Value::Text(esc.clone()));
            params.push(Value::Text(esc.clone()));

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(s.creator) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 8 ELSE 0 END)".to_string(),
            );
            params.push(Value::Text(esc.clone()));

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(b.version) = NORMALIZE_TEXT(?) THEN 15 ELSE 0 END)"
                    .to_string(),
            );
            params.push(Value::Text(tok.to_string()));

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(b.version) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 6 ELSE 0 END)".to_string(),
            );
            params.push(Value::Text(esc.clone()));

            score_parts.push(
                "(CASE WHEN NORMALIZE_TEXT(s.tags) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' OR NORMALIZE_TEXT(s.source) LIKE '%' || NORMALIZE_TEXT(?) || '%' ESCAPE '\\' THEN 2 ELSE 0 END)".to_string(),
            );
            params.push(Value::Text(esc.clone()));
            params.push(Value::Text(esc));
        }
    }

    (score_parts.join(" + "), params)
}

pub(super) fn build_order_by(query: &BeatmapFilterQuery) -> (String, Vec<Value>) {
    let sort_by = query.sort_by.unwrap_or(SortField::Relevance);
    let dir = match query.sort_order.unwrap_or(SortDirection::Asc) {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
    };

    match sort_by {
        SortField::Relevance => {
            let search_raw = query.search.as_deref().unwrap_or("").trim();
            if search_raw.is_empty() {
                return (
                    "ORDER BY MAX(b.stars) DESC, s.id DESC".to_string(),
                    Vec::new(),
                );
            }
            let (score_expr, params) = build_relevance_score_expr(search_raw);
            (
                format!("ORDER BY SUM({score_expr}) DESC, MAX(b.stars) DESC, s.id DESC"),
                params,
            )
        }
        SortField::Title => (
            format!("ORDER BY LOWER(s.title) {dir}, LOWER(s.artist) {dir}, s.id ASC"),
            Vec::new(),
        ),
        SortField::Artist => (
            format!("ORDER BY LOWER(s.artist) {dir}, LOWER(s.title) {dir}, s.id ASC"),
            Vec::new(),
        ),
        SortField::Creator => (
            format!("ORDER BY LOWER(s.creator) {dir}, s.id ASC"),
            Vec::new(),
        ),
        SortField::Bpm => (format!("ORDER BY s.bpm {dir}, s.id ASC"), Vec::new()),
        SortField::Stars => (format!("ORDER BY MAX(b.stars) {dir}, s.id ASC"), Vec::new()),
        SortField::DateAdded => (format!("ORDER BY s.added_at {dir}, s.id ASC"), Vec::new()),
        SortField::LastPlayed => (
            format!("ORDER BY MAX(b.last_played) {dir}, s.id ASC"),
            Vec::new(),
        ),
        SortField::DifficultyCount => {
            (format!("ORDER BY COUNT(b.md5) {dir}, s.id ASC"), Vec::new())
        }
        SortField::DrainTime => (
            format!("ORDER BY MAX(b.hit_length) {dir}, s.id ASC"),
            Vec::new(),
        ),
        SortField::Version => (
            format!("ORDER BY LOWER(b.version) {dir}, s.id ASC"),
            Vec::new(),
        ),
    }
}

pub(super) fn build_beatmap_order_by(query: &BeatmapFilterQuery) -> (String, Vec<Value>) {
    let sort_by = query.sort_by.unwrap_or(SortField::Relevance);
    let dir = match query.sort_order.unwrap_or(SortDirection::Asc) {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
    };

    match sort_by {
        SortField::Relevance => {
            let search_raw = query.search.as_deref().unwrap_or("").trim();
            if search_raw.is_empty() {
                return (
                    "ORDER BY b.stars DESC, s.id DESC, b.md5 ASC".to_string(),
                    Vec::new(),
                );
            }
            let (score_expr, params) = build_relevance_score_expr(search_raw);
            (
                format!("ORDER BY ({score_expr}) DESC, b.stars DESC, s.id DESC, b.md5 ASC"),
                params,
            )
        }
        SortField::Title => (
            format!("ORDER BY LOWER(s.title) {dir}, LOWER(s.artist) {dir}, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::Artist => (
            format!("ORDER BY LOWER(s.artist) {dir}, LOWER(s.title) {dir}, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::Creator => (
            format!("ORDER BY LOWER(s.creator) {dir}, s.id ASC, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::Bpm => (
            format!("ORDER BY b.bpm {dir}, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::Stars => (
            format!("ORDER BY b.stars {dir}, b.bpm ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::DateAdded => (
            format!("ORDER BY s.added_at {dir}, s.id ASC, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::LastPlayed => (
            format!("ORDER BY b.last_played {dir}, s.id ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::DifficultyCount => (
            format!("ORDER BY b.stars {dir}, s.id ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::DrainTime => (
            format!("ORDER BY b.hit_length {dir}, s.id ASC, b.md5 ASC"),
            Vec::new(),
        ),
        SortField::Version => (
            format!("ORDER BY LOWER(b.version) {dir}, b.stars ASC, b.md5 ASC"),
            Vec::new(),
        ),
    }
}
