//! Local operator assignment; no web request can grant this permission.

use crate::cli::OperatorAction;
use anyhow::{Result, anyhow};
use std::path::Path;

/// Apply a local operator command under the account-maintenance lease.
pub fn operator(project_dir: &Path, action: OperatorAction) -> Result<()> {
    let _lease = crate::maintenance::exclusive(project_dir)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let message = runtime.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        apply(&pool, action).await
    })?;
    println!("{message}");
    Ok(())
}

async fn apply(pool: &sakka_db::Pool, action: OperatorAction) -> Result<String> {
    match action {
        OperatorAction::List => {
            let operators = sakka_db::operators::list(pool).await?;
            if operators.is_empty() {
                return Ok("No operators assigned.".into());
            }
            Ok(operators
                .into_iter()
                .map(|operator| {
                    let status = if operator.role == "admin" {
                        "active"
                    } else {
                        "inactive: not an admin"
                    };
                    format!(
                        "{}\t{status}\tassigned {}",
                        operator.username, operator.assigned_at
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"))
        }
        OperatorAction::Grant { username } => {
            let account = sakka_db::users::find_by_username(pool, &username)
                .await?
                .ok_or_else(|| anyhow!("Account '{username}' not found"))?;
            sakka_db::operators::grant(pool, account.id).await?;
            Ok(format!(
                "Operator permission assigned to '{}'.",
                account.username
            ))
        }
        OperatorAction::Revoke { username } => {
            let account = sakka_db::users::find_by_username(pool, &username)
                .await?
                .ok_or_else(|| anyhow!("Account '{username}' not found"))?;
            let removed = sakka_db::operators::revoke(pool, account.id).await?;
            Ok(if removed {
                format!("Operator permission removed from '{}'.", account.username)
            } else {
                format!("No operator permission assigned to '{}'.", account.username)
            })
        }
    }
}

#[cfg(test)]
mod tests;
