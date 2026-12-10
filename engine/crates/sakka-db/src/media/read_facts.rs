//! Batched media access facts without the larger media metadata fields.

use crate::Pool;
use anyhow::Result;
use std::collections::HashMap;

/// The stored fields needed to decide whether a media file is readable.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct ReadFacts {
    pub filename: String,
    pub backend: String,
    pub is_private: bool,
}

/// Return access facts for the requested names, omitting missing rows.
pub async fn read_facts_many(pool: &Pool, names: &[String]) -> Result<HashMap<String, ReadFacts>> {
    let mut rows = HashMap::new();
    for chunk in names.chunks(500) {
        let placeholders: Vec<_> = (1..=chunk.len()).map(|i| format!("${i}")).collect();
        let raw = format!(
            "SELECT filename, backend, is_private FROM media WHERE filename IN ({})",
            placeholders.join(", "),
        );
        let sql = crate::q(&raw);
        let mut query = sqlx::query_as::<_, ReadFacts>(sqlx::AssertSqlSafe(sql));
        for name in chunk {
            query = query.bind(name);
        }
        for row in query.fetch_all(pool).await? {
            rows.insert(row.filename.clone(), row);
        }
    }
    Ok(rows)
}
