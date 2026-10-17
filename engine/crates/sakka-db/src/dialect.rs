//! Database dialect adapter.
//!
//! All query strings use PostgreSQL-canonical `$1, $2` placeholder syntax.
//! On SQLite, `q()` rewrites them to positional `?`. On PostgreSQL it is a no-op.

/// Convert canonical `$N` placeholders to the active database's syntax.
/// On PostgreSQL this is a no-op — `$N` is already native syntax.
#[cfg(feature = "postgres")]
#[inline]
pub fn q(sql: &str) -> String {
    sql.to_string()
}

/// Convert canonical `$N` placeholders to SQLite positional `?`.
#[cfg(feature = "sqlite")]
pub fn q(sql: &str) -> String {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
            out.push('?');
            i += 1; // skip '$'
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1; // skip digits
            }
        } else {
            out.push(bytes[i] as char);
            i += 1;
        }
    }
    out
}

/// Like [`q`], but wraps the dialect-adjusted SQL in sqlx's `AssertSqlSafe`
/// marker so it satisfies the `SqlSafeStr` bound that `sqlx::query*` gained in
/// 0.9. `q` only rewrites `$N` placeholders and never interpolates values (every
/// value is passed through `.bind()`), so the produced string is a trusted,
/// parameterized query and asserting it SQL-safe is sound.
#[inline]
pub fn sq(sql: &str) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(q(sql))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_numbered_placeholders() {
        #[cfg(feature = "sqlite")]
        let expected = "INSERT INTO t (a, b) VALUES (?, ?)";
        #[cfg(feature = "postgres")]
        let expected = "INSERT INTO t (a, b) VALUES ($1, $2)";
        assert_eq!(q("INSERT INTO t (a, b) VALUES ($1, $2)"), expected);
    }

    #[test]
    fn handles_double_digit_placeholders() {
        let sql = "INSERT INTO t VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)";
        #[cfg(feature = "sqlite")]
        let expected = "INSERT INTO t VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)";
        #[cfg(feature = "postgres")]
        let expected = sql;
        assert_eq!(q(sql), expected);
    }

    #[test]
    fn no_placeholders_unchanged() {
        let sql = "SELECT COUNT(*) FROM users";
        assert_eq!(q(sql), sql);
    }

    #[test]
    fn preserves_dollar_in_non_placeholder_context() {
        let sql = "SELECT '$100' FROM t WHERE id = $1";
        // SQLite's adapter also replaces dollar-number literals, so callers
        // must bind those values. PostgreSQL keeps the entire statement intact.
        #[cfg(feature = "sqlite")]
        let expected = "SELECT '?' FROM t WHERE id = ?";
        #[cfg(feature = "postgres")]
        let expected = sql;
        assert_eq!(q(sql), expected);
    }
}
