//! Session admission: firewall, network policy and proof rows.

use super::*;
use crate::users::Role;

const SECRET: &str = "synthetic-secret";
const CODE: &str = "731284";

fn totp<'a>(first: &'a FirstFactor, user_id: i64, secret: &'a str) -> Proof<'a> {
    Proof::Totp {
        first,
        user_id,
        password_hash: "$2b$hash",
        role: "user",
        secret,
        code: CODE,
    }
}

async fn claims(pool: &Pool, user_id: i64) -> i64 {
    sqlx::query_scalar(crate::sq(
        "SELECT COUNT(*) FROM totp_code_claims WHERE user_id=$1",
    ))
    .bind(user_id)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn recorded_factor(pool: &Pool, session: &AdmittedSession) -> Option<String> {
    sqlx::query_scalar(crate::sq(
        "SELECT second_factor FROM sessions WHERE token=$1",
    ))
    .bind(sha256_hex(session.token()))
    .fetch_one(pool)
    .await
    .unwrap()
}

use sakka_auth::sha256_hex;

// ── Firewall ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn blocked_address_gets_no_session() {
    let pool = test_database().await;
    let uid = user(&pool, "blocked", Role::User).await;
    let rules = Rules::new().await;
    rules.block(WAN).await;
    assert_eq!(
        refused(session_through(&pool, &rules, from(WAN), password(uid, "user")).await),
        Refusal::Blocked
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
}

#[tokio::test]
async fn block_committed_after_the_cache_loaded_still_applies() {
    let pool = test_database().await;
    let uid = user(&pool, "late-block", Role::User).await;
    let rules = Rules::new().await;
    // The cache holds the empty rule set before the block commits.
    rules.gate().verdict(WAN.parse().unwrap()).await.unwrap();
    rules.block(WAN).await;
    assert_eq!(
        refused(session_through(&pool, &rules, from(WAN), password(uid, "user")).await),
        Refusal::Blocked
    );
}

#[tokio::test]
async fn allowlisted_and_direct_local_addresses_pass_the_firewall() {
    let pool = test_database().await;
    let uid = user(&pool, "allowed", Role::User).await;
    let rules = Rules::new().await;
    rules.block("203.0.113.0/24").await;
    rules.allow(WAN).await;
    admitted(session_through(&pool, &rules, from(WAN), password(uid, "user")).await);
    rules.block(LOCAL).await;
    admitted(session_through(&pool, &rules, from(LOCAL), password(uid, "user")).await);
    // A forwarded loopback address behind a remote peer is not exempt.
    let forwarded = Origin::network("198.51.100.7".parse().unwrap(), LOCAL.parse().unwrap());
    assert_eq!(
        refused(session_through(&pool, &rules, forwarded, password(uid, "user")).await),
        Refusal::Blocked
    );
}

#[tokio::test]
async fn unreadable_firewall_refuses_with_an_error() {
    let pool = test_database().await;
    let uid = user(&pool, "fw-down", Role::User).await;
    let rules = Rules::new().await;
    rules.pool.close().await;
    assert!(
        session_through(&pool, &rules, from(WAN), password(uid, "user"))
            .await
            .is_err()
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
}

// ── Password ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn password_session_rechecks_current_network_deny() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    set_policy(
        &pool,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await;
    assert_eq!(
        refused(session(&pool, from(WAN), password(uid, "user")).await),
        Refusal::ZoneDenied
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
}

#[tokio::test]
async fn password_session_uses_current_user_override_and_mfa_rule() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    let mut policy = serde_json::json!({
        "roles": {"user": {"wan": {"allowed": false}}},
        "users": {}
    });
    policy["users"][uid.to_string()] = serde_json::json!({
        "wan": {"allowed": true, "mfa": "required"}
    });
    set_policy(&pool, &policy.to_string()).await;
    assert_eq!(
        refused(session(&pool, from(WAN), password(uid, "user")).await),
        Refusal::MfaRequired
    );
    policy["users"][uid.to_string()]["wan"]["mfa"] = serde_json::json!("optional");
    set_policy(&pool, &policy.to_string()).await;
    let admitted = admitted(session(&pool, from(WAN), password(uid, "user")).await);
    assert_eq!(admitted.user_id(), uid);
    assert_eq!(recorded_factor(&pool, &admitted).await, None);
    assert_eq!(sessions_of(&pool, uid).await, 1);
}

#[tokio::test]
async fn password_session_fails_closed_on_unreadable_policy_and_changed_credentials() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    set_policy(&pool, "{").await;
    assert!(
        session(&pool, from(WAN), password(uid, "user"))
            .await
            .is_err()
    );
    crate::settings::delete(&pool, crate::settings::MAC_CONFIG)
        .await
        .unwrap();
    let stale = Proof::Password {
        user_id: uid,
        password_hash: "old-hash",
        role: "user",
    };
    assert_eq!(
        refused(session(&pool, from(LOCAL), stale).await),
        Refusal::CredentialsChanged
    );
    assert_eq!(
        refused(session(&pool, from(LOCAL), password(uid, "admin")).await),
        Refusal::CredentialsChanged
    );
    crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
        .await
        .unwrap();
    assert!(
        session(&pool, from(LOCAL), password(uid, "user"))
            .await
            .is_err()
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
}

#[tokio::test]
async fn password_session_asks_for_an_enrolled_authenticator_unless_exempt() {
    let pool = test_database().await;
    let uid = user(&pool, "enrolled", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    assert_eq!(
        refused(session(&pool, from(LOCAL), password(uid, "user")).await),
        Refusal::MfaRequired
    );
    set_policy(&pool, r#"{"roles":{"user":{"local":{"mfa":"exempt"}}}}"#).await;
    admitted(session(&pool, from(LOCAL), password(uid, "user")).await);
}

#[tokio::test]
async fn admin_password_session_outside_localhost_needs_a_second_factor() {
    let pool = test_database().await;
    let uid = user(&pool, "admin", Role::Admin).await;
    for ip in [WAN, LAN] {
        assert_eq!(
            refused(session(&pool, from(ip), password(uid, "admin")).await),
            Refusal::MfaRequired,
            "{ip}"
        );
    }
    admitted(session(&pool, from(LOCAL), password(uid, "admin")).await);
}

// ── Setup token ─────────────────────────────────────────────────────────────

#[tokio::test]
async fn verified_setup_token_preserves_remote_bootstrap_but_not_network_deny() {
    let pool = test_database().await;
    let uid = user(&pool, "bootstrap-admin", Role::Admin).await;
    crate::settings::set(&pool, crate::settings::REGISTRATION_OPEN, "false")
        .await
        .unwrap();
    let setup = Proof::SetupToken {
        user_id: uid,
        password_hash: "$2b$hash",
        role: "admin",
    };
    assert_eq!(
        refused(session(&pool, from(WAN), password(uid, "admin")).await),
        Refusal::MfaRequired
    );
    let admitted = admitted(session(&pool, from(WAN), setup).await);
    assert_eq!(admitted.ttl_secs(), SETUP_TOKEN_SESSION_SECS);
    assert_eq!(
        recorded_factor(&pool, &admitted).await.as_deref(),
        Some("setup-token")
    );
    set_policy(&pool, r#"{"roles":{"admin":{"wan":{"mfa":"required"}}}}"#).await;
    assert_eq!(
        refused(session(&pool, from(WAN), setup).await),
        Refusal::MfaRequired,
        "a setup token must not override an explicit MFA policy"
    );
    set_policy(&pool, r#"{"roles":{"admin":{"wan":{"allowed":false}}}}"#).await;
    assert_eq!(
        refused(session(&pool, from(WAN), setup).await),
        Refusal::ZoneDenied
    );
    assert_eq!(sessions_of(&pool, uid).await, 1);
}

// ── TOTP ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn totp_session_rechecks_current_network_deny_before_claim() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    set_policy(
        &pool,
        r#"{"roles":{"user":{"wan":{"allowed":false}}},"users":{}}"#,
    )
    .await;
    assert_eq!(
        refused(session(&pool, from(WAN), totp(&FirstFactor::Password, uid, SECRET)).await),
        Refusal::ZoneDenied
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
    assert_eq!(
        claims(&pool, uid).await,
        0,
        "a denied login must not burn its valid code"
    );
}

#[tokio::test]
async fn totp_session_honors_current_user_override_and_required_mfa() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    let mut policy = serde_json::json!({
        "roles": {"user": {"wan": {"allowed": false}}},
        "users": {}
    });
    policy["users"][uid.to_string()] = serde_json::json!({
        "wan": {"allowed": true, "mfa": "required"}
    });
    set_policy(&pool, &policy.to_string()).await;
    let admitted =
        admitted(session(&pool, from(WAN), totp(&FirstFactor::Password, uid, SECRET)).await);
    assert_eq!(
        recorded_factor(&pool, &admitted).await.as_deref(),
        Some("totp")
    );
}

#[tokio::test]
async fn totp_session_fails_closed_on_invalid_policy_or_missing_lock_row() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    set_policy(&pool, "{").await;
    let first = FirstFactor::Password;
    assert!(
        session(&pool, from(WAN), totp(&first, uid, SECRET))
            .await
            .is_err()
    );
    crate::settings::delete(&pool, crate::settings::MAC_CONFIG)
        .await
        .unwrap();
    crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
        .await
        .unwrap();
    assert!(
        session(&pool, from(LOCAL), totp(&first, uid, SECRET))
            .await
            .is_err()
    );
    assert_eq!(claims(&pool, uid).await, 0);
}

#[tokio::test]
async fn one_totp_code_creates_only_one_session() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    let first = FirstFactor::Password;
    admitted(session(&pool, from(LOCAL), totp(&first, uid, SECRET)).await);
    assert_eq!(
        refused(session(&pool, from(LOCAL), totp(&first, uid, SECRET)).await),
        Refusal::CodeReplayed
    );
    assert_eq!(sessions_of(&pool, uid).await, 1);
    let stored: String = sqlx::query_scalar(crate::sq(
        "SELECT code_hash FROM totp_code_claims WHERE user_id = $1",
    ))
    .bind(uid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_ne!(stored, CODE, "raw TOTP codes must not be stored");
}

#[tokio::test]
async fn changed_totp_secret_cannot_create_a_session() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, "replacement-secret")
        .await
        .unwrap();
    assert_eq!(
        refused(
            session(
                &pool,
                from(LOCAL),
                totp(&FirstFactor::Password, uid, "old-secret")
            )
            .await
        ),
        Refusal::CredentialsChanged
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
}

#[tokio::test]
async fn failed_session_insert_rolls_back_totp_claim() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    let first = FirstFactor::Password;
    #[cfg(feature = "sqlite")]
    let (fail, restore) = (
        "CREATE TRIGGER refuse_sessions BEFORE INSERT ON sessions
         BEGIN SELECT RAISE(ABORT, 'synthetic insert failure'); END",
        "DROP TRIGGER refuse_sessions",
    );
    #[cfg(feature = "postgres")]
    let (fail, restore) = (
        "ALTER TABLE sessions ADD CONSTRAINT refuse_sessions CHECK (false) NOT VALID",
        "ALTER TABLE sessions DROP CONSTRAINT refuse_sessions",
    );
    sqlx::query(fail).execute(&pool).await.unwrap();
    assert!(
        session(&pool, from(LOCAL), totp(&first, uid, SECRET))
            .await
            .is_err()
    );
    sqlx::query(restore).execute(&pool).await.unwrap();
    assert_eq!(claims(&pool, uid).await, 0);
    admitted(session(&pool, from(LOCAL), totp(&first, uid, SECRET)).await);
}

#[tokio::test]
async fn concurrent_totp_claims_admit_exactly_one() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    let first = FirstFactor::Password;
    let (a, b) = tokio::join!(
        session(&pool, from(LOCAL), totp(&first, uid, SECRET)),
        session(&pool, from(LOCAL), totp(&first, uid, SECRET)),
    );
    let outcomes = [a.unwrap(), b.unwrap()];
    assert_eq!(
        outcomes
            .iter()
            .filter(|outcome| matches!(outcome, Admission::Session(_)))
            .count(),
        1
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| matches!(outcome, Admission::Refused(Refusal::CodeReplayed)))
    );
}

#[tokio::test]
async fn totp_step_rechecks_its_passkey_or_oidc_first_factor() {
    let pool = test_database().await;
    let uid = user(&pool, "testuser", Role::User).await;
    crate::totp::set_secret(&pool, uid, SECRET).await.unwrap();
    let passkey = FirstFactor::Passkey {
        credential_id_hex: "aabbccdd".into(),
    };
    let oidc = FirstFactor::Oidc {
        provider: "test".into(),
        subject: "subject-1".into(),
    };
    for first in [&passkey, &oidc] {
        assert_eq!(
            refused(session(&pool, from(LOCAL), totp(first, uid, SECRET)).await),
            Refusal::FactorRemoved,
            "{first:?}"
        );
    }
    assert_eq!(claims(&pool, uid).await, 0);
    crate::oidc::link(&pool, uid, "test", "subject-1")
        .await
        .unwrap();
    admitted(session(&pool, from(LOCAL), totp(&oidc, uid, SECRET)).await);
}

// ── Passkey ─────────────────────────────────────────────────────────────────

async fn passkey_fixture() -> (Pool, i64, String) {
    let pool = test_database().await;
    let user_id = crate::users::create(
        &pool,
        "passkey-admission-user",
        "observed-hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    let credential_id = "aabbccdd".to_string();
    crate::passkeys::insert(&pool, user_id, "{}", "Synthetic key", &credential_id)
        .await
        .unwrap();
    (pool, user_id, credential_id)
}

fn passkey<'a>(user_id: i64, password_hash: &'a str, credential_id_hex: &'a str) -> Proof<'a> {
    Proof::Passkey {
        user_id,
        password_hash,
        role: "user",
        credential_id_hex,
    }
}

#[tokio::test]
async fn committed_wan_deny_prevents_verified_passkey_session() {
    let (pool, user_id, credential_id) = passkey_fixture().await;
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#).await;
    assert_eq!(
        refused(
            session(
                &pool,
                from(WAN),
                passkey(user_id, "observed-hash", &credential_id)
            )
            .await
        ),
        Refusal::ZoneDenied
    );
    assert_eq!(sessions_of(&pool, user_id).await, 0);
}

#[tokio::test]
async fn deleted_verified_passkey_cannot_create_session() {
    let (pool, user_id, credential_id) = passkey_fixture().await;
    let row_id = crate::passkeys::find_row_id_by_cred_id(&pool, user_id, &[0xaa, 0xbb, 0xcc, 0xdd])
        .await
        .unwrap()
        .unwrap();
    assert!(
        crate::passkeys::delete(&pool, row_id, user_id)
            .await
            .unwrap()
    );
    assert_eq!(
        refused(
            session(
                &pool,
                from(LOCAL),
                passkey(user_id, "observed-hash", &credential_id)
            )
            .await
        ),
        Refusal::FactorRemoved
    );
    assert_eq!(sessions_of(&pool, user_id).await, 0);
}

#[tokio::test]
async fn user_override_and_new_mfa_rule_are_checked_before_passkey_session() {
    let (pool, user_id, credential_id) = passkey_fixture().await;
    let mut policy = serde_json::json!({
        "roles": {"user": {"wan": {"allowed": false}}},
        "users": {}
    });
    policy["users"][user_id.to_string()] =
        serde_json::json!({"wan": {"allowed": true, "mfa": "required"}});
    set_policy(&pool, &policy.to_string()).await;
    let proof = passkey(user_id, "observed-hash", &credential_id);
    assert_eq!(
        refused(session(&pool, from(WAN), proof).await),
        Refusal::MfaRequired
    );
    policy["users"][user_id.to_string()]["wan"]["mfa"] = serde_json::json!("optional");
    set_policy(&pool, &policy.to_string()).await;
    admitted(session(&pool, from(WAN), proof).await);
    assert_eq!(sessions_of(&pool, user_id).await, 1);
}

#[tokio::test]
async fn changed_account_and_foreign_passkey_are_rejected() {
    let (pool, user_id, credential_id) = passkey_fixture().await;
    assert_eq!(
        refused(
            session(
                &pool,
                from(LOCAL),
                passkey(user_id, "old-hash", &credential_id)
            )
            .await
        ),
        Refusal::CredentialsChanged
    );
    let other_id = crate::users::create(
        &pool,
        "other-passkey-user",
        "observed-hash",
        crate::users::Role::User,
    )
    .await
    .unwrap();
    assert_eq!(
        refused(
            session(
                &pool,
                from(LOCAL),
                passkey(other_id, "observed-hash", &credential_id)
            )
            .await
        ),
        Refusal::FactorRemoved
    );
    assert_eq!(sessions_of(&pool, user_id).await, 0);
    assert_eq!(sessions_of(&pool, other_id).await, 0);
}

#[tokio::test]
async fn unreadable_policy_and_missing_lock_row_fail_closed_for_passkeys() {
    let (pool, user_id, credential_id) = passkey_fixture().await;
    set_policy(&pool, "{").await;
    let proof = passkey(user_id, "observed-hash", &credential_id);
    assert!(session(&pool, from(WAN), proof).await.is_err());
    crate::settings::delete(&pool, crate::settings::MAC_CONFIG)
        .await
        .unwrap();
    crate::settings::delete(&pool, crate::settings::REGISTRATION_OPEN)
        .await
        .unwrap();
    assert!(session(&pool, from(LOCAL), proof).await.is_err());
    assert_eq!(sessions_of(&pool, user_id).await, 0);
}

// ── OIDC ────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn oidc_session_needs_the_current_link_and_zone() {
    let pool = test_database().await;
    let uid = user(&pool, "oidc-user", Role::User).await;
    let proof = Proof::Oidc {
        user_id: uid,
        provider: "test",
        subject: "subject-1",
    };
    assert_eq!(
        refused(session(&pool, from(WAN), proof).await),
        Refusal::FactorRemoved
    );
    crate::oidc::link(&pool, uid, "test", "subject-1")
        .await
        .unwrap();
    set_policy(&pool, r#"{"roles":{"user":{"wan":{"allowed":false}}}}"#).await;
    assert_eq!(
        refused(session(&pool, from(WAN), proof).await),
        Refusal::ZoneDenied
    );
    admitted(session(&pool, from(LAN), proof).await);
    assert_eq!(sessions_of(&pool, uid).await, 1);
}

#[tokio::test]
async fn check_runs_every_test_and_creates_nothing() {
    let pool = test_database().await;
    let uid = user(&pool, "checked", Role::User).await;
    let rules = Rules::new().await;
    let grant = Grant::Session {
        proof: password(uid, "user"),
        ttl_secs: 3600,
        access_revision: access_revision(&pool).await.unwrap(),
    };
    assert_eq!(
        check(&pool, rules.gate(), from(WAN), grant).await.unwrap(),
        None
    );
    assert_eq!(sessions_of(&pool, uid).await, 0);
    rules.block(WAN).await;
    assert_eq!(
        check(&pool, rules.gate(), from(WAN), grant).await.unwrap(),
        Some(Refusal::Blocked)
    );
}

#[tokio::test]
async fn account_access_session_admission_orders_before_or_after_disable() {
    use crate::{
        grant_authority::GrantActor,
        users::{AccessUpdate, set_disabled_authorized},
    };
    use std::time::Duration;

    let tmp = tempfile::tempdir().unwrap();
    let pool = crate::test_support::concurrent_pool(tmp.path()).await;
    let rules = Rules::new().await;
    let id = user(&pool, "held-session-owner", crate::users::Role::User).await;
    let origin = from(LOCAL);
    let starting_revision = access_revision(&pool).await.unwrap();
    assert_eq!(starting_revision, 0);
    let fixture_timestamp = crate::users::find_by_id(&pool, id)
        .await
        .unwrap()
        .unwrap()
        .updated_at;
    let grant = |access_revision| Grant::Session {
        proof: password(id, "user"),
        ttl_secs: 3600,
        access_revision,
    };

    let Cleared {
        mut tx,
        grant: cleared,
    } = clear(&pool, rules.gate(), origin, grant(starting_revision))
        .await
        .unwrap()
        .unwrap();
    let ClearedGrant::Session(cleared_session) = cleared else {
        panic!("session grant cleared as a different type");
    };
    let (started, waiting) = tokio::sync::oneshot::channel();
    let mut disable = tokio::spawn({
        let pool = pool.clone();
        async move {
            started.send(()).unwrap();
            set_disabled_authorized(&pool, id, true, GrantActor::GlobalToken).await
        }
    });
    waiting.await.unwrap();
    let early = tokio::time::timeout(Duration::from_millis(200), &mut disable).await;
    let session = cleared_session.insert(&mut tx).await.unwrap();
    tx.commit().await.unwrap();
    assert!(
        early.is_err(),
        "disable passed the user row held by session admission"
    );
    assert_eq!(
        tokio::time::timeout(crate::test_support::HANG_LIMIT, disable)
            .await
            .unwrap()
            .unwrap()
            .unwrap(),
        AccessUpdate::Applied
    );
    assert!(
        current(&pool, Presented::Session(session.token()))
            .await
            .unwrap()
            .is_none()
    );
    let disabled_revision = access_revision(&pool).await.unwrap();
    assert_eq!(disabled_revision, starting_revision + 1);
    assert_eq!(
        refused(admit(&pool, rules.gate(), origin, grant(disabled_revision)).await),
        Refusal::CredentialsChanged
    );
    assert_eq!(
        set_disabled_authorized(&pool, id, false, GrantActor::GlobalToken)
            .await
            .unwrap(),
        AccessUpdate::Applied
    );
    // Give the starting and ending account states the same wall clock time
    // without depending on the machine finishing both writes in one second.
    sqlx::query(crate::sq("UPDATE users SET updated_at=$1 WHERE id=$2"))
        .bind(fixture_timestamp)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
    let enabled_revision = access_revision(&pool).await.unwrap();
    assert_eq!(enabled_revision, disabled_revision + 1);
    for stale in [starting_revision, disabled_revision] {
        assert_eq!(
            refused(admit(&pool, rules.gate(), origin, grant(stale)).await),
            Refusal::CredentialsChanged
        );
    }
    admitted(admit(&pool, rules.gate(), origin, grant(enabled_revision)).await);
    crate::test_support::cleanup(pool).await;
}

/// `ProofKind::ALL` lists every kind: the exhaustive match below gives each
/// kind its position, so a kind missing from `ALL` leaves a gap.
#[test]
fn proof_kind_all_lists_every_kind() {
    fn position(kind: ProofKind) -> usize {
        match kind {
            ProofKind::Password => 0,
            ProofKind::Passkey => 1,
            ProofKind::Oidc => 2,
            ProofKind::Totp => 3,
            ProofKind::SetupToken => 4,
        }
    }
    let positions: Vec<usize> = ProofKind::ALL.into_iter().map(position).collect();
    assert_eq!(positions, (0..=4).collect::<Vec<_>>());
    let first = FirstFactor::Password;
    let proofs = [
        password(1, "user"),
        Proof::Passkey {
            user_id: 1,
            password_hash: "",
            role: "user",
            credential_id_hex: "",
        },
        Proof::Oidc {
            user_id: 1,
            provider: "",
            subject: "",
        },
        Proof::Totp {
            first: &first,
            user_id: 1,
            password_hash: "",
            role: "user",
            secret: "",
            code: "",
        },
        Proof::SetupToken {
            user_id: 1,
            password_hash: "",
            role: "user",
        },
    ];
    let kinds: Vec<ProofKind> = proofs.iter().map(Proof::kind).collect();
    assert_eq!(kinds, ProofKind::ALL);
}
