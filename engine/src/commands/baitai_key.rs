//! `sakka baitai-key`: mint, rescope and list baitai's own API keys, and the
//! startup warning for submit keys without an owner.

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

/// `sakka baitai-key …` — mint, rescope and list baitai's own API keys
/// (decoupled from user tokens).
pub fn baitai_key(project_dir: &Path, action: crate::cli::BaitaiKeyAction) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()?;
    let message = rt.block_on(async {
        let pool = sakka_db::init(project_dir).await?;
        apply_baitai_key(&pool, action).await
    })?;
    println!("{message}");
    Ok(())
}

async fn apply_baitai_key(
    pool: &sakka_db::Pool,
    action: crate::cli::BaitaiKeyAction,
) -> Result<String> {
    use crate::cli::BaitaiKeyAction;
    match action {
        BaitaiKeyAction::Create {
            role,
            label,
            owner,
            scope,
        } => {
            let scope = submit_key_scope(&role, owner, scope)?;
            baitai_key_create(pool, &role, &label, scope).await
        }
        BaitaiKeyAction::SetScope { id, owner, scope } => {
            baitai_key_set_scope(pool, id, submit_scope(owner, scope)?).await
        }
        BaitaiKeyAction::List => {
            let keys = sakka_db::baitai_api_keys::list(pool).await?;
            if keys.is_empty() {
                return Ok("No baitai keys.".into());
            }
            Ok(keys.iter().map(key_line).collect::<Vec<_>>().join("\n"))
        }
    }
}

/// Owner username and scope of a submit key, as given on the command line.
struct SubmitKeyScope {
    owner: String,
    spaces: Vec<String>,
    space_scope: sakka_db::baitai_api_keys::SpaceScope,
    instance_media: bool,
}

/// A submit key needs an owner and a scope; a worker key takes neither.
fn submit_key_scope(
    role: &str,
    owner: Option<String>,
    scope: crate::cli::KeyScopeArgs,
) -> Result<Option<SubmitKeyScope>> {
    validate_baitai_role(role)?;
    if role == "submit" {
        let owner = owner.ok_or_else(|| anyhow!("a submit key needs --owner <username>"))?;
        return submit_scope(owner, scope).map(Some);
    }
    if owner.is_some() || !scope.spaces.is_empty() || scope.all_spaces || scope.instance_media {
        return Err(anyhow!(
            "--owner, --space, --all-spaces and --instance-media apply only to submit keys"
        ));
    }
    Ok(None)
}

/// The scope a submit key owned by `owner` gets from the scope flags.
fn submit_scope(owner: String, scope: crate::cli::KeyScopeArgs) -> Result<SubmitKeyScope> {
    use sakka_db::baitai_api_keys::SpaceScope;
    let crate::cli::KeyScopeArgs {
        spaces,
        all_spaces,
        instance_media,
    } = scope;
    if spaces.is_empty() && !all_spaces && !instance_media {
        return Err(anyhow!(
            "a submit key needs --space <name>, --all-spaces or --instance-media"
        ));
    }
    if all_spaces && !spaces.is_empty() {
        return Err(anyhow!("--space and --all-spaces cannot be combined"));
    }
    let space_scope = if all_spaces {
        SpaceScope::OwnerReadable
    } else {
        SpaceScope::Listed
    };
    Ok(SubmitKeyScope {
        owner,
        spaces,
        space_scope,
        instance_media,
    })
}

async fn owner_id(pool: &sakka_db::Pool, username: &str) -> Result<i64> {
    Ok(sakka_db::users::find_by_username(pool, username)
        .await?
        .ok_or_else(|| anyhow!("no account named '{username}'"))?
        .id)
}

/// Generate a random key, store only its sha256 hash in `baitai_api_keys`, and
/// return the message that shows the raw key ONCE (it cannot be recovered).
async fn baitai_key_create(
    pool: &sakka_db::Pool,
    role: &str,
    label: &str,
    scope: Option<SubmitKeyScope>,
) -> Result<String> {
    use rand::RngExt;
    validate_baitai_role(role)?;

    let suffix: String = rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(48)
        .map(char::from)
        .collect();
    let raw = format!("bk_{suffix}");
    let hash = crate::api::auth::sha256_hex(&raw);

    match scope {
        Some(scope) => {
            let owner = owner_id(pool, &scope.owner).await?;
            sakka_db::baitai_api_keys::create_submit(
                pool,
                &hash,
                label,
                sakka_db::baitai_api_keys::SubmitScope {
                    owner_user_id: owner,
                    spaces: &scope.spaces,
                    space_scope: scope.space_scope,
                    instance_media: scope.instance_media,
                },
            )
            .await?;
        }
        None => {
            sakka_db::baitai_api_keys::create(pool, &hash, role, label).await?;
        }
    }
    Ok(format!(
        "baitai {role} key '{label}' created. Save this — it is shown once:\n\n  {raw}"
    ))
}

/// Replace submit key `id`'s owner and scope; returns its new `list` line.
async fn baitai_key_set_scope(
    pool: &sakka_db::Pool,
    id: i64,
    scope: SubmitKeyScope,
) -> Result<String> {
    use sakka_db::baitai_api_keys::SetScope;
    let owner = owner_id(pool, &scope.owner).await?;
    let outcome = sakka_db::baitai_api_keys::set_scope(
        pool,
        id,
        sakka_db::baitai_api_keys::SubmitScope {
            owner_user_id: owner,
            spaces: &scope.spaces,
            space_scope: scope.space_scope,
            instance_media: scope.instance_media,
        },
    )
    .await?;
    match outcome {
        SetScope::NotFound => return Err(anyhow!("no baitai key {id}")),
        SetScope::WorkerKey => return Err(anyhow!("baitai key {id} is a worker key")),
        SetScope::Revoked => return Err(anyhow!("baitai key {id} is revoked")),
        SetScope::Updated => {}
    }
    sakka_db::baitai_api_keys::list(pool)
        .await?
        .iter()
        .find(|key| key.id == id)
        .map(key_line)
        .ok_or_else(|| anyhow!("no baitai key {id}"))
}

/// One `sakka baitai-key list` line: id, role, label, then for a submit key
/// its owner and scope, then `revoked` when it is.
fn key_line(key: &sakka_db::baitai_api_keys::KeyListing) -> String {
    use sakka_db::baitai_api_keys::SpaceScope;
    let mut fields = vec![key.id.to_string(), key.role.clone(), key.label.clone()];
    if key.role == "submit" {
        fields.push(key.owner.clone().unwrap_or_else(|| "no owner".into()));
        let mut scope: Vec<String> = match key.space_scope {
            SpaceScope::OwnerReadable => vec!["spaces its owner can read".into()],
            SpaceScope::Listed => key.spaces.clone(),
        };
        if key.instance_media {
            scope.push("instance media".into());
        }
        fields.push(if scope.is_empty() {
            "no scope".into()
        } else {
            scope.join(", ")
        });
    }
    if key.revoked {
        fields.push("revoked".into());
    }
    fields.join("\t")
}

/// The startup warnings: one per unrevoked submit key with no owner.
pub async fn submit_key_warnings(pool: &sakka_db::Pool) -> Result<Vec<String>> {
    Ok(sakka_db::baitai_api_keys::list(pool)
        .await?
        .into_iter()
        .filter(|key| key.role == "submit" && !key.revoked && key.owner.is_none())
        .map(|key| {
            let (id, label) = (key.id, &key.label);
            format!(
                "submit key {id} ({label}) has no owner and reaches only public and unlisted \
                 spaces; fix: sakka baitai-key set-scope {id} --owner <username> --all-spaces \
                 --instance-media"
            )
        })
        .collect())
}

#[cfg(test)]
mod tests;
