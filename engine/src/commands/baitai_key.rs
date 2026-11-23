//! `sakka baitai-key`: mint baitai's own API keys.

use anyhow::{Result, anyhow};
use std::path::Path;

/// Baitai key roles. `submit` = clients (POST jobs + read status);
/// `worker` = encoders (claim + report). Pure guard, kept testable.
pub fn validate_baitai_role(role: &str) -> Result<()> {
    match role {
        "submit" | "worker" => Ok(()),
        other => Err(anyhow!(
            "unknown baitai key role '{other}' (expected submit|worker)"
        )),
    }
}

/// `sakka baitai-key …` — mint baitai's own API keys (decoupled from user tokens).
pub fn baitai_key(project_dir: &Path, action: crate::cli::BaitaiKeyAction) -> Result<()> {
    match action {
        crate::cli::BaitaiKeyAction::Create {
            role,
            label,
            owner,
            spaces,
            instance_media,
        } => {
            let scope = submit_key_scope(&role, owner, spaces, instance_media)?;
            baitai_key_create(project_dir, &role, &label, scope)
        }
    }
}

/// Owner username and scope of a submit key, as given on the command line.
struct SubmitKeyScope {
    owner: String,
    spaces: Vec<String>,
    instance_media: bool,
}

/// A submit key needs an owner and a scope; a worker key takes neither.
fn submit_key_scope(
    role: &str,
    owner: Option<String>,
    spaces: Vec<String>,
    instance_media: bool,
) -> Result<Option<SubmitKeyScope>> {
    validate_baitai_role(role)?;
    if role != "submit" {
        if owner.is_some() || !spaces.is_empty() || instance_media {
            return Err(anyhow!(
                "--owner, --space and --instance-media apply only to submit keys"
            ));
        }
        return Ok(None);
    }
    let owner = owner.ok_or_else(|| anyhow!("a submit key needs --owner <username>"))?;
    if spaces.is_empty() && !instance_media {
        return Err(anyhow!(
            "a submit key needs at least one --space <name> or --instance-media"
        ));
    }
    Ok(Some(SubmitKeyScope {
        owner,
        spaces,
        instance_media,
    }))
}

/// Generate a random key, store only its sha256 hash in `baitai_api_keys`, and
/// print the raw key ONCE (it cannot be recovered).
fn baitai_key_create(
    project_dir: &Path,
    role: &str,
    label: &str,
    scope: Option<SubmitKeyScope>,
) -> Result<()> {
    use rand::RngExt;
    validate_baitai_role(role)?;

    let suffix: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let raw = format!("bk_{suffix}");
    let hash = crate::api::auth::sha256_hex(&raw);

    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        match scope {
            Some(scope) => {
                let owner = sakka_db::users::find_by_username(&pool, &scope.owner)
                    .await?
                    .ok_or_else(|| anyhow!("no account named '{}'", scope.owner))?;
                sakka_db::baitai_api_keys::create_submit(
                    &pool,
                    &hash,
                    label,
                    sakka_db::baitai_api_keys::SubmitScope {
                        owner_user_id: owner.id,
                        spaces: &scope.spaces,
                        instance_media: scope.instance_media,
                    },
                )
                .await?;
            }
            None => {
                sakka_db::baitai_api_keys::create(&pool, &hash, role, label).await?;
            }
        }
        Ok::<(), anyhow::Error>(())
    })?;

    println!("baitai {role} key '{label}' created. Save this — it is shown once:\n");
    println!("  {raw}");
    Ok(())
}

#[cfg(test)]
mod tests;
