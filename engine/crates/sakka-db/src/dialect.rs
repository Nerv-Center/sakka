//! Database dialect adapter.
//!
//! All query strings use PostgreSQL-canonical `$1, $2` placeholder syntax.
//! On SQLite, `q()` rewrites them to numbered `?N` placeholders. On PostgreSQL it is a no-op.

/// Convert canonical `$N` placeholders to the active database's syntax.
/// On PostgreSQL this is a no-op — `$N` is already native syntax.
#[cfg(feature = "postgres")]
#[inline]
pub fn q(sql: &str) -> String {
    sql.to_string()
}

/// Convert canonical `$N` placeholders to SQLite numbered `?N`.
/// Numbering keeps repeated parameters bound to the same value.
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
                out.push(bytes[i] as char);
                i += 1;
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

/// Begin a transaction that will write after it reads.
///
/// On SQLite a deferred transaction takes the write lock only at its first
/// write. If another connection commits between the transaction's first read
/// and that write, SQLite fails the write at once with SQLITE_BUSY (5) or
/// SQLITE_BUSY_SNAPSHOT (517); the connection's busy timeout does not apply.
/// `BEGIN IMMEDIATE` takes the write lock up front, so a busy database makes
/// the caller wait for the busy timeout instead.
///
/// SQLite's busy handler polls for the lock with sleeps of up to 100 ms and
/// serves no waiter first: with many writers in this process, one waiter can
/// miss every moment the lock is free until its timeout runs out and fail
/// with "database is locked". Callers of this function therefore wait in a
/// first-come, first-served queue before they open the transaction and keep
/// their place until it commits or is dropped. There is one queue per
/// process, since the engine opens one content database.
///
/// PostgreSQL has no such upgrade or single writer and starts an ordinary
/// transaction without the queue.
pub async fn begin_write(pool: &crate::Pool) -> Result<WriteTransaction, sqlx::Error> {
    #[cfg(feature = "sqlite")]
    {
        static WRITE_QUEUE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let turn = WRITE_QUEUE.lock().await;
        let tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        Ok(WriteTransaction { tx, _turn: turn })
    }
    #[cfg(feature = "postgres")]
    {
        Ok(WriteTransaction {
            tx: pool.begin().await?,
        })
    }
}

/// Transaction opened by [`begin_write`]. On SQLite it holds the caller's
/// place in the write queue until it is committed or dropped.
pub struct WriteTransaction {
    // Declared before the queue place so a dropped transaction starts its
    // rollback before the next writer is let in.
    tx: sqlx::Transaction<'static, crate::Db>,
    #[cfg(feature = "sqlite")]
    _turn: tokio::sync::MutexGuard<'static, ()>,
}

impl WriteTransaction {
    pub async fn commit(self) -> Result<(), sqlx::Error> {
        self.tx.commit().await
    }
}

impl std::ops::Deref for WriteTransaction {
    type Target = sqlx::Transaction<'static, crate::Db>;

    fn deref(&self) -> &Self::Target {
        &self.tx
    }
}

impl std::ops::DerefMut for WriteTransaction {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.tx
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_numbered_placeholders() {
        #[cfg(feature = "sqlite")]
        let expected = "INSERT INTO t (a, b) VALUES (?1, ?2)";
        #[cfg(feature = "postgres")]
        let expected = "INSERT INTO t (a, b) VALUES ($1, $2)";
        assert_eq!(q("INSERT INTO t (a, b) VALUES ($1, $2)"), expected);
    }

    #[test]
    fn repeated_numbered_placeholder_reuses_the_same_binding() {
        #[cfg(feature = "sqlite")]
        let expected = "SELECT ?1 UNION ALL SELECT ?1";
        #[cfg(feature = "postgres")]
        let expected = "SELECT $1 UNION ALL SELECT $1";
        assert_eq!(q("SELECT $1 UNION ALL SELECT $1"), expected);
    }

    #[test]
    fn handles_double_digit_placeholders() {
        let sql = "INSERT INTO t VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)";
        #[cfg(feature = "sqlite")]
        let expected = "INSERT INTO t VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)";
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
        let expected = "SELECT '?100' FROM t WHERE id = ?1";
        #[cfg(feature = "postgres")]
        let expected = sql;
        assert_eq!(q(sql), expected);
    }
}
