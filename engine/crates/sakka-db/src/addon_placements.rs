//! Per-scope CSS-extension addon placements (the addon *instance* store).
//!
//! A placement records which addon (type) is dropped onto which catalog slot,
//! in which scope, with its parameter values. The addon *type* — a file package
//! (`manifest` + `style.css` + `assets/`) — lives on disk like a theme; this
//! table holds only the placement, mirroring how `theme_configs` stores per-
//! scope token/appearance overrides. A missing row means "no addon there".

use anyhow::Result;
use serde_json::Value;

use super::Pool;

/// One placed addon instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonPlacement {
    /// `default` | `homepage` | `space.<slug>`.
    pub scope: String,
    /// Catalog slot id the addon decorates.
    pub slot_id: String,
    /// Addon type id (the on-disk file package).
    pub addon_id: String,
    /// Decoded parameter values for this placement.
    pub params: Value,
}

/// Place (upsert) an addon on a slot within a scope, with its parameters.
/// Re-placing the same `(scope, slot, addon)` replaces its parameters.
pub async fn place(
    pool: &Pool,
    scope: &str,
    slot_id: &str,
    addon_id: &str,
    params: &Value,
) -> Result<()> {
    let mut tx = crate::begin_write(pool).await?;
    place_in(&mut tx, scope, slot_id, addon_id, params).await?;
    tx.commit().await?;
    Ok(())
}

/// Place an addon inside the caller's authorized write transaction.
pub(crate) async fn place_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    scope: &str,
    slot_id: &str,
    addon_id: &str,
    params: &Value,
) -> Result<()> {
    let now = sakka_content::dates::now_seconds();
    let params_json = serde_json::to_string(params)?;
    sqlx::query(crate::sq(
        "INSERT INTO addon_placements (scope, slot_id, addon_id, params, updated_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT(scope, slot_id, addon_id)
         DO UPDATE SET params = excluded.params, updated_at = excluded.updated_at",
    ))
    .bind(scope)
    .bind(slot_id)
    .bind(addon_id)
    .bind(&params_json)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Remove a placement. Returns true when a row was deleted.
pub async fn remove(pool: &Pool, scope: &str, slot_id: &str, addon_id: &str) -> Result<bool> {
    let mut tx = crate::begin_write(pool).await?;
    let removed = remove_in(&mut tx, scope, slot_id, addon_id).await?;
    tx.commit().await?;
    Ok(removed)
}

/// Remove a placement inside the caller's authorized write transaction.
pub(crate) async fn remove_in(
    tx: &mut sqlx::Transaction<'_, crate::Db>,
    scope: &str,
    slot_id: &str,
    addon_id: &str,
) -> Result<bool> {
    let result = sqlx::query(crate::sq(
        "DELETE FROM addon_placements WHERE scope = $1 AND slot_id = $2 AND addon_id = $3",
    ))
    .bind(scope)
    .bind(slot_id)
    .bind(addon_id)
    .execute(&mut **tx)
    .await?;
    Ok(result.rows_affected() > 0)
}

/// All placements within a scope, ordered by `(slot_id, addon_id)` for stable
/// output (e.g. when rendering a page). Used to gather every addon that applies
/// to a given page/space.
///
/// NB: ordering is currently alphabetical by `addon_id` within a slot; an
/// explicit stacking order for multiple addons on one slot is a future refinement.
pub async fn list_for_scope(pool: &Pool, scope: &str) -> Result<Vec<AddonPlacement>> {
    let rows: Vec<(String, String, String, String)> = sqlx::query_as(crate::sq(
        "SELECT scope, slot_id, addon_id, params FROM addon_placements
         WHERE scope = $1 ORDER BY slot_id, addon_id",
    ))
    .bind(scope)
    .fetch_all(pool)
    .await?;

    rows.into_iter()
        .map(|(scope, slot_id, addon_id, params)| {
            Ok(AddonPlacement {
                scope,
                slot_id,
                addon_id,
                params: serde_json::from_str(&params)?,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::pool as test_database;

    #[tokio::test]
    async fn place_and_list_round_trip() {
        let pool = test_database().await;
        place(
            &pool,
            "space.blog",
            "page-background",
            "scanlines",
            &serde_json::json!({"opacity": 0.2}),
        )
        .await
        .unwrap();

        let rows = list_for_scope(&pool, "space.blog").await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].addon_id, "scanlines");
        assert_eq!(rows[0].slot_id, "page-background");
        assert_eq!(rows[0].params["opacity"], 0.2);
    }

    #[tokio::test]
    async fn place_upserts_params() {
        let pool = test_database().await;
        place(
            &pool,
            "default",
            "card",
            "glow",
            &serde_json::json!({"r": 1}),
        )
        .await
        .unwrap();
        place(
            &pool,
            "default",
            "card",
            "glow",
            &serde_json::json!({"r": 5}),
        )
        .await
        .unwrap();

        let rows = list_for_scope(&pool, "default").await.unwrap();
        assert_eq!(rows.len(), 1, "same (scope,slot,addon) is one row");
        assert_eq!(rows[0].params["r"], 5);
    }

    #[tokio::test]
    async fn distinct_addons_and_slots_coexist() {
        let pool = test_database().await;
        // Two addons on one slot, and one addon across two slots.
        place(
            &pool,
            "default",
            "page-background",
            "scanlines",
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        place(
            &pool,
            "default",
            "page-background",
            "vignette",
            &serde_json::json!({}),
        )
        .await
        .unwrap();
        place(
            &pool,
            "default",
            "card",
            "scanlines",
            &serde_json::json!({}),
        )
        .await
        .unwrap();

        let rows = list_for_scope(&pool, "default").await.unwrap();
        assert_eq!(rows.len(), 3);
        // Stable ordering by (slot_id, addon_id).
        assert_eq!(rows[0].slot_id, "card");
        assert_eq!(rows[1].addon_id, "scanlines");
        assert_eq!(rows[2].addon_id, "vignette");
    }

    #[tokio::test]
    async fn list_for_scope_is_scoped() {
        let pool = test_database().await;
        place(&pool, "default", "card", "a", &serde_json::json!({}))
            .await
            .unwrap();
        place(&pool, "space.x", "card", "b", &serde_json::json!({}))
            .await
            .unwrap();

        assert_eq!(list_for_scope(&pool, "default").await.unwrap().len(), 1);
        assert_eq!(
            list_for_scope(&pool, "space.x").await.unwrap()[0].addon_id,
            "b"
        );
        assert!(
            list_for_scope(&pool, "space.other")
                .await
                .unwrap()
                .is_empty()
        );
    }

    #[tokio::test]
    async fn remove_deletes_placement() {
        let pool = test_database().await;
        place(&pool, "default", "card", "glow", &serde_json::json!({}))
            .await
            .unwrap();

        assert!(remove(&pool, "default", "card", "glow").await.unwrap());
        assert!(
            !remove(&pool, "default", "card", "glow").await.unwrap(),
            "second remove is a no-op"
        );
        assert!(list_for_scope(&pool, "default").await.unwrap().is_empty());
    }
}
