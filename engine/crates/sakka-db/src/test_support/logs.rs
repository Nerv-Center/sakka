//! Seed stored events for log reader and endpoint tests.

use crate::Pool;

#[derive(Default)]
pub struct AuditSeed<'a> {
    pub action: &'a str,
    pub resource_type: Option<&'a str>,
    pub resource_id: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub username: Option<&'a str>,
    pub ip_addr: Option<&'a str>,
    pub created_at: i64,
    pub scope_key: &'a str,
}

/// Insert an audit row with a fixed timestamp and scope.
pub async fn audit_row(pool: &Pool, seed: AuditSeed<'_>) -> i64 {
    sqlx::query_scalar(crate::sq(
        "INSERT INTO audit_log
            (action, resource_type, resource_id, detail, username, ip_addr, created_at, scope_key)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING id",
    ))
    .bind(seed.action)
    .bind(seed.resource_type)
    .bind(seed.resource_id)
    .bind(seed.detail)
    .bind(seed.username)
    .bind(seed.ip_addr)
    .bind(seed.created_at)
    .bind(seed.scope_key)
    .fetch_one(pool)
    .await
    .expect("insert audit fixture")
}

/// Insert one firewall hit. The given time is in microseconds.
pub async fn firewall_row(
    pool: &Pool,
    ip: &str,
    reason: &str,
    provider: &str,
    country: Option<&str>,
    last_seen_at: i64,
) -> i64 {
    #[cfg(feature = "sqlite")]
    const INSERT: &str = "INSERT INTO connection_log
        (ip, reason, provider, country, hits, first_seen, last_seen)
        VALUES ($1, $2, $3, $4, 1, $5, $5) RETURNING id";
    #[cfg(feature = "postgres")]
    const INSERT: &str = "INSERT INTO connection_log
        (ip, reason, provider, country, hits, first_seen, last_seen)
        VALUES ($1, $2, $3, $4, 1, CAST($5 AS TIMESTAMP), CAST($5 AS TIMESTAMP)) RETURNING id";

    let timestamp = jiff::Timestamp::from_microsecond(last_seen_at)
        .expect("firewall fixture timestamp must be representable");
    sqlx::query_scalar(crate::sq(INSERT))
        .bind(ip)
        .bind(reason)
        .bind(provider)
        .bind(country)
        .bind(crate::firewall::log_time(timestamp))
        .fetch_one(pool)
        .await
        .expect("insert firewall fixture")
}

/// Insert one honeypot hit. The given time is in seconds.
pub async fn honeypot_row(pool: &Pool, ip: &str, user_agent: &str, last_seen: i64) {
    sqlx::query(crate::sq(
        "INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)
         VALUES ($1, $2, 1, $3, $3)",
    ))
    .bind(ip)
    .bind(user_agent)
    .bind(last_seen)
    .execute(pool)
    .await
    .expect("insert honeypot fixture");
}

/// Seed an encode job with the requested status, timestamps, and error.
pub async fn encode_job(
    pool: &Pool,
    media_filename: &str,
    kind: &str,
    status: &str,
    created_at: i64,
    completed_at: Option<i64>,
    last_error: Option<&str>,
) -> i64 {
    let id = crate::baitai_jobs::enqueue_attributed(
        pool,
        media_filename,
        None,
        "local",
        kind,
        80,
        None,
        None,
    )
    .await
    .expect("enqueue encode fixture");
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status = $1, created_at = $2, completed_at = $3, last_error = $4
         WHERE id = $5",
    ))
    .bind(status)
    .bind(created_at)
    .bind(completed_at)
    .bind(last_error)
    .bind(id)
    .execute(pool)
    .await
    .expect("update encode fixture");
    id
}
