//! Transactional grant admission and audit-before-delivery. Callers hold the
//! content mutation lock while resolving bytes and committing successful views.
use crate::content_references::{Connection, begin_hold, begin_write};
use crate::investigations::{InvestigationGrant, NewGrant, RETENTION_SECONDS};
use crate::{Pool, sq};
use anyhow::{Result, ensure};

/// Create a grant and its requested event atomically.
pub async fn create(pool: &Pool, request: NewGrant, now: i64) -> Result<InvestigationGrant> {
    let mut tx = begin_write(pool).await?;
    let grant = create_in(&mut tx, request, now).await?;
    tx.commit().await?;
    Ok(grant)
}

/// Admit a resolved snapshot while holding the caller's content lock.
pub async fn create_in(
    conn: &mut Connection,
    request: NewGrant,
    now: i64,
) -> Result<InvestigationGrant> {
    let reason = request.reason.trim();
    ensure!(
        (20..=1000).contains(&reason.chars().count()),
        "Reason must contain 20 to 1000 characters"
    );
    ensure!(
        request.expires_at > now && request.expires_at <= now + 3600,
        "Invalid access deadline"
    );
    let admin: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM users WHERE id=$1 AND role='admin'",
    ))
    .bind(request.actor_user_id)
    .fetch_one(&mut *conn)
    .await?;
    ensure!(admin == 1, "Current administrator account required");
    let id = uuid::Uuid::new_v4().to_string();
    let subject_key = request.reference.subject_key();
    let scope_key = request
        .reference
        .space()
        .map(|space| format!("space:{space}"));
    sqlx::query(sq("INSERT INTO investigation_grants
        (id,actor_user_id,actor_name,reference_json,canonical_reference,subject_key,scope_key,owner_space_key,identity,reason,created_at,expires_at)
        VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"))
        .bind(&id).bind(request.actor_user_id).bind(&request.actor_name)
        .bind(serde_json::to_string(&request.reference)?).bind(&request.canonical_reference)
        .bind(subject_key).bind(scope_key).bind(request.owner_space_key).bind(request.identity)
        .bind(reason).bind(now).bind(request.expires_at).execute(&mut *conn).await?;
    event_in(
        conn,
        &id,
        Some(request.actor_user_id),
        Some(&request.actor_name),
        "requested",
        now,
    )
    .await?;
    Ok(get_in(conn, &id).await?.expect("inserted grant"))
}

/// Retrieve a persistent grant; callers enforce account ownership.
pub async fn get(pool: &Pool, id: &str) -> Result<Option<InvestigationGrant>> {
    Ok(
        sqlx::query_as(sq("SELECT * FROM investigation_grants WHERE id=$1"))
            .bind(id)
            .fetch_optional(pool)
            .await?,
    )
}

/// Retrieve a grant within the content lock.
pub async fn get_in(conn: &mut Connection, id: &str) -> Result<Option<InvestigationGrant>> {
    #[cfg(feature = "postgres")]
    let query = "SELECT * FROM investigation_grants WHERE id=$1 FOR UPDATE";
    #[cfg(feature = "sqlite")]
    let query = "SELECT * FROM investigation_grants WHERE id=$1";
    Ok(sqlx::query_as(sq(query))
        .bind(id)
        .fetch_optional(conn)
        .await?)
}

/// Page only the requesting account's records, with no other-admin totals.
pub async fn list_for_actor(
    pool: &Pool,
    actor: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<InvestigationGrant>> {
    Ok(sqlx::query_as(sq("SELECT * FROM investigation_grants WHERE actor_user_id=$1 ORDER BY created_at DESC,id DESC LIMIT $2 OFFSET $3"))
        .bind(actor).bind(limit.clamp(1,100)).bind(offset.max(0)).fetch_all(pool).await?)
}

/// Successful content admissions for a bounded set of grant IDs.
pub async fn view_counts(
    pool: &Pool,
    ids: &[String],
) -> Result<std::collections::HashMap<String, i64>> {
    let mut counts = std::collections::HashMap::new();
    for chunk in ids.chunks(500) {
        let placeholders: Vec<_> = (1..=chunk.len()).map(|index| format!("${index}")).collect();
        let query = format!(
            "SELECT grant_id,COUNT(*) FROM investigation_events WHERE action='viewed' AND grant_id IN ({}) GROUP BY grant_id",
            placeholders.join(",")
        );
        let mut query = sqlx::query_as::<_, (String, i64)>(sq(&query));
        for id in chunk {
            query = query.bind(id);
        }
        counts.extend(query.fetch_all(pool).await?);
    }
    Ok(counts)
}

/// Ended activity for the current administrator of a stable space incarnation.
/// The membership join fences replacement spaces and concurrent role changes;
/// filtering precedes pagination and never exposes an active-record total.
pub async fn list_ended_for_space_admin(
    pool: &Pool,
    actor: i64,
    space: &str,
    now: i64,
    limit: i64,
    offset: i64,
) -> Result<Vec<InvestigationGrant>> {
    Ok(sqlx::query_as(sq("SELECT g.* FROM investigation_grants g
        JOIN content_references r ON r.key=g.owner_space_key AND r.kind='space' AND r.state=0
        JOIN spaces s ON s.slug=r.slug
        JOIN space_permissions p ON p.space_slug=s.slug AND p.user_id=$1 AND p.role IN ('space-admin','admin')
        WHERE s.slug=$2 AND (g.ended_at IS NOT NULL OR g.expires_at <= $3)
        ORDER BY g.created_at DESC,g.id DESC LIMIT $4 OFFSET $5"))
        .bind(actor).bind(space).bind(now).bind(limit.clamp(1,100)).bind(offset.max(0)).fetch_all(pool).await?)
}

/// Append an event; an error must abort its surrounding transaction.
async fn event_in(
    conn: &mut Connection,
    id: &str,
    actor: Option<i64>,
    name: Option<&str>,
    action: &str,
    now: i64,
) -> Result<()> {
    sqlx::query(sq("INSERT INTO investigation_events(grant_id,actor_user_id,actor_name,action,created_at) VALUES($1,$2,$3,$4,$5)"))
        .bind(id).bind(actor).bind(name).bind(action).bind(now).execute(conn).await?;
    Ok(())
}

/// Validate the current grant and append a view before any response bytes.
/// The caller also verifies the immutable snapshot identity in this transaction.
pub async fn record_view_in(
    conn: &mut Connection,
    hint: &InvestigationGrant,
    actor: i64,
    now: i64,
) -> Result<bool> {
    let Some(grant) = get_in(conn, &hint.id).await? else {
        return Ok(false);
    };
    if grant.actor_user_id != Some(actor) || grant.ended_at.is_some() {
        return Ok(false);
    }
    if now >= grant.expires_at {
        end_in(conn, &grant, None, None, "expired", now).await?;
        return Ok(false);
    }
    let admin: i64 = sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM users WHERE id=$1 AND role='admin'",
    ))
    .bind(actor)
    .fetch_one(&mut *conn)
    .await?;
    if admin != 1 {
        return Ok(false);
    }
    event_in(
        conn,
        &grant.id,
        Some(actor),
        Some(&grant.actor_name),
        "viewed",
        now,
    )
    .await?;
    Ok(true)
}

/// End an existing grant once. Expiry always wins at or after its deadline.
pub async fn end(
    pool: &Pool,
    id: &str,
    actor: Option<i64>,
    name: Option<&str>,
    reason: &str,
    now: i64,
) -> Result<Option<InvestigationGrant>> {
    let mut tx = begin_hold(pool).await?;
    if let Some(grant) = get_in(&mut tx, id).await? {
        end_in(&mut tx, &grant, actor, name, reason, now).await?;
    }
    let grant = get_in(&mut tx, id).await?;
    tx.commit().await?;
    Ok(grant)
}

/// End a grant under the administrator's authorized write, which records the
/// ending administrator and commits the end with their current authority.
pub async fn end_authorized(
    write: &mut crate::authorized::Authorized,
    id: &str,
    name: Option<&str>,
    reason: &str,
    now: i64,
) -> Result<Option<InvestigationGrant>> {
    let actor = write.user_id();
    if let Some(grant) = get_in(write.tx(), id).await? {
        end_in(write.tx(), &grant, actor, name, reason, now).await?;
    }
    get_in(write.tx(), id).await
}

/// End a grant in the caller's content transaction without duplicate events.
pub async fn end_in(
    conn: &mut Connection,
    hint: &InvestigationGrant,
    actor: Option<i64>,
    name: Option<&str>,
    reason: &str,
    now: i64,
) -> Result<()> {
    ensure!(
        matches!(reason, "revoked" | "expired" | "changed"),
        "Invalid end reason"
    );
    let Some(grant) = get_in(conn, &hint.id).await? else {
        return Ok(());
    };
    if grant.ended_at.is_some() {
        return Ok(());
    }
    let expired = now >= grant.expires_at;
    let reason = if expired { "expired" } else { reason };
    let ended = if expired {
        grant.expires_at
    } else {
        now.max(grant.created_at)
    };
    // The database end trigger appends the event in this same transaction,
    // including when a content mutation invalidates the grant.
    sqlx::query(sq("UPDATE investigation_grants SET ended_at=$1,end_reason=$2,end_actor_user_id=$3,end_actor_name=$4 WHERE id=$5 AND ended_at IS NULL"))
        .bind(ended).bind(reason).bind(actor).bind(name).bind(&grant.id).execute(conn).await?;
    Ok(())
}

/// Record elapsed deadlines once, and remove records only after 365 ended days.
pub async fn cleanup(pool: &Pool, now: i64) -> Result<()> {
    loop {
        let mut tx = begin_write(pool).await?;
        let expired: Vec<InvestigationGrant> = sqlx::query_as(sq("SELECT * FROM investigation_grants WHERE ended_at IS NULL AND expires_at <= $1 ORDER BY expires_at LIMIT 500"))
            .bind(now).fetch_all(&mut **tx).await?;
        let count = expired.len();
        for grant in expired {
            end_in(&mut tx, &grant, None, None, "expired", now).await?;
        }
        sqlx::query(sq("DELETE FROM investigation_grants WHERE ended_at < $1"))
            .bind(now - RETENTION_SECONDS)
            .execute(&mut **tx)
            .await?;
        tx.commit().await?;
        if count < 500 {
            break;
        }
    }
    Ok(())
}

/// Count committed deliveries for a single access record.
pub async fn view_count(pool: &Pool, id: &str) -> Result<i64> {
    Ok(sqlx::query_scalar(sq(
        "SELECT COUNT(*) FROM investigation_events WHERE grant_id=$1 AND action='viewed'",
    ))
    .bind(id)
    .fetch_one(pool)
    .await?)
}
