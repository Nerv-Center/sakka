//! Transactional connection mutations and scoped reads; no network policy or I/O.
use super::{ConnectionConfig, ConnectionError, ConnectionSummary};
use crate::{Db, Pool, begin_write, post_documents::DocumentActor, sq};
use sakka_content::content::table_sources::{TableMappingV1, validate_mapping};
use sakka_content::source_error::SourceError;

const MAX_LABEL_BYTES: usize = 256;
const MAX_ENDPOINT_BYTES: usize = 4096;
const MAX_MAPPING_BYTES: usize = 1024 * 1024;

#[derive(sqlx::FromRow)]
struct ConfigRow {
    id: String,
    space_slug: String,
    label: String,
    current_revision: i64,
    disabled: bool,
    revision: i64,
    endpoint: String,
    mapping_json: String,
    created_at: i64,
}
impl ConfigRow {
    fn into_config(self) -> Result<ConnectionConfig, ConnectionError> {
        if self.mapping_json.len() > MAX_MAPPING_BYTES {
            return Err(stored_mapping_error());
        }
        let mapping: TableMappingV1 =
            serde_json::from_str(&self.mapping_json).map_err(|_| stored_mapping_error())?;
        validate_mapping(&mapping).map_err(|_| stored_mapping_error())?;
        Ok(ConnectionConfig {
            connection: ConnectionSummary {
                id: self.id,
                space_slug: self.space_slug,
                label: self.label,
                current_revision: self.current_revision,
                disabled: self.disabled,
            },
            revision: self.revision,
            endpoint: self.endpoint,
            mapping,
            created_at: self.created_at,
        })
    }
}
struct Configuration {
    label: String,
    endpoint: String,
    mapping_json: String,
}
fn stored_mapping_error() -> ConnectionError {
    ConnectionError::Storage(anyhow::anyhow!("Stored table source mapping is invalid"))
}
fn configuration(
    label: &str,
    endpoint: &str,
    mapping: &TableMappingV1,
) -> Result<Configuration, ConnectionError> {
    if label.len() > MAX_LABEL_BYTES || endpoint.len() > MAX_ENDPOINT_BYTES {
        return Err(ConnectionError::Limit);
    }
    if label.trim().is_empty() || label.chars().any(char::is_control) {
        return Err(ConnectionError::Invalid("Invalid table source label"));
    }
    // This is a bounded URI-like string check, not an HTTP approval. The engine
    // must validate its scheme, credentials, destination and policy on every use.
    if endpoint.is_empty()
        || !endpoint.contains("://")
        || endpoint
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(ConnectionError::Invalid("Invalid table source endpoint"));
    }
    validate_mapping(mapping).map_err(|error| match error {
        SourceError::Limit => ConnectionError::Limit,
        _ => ConnectionError::Invalid("Invalid table source mapping"),
    })?;
    let mapping_json = serde_json::to_string(mapping)
        .map_err(|_| ConnectionError::Invalid("Invalid table source mapping"))?;
    if mapping_json.len() > MAX_MAPPING_BYTES {
        return Err(ConnectionError::Limit);
    }
    Ok(Configuration {
        label: label.into(),
        endpoint: endpoint.into(),
        mapping_json,
    })
}
fn valid_scope(space: &str) -> Result<(), ConnectionError> {
    if space.len() > 255 {
        return Err(ConnectionError::Limit);
    }
    if space.is_empty() || space.chars().any(char::is_control) {
        return Err(ConnectionError::Invalid("Invalid table source space"));
    }
    Ok(())
}
fn valid_id(id: &str) -> Result<(), ConnectionError> {
    let mut buffer = [0; 36];
    if id.len() != 36 {
        return Err(ConnectionError::Invalid("Invalid table source ID"));
    }
    let uuid = uuid::Uuid::parse_str(id)
        .map_err(|_| ConnectionError::Invalid("Invalid table source ID"))?;
    if uuid.hyphenated().encode_lower(&mut buffer) != id {
        return Err(ConnectionError::Invalid("Invalid table source ID"));
    }
    Ok(())
}
fn valid_revision(revision: i64) -> Result<(), ConnectionError> {
    if revision <= 0 {
        return Err(ConnectionError::Invalid("Invalid table source revision"));
    }
    Ok(())
}
fn write_error(error: sqlx::Error) -> ConnectionError {
    if error
        .as_database_error()
        .is_some_and(|error| error.is_unique_violation())
    {
        ConnectionError::Conflict
    } else {
        ConnectionError::Storage(error.into())
    }
}
async fn hold(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: &DocumentActor,
) -> Result<(), ConnectionError> {
    if actor
        .holds_credential(tx)
        .await
        .map_err(ConnectionError::Storage)?
    {
        Ok(())
    } else {
        Err(ConnectionError::CredentialRevoked)
    }
}
async fn authorize(
    tx: &mut sqlx::Transaction<'_, Db>,
    actor: i64,
    space: &str,
    admin: bool,
) -> Result<(), ConnectionError> {
    #[cfg(feature = "postgres")]
    let statement = "SELECT p.role FROM space_permissions p JOIN users u ON u.id=p.user_id JOIN spaces s ON s.slug=p.space_slug WHERE p.user_id=$1 AND p.space_slug=$2 FOR SHARE OF p,u,s";
    #[cfg(feature = "sqlite")]
    let statement = "SELECT p.role FROM space_permissions p JOIN users u ON u.id=p.user_id JOIN spaces s ON s.slug=p.space_slug WHERE p.user_id=$1 AND p.space_slug=$2";
    // Membership, account existence and space existence are read inside this
    // transaction. PostgreSQL locks them until commit; SQLite writes begin immediate.
    let role: Option<String> = sqlx::query_scalar(sq(statement))
        .bind(actor)
        .bind(space)
        .fetch_optional(&mut **tx)
        .await?;
    if role.is_none() && crate::grant_authority::hidden_without_grant(tx, space).await? {
        return Err(ConnectionError::Missing);
    }
    let allowed = role.is_some_and(|role| {
        if admin {
            role == "space-admin"
        } else {
            crate::permissions::is_write_role(&role)
        }
    });
    if !allowed {
        return Err(ConnectionError::Denied);
    }
    Ok(())
}
async fn current(
    tx: &mut sqlx::Transaction<'_, Db>,
    space: &str,
    id: &str,
    lock: bool,
) -> Result<ConfigRow, ConnectionError> {
    #[cfg(feature = "postgres")]
    if lock {
        // Lock only the mutable head. A joined SELECT FOR UPDATE can resume
        // after a concurrent commit with the new head but its old statement
        // snapshot of revision rows, making an existing connection disappear.
        sqlx::query_scalar::<_, i64>("SELECT current_revision FROM table_source_connections WHERE space_slug=$1 AND id=$2 FOR UPDATE")
            .bind(space)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or(ConnectionError::Missing)?;
    }
    #[cfg(feature = "sqlite")]
    let _ = lock;
    // Start a new statement after any lock wait so the immutable revision
    // selected by the locked head is visible under READ COMMITTED.
    let statement = "SELECT c.id,c.space_slug,c.label,c.current_revision,c.disabled,r.revision,r.endpoint,r.mapping_json,r.created_at FROM table_source_connections c JOIN table_source_connection_revisions r ON r.connection_id=c.id AND r.revision=c.current_revision WHERE c.space_slug=$1 AND c.id=$2";
    sqlx::query_as(sq(statement))
        .bind(space)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ConnectionError::Missing)
}
async fn insert_revision(
    tx: &mut sqlx::Transaction<'_, Db>,
    id: &str,
    revision: i64,
    endpoint: &str,
    mapping_json: &str,
    created_at: i64,
) -> Result<(), ConnectionError> {
    sqlx::query(sq("INSERT INTO table_source_connection_revisions(connection_id,revision,endpoint,mapping_json,created_at) VALUES($1,$2,$3,$4,$5)"))
        .bind(id).bind(revision).bind(endpoint).bind(mapping_json).bind(created_at).execute(&mut **tx).await.map_err(write_error)?;
    Ok(())
}

/// Create the first immutable configuration as a current explicit space administrator.
/// `endpoint` must already be approved by the engine; this store performs no network checks.
pub async fn create(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    id: &str,
    label: &str,
    endpoint: &str,
    mapping: &TableMappingV1,
) -> Result<ConnectionConfig, ConnectionError> {
    valid_scope(space)?;
    valid_id(id)?;
    let config = configuration(label, endpoint, mapping)?;
    let mut tx = begin_write(pool).await?;
    hold(&mut tx, actor).await?;
    authorize(&mut tx, actor.user_id, space, true).await?;
    sqlx::query(sq("INSERT INTO table_source_connections(id,space_slug,label,current_revision,disabled,created_by) VALUES($1,$2,$3,1,FALSE,$4)"))
        .bind(id).bind(space).bind(&config.label).bind(actor.user_id).execute(&mut **tx).await.map_err(write_error)?;
    let created_at = chrono::Utc::now().timestamp();
    insert_revision(
        &mut tx,
        id,
        1,
        &config.endpoint,
        &config.mapping_json,
        created_at,
    )
    .await?;
    let result = ConfigRow {
        id: id.into(),
        space_slug: space.into(),
        label: config.label,
        current_revision: 1,
        disabled: false,
        revision: 1,
        endpoint: config.endpoint,
        mapping_json: config.mapping_json,
        created_at,
    }
    .into_config()?;
    tx.commit().await?;
    Ok(result)
}
/// Read current configuration as a current explicit space writer, including disabled state.
pub async fn get(
    pool: &Pool,
    actor: i64,
    space: &str,
    id: &str,
) -> Result<ConnectionConfig, ConnectionError> {
    valid_scope(space)?;
    valid_id(id)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor, space, false).await?;
    let config = current(&mut tx, space, id, false).await?.into_config()?;
    tx.commit().await?;
    Ok(config)
}
/// Read a historical configuration while checking current space access.
/// The returned connection metadata reports the current pointer and disabled state.
pub async fn get_revision(
    pool: &Pool,
    actor: i64,
    space: &str,
    id: &str,
    revision: i64,
) -> Result<ConnectionConfig, ConnectionError> {
    valid_scope(space)?;
    valid_id(id)?;
    valid_revision(revision)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor, space, false).await?;
    let row:ConfigRow=sqlx::query_as(sq("SELECT c.id,c.space_slug,c.label,c.current_revision,c.disabled,r.revision,r.endpoint,r.mapping_json,r.created_at FROM table_source_connections c JOIN table_source_connection_revisions r ON r.connection_id=c.id WHERE c.space_slug=$1 AND c.id=$2 AND r.revision=$3"))
        .bind(space).bind(id).bind(revision).fetch_optional(&mut *tx).await?.ok_or(ConnectionError::Missing)?;
    let result = row.into_config()?;
    tx.commit().await?;
    Ok(result)
}
/// List only connection metadata for current explicit space writers; no endpoints are selected.
pub async fn list(
    pool: &Pool,
    actor: i64,
    space: &str,
) -> Result<Vec<ConnectionSummary>, ConnectionError> {
    valid_scope(space)?;
    let mut tx = pool.begin().await?;
    authorize(&mut tx, actor, space, false).await?;
    let rows=sqlx::query_as(sq("SELECT id,space_slug,label,current_revision,disabled FROM table_source_connections WHERE space_slug=$1 ORDER BY label,id"))
        .bind(space).fetch_all(&mut *tx).await?;
    tx.commit().await?;
    Ok(rows)
}
/// Append a configuration revision using compare-and-swap. Disabled sources stay disabled.
pub async fn update(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    id: &str,
    expected: i64,
    label: &str,
    endpoint: &str,
    mapping: &TableMappingV1,
) -> Result<ConnectionConfig, ConnectionError> {
    let config = configuration(label, endpoint, mapping)?;
    change(pool, actor, space, id, expected, Some(config), false).await
}
/// Disable using compare-and-swap, retaining all historical configurations.
/// The state transition appends a revision; repeating it at its current revision is a no-op.
pub async fn disable(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    id: &str,
    expected: i64,
) -> Result<ConnectionConfig, ConnectionError> {
    change(pool, actor, space, id, expected, None, true).await
}
async fn change(
    pool: &Pool,
    actor: &DocumentActor,
    space: &str,
    id: &str,
    expected: i64,
    replacement: Option<Configuration>,
    disable: bool,
) -> Result<ConnectionConfig, ConnectionError> {
    valid_scope(space)?;
    valid_id(id)?;
    valid_revision(expected)?;
    let mut tx = begin_write(pool).await?;
    hold(&mut tx, actor).await?;
    authorize(&mut tx, actor.user_id, space, true).await?;
    let mut row = current(&mut tx, space, id, true).await?;
    if row.current_revision != expected {
        return Err(ConnectionError::Conflict);
    }
    if disable && row.disabled {
        let result = row.into_config()?;
        tx.commit().await?;
        return Ok(result);
    }
    let next = expected.checked_add(1).ok_or(ConnectionError::Limit)?;
    if let Some(config) = replacement {
        row.label = config.label;
        row.endpoint = config.endpoint;
        row.mapping_json = config.mapping_json;
    }
    row.created_at = chrono::Utc::now().timestamp();
    insert_revision(
        &mut tx,
        id,
        next,
        &row.endpoint,
        &row.mapping_json,
        row.created_at,
    )
    .await?;
    row.disabled |= disable;
    let changed=sqlx::query(sq("UPDATE table_source_connections SET label=$1,current_revision=$2,disabled=$3 WHERE id=$4 AND space_slug=$5 AND current_revision=$6"))
        .bind(&row.label).bind(next).bind(row.disabled).bind(id).bind(space).bind(expected).execute(&mut **tx).await?;
    if changed.rows_affected() != 1 {
        return Err(ConnectionError::Conflict);
    }
    row.current_revision = next;
    row.revision = next;
    let result = row.into_config()?;
    tx.commit().await?;
    Ok(result)
}
