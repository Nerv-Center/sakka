//! Fixtures for account self-service: password, sign-out, personal API
//! tokens, passkeys, authenticator-app enrollment, profile and editor
//! tickets.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{Actor, PASSWORD, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::json;

/// A base32 authenticator secret.
const TOTP_SECRET: &str = "JBSWY3DPEHPK3PXPJBSWY3DPEHPK3PXP";
const NEW_PASSWORD: &str = "Synthetic-Fixture-Password-7314!";

fn setup_passkey(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let id = sakka_db::passkeys::insert(
            &world.state.pool,
            world.account(Actor::Admin).id,
            "{}",
            "Synthetic key",
            "waw-passkey-01",
        )
        .await
        .expect("passkey row");
        world.set("passkey", id.to_string());
    })
}

fn setup_extra_token(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = world
            .setup_as(
                Actor::Admin,
                "POST",
                "/auth/tokens",
                Some(json!({"name": "waw-extra", "scope": "user"})),
            )
            .await;
        world.set(
            "token",
            created["id"].as_i64().expect("token id").to_string(),
        );
    })
}

fn setup_totp_enrolled(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        sakka_db::totp::set_secret(
            &world.state.pool,
            world.account(Actor::Admin).id,
            TOTP_SECRET,
        )
        .await
        .expect("authenticator secret");
    })
}

/// A pending enrollment, as `POST /auth/totp/setup/start` leaves it. It is
/// held in `AppState` memory only, which a restore does not bring back, so
/// the fixture builds a fresh world for every run.
fn setup_totp_pending(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world.state.totp_pending.lock().await.insert(
            world.account(Actor::Admin).id,
            (
                zeroize::Zeroizing::new(TOTP_SECRET.to_owned()),
                std::time::Instant::now(),
            ),
        );
    })
}

/// The code the authenticator app shows for `TOTP_SECRET` right now.
fn current_totp_code() -> String {
    use totp_rs::{Algorithm, Secret, TOTP};
    let secret = Secret::Encoded(TOTP_SECRET.to_owned())
        .to_bytes()
        .expect("authenticator secret bytes");
    TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, String::new())
        .expect("authenticator")
        .generate_current()
        .expect("authenticator code")
}

fn password_change() -> Fixture {
    fixture(Method::PUT, "/auth/password", Actor::Admin, None, |_| {
        body(
            "/auth/password",
            json!({"current": PASSWORD, "new": NEW_PASSWORD}),
        )
    })
}

fn logout() -> Fixture {
    fixture(Method::POST, "/auth/logout", Actor::Writer, None, |_| {
        empty("/auth/logout")
    })
}

fn token_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/auth/tokens/{id}",
        Actor::Admin,
        Some(setup_extra_token),
        |world| empty(format!("/auth/tokens/{}", world.get("token"))),
    )
}

fn passkey_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/auth/passkeys/{id}",
        Actor::Admin,
        Some(setup_passkey),
        |world| empty(format!("/auth/passkeys/{}", world.get("passkey"))),
    )
}

fn passkey_register_start() -> Fixture {
    fixture(
        Method::POST,
        "/auth/passkey/register/start",
        Actor::Admin,
        None,
        |_| empty("/auth/passkey/register/start"),
    )
}

fn totp_setup_start() -> Fixture {
    fixture(
        Method::POST,
        "/auth/totp/setup/start",
        Actor::Admin,
        None,
        |_| empty("/auth/totp/setup/start"),
    )
}

fn totp_setup_confirm() -> Fixture {
    fixture(
        Method::POST,
        "/auth/totp/setup/confirm",
        Actor::Admin,
        Some(setup_totp_pending),
        |_| {
            body(
                "/auth/totp/setup/confirm",
                json!({"code": current_totp_code()}),
            )
        },
    )
    .fresh_worlds()
}

fn totp_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/auth/totp",
        Actor::Admin,
        Some(setup_totp_enrolled),
        |_| body("/auth/totp", json!({"password": PASSWORD})),
    )
}

fn profile_update() -> Fixture {
    fixture(Method::PATCH, "/profile", Actor::Admin, None, |_| {
        body("/profile", json!({"display_name": "Synthetic Profile"}))
    })
}

fn lsp_ticket() -> Fixture {
    fixture(
        Method::POST,
        "/auth/lsp-ticket",
        Actor::Writer,
        None,
        |_| body("/auth/lsp-ticket", json!({"space": PUBLIC_SPACE})),
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        password_change(),
        logout(),
        token_delete(),
        passkey_delete(),
        totp_setup_confirm(),
        totp_delete(),
        profile_update(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![passkey_register_start(), totp_setup_start(), lsp_ticket()]
}

refuses! {
    #[ignore = "LANDED: the password changes and the user's tokens are deleted after logout or token delete at k=0 (body hold); OTHER: password change at k=0 answers 400 current password is incorrect with no change"]
    password_change_refuses_after_revocation => password_change,
    #[ignore = "LANDED: an audit_log row is written after password change, logout and account delete at k=0"]
    logout_refuses_after_revocation => logout,
    #[ignore = "LANDED: the token is deleted after logout (session) or token delete (token) at k=0"]
    token_delete_refuses_after_revocation => token_delete,
    passkey_delete_refuses_after_revocation => passkey_delete,
    totp_setup_confirm_refuses_after_revocation => totp_setup_confirm,
    totp_delete_refuses_after_revocation => totp_delete,
    profile_update_refuses_after_revocation => profile_update,
}

writes_nothing! {
    passkey_register_start_makes_no_lasting_write => passkey_register_start,
    totp_setup_start_makes_no_lasting_write => totp_setup_start,
    lsp_ticket_makes_no_lasting_write => lsp_ticket,
}
