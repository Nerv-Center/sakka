//! Account admission: setup, open registration, OIDC provisioning,
//! invitations and the local operator.

use super::*;
use crate::invitations::{CreateParams, Issuer};
use crate::users::Role;

async fn account(pool: &Pool, origin: Origin, new_account: NewAccount<'_>) -> Result<Admission> {
    let rules = Rules::new().await;
    admit(pool, rules.gate(), origin, Grant::Account(new_account)).await
}

#[track_caller]
fn created(admission: Result<Admission>) -> AdmittedAccount {
    match admission.unwrap() {
        Admission::Account(account) => account,
        other => panic!("expected an account, got {other:?}"),
    }
}

fn open(username: &str) -> NewAccount<'_> {
    NewAccount::OpenRegistration {
        username,
        password_hash: "$2b$hash",
    }
}

fn provision<'a>(username: &'a str, subject: &'a str) -> NewAccount<'a> {
    NewAccount::OidcProvision {
        username,
        provider: "test",
        subject,
    }
}

async fn registration(pool: &Pool, open: bool) {
    crate::settings::set(
        pool,
        crate::settings::REGISTRATION_OPEN,
        if open { "true" } else { "false" },
    )
    .await
    .unwrap();
}

async fn exists(pool: &Pool, username: &str) -> bool {
    crate::users::find_by_username(pool, username)
        .await
        .unwrap()
        .is_some()
}

// --- bootstrap ---

#[tokio::test]
async fn first_admin_claim_creates_exactly_one_administrator() {
    let pool = test_database().await;
    let bootstrap = |username| NewAccount::Bootstrap {
        username,
        password_hash: "$2b$hash",
    };
    let first = created(account(&pool, from(WAN), bootstrap("first-admin")).await);
    assert_eq!(first.role(), Role::Admin);
    assert_eq!(
        refused(account(&pool, from(WAN), bootstrap("second-admin")).await),
        Refusal::SetupClaimed
    );
    assert_eq!(crate::users::count(&pool).await.unwrap(), 1);
}

#[tokio::test]
async fn first_admin_setup_is_refused_from_a_blocked_address() {
    let pool = test_database().await;
    let rules = Rules::new().await;
    rules.block(WAN).await;
    let admission = admit(
        &pool,
        rules.gate(),
        from(WAN),
        Grant::Account(NewAccount::Bootstrap {
            username: "blocked-admin",
            password_hash: "$2b$hash",
        }),
    )
    .await;
    assert_eq!(refused(admission), Refusal::Blocked);
    assert_eq!(crate::users::count(&pool).await.unwrap(), 0);
    // The refused setup left the bootstrap slot free.
    let admin = created(
        admit(
            &pool,
            rules.gate(),
            from(LOCAL),
            Grant::Account(NewAccount::Bootstrap {
                username: "local-admin",
                password_hash: "$2b$hash",
            }),
        )
        .await,
    );
    assert_eq!(admin.role(), Role::Admin);
}

// --- open registration ---

#[tokio::test]
async fn closed_registration_cannot_insert_a_user() {
    let pool = test_database().await;
    registration(&pool, false).await;
    assert_eq!(
        refused(account(&pool, from(LOCAL), open("blocked-signup")).await),
        Refusal::RegistrationClosed
    );
    assert!(!exists(&pool, "blocked-signup").await);
    registration(&pool, true).await;
    let user = created(account(&pool, from(LOCAL), open("accepted-signup")).await);
    assert_eq!(user.role(), Role::User);
    let row = crate::users::find_by_id(&pool, user.user_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.role, "user");
}

#[tokio::test]
async fn open_registration_rechecks_network_policy_before_insert() {
    let pool = test_database().await;
    registration(&pool, true).await;
    set_policy(
        &pool,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await;
    assert_eq!(
        refused(account(&pool, from(WAN), open("wan-denied")).await),
        Refusal::ZoneDenied
    );
    assert!(!exists(&pool, "wan-denied").await);
}

#[tokio::test]
async fn open_registration_rejects_required_mfa_and_malformed_policy() {
    let pool = test_database().await;
    registration(&pool, true).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#).await;
    assert_eq!(
        refused(account(&pool, from(WAN), open("needs-mfa")).await),
        Refusal::MfaRequired
    );
    set_policy(&pool, "{").await;
    assert!(
        account(&pool, from(WAN), open("invalid-policy"))
            .await
            .is_err()
    );
    for username in ["needs-mfa", "invalid-policy"] {
        assert!(!exists(&pool, username).await);
    }
}

#[tokio::test]
async fn open_registration_is_refused_from_a_blocked_address() {
    let pool = test_database().await;
    registration(&pool, true).await;
    let rules = Rules::new().await;
    rules.block(WAN).await;
    let admission = admit(
        &pool,
        rules.gate(),
        from(WAN),
        Grant::Account(open("blocked-address")),
    )
    .await;
    assert_eq!(refused(admission), Refusal::Blocked);
    assert!(!exists(&pool, "blocked-address").await);
}

// --- OIDC provisioning ---

#[tokio::test]
async fn new_oidc_identity_obeys_closed_registration_atomically() {
    let pool = test_database().await;
    crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
        .await
        .unwrap();
    // Without the policy row there is no lock to order the admission by.
    assert!(
        account(
            &pool,
            from(LOCAL),
            provision("missing-policy-oidc", "missing-sub")
        )
        .await
        .is_err()
    );
    assert!(!exists(&pool, "missing-policy-oidc").await);

    registration(&pool, false).await;
    assert_eq!(
        refused(account(&pool, from(LOCAL), provision("closed-oidc", "closed-sub")).await),
        Refusal::RegistrationClosed
    );
    assert!(!exists(&pool, "closed-oidc").await);
    assert_eq!(
        crate::oidc::find_by_subject(&pool, "test", "closed-sub")
            .await
            .unwrap(),
        None
    );

    registration(&pool, true).await;
    let user = created(account(&pool, from(LOCAL), provision("open-oidc", "open-sub")).await);
    assert_eq!(
        crate::oidc::find_by_subject(&pool, "test", "open-sub")
            .await
            .unwrap(),
        Some(user.user_id())
    );

    // A second account for the same identity fails on the link and leaves
    // no account behind.
    assert!(
        account(&pool, from(LOCAL), provision("orphan-oidc", "open-sub"))
            .await
            .is_err()
    );
    assert!(!exists(&pool, "orphan-oidc").await);
}

#[tokio::test]
async fn oidc_enrollment_waits_for_registration_close() {
    let pool = test_database().await;
    registration(&pool, true).await;
    let mut close = crate::begin_write(&pool).await.unwrap();
    sqlx::query(crate::sq(
        "UPDATE settings SET value='false' WHERE key='registration_open'",
    ))
    .execute(&mut **close)
    .await
    .unwrap();
    let other_pool = pool.clone();
    let mut enrolling = tokio::spawn(async move {
        account(&other_pool, from(LOCAL), provision("late-oidc", "late-sub")).await
    });
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(150), &mut enrolling)
            .await
            .is_err(),
        "enrollment passed a registration close before it committed"
    );
    close.commit().await.unwrap();
    assert_eq!(
        refused(enrolling.await.unwrap()),
        Refusal::RegistrationClosed
    );
    assert!(!exists(&pool, "late-oidc").await);
}

#[tokio::test]
async fn oidc_enrollment_rechecks_network_policy_before_insert() {
    let pool = test_database().await;
    registration(&pool, true).await;
    set_policy(
        &pool,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await;
    assert_eq!(
        refused(account(&pool, from(WAN), provision("late-mac-oidc", "late-mac-sub")).await),
        Refusal::ZoneDenied,
        "a callback that passed an earlier allow must obey the current deny"
    );
    assert!(!exists(&pool, "late-mac-oidc").await);
    assert_eq!(
        crate::oidc::find_by_subject(&pool, "test", "late-mac-sub")
            .await
            .unwrap(),
        None
    );
}

#[tokio::test]
async fn oidc_enrollment_rejects_required_mfa_and_malformed_policy() {
    let pool = test_database().await;
    registration(&pool, true).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#).await;
    assert_eq!(
        refused(account(&pool, from(WAN), provision("mfa-oidc", "mfa-sub")).await),
        Refusal::MfaRequired
    );
    set_policy(&pool, "{").await;
    assert!(
        account(
            &pool,
            from(WAN),
            provision("malformed-oidc", "malformed-sub")
        )
        .await
        .is_err()
    );
    for (username, subject) in [("mfa-oidc", "mfa-sub"), ("malformed-oidc", "malformed-sub")] {
        assert!(!exists(&pool, username).await);
        assert_eq!(
            crate::oidc::find_by_subject(&pool, "test", subject)
                .await
                .unwrap(),
            None
        );
    }
}

// --- invitations ---

struct Invite<'a> {
    token: &'a str,
    role: &'a str,
    invited_by: Option<i64>,
    issuer: Issuer,
    scope_type: &'a str,
    scope_value: Option<&'a str>,
}

impl<'a> Invite<'a> {
    fn global(token: &'a str, role: &'a str) -> Self {
        Self {
            token,
            role,
            invited_by: None,
            issuer: Issuer::GlobalToken,
            scope_type: "site",
            scope_value: None,
        }
    }

    fn by(token: &'a str, role: &'a str, inviter: i64) -> Self {
        Self {
            invited_by: Some(inviter),
            issuer: Issuer::User,
            ..Self::global(token, role)
        }
    }

    async fn create(self, pool: &Pool) {
        crate::invitations::create(
            pool,
            &CreateParams {
                token_hash: self.token,
                email: None,
                role: self.role,
                invited_by: self.invited_by,
                issuer: self.issuer,
                ttl_secs: 3600,
                identity_type: None,
                identity_value: None,
                scope_type: self.scope_type,
                scope_value: self.scope_value,
                max_uses: 1,
                theme: None,
                message: None,
            },
        )
        .await
        .unwrap();
    }
}

fn redeem<'a>(token: &'a str, role: &'a str, username: &'a str) -> NewAccount<'a> {
    NewAccount::Invitation {
        token_hash: token,
        expected_role: role,
        username,
        password_hash: "$2b$hash",
    }
}

async fn use_count(pool: &Pool, token: &str) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT use_count FROM invitations WHERE token_hash=$1",
    ))
    .bind(token)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn account_access_disabled_issuers_cannot_authorize_invitation_redemption() {
    use crate::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };

    let pool = test_database().await;
    user(&pool, "standing-admin", Role::Admin).await;
    let site_issuer = user(&pool, "site-issuer", Role::Admin).await;
    let space_issuer = user(&pool, "space-issuer", Role::User).await;
    sqlx::query("INSERT INTO spaces (slug, name, visibility) VALUES ('access-club', 'Access Club', 'private')")
        .execute(&pool).await.unwrap();
    crate::permissions::set(&pool, space_issuer, "access-club", "space-admin")
        .await
        .unwrap();
    Invite::by("site-invite", "user", site_issuer)
        .create(&pool)
        .await;
    Invite {
        scope_type: "space",
        scope_value: Some("access-club"),
        ..Invite::by("space-invite", "author", space_issuer)
    }
    .create(&pool)
    .await;
    Invite::global("unrelated-invite", "user")
        .create(&pool)
        .await;

    for (issuer, token, role, username) in [
        (site_issuer, "site-invite", "user", "new-site-user"),
        (space_issuer, "space-invite", "author", "new-space-user"),
    ] {
        assert_eq!(
            set_disabled_authorized(&pool, issuer, true, GrantActor::GlobalToken)
                .await
                .unwrap(),
            AccessUpdate::Applied
        );
        assert_eq!(
            refused(account(&pool, from(LOCAL), redeem(token, role, username)).await),
            Refusal::InviterRevoked
        );
        assert_unclaimed(&pool, token, username).await;
        assert_eq!(
            set_disabled_authorized(&pool, issuer, false, GrantActor::GlobalToken)
                .await
                .unwrap(),
            AccessUpdate::Applied
        );
        created(account(&pool, from(LOCAL), redeem(token, role, username)).await);
    }
    created(
        account(
            &pool,
            from(LOCAL),
            redeem("unrelated-invite", "user", "other-user"),
        )
        .await,
    );
}

async fn assert_unclaimed(pool: &Pool, token: &str, username: &str) {
    assert_eq!(use_count(pool, token).await, 0);
    assert!(!exists(pool, username).await);
}

#[tokio::test]
async fn denied_zone_does_not_claim_invitation_or_create_account() {
    let pool = test_database().await;
    Invite::global("denied-invite", "user").create(&pool).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#).await;
    assert_eq!(
        refused(
            account(
                &pool,
                from(WAN),
                redeem("denied-invite", "user", "denied-user")
            )
            .await
        ),
        Refusal::ZoneDenied
    );
    assert_unclaimed(&pool, "denied-invite", "denied-user").await;
}

#[tokio::test]
async fn required_mfa_does_not_claim_invitation_or_create_account() {
    let pool = test_database().await;
    Invite::global("mfa-invite", "user").create(&pool).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"mfa":"required"}}}}"#).await;
    assert_eq!(
        refused(account(&pool, from(WAN), redeem("mfa-invite", "user", "mfa-user")).await),
        Refusal::MfaRequired
    );
    assert_unclaimed(&pool, "mfa-invite", "mfa-user").await;
}

#[tokio::test]
async fn administrator_invitation_uses_nonlocal_mfa_floor() {
    let pool = test_database().await;
    Invite::global("admin-floor-invite", "admin")
        .create(&pool)
        .await;
    assert_eq!(
        refused(
            account(
                &pool,
                from(WAN),
                redeem("admin-floor-invite", "admin", "floor-admin")
            )
            .await
        ),
        Refusal::MfaRequired
    );
    assert_unclaimed(&pool, "admin-floor-invite", "floor-admin").await;
}

#[tokio::test]
async fn malformed_policy_and_missing_lock_row_fail_closed() {
    let pool = test_database().await;
    Invite::global("broken-policy-invite", "user")
        .create(&pool)
        .await;
    set_policy(&pool, "{").await;
    assert!(
        account(
            &pool,
            from(WAN),
            redeem("broken-policy-invite", "user", "broken-policy-user")
        )
        .await
        .is_err()
    );
    assert_unclaimed(&pool, "broken-policy-invite", "broken-policy-user").await;
    set_policy(&pool, "{}").await;
    sqlx::query(crate::sq("DELETE FROM settings WHERE key=$1"))
        .bind(crate::settings::REGISTRATION_OPEN)
        .execute(&pool)
        .await
        .unwrap();
    assert!(
        account(
            &pool,
            from(WAN),
            redeem("broken-policy-invite", "user", "missing-lock-user")
        )
        .await
        .is_err()
    );
    assert_unclaimed(&pool, "broken-policy-invite", "missing-lock-user").await;
}

#[tokio::test]
async fn allowed_local_invitation_creates_user_once() {
    let pool = test_database().await;
    Invite::global("allowed-invite", "user").create(&pool).await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#).await;
    let user = created(
        account(
            &pool,
            from(LOCAL),
            redeem("allowed-invite", "user", "allowed-user"),
        )
        .await,
    );
    assert_eq!(user.invitation().unwrap().use_count, 1);
    assert!(exists(&pool, "allowed-user").await);
    assert_eq!(
        refused(
            account(
                &pool,
                from(LOCAL),
                redeem("allowed-invite", "user", "second-user")
            )
            .await
        ),
        Refusal::InvitationInvalid
    );
}

#[tokio::test]
async fn invitation_with_a_changed_role_is_invalid() {
    let pool = test_database().await;
    Invite::global("role-invite", "admin").create(&pool).await;
    assert_eq!(
        refused(
            account(
                &pool,
                from(LOCAL),
                redeem("role-invite", "user", "role-user")
            )
            .await
        ),
        Refusal::InvitationInvalid
    );
    assert_unclaimed(&pool, "role-invite", "role-user").await;
}

#[tokio::test]
async fn invitation_from_a_demoted_admin_is_refused() {
    let pool = test_database().await;
    // A second admin, so the inviter is not the last one.
    user(&pool, "remaining-admin", Role::Admin).await;
    let inviter = user(&pool, "demoted-inviter", Role::Admin).await;
    Invite::by("demoted-invite", "admin", inviter)
        .create(&pool)
        .await;
    assert!(
        crate::users::update_role(&pool, inviter, Role::User)
            .await
            .unwrap()
    );
    assert_eq!(
        refused(
            account(
                &pool,
                from(LOCAL),
                redeem("demoted-invite", "admin", "invited-admin")
            )
            .await
        ),
        Refusal::InviterRevoked
    );
    assert_unclaimed(&pool, "demoted-invite", "invited-admin").await;
}

#[tokio::test]
async fn user_invitation_without_an_inviter_is_refused() {
    let pool = test_database().await;
    let inviter = user(&pool, "deleted-inviter", Role::Admin).await;
    Invite::by("orphan-invite", "user", inviter)
        .create(&pool)
        .await;
    crate::users::delete(&pool, inviter).await.unwrap();
    assert_eq!(
        refused(
            account(
                &pool,
                from(LOCAL),
                redeem("orphan-invite", "user", "orphan-user")
            )
            .await
        ),
        Refusal::InviterRevoked
    );
    assert_unclaimed(&pool, "orphan-invite", "orphan-user").await;
}

#[tokio::test]
async fn space_invitation_needs_the_inviter_to_stay_space_admin() {
    let pool = test_database().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces (slug, name, visibility) VALUES ('club', 'Club', 'private')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let inviter = user(&pool, "space-inviter", Role::User).await;
    crate::permissions::set(&pool, inviter, "club", "space-admin")
        .await
        .unwrap();
    for token in ["kept-invite", "lost-invite"] {
        Invite {
            scope_type: "space",
            scope_value: Some("club"),
            ..Invite::by(token, "author", inviter)
        }
        .create(&pool)
        .await;
    }
    let kept = created(
        account(
            &pool,
            from(LOCAL),
            redeem("kept-invite", "author", "kept-member"),
        )
        .await,
    );
    assert_eq!(
        crate::permissions::get(&pool, kept.user_id(), "club")
            .await
            .unwrap()
            .map(|grant| grant.role)
            .as_deref(),
        Some("author")
    );

    crate::permissions::delete(&pool, inviter, "club")
        .await
        .unwrap();
    assert_eq!(
        refused(
            account(
                &pool,
                from(LOCAL),
                redeem("lost-invite", "author", "lost-member")
            )
            .await
        ),
        Refusal::InviterRevoked
    );
    assert_unclaimed(&pool, "lost-invite", "lost-member").await;
}

#[tokio::test]
async fn invitation_redemption_is_refused_from_a_blocked_address() {
    let pool = test_database().await;
    Invite::global("blocked-invite", "user").create(&pool).await;
    let rules = Rules::new().await;
    rules.block(WAN).await;
    let admission = admit(
        &pool,
        rules.gate(),
        from(WAN),
        Grant::Account(redeem("blocked-invite", "user", "blocked-member")),
    )
    .await;
    assert_eq!(refused(admission), Refusal::Blocked);
    assert_unclaimed(&pool, "blocked-invite", "blocked-member").await;
}

// --- local operator ---

#[tokio::test]
async fn local_operator_creates_the_requested_role() {
    let pool = test_database().await;
    let admin = created(
        account(
            &pool,
            Origin::local_process(),
            NewAccount::LocalOperator {
                username: "cli-admin",
                password_hash: "$2b$hash",
                role: Role::Admin,
            },
        )
        .await,
    );
    assert_eq!(admin.role(), Role::Admin);
    let row = crate::users::find_by_id(&pool, admin.user_id())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.role, "admin");
}
