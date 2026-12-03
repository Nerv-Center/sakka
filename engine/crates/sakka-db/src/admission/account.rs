//! Account admission: the registration, invitation and setup checks and the
//! user insert.

use anyhow::Result;
use sakka_auth::{NetworkZone, mac::MacConfig};

use super::{
    AdmittedAccount, NewAccount, Origin, Policy, Refusal, policy_and_firewall, zone_refusal,
};
use crate::{
    WriteTransaction, firewall, grant_authority, invitations::InvitationRow, sq, users::Role,
};

/// An account every check allowed, waiting for its insert.
pub(super) struct ClearedAccount {
    username: String,
    password_hash: String,
    role: Role,
    client: Option<String>,
    /// Write the `USER_CREATE` audit row in the insert's transaction.
    audit_creation: bool,
    extra: Extra,
}

enum Extra {
    None,
    OidcLink { provider: String, subject: String },
    Invitation(Box<InvitationRow>),
}

impl ClearedAccount {
    pub(super) async fn insert(self, tx: &mut WriteTransaction) -> Result<AdmittedAccount> {
        let now = sakka_content::dates::now_seconds();
        let user_id = sqlx::query_scalar::<_, i64>(sq(
            "INSERT INTO users (username, password_hash, role, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $4)
             RETURNING id",
        ))
        .bind(&self.username)
        .bind(&self.password_hash)
        .bind(self.role.as_str())
        .bind(now)
        .fetch_one(&mut ***tx)
        .await?;
        if self.audit_creation {
            crate::audit::log_in(
                tx,
                Some(user_id),
                crate::audit::actions::USER_CREATE,
                Some("user"),
                Some(&self.username),
                None,
                self.client.as_deref(),
            )
            .await?;
        }
        let invitation = match self.extra {
            Extra::None => None,
            Extra::OidcLink { provider, subject } => {
                sqlx::query(sq(
                    "INSERT INTO oidc_identities (user_id, provider, subject, created_at)
                     VALUES ($1, $2, $3, $4)",
                ))
                .bind(user_id)
                .bind(provider)
                .bind(subject)
                .bind(now)
                .execute(&mut ***tx)
                .await?;
                None
            }
            Extra::Invitation(invitation) => {
                record_redemption(tx, &invitation, user_id, self.client.as_deref(), now).await?;
                Some(*invitation)
            }
        };
        Ok(AdmittedAccount {
            user_id,
            role: self.role,
            invitation,
        })
    }
}

pub(super) async fn clear(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
    account: NewAccount<'_>,
) -> Result<Result<ClearedAccount, Refusal>> {
    let zone = origin.zone();
    let client = origin.client().map(|ip| ip.to_string());
    // Registration through `POST /auth/register` records the new account;
    // OIDC provisioning and the local account command record no row.
    let audit_creation = matches!(
        account,
        NewAccount::Bootstrap { .. }
            | NewAccount::OpenRegistration { .. }
            | NewAccount::Invitation { .. }
    );
    let cleared = |username: &str, password_hash: &str, role: Role, extra: Extra| ClearedAccount {
        username: username.to_owned(),
        password_hash: password_hash.to_owned(),
        role,
        client: client.clone(),
        audit_creation,
        extra,
    };
    match account {
        NewAccount::Bootstrap {
            username,
            password_hash,
        } => {
            // The server setup authority stands in for the network policy;
            // only the firewall applies.
            if let Err(refusal) = policy_and_firewall(tx, fw, origin).await? {
                return Ok(Err(refusal));
            }
            if !claim_bootstrap(tx).await? {
                return Ok(Err(Refusal::SetupClaimed));
            }
            Ok(Ok(cleared(
                username,
                password_hash,
                Role::Admin,
                Extra::None,
            )))
        }
        NewAccount::OpenRegistration {
            username,
            password_hash,
        } => {
            if let Err(refusal) = open_registration(tx, fw, origin, zone).await? {
                return Ok(Err(refusal));
            }
            Ok(Ok(cleared(
                username,
                password_hash,
                Role::User,
                Extra::None,
            )))
        }
        NewAccount::OidcProvision {
            username,
            provider,
            subject,
        } => {
            if let Err(refusal) = open_registration(tx, fw, origin, zone).await? {
                return Ok(Err(refusal));
            }
            let link = Extra::OidcLink {
                provider: provider.to_owned(),
                subject: subject.to_owned(),
            };
            Ok(Ok(cleared(username, "*", Role::User, link)))
        }
        NewAccount::Invitation {
            token_hash,
            expected_role,
            username,
            password_hash,
        } => {
            let invitation =
                match clear_invitation(tx, fw, origin, zone, token_hash, expected_role).await? {
                    Ok(invitation) => invitation,
                    Err(refusal) => return Ok(Err(refusal)),
                };
            let role = invitation_system_role(&invitation.role);
            Ok(Ok(cleared(
                username,
                password_hash,
                role,
                Extra::Invitation(Box::new(invitation)),
            )))
        }
        NewAccount::LocalOperator {
            username,
            password_hash,
            role,
        } => {
            if let Err(refusal) = policy_and_firewall(tx, fw, origin).await? {
                return Ok(Err(refusal));
            }
            Ok(Ok(cleared(username, password_hash, role, Extra::None)))
        }
    }
}

/// The system role an invitation's role creates.
fn invitation_system_role(invitation_role: &str) -> Role {
    if invitation_role == "admin" {
        Role::Admin
    } else {
        Role::User
    }
}

/// The network policy a new account of `role` meets in `zone`. A new account
/// has no per-user override, so only the role policies apply.
fn new_account_refusal(config: &MacConfig, role: Role, zone: NetworkZone) -> Option<Refusal> {
    let role_config = MacConfig {
        roles: config.roles.clone(),
        ..Default::default()
    };
    zone_refusal(
        role_config.evaluate(0, role.as_str(), zone),
        role.as_str(),
        zone,
        None,
    )
}

async fn open_registration(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
    zone: NetworkZone,
) -> Result<Result<(), Refusal>> {
    let Policy {
        mac,
        registration_open,
    } = match policy_and_firewall(tx, fw, origin).await? {
        Ok(policy) => policy,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if !registration_open {
        return Ok(Err(Refusal::RegistrationClosed));
    }
    Ok(match new_account_refusal(&mac, Role::User, zone) {
        Some(refusal) => Err(refusal),
        None => Ok(()),
    })
}

/// The invitation facts redemption rechecks, read before any lock.
#[derive(sqlx::FromRow)]
struct IssuedBy {
    invited_by: Option<i64>,
    issuer: String,
    scope_type: String,
    scope_value: Option<String>,
}

/// Recheck the invitation and its issuer's authority, then claim one use.
/// Lock order: the inviter's user row, the policy row, the space, then the
/// invitation row.
async fn clear_invitation(
    tx: &mut WriteTransaction,
    fw: firewall::Gate<'_>,
    origin: Origin,
    zone: NetworkZone,
    token_hash: &str,
    expected_role: &str,
) -> Result<Result<InvitationRow, Refusal>> {
    let issued: Option<IssuedBy> = sqlx::query_as(sq(
        "SELECT invited_by, issuer, scope_type, scope_value FROM invitations WHERE token_hash=$1",
    ))
    .bind(token_hash)
    .fetch_optional(&mut ***tx)
    .await?;
    let Some(issued) = issued else {
        return Ok(Err(Refusal::InvitationInvalid));
    };
    let inviter = match (issued.issuer.as_str(), issued.invited_by) {
        ("global-token", None) => None,
        ("user", Some(inviter)) => {
            if !grant_authority::lock_user(tx, inviter).await? {
                return Ok(Err(Refusal::InviterRevoked));
            }
            Some(inviter)
        }
        // A user invitation whose inviter was deleted, or a row that names
        // both issuers, has no authority behind it.
        _ => return Ok(Err(Refusal::InviterRevoked)),
    };

    let policy = match policy_and_firewall(tx, fw, origin).await? {
        Ok(policy) => policy,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if let Some(refusal) =
        new_account_refusal(&policy.mac, invitation_system_role(expected_role), zone)
    {
        return Ok(Err(refusal));
    }

    let Some(space) =
        crate::invitations::authority_space(&issued.scope_type, issued.scope_value.as_deref())
    else {
        return Ok(Err(Refusal::InviterRevoked));
    };
    if grant_authority::current_for(tx, inviter, space).await?
        != grant_authority::GrantStatus::Current
    {
        return Ok(Err(Refusal::InviterRevoked));
    }

    let now = sakka_content::dates::now_seconds();
    let issuer_matches = match inviter {
        Some(_) => "issuer = 'user' AND invited_by = $5",
        None => "issuer = 'global-token' AND invited_by IS NULL",
    };
    let claim_sql = format!(
        "UPDATE invitations
         SET use_count = use_count + 1,
             used_at = CASE
               WHEN use_count + 1 >= max_uses THEN $1
               ELSE used_at
             END
         WHERE token_hash = $2
           AND use_count < max_uses
           AND expires_at > $3
           AND role = $4
           AND {issuer_matches}
         RETURNING *"
    );
    let mut claim = sqlx::query_as::<_, InvitationRow>(sq(&claim_sql))
        .bind(now)
        .bind(token_hash)
        .bind(now)
        .bind(expected_role);
    if let Some(inviter) = inviter {
        claim = claim.bind(inviter);
    }
    let claimed = claim.fetch_optional(&mut ***tx).await?;
    Ok(claimed.ok_or(Refusal::InvitationInvalid))
}

/// The space grant, redemption record and audit entry of a redeemed
/// invitation, in the transaction that created `user_id`.
async fn record_redemption(
    tx: &mut WriteTransaction,
    invitation: &InvitationRow,
    user_id: i64,
    client: Option<&str>,
    now: i64,
) -> Result<()> {
    if invitation.scope_type == "space"
        && let Some(ref space_slug) = invitation.scope_value
        && matches!(
            invitation.role.as_str(),
            "reader" | "author" | "editor" | "space-admin"
        )
    {
        sqlx::query(sq(
            "INSERT INTO space_permissions (user_id, space_slug, role)
             VALUES ($1, $2, $3)
             ON CONFLICT(user_id, space_slug) DO UPDATE SET role = excluded.role",
        ))
        .bind(user_id)
        .bind(space_slug)
        .bind(&invitation.role)
        .execute(&mut ***tx)
        .await?;
    }

    sqlx::query(sq(
        "INSERT INTO invite_redemptions (token_hash, user_id, redeemed_at, ip_addr)
         VALUES ($1, $2, $3, $4)",
    ))
    .bind(&invitation.token_hash)
    .bind(user_id)
    .bind(now)
    .bind(client)
    .execute(&mut ***tx)
    .await?;

    let detail = serde_json::json!({
        "scope_type": invitation.scope_type,
        "scope_value": invitation.scope_value,
        "role": invitation.role,
    })
    .to_string();
    let audit_scope = crate::audit::visibility::scope_key(
        tx,
        "invite.redeem",
        Some("invitation"),
        Some(&invitation.token_hash),
        Some(&detail),
    )
    .await?;
    sqlx::query(sq("INSERT INTO audit_log
         (user_id, action, resource_type, resource_id, detail, ip_addr, created_at, scope_key)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)"))
    .bind(Some(user_id))
    .bind("invite.redeem")
    .bind("invitation")
    .bind(&invitation.token_hash)
    .bind(detail)
    .bind(client)
    .bind(now)
    .bind(audit_scope)
    .execute(&mut ***tx)
    .await?;
    Ok(())
}

/// Claim the one bootstrap slot. Concurrent setups cannot both create an
/// administrator.
async fn claim_bootstrap(tx: &mut WriteTransaction) -> Result<bool> {
    let now = sakka_content::dates::now_seconds();
    let claimed = sqlx::query_scalar::<_, i32>(sq("INSERT INTO bootstrap_claim (id, claimed_at)
         VALUES (1, $1)
         ON CONFLICT(id) DO NOTHING
         RETURNING id"))
    .bind(now)
    .fetch_optional(&mut ***tx)
    .await?;
    Ok(claimed.is_some())
}
