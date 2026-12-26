//! Final authority boundary for durable space-settings changes.

use anyhow::Result;

use crate::grant_authority::{GrantActor, GrantStatus};
use crate::{Pool, WriteTransaction, sq};

use super::SpaceRow;

/// Whether the caller left the theme assignment alone, set it, or cleared it.
pub enum ThemeChange {
    Unchanged,
    Set(String),
    Clear,
}

/// Result of checking a presenting credential and current space authority.
pub enum BeginSpaceWrite {
    Granted(SpaceWrite),
    CredentialRevoked,
    DeniedPublic,
    HiddenOrMissing,
}

/// Current space row and authority held until its write transaction commits.
pub struct SpaceWrite {
    tx: WriteTransaction,
    row: SpaceRow,
    is_system_admin: bool,
    is_space_admin: bool,
    /// The storage this write takes off the space, for its audit row.
    removed_storage: Option<String>,
}

/// Begin a write only while the presenting credential and space authority are
/// still current. The user and space locks serialize with role removal.
pub async fn begin_authorized_write(
    pool: &Pool,
    actor: GrantActor<'_>,
    slug: &str,
) -> Result<BeginSpaceWrite> {
    let mut tx = crate::begin_write(pool).await?;
    // Portal publication locks the queue before the space row. Preserve that
    // order here so a concurrent publication cannot deadlock this write.
    crate::sidebars::lock_queue(&mut tx).await?;
    match crate::grant_authority::current(&mut tx, actor, Some(slug)).await? {
        GrantStatus::CredentialRevoked => return Ok(BeginSpaceWrite::CredentialRevoked),
        GrantStatus::AuthorityRevoked => {
            let row = super::get_in(&mut tx, slug).await?;
            return Ok(match row {
                Some(row) if row.visibility.is_readable_without_role() => {
                    BeginSpaceWrite::DeniedPublic
                }
                _ => BeginSpaceWrite::HiddenOrMissing,
            });
        }
        GrantStatus::Current => {}
    }
    let Some(row) = super::get_in(&mut tx, slug).await? else {
        return Ok(BeginSpaceWrite::HiddenOrMissing);
    };
    let (is_system_admin, is_space_admin) = match actor {
        GrantActor::GlobalToken => (true, false),
        GrantActor::Personal { user_id, .. } => {
            let role: String = sqlx::query_scalar(sq("SELECT role FROM users WHERE id=$1"))
                .bind(user_id)
                .fetch_one(&mut **tx)
                .await?;
            let is_space_admin: bool = sqlx::query_scalar(sq(
                "SELECT EXISTS (SELECT 1 FROM space_permissions WHERE user_id=$1
                 AND space_slug=$2 AND role='space-admin')",
            ))
            .bind(user_id)
            .bind(slug)
            .fetch_one(&mut **tx)
            .await?;
            (role == "admin", is_space_admin)
        }
    };
    Ok(BeginSpaceWrite::Granted(SpaceWrite {
        tx,
        row,
        is_system_admin,
        is_space_admin,
        removed_storage: None,
    }))
}

impl SpaceWrite {
    /// The latest committed row, loaded after acquiring the authority lock.
    pub fn row(&self) -> &SpaceRow {
        &self.row
    }

    /// Take the storage off `row` when this write makes the space private,
    /// unless it is one of `local`: its private files then go where a private
    /// space without a choice keeps them. A remote storage that is not
    /// configured now counts too, as it may be configured again.
    ///
    /// `local` is the outcome of reading the local storages, needed only when
    /// this write takes a space with a storage out of public reach.
    pub fn leave_remote_storage_when_made_private<E>(
        &mut self,
        row: &mut SpaceRow,
        local: std::result::Result<Vec<String>, E>,
    ) -> std::result::Result<(), E> {
        if self.row.visibility.is_readable_without_role()
            && !row.visibility.is_readable_without_role()
            && row.backend_name.is_some()
        {
            let local = local?;
            self.removed_storage = row.backend_name.take_if(|name| !local.contains(name));
        }
        Ok(())
    }

    /// Check the current presentation policy without releasing the write lock.
    pub async fn can_customize(&mut self) -> Result<bool> {
        if self.is_system_admin && self.row.visibility.is_readable_without_role() {
            return Ok(true);
        }
        if !self.is_space_admin {
            return Ok(false);
        }
        let value: Option<String> =
            sqlx::query_scalar(sq("SELECT value FROM settings WHERE key=$1"))
                .bind(crate::settings::space_customization_key(&self.row.slug))
                .fetch_optional(&mut **self.tx)
                .await?;
        Ok(match value {
            None => true,
            Some(value) => value.trim().parse::<bool>().unwrap_or(false),
        })
    }

    /// A published Portal owns the layout; legacy settings cannot replace it.
    pub async fn check_layout_change(&mut self, changes_layout: bool) -> Result<bool> {
        if !changes_layout {
            return Ok(true);
        }
        let published: bool = sqlx::query_scalar(sq("SELECT EXISTS (SELECT 1 FROM space_portals
             WHERE space_slug=$1 AND published_json IS NOT NULL)"))
        .bind(&self.row.slug)
        .fetch_one(&mut **self.tx)
        .await?;
        Ok(!published)
    }

    /// Validate a named Git remote against the same committed DB view.
    pub async fn git_remote_exists(&mut self, codename: &str) -> Result<bool> {
        sqlx::query_scalar(sq(
            "SELECT EXISTS (SELECT 1 FROM git_remotes WHERE codename=$1)",
        ))
        .bind(codename)
        .fetch_one(&mut **self.tx)
        .await
        .map_err(Into::into)
    }

    /// Save a navigation draft while current space authority remains locked.
    pub async fn save_navigation(
        mut self,
        draft: &sakka_content::navigation::NavigationDraft,
        expected: i64,
    ) -> Result<Option<crate::space_navigation::StoredNavigation>> {
        let saved =
            crate::space_navigation::save_state_in(&mut self.tx, &self.row.slug, draft, expected)
                .await?;
        self.tx.commit().await?;
        Ok(saved)
    }

    /// Capture a navigation publication before releasing current authority.
    pub async fn enqueue_navigation_publication(
        mut self,
        expected: i64,
        request: &str,
    ) -> Result<Option<crate::publications::Operation>> {
        let operation = crate::publications::enqueue_space_navigation_in(
            &mut self.tx,
            &self.row.slug,
            expected,
            request,
        )
        .await?;
        if operation.is_some() {
            self.tx.commit().await?;
        }
        Ok(operation)
    }

    /// Save a Portal draft while current space authority remains locked.
    pub async fn save_portal(
        mut self,
        draft: &sakka_content::space_portal::SpacePortalDraft,
        expected: i64,
    ) -> Result<Option<crate::space_portals::StoredPortal>> {
        let saved =
            crate::space_portals::save_state_in(&mut self.tx, &self.row.slug, draft, expected)
                .await?;
        if saved.is_some() {
            self.tx.commit().await?;
        }
        Ok(saved)
    }

    /// Save a supporting Page and its routes while current authority is locked.
    pub async fn save_space_page(
        mut self,
        key: &str,
        draft: &sakka_content::space_page::SpacePageDraft,
        expected: i64,
    ) -> Result<Option<crate::space_pages::StoredSpacePage>> {
        let saved =
            crate::space_pages::save_state_in(&mut self.tx, &self.row.slug, key, draft, expected)
                .await?;
        if saved.is_some() {
            self.tx.commit().await?;
        }
        Ok(saved)
    }

    /// Delete a supporting Page while current credential, customization, and
    /// space authority remain locked through the reference and privacy writes.
    pub async fn delete_space_page(mut self, key: &str) -> Result<bool> {
        let deleted = crate::space_pages::delete_in(&mut self.tx, &self.row.slug, key).await?;
        if deleted {
            self.tx.commit().await?;
        }
        Ok(deleted)
    }

    /// Create a supporting Page while current space authority is locked.
    pub async fn create_space_page(
        mut self,
        draft: &sakka_content::space_page::SpacePageDraft,
    ) -> Result<crate::space_pages::StoredSpacePage> {
        let page = crate::space_pages::create_in(&mut self.tx, &self.row.slug, draft).await?;
        self.tx.commit().await?;
        Ok(page)
    }

    /// Capture a supporting-Page publication before releasing current authority.
    pub async fn enqueue_space_page_publication(
        mut self,
        key: &str,
        expected: i64,
        request: &str,
    ) -> Result<Option<crate::publications::Operation>> {
        let operation = crate::publications::enqueue_space_page_in(
            &mut self.tx,
            &self.row.slug,
            key,
            expected,
            request,
        )
        .await?;
        if operation.is_some() {
            self.tx.commit().await?;
        }
        Ok(operation)
    }

    /// Capture a Portal publication before releasing current authority.
    pub async fn enqueue_portal_publication(
        mut self,
        expected: i64,
        request: &str,
    ) -> Result<Option<crate::publications::Operation>> {
        let operation =
            crate::publications::enqueue_portal_in(&mut self.tx, &self.row.slug, expected, request)
                .await?;
        if operation.is_some() {
            self.tx.commit().await?;
        }
        Ok(operation)
    }

    /// Persist the current-row edit and optional theme assignment atomically,
    /// with the `SPACE_UPDATE` audit row naming `actor`.
    pub async fn save(
        mut self,
        row: &SpaceRow,
        theme: ThemeChange,
        actor: Option<i64>,
    ) -> Result<()> {
        super::update_in(&mut self.tx, &self.row.slug, row).await?;
        let scope = format!("space.{}", self.row.slug);
        match theme {
            ThemeChange::Unchanged => {}
            ThemeChange::Set(theme) => {
                let now = sakka_content::dates::now_seconds();
                sqlx::query(sq(
                    "INSERT INTO theme_assignments (scope, theme_slug, updated_at)
                     VALUES ($1,$2,$3) ON CONFLICT(scope) DO UPDATE
                     SET theme_slug=excluded.theme_slug,updated_at=excluded.updated_at",
                ))
                .bind(&scope)
                .bind(theme)
                .bind(now)
                .execute(&mut **self.tx)
                .await?;
            }
            ThemeChange::Clear => {
                sqlx::query(sq("DELETE FROM theme_assignments WHERE scope=$1"))
                    .bind(&scope)
                    .execute(&mut **self.tx)
                    .await?;
            }
        }
        let detail = self
            .removed_storage
            .map(|name| format!("Removed the storage {name}, because the space was made private"));
        crate::audit::log_in(
            &mut self.tx,
            actor,
            crate::audit::actions::SPACE_UPDATE,
            Some("space"),
            Some(&self.row.slug),
            detail.as_deref(),
            None,
        )
        .await?;
        self.tx.commit().await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
