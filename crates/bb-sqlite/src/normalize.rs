use rusqlite::functions::FunctionFlags;
use rusqlite::Connection;
use unicode_normalization::UnicodeNormalization;

/// Normalizes a string for diacritic-insensitive, case-insensitive, and whitespace-collapsed search:
/// 1. Replaces Vietnamese `đ`/`Đ` with `d`.
/// 2. Decomposes into Unicode NFD form.
/// 3. Filters out combining diacritical marks (`\u{0300}..=\u{036F}`).
/// 4. Converts all characters to lowercase.
/// 5. Collapses multiple consecutive whitespace characters into a single space and trims edges.
#[must_use]
pub fn normalize_text(input: &str) -> String {
    let preprocessed: String = input
        .chars()
        .map(|c| match c {
            'đ' | 'Đ' => 'd',
            other => other,
        })
        .collect();

    let stripped: String = preprocessed
        .nfd()
        .filter(|&c| !('\u{0300}'..='\u{036F}').contains(&c))
        .collect();

    let mut result = String::with_capacity(stripped.len());
    let mut last_was_space = false;

    for c in stripped.to_lowercase().chars() {
        if c.is_whitespace() {
            if !last_was_space {
                result.push(' ');
                last_was_space = true;
            }
        } else {
            result.push(c);
            last_was_space = false;
        }
    }

    result.trim().to_string()
}

/// Registers the deterministic custom `NORMALIZE_TEXT` scalar function on a SQLite connection.
///
/// # Errors
/// Returns `rusqlite::Error` if function creation fails.
pub fn register_normalize_function(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.create_scalar_function(
        "NORMALIZE_TEXT",
        1,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let val = ctx.get_raw(0);
            match val.as_str() {
                Ok(s) => Ok(normalize_text(s)),
                Err(_) => Ok(String::new()),
            }
        },
    )
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_vietnamese_diacritics() {
        assert_eq!(normalize_text("Tiếng Việt"), "tieng viet");
        assert_eq!(normalize_text("tiếng việt"), "tieng viet");
        assert_eq!(normalize_text("TIẾNG VIỆT"), "tieng viet");
        assert_eq!(normalize_text("Đi Đu Đưa Đi"), "di du dua di");
        assert_eq!(normalize_text("Bích Phương"), "bich phuong");
    }

    #[test]
    fn test_normalize_whitespace_and_casing() {
        assert_eq!(
            normalize_text("  Make   It   Funky  Now  "),
            "make it funky now"
        );
        assert_eq!(normalize_text("TUYU"), "tuyu");
        assert_eq!(normalize_text(""), "");
    }

    #[test]
    fn test_sqlite_scalar_function_execution() {
        let conn = Connection::open_in_memory().unwrap();
        register_normalize_function(&conn).unwrap();

        let res: String = conn
            .query_row(
                "SELECT NORMALIZE_TEXT('Đường Đến Ngày Vinh Quang')",
                [],
                |r| r.get(0),
            )
            .unwrap();

        assert_eq!(res, "duong den ngay vinh quang");
    }
}
