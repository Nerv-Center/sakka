//! Shared ordering and filtering for administrative logs. PostgreSQL reads
//! use one read-only transaction, and SQLite reads use the connection pool.

use crate::Pool;

mod audit;
mod encode;
pub mod firewall;
mod honeypot;
pub mod severity;
mod sql;

#[cfg(test)]
mod tests;

pub const AT_PER_SECOND: i64 = 1_000_000;
const AT_PER_MILLISECOND: i64 = AT_PER_SECOND / 1_000;

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum LogCategory {
    Audit,
    Firewall,
    Honeypot,
    Encode,
}

impl LogCategory {
    pub const ALL: [Self; 4] = [Self::Audit, Self::Firewall, Self::Honeypot, Self::Encode];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Audit => "audit",
            Self::Firewall => "firewall",
            Self::Honeypot => "honeypot",
            Self::Encode => "encode",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|category| category.as_str() == text)
    }
}

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    serde::Serialize,
    serde::Deserialize,
    schemars::JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum LogSeverity {
    Info,
    Notice,
    Warning,
    Error,
}

impl LogSeverity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Notice => "notice",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Info, Self::Notice, Self::Warning, Self::Error]
            .into_iter()
            .find(|severity| severity.as_str() == text)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogOrder {
    Desc,
    Asc,
}

impl LogOrder {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Desc => "desc",
            Self::Asc => "asc",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::Desc, Self::Asc]
            .into_iter()
            .find(|order| order.as_str() == text)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum RowKey {
    Id(i64),
    Ip(String),
}

/// Field order is the sort order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct LogKey {
    /// Unix time in microseconds.
    pub at: i64,
    pub category: LogCategory,
    pub row: RowKey,
}

#[derive(Clone, Copy)]
pub struct LogFilter<'a> {
    pub until_ms: i64,
    pub audit_max_id: i64,
    /// None means there is no lower time bound.
    pub since_ms: Option<i64>,
    /// An empty slice matches every severity.
    pub severities: &'a [LogSeverity],
    /// A trimmed, non-empty search string with no SQL escaping applied.
    pub search: Option<&'a str>,
}

#[derive(Clone, Copy)]
pub struct LogPage<'a> {
    pub filter: LogFilter<'a>,
    pub after: Option<&'a LogKey>,
    pub order: LogOrder,
    pub limit: i64,
}

impl LogPage<'_> {
    fn cursor(&self) -> Option<(&LogKey, LogOrder)> {
        self.after.map(|key| (key, self.order))
    }
}

pub struct LogPageRow<T> {
    pub key: LogKey,
    pub severity: LogSeverity,
    pub row: T,
}

pub fn ms_to_at(ms: i64) -> i64 {
    ms * AT_PER_MILLISECOND
}

pub fn at_to_ms(at: i64) -> i64 {
    at.div_euclid(AT_PER_MILLISECOND)
}

pub fn column_unit(category: LogCategory) -> i64 {
    if cfg!(feature = "postgres") && category == LogCategory::Firewall {
        1
    } else {
        AT_PER_SECOND
    }
}

pub fn at_most(at: i64, unit: i64) -> i64 {
    at.div_euclid(unit)
}

pub fn below(at: i64, unit: i64) -> i64 {
    at_most(at.saturating_sub(1), unit)
}

pub fn at_least(at: i64, unit: i64) -> i64 {
    at.div_euclid(unit) + i64::from(at.rem_euclid(unit) != 0)
}

pub fn above(at: i64, unit: i64) -> i64 {
    at_most(at, unit).saturating_add(1)
}

pub fn like_pattern(search: &str) -> String {
    let mut pattern = String::with_capacity(search.len() + 2);
    pattern.push('%');
    for character in search.chars() {
        if matches!(character, '\\' | '%' | '_') {
            pattern.push('\\');
        }
        pattern.push(character);
    }
    pattern.push('%');
    pattern
}

pub struct LogReader {
    #[cfg(feature = "sqlite")]
    pool: Pool,
    #[cfg(feature = "postgres")]
    tx: crate::Transaction<'static>,
}

impl LogReader {
    /// On PostgreSQL, start a read-only transaction with JIT disabled.
    pub async fn begin(pool: &Pool) -> anyhow::Result<Self> {
        #[cfg(feature = "sqlite")]
        {
            Ok(Self { pool: pool.clone() })
        }

        #[cfg(feature = "postgres")]
        {
            let mut tx = pool.begin().await?;
            sqlx::query("SET TRANSACTION READ ONLY")
                .execute(&mut *tx)
                .await?;
            sqlx::query("SET LOCAL jit = off").execute(&mut *tx).await?;
            Ok(Self { tx })
        }
    }

    /// Commit the PostgreSQL transaction, if present.
    pub async fn finish(self) -> anyhow::Result<()> {
        #[cfg(feature = "postgres")]
        self.tx.commit().await?;
        Ok(())
    }

    /// Capture the last audit ID to bound pages for the current list.
    pub async fn audit_max_id(&mut self) -> anyhow::Result<i64> {
        let query = sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM audit_log");

        #[cfg(feature = "sqlite")]
        {
            Ok(query.fetch_one(&self.pool).await?)
        }

        #[cfg(feature = "postgres")]
        {
            let mut savepoint = crate::savepoint(&mut self.tx).await?;
            let id = query.fetch_one(&mut *savepoint).await?;
            savepoint.commit().await?;
            Ok(id)
        }
    }

    #[cfg(all(test, feature = "postgres"))]
    pub(crate) fn connection(&mut self) -> &mut sqlx::PgConnection {
        &mut self.tx
    }
}
