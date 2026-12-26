//! Transactional authority boundary for administrator settings writes.
//!
//! The presenting credential and current account role are checked while a
//! write transaction holds the user's row. Settings writes through this guard
//! commit before a concurrent role or credential revocation can complete.

use crate::grant_authority::{GrantActor, GrantStatus};
use crate::{Pool, sq};
use anyhow::Result;

/// Result of acquiring current authority for an administrator settings write.
pub enum BeginAdminWrite {
    Granted(AdminWrite),
    CredentialRevoked,
    AuthorityRevoked,
}

/// An authorized settings writer that owns its write transaction.
pub struct AdminWrite {
    tx: crate::WriteTransaction,
    /// The account whose authority `begin` checked; `None` for the
    /// instance token.
    actor: Option<i64>,
}

/// Lock and verify the actor before any settings mutation.
pub async fn begin(
    pool: &Pool,
    actor: GrantActor<'_>,
    require_operator: bool,
) -> Result<BeginAdminWrite> {
    let tx = crate::begin_write(pool).await?;
    authorize(tx, actor, require_operator).await
}

/// [`begin`] for a write that queues a publication. The publication queue is
/// locked before the user, as an account change locks them.
pub async fn begin_publication(pool: &Pool, actor: GrantActor<'_>) -> Result<BeginAdminWrite> {
    let mut tx = crate::begin_write(pool).await?;
    crate::sidebars::lock_queue(&mut tx).await?;
    authorize(tx, actor, false).await
}

async fn authorize(
    mut tx: crate::WriteTransaction,
    actor: GrantActor<'_>,
    require_operator: bool,
) -> Result<BeginAdminWrite> {
    let account = actor.account_id();
    let status = if require_operator {
        crate::grant_authority::current_operator(&mut tx, actor).await?
    } else {
        crate::grant_authority::current(&mut tx, actor, None).await?
    };
    match status {
        GrantStatus::CredentialRevoked => return Ok(BeginAdminWrite::CredentialRevoked),
        GrantStatus::AuthorityRevoked => return Ok(BeginAdminWrite::AuthorityRevoked),
        GrantStatus::Current => {}
    }
    Ok(BeginAdminWrite::Granted(AdminWrite { tx, actor: account }))
}

impl AdminWrite {
    /// Includes unpublished reservations, which also own their destination.
    pub async fn backend_has_media(&mut self, name: &str) -> Result<bool> {
        Ok(
            sqlx::query_scalar(sq("SELECT EXISTS (SELECT 1 FROM media WHERE backend=$1)"))
                .bind(name)
                .fetch_one(&mut **self.tx)
                .await?,
        )
    }

    /// An explicit space assignment must be cleared before removing its storage.
    pub async fn backend_has_spaces(&mut self, name: &str) -> Result<bool> {
        Ok(sqlx::query_scalar(sq(
            "SELECT EXISTS (SELECT 1 FROM spaces WHERE backend_name=$1)",
        ))
        .bind(name)
        .fetch_one(&mut **self.tx)
        .await?)
    }

    /// Enlist journaled files in this same authorized settings transaction.
    pub async fn record_filesystem_mutation(
        &mut self,
        id: &str,
    ) -> Result<crate::filesystem_mutations::Receipt> {
        crate::filesystem_mutations::record(&mut self.tx, id).await
    }

    /// Check a target space under the same transaction as the settings write.
    /// The site-admin role was checked by `begin`; private spaces also need an
    /// explicit space-admin membership. The space lock serializes privacy and
    /// membership changes with this decision.
    pub async fn can_administer_space(&mut self, user_id: i64, space: &str) -> Result<bool> {
        let Some(visibility) = crate::grant_authority::lock_space(&mut self.tx, space).await?
        else {
            return Ok(false);
        };
        if matches!(visibility.as_str(), "public" | "unlisted") {
            return Ok(true);
        }
        let assigned: bool =
            sqlx::query_scalar(sq("SELECT EXISTS (SELECT 1 FROM space_permissions
             WHERE user_id=$1 AND space_slug=$2 AND role='space-admin')"))
            .bind(user_id)
            .bind(space)
            .fetch_one(&mut **self.tx)
            .await?;
        Ok(assigned)
    }

    /// Set a theme assignment while current administrator authority is held.
    pub async fn set_theme_assignment(&mut self, scope: &str, theme_slug: &str) -> Result<()> {
        let now = sakka_content::dates::now_seconds();
        sqlx::query(sq(
            "INSERT INTO theme_assignments (scope, theme_slug, updated_at)
             VALUES ($1, $2, $3)
             ON CONFLICT(scope) DO UPDATE SET
             theme_slug=excluded.theme_slug, updated_at=excluded.updated_at",
        ))
        .bind(scope)
        .bind(theme_slug)
        .bind(now)
        .execute(&mut **self.tx)
        .await?;
        Ok(())
    }

    /// Remove a theme assignment while current administrator authority is held.
    pub async fn delete_theme_assignment(&mut self, scope: &str) -> Result<()> {
        sqlx::query(sq("DELETE FROM theme_assignments WHERE scope=$1"))
            .bind(scope)
            .execute(&mut **self.tx)
            .await?;
        Ok(())
    }

    /// Store one theme configuration while current operator authority is held.
    pub async fn set_theme_config(
        &mut self,
        theme: &str,
        scope: &str,
        key: &str,
        config: &serde_json::Value,
    ) -> Result<()> {
        let now = sakka_content::dates::now_seconds();
        let encoded = serde_json::to_string(config)?;
        sqlx::query(sq(
            "INSERT INTO theme_configs (theme_slug, scope, key, config, updated_at)
             VALUES ($1, $2, $3, $4, $5)
             ON CONFLICT(theme_slug, scope, key) DO UPDATE SET
             config=excluded.config, updated_at=excluded.updated_at",
        ))
        .bind(theme)
        .bind(scope)
        .bind(key)
        .bind(encoded)
        .bind(now)
        .execute(&mut **self.tx)
        .await?;
        Ok(())
    }

    /// Copy a theme's settings while current operator authority is held.
    pub async fn copy_theme_configs(&mut self, from: &str, to: &str) -> Result<u64> {
        crate::theme_configs::copy_theme_in(&mut self.tx, from, to).await
    }

    /// Replace an imported theme's settings while current operator authority is held.
    pub async fn replace_theme_configs(
        &mut self,
        theme: &str,
        rows: &[crate::theme_configs::ThemeConfigRow],
    ) -> Result<()> {
        crate::theme_configs::replace_theme_in(&mut self.tx, theme, rows).await
    }

    /// Delete every setting of a theme while current operator authority is held.
    pub async fn delete_theme_configs(&mut self, theme: &str) -> Result<u64> {
        let result = sqlx::query(sq("DELETE FROM theme_configs WHERE theme_slug=$1"))
            .bind(theme)
            .execute(&mut **self.tx)
            .await?;
        Ok(result.rows_affected())
    }

    /// Place an addon while current operator authority is held.
    pub async fn place_addon(
        &mut self,
        scope: &str,
        slot_id: &str,
        addon_id: &str,
        params: &serde_json::Value,
    ) -> Result<()> {
        crate::addon_placements::place_in(&mut self.tx, scope, slot_id, addon_id, params).await
    }

    /// Remove an addon placement while current operator authority is held.
    pub async fn remove_addon(
        &mut self,
        scope: &str,
        slot_id: &str,
        addon_id: &str,
    ) -> Result<bool> {
        crate::addon_placements::remove_in(&mut self.tx, scope, slot_id, addon_id).await
    }

    /// Create an encoding preset while current administrator authority is held.
    pub async fn create_encoding_preset(
        &mut self,
        name: &str,
        recipe_json: &str,
    ) -> Result<crate::encoding_presets::Row> {
        Ok(crate::encoding_presets::create_in(&mut self.tx, name, recipe_json).await?)
    }

    /// Update an encoding preset while current administrator authority is held.
    pub async fn update_encoding_preset(
        &mut self,
        id: i64,
        expected_revision: i64,
        name: &str,
        recipe_json: &str,
    ) -> Result<Option<crate::encoding_presets::Row>> {
        Ok(crate::encoding_presets::update_in(
            &mut self.tx,
            id,
            expected_revision,
            name,
            recipe_json,
        )
        .await?)
    }

    /// Read default references while the preset deletion transaction is held.
    pub async fn list_encoding_defaults(
        &mut self,
    ) -> std::result::Result<Vec<(String, i64)>, sqlx::Error> {
        crate::encoding_presets::list_defaults_in(&mut self.tx).await
    }

    /// Delete an encoding preset while current administrator authority is held.
    pub async fn delete_encoding_preset(
        &mut self,
        id: i64,
    ) -> std::result::Result<bool, sqlx::Error> {
        crate::encoding_presets::delete_in(&mut self.tx, id).await
    }

    /// Assign an encoding default while current administrator authority is held.
    pub async fn set_encoding_default_if_present(
        &mut self,
        kind: &str,
        preset_id: Option<i64>,
    ) -> std::result::Result<bool, sqlx::Error> {
        crate::encoding_presets::set_default_if_present_in(&mut self.tx, kind, preset_id).await
    }

    /// Save the home Portal draft while current administrator authority is held.
    pub async fn save_home_portal(
        &mut self,
        draft: &sakka_content::home_portal::HomePortalDraft,
        expected: i64,
    ) -> Result<Option<crate::home_portal::StoredHomePortal>> {
        crate::home_portal::save_state_in(&mut self.tx, draft, expected).await
    }

    /// Capture a home Portal publication while current administrator authority
    /// is held, on a writer from [`begin_publication`].
    pub async fn enqueue_home_portal_publication(
        &mut self,
        expected: i64,
        request_id: &str,
    ) -> Result<Option<crate::publications::Operation>> {
        crate::publications::enqueue_home_portal_in(&mut self.tx, expected, request_id).await
    }

    /// Durably admit cancellation by revoking its media capabilities while
    /// current administrator authority is held.
    pub async fn revoke_media_capabilities(
        &mut self,
        hashes: &[String],
        expires_at: i64,
    ) -> Result<()> {
        crate::media_cap_revocations::insert_many_in(&mut self.tx, hashes, expires_at).await
    }

    /// Read a theme configuration inside the authorized write transaction.
    pub async fn get_theme_config(
        &mut self,
        theme: &str,
        scope: &str,
        key: &str,
    ) -> Result<Option<serde_json::Value>> {
        let encoded: Option<String> = sqlx::query_scalar(sq(
            "SELECT config FROM theme_configs WHERE theme_slug=$1 AND scope=$2 AND key=$3",
        ))
        .bind(theme)
        .bind(scope)
        .bind(key)
        .fetch_optional(&mut **self.tx)
        .await?;
        encoded
            .map(|value| serde_json::from_str(&value).map_err(Into::into))
            .transpose()
    }

    /// Remove a theme configuration inside the authorized write transaction.
    pub async fn delete_theme_config(&mut self, theme: &str, scope: &str, key: &str) -> Result<()> {
        sqlx::query(sq(
            "DELETE FROM theme_configs WHERE theme_slug=$1 AND scope=$2 AND key=$3",
        ))
        .bind(theme)
        .bind(scope)
        .bind(key)
        .execute(&mut **self.tx)
        .await?;
        Ok(())
    }

    /// Hold the admission policy lock exclusively until this writer commits.
    /// Every session, account and token admission takes it shared before
    /// reading the network policy or the firewall, so a policy or rule
    /// change that commits through this writer applies to every admission
    /// that has not yet taken the lock.
    pub(crate) async fn lock_admission_policy(&mut self) -> Result<()> {
        let _ = crate::users::registration_policy_row_in(&mut self.tx).await?;
        Ok(())
    }

    /// Upsert one setting inside the authorized transaction.
    pub async fn set(&mut self, key: &str, value: &str) -> Result<()> {
        if key == crate::settings::MAC_CONFIG {
            // Admissions lock this row before reading MAC policy. Lock it
            // before changing MAC so a committed deny cannot be overtaken.
            self.lock_admission_policy().await?;
        }
        let now = sakka_content::dates::now_seconds();
        sqlx::query(sq(
            "INSERT INTO settings (key, value, updated_at) VALUES ($1, $2, $3)
             ON CONFLICT(key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
        ))
        .bind(key)
        .bind(value)
        .bind(now)
        .execute(&mut **self.tx)
        .await?;
        Ok(())
    }

    /// Delete one setting inside the authorized transaction.
    pub async fn delete(&mut self, key: &str) -> Result<()> {
        sqlx::query(sq("DELETE FROM settings WHERE key=$1"))
            .bind(key)
            .execute(&mut **self.tx)
            .await?;
        Ok(())
    }

    /// Upsert a validated batch without releasing the authority lock.
    pub async fn set_batch(&mut self, entries: &[(&str, &str)]) -> Result<usize> {
        for (key, value) in entries {
            self.set(key, value).await?;
        }
        Ok(entries.len())
    }

    /// Write an audit row by the checked actor in this transaction, so it
    /// commits with the settings write or not at all.
    pub async fn audit(
        &mut self,
        action: &str,
        resource_type: Option<&str>,
        resource_id: Option<&str>,
        detail: Option<&str>,
    ) -> Result<()> {
        crate::audit::log_in(
            &mut self.tx,
            self.actor,
            action,
            resource_type,
            resource_id,
            detail,
            None,
        )
        .await
    }

    /// Publish all writes and release the user's row lock.
    pub async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
