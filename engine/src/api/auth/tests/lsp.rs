//! LSP ticket issuance and single-use authentication tests.
use super::*;

async fn lsp_ticket(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    body: Json<LspTicketRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let session = generate_token();
    sakka_db::sessions::create(&state.pool, &session, user.id, 3600).await?;
    let mut headers = HeaderMap::new();
    headers.insert(
        header::AUTHORIZATION,
        format!("Bearer {session}")
            .parse()
            .expect("test token is ASCII"),
    );
    crate::api::auth::lsp_ticket(State(state), Extension(user), headers, body).await
}

// --- lsp_ticket ---

#[tokio::test]
async fn test_lsp_ticket_issued_and_single_use() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    // Ticket issuance still requires a real space and explicit writer membership.
    let auth = register_user(state.clone(), "tick-user", "password12345").await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;

    sakka_db::permissions::set(&state.pool, auth.user.id, "alpha", "author")
        .await
        .unwrap();
    let auth_user = AuthUser {
        id: auth.user.id,
        username: auth.user.username.clone(),
        role: auth.user.role.clone(),
    };

    // Issue a ticket for that exact space.
    let resp = lsp_ticket(
        State(state.clone()),
        Extension(auth_user),
        Json(LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await;
    let resp = resp.into_response();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let ticket = json["ticket"].as_str().unwrap().to_string();
    assert!(!ticket.is_empty());

    // Ticket must be in the store
    let hash = sha256_hex(&ticket);
    assert!(state.lsp_tickets.lock().await.contains_key(&hash));

    // Simulate ticket redemption (as lsp_ws_handler does it)
    let redeemed = {
        let mut tickets = state.lsp_tickets.lock().await;
        let now = std::time::Instant::now();
        match tickets.get(&hash).cloned() {
            Some(t) if t.expiry > now => {
                tickets.remove(&hash);
                true
            }
            _ => false,
        }
    };
    assert!(redeemed, "ticket must be redeemable");

    // After redemption the ticket must be gone (single-use)
    assert!(!state.lsp_tickets.lock().await.contains_key(&hash));
}

// --- lsp_ticket gate: per-space write role ────────────────────────────────

/// Seed a plain `user`-role account and grant it the given per-space role.
/// Returns an `AuthUser` ready to pass as an `Extension` to handlers.
async fn make_user_with_space_role(
    pool: &sakka_db::Pool,
    username: &str,
    space: &str,
    role: &str,
) -> AuthUser {
    let uid = sakka_db::users::create(
        pool,
        username,
        "$argon2id$dummy_hash",
        sakka_db::users::Role::User,
    )
    .await
    .expect("create user");
    sakka_db::permissions::set(pool, uid, space, role)
        .await
        .expect("set space role");
    AuthUser {
        id: uid,
        username: username.to_string(),
        role: "user".to_string(),
    }
}

#[tokio::test]
async fn one_writer_cannot_exhaust_every_lsp_ticket_slot() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "public").await;
    let attacker =
        make_user_with_space_role(&state.pool, "ticket-flooder", "alpha", "author").await;
    let victim = make_user_with_space_role(&state.pool, "ticket-victim", "alpha", "author").await;

    for _ in 0..100 {
        let response = lsp_ticket(
            State(state.clone()),
            Extension(attacker.clone()),
            Json(LspTicketRequest {
                space: "alpha".into(),
            }),
        )
        .await;
        assert!(response.is_ok(), "the writer may refresh their own ticket");
    }
    let response = lsp_ticket(
        State(state.clone()),
        Extension(victim),
        Json(LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await;
    println!(
        "victim LSP ticket after 100 attacker tickets: {:?}",
        response
            .as_ref()
            .map(|_| StatusCode::OK)
            .map_err(ApiError::status)
    );
    assert!(response.is_ok(), "another writer must retain LSP access");
    assert!(state.lsp_tickets.lock().await.len() <= 100);
}

#[tokio::test]
async fn lsp_ticket_requires_write_role_in_the_named_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "public").await;
    // A reader-only user in space "alpha".
    let reader = make_user_with_space_role(&state.pool, "rita", "alpha", "reader").await;
    let resp = lsp_ticket(
        State(state.clone()),
        Extension(reader),
        Json(LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await;
    assert!(
        matches!(resp, Err(ref e) if e.status() == StatusCode::FORBIDDEN),
        "reader must be refused a ticket for the space"
    );

    // An author in "alpha" gets a ticket, and it records the space.
    let author = make_user_with_space_role(&state.pool, "amy", "alpha", "author").await;
    let resp = lsp_ticket(
        State(state.clone()),
        Extension(author),
        Json(LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await
    .expect("author gets a ticket")
    .into_response();
    assert_eq!(resp.status(), StatusCode::OK);
    let tickets = state.lsp_tickets.lock().await;
    assert!(
        tickets.values().any(|t| t.space == "alpha"),
        "ticket records the space"
    );
}

// --- LSP auth: regression tests for the session-token bypass ───────────
//
// Background: `/api/lsp` previously accepted any valid user session token
// as a credential, bypassing the `require_admin` gate enforced
// by `/api/auth/lsp-ticket`. A low-privilege viewer with a session could
// open an LSP WebSocket and drive tinymist (read+write) over the project
// directory. Fix: `authenticate_lsp_token` accepts only LSP tickets and
// the operator-level API token.

/// Build a state whose `api_token_hash` is set, so the LSP auth check
/// does not short-circuit through the dev-mode no-auth branch.
async fn make_state_with_auth(tmp: &std::path::Path) -> Arc<AppState> {
    let state = make_state(tmp).await;
    // SAFETY: we mutate the Arc'd state once during setup, before any
    // other tasks share it. Use Arc::get_mut for clarity.
    let mut state = state;
    Arc::get_mut(&mut state)
        .expect("unique handle during setup")
        .api_token_hash = Some("$2b$04$abcdefghijklmnopqrstuv".to_string()); // bogus token — verify_password rejects it (not argon2id)
    state
}

#[tokio::test]
async fn test_lsp_auth_rejects_raw_session_token() {
    let tmp = TempDir::new().unwrap();
    let state = make_state_with_auth(tmp.path()).await;
    let auth = register_user(state.clone(), "viewer", "password12345").await;
    let session_token = auth.token.clone();

    // Sanity: the session is real and resolves to a user.
    let uid = sakka_db::sessions::find_for_user(&state.pool, &session_token)
        .await
        .unwrap();
    assert_eq!(
        uid,
        Some(auth.user.id),
        "session must be valid for this regression to be meaningful"
    );

    // Regression: the LSP handler must NOT accept a raw session token.
    let ok = crate::api::lsp::authenticate_lsp_token(
        &state,
        crate::api::origin_from("127.0.0.1").0,
        crate::api::auth_quota::AttemptBudget(10),
        &session_token,
    )
    .await
    .unwrap();
    assert!(
        ok.is_none(),
        "LSP must reject raw session tokens — only tickets and the API token are valid"
    );

    // And the session must still be valid afterward (not consumed).
    let uid = sakka_db::sessions::find_for_user(&state.pool, &session_token)
        .await
        .unwrap();
    assert_eq!(
        uid,
        Some(auth.user.id),
        "rejected auth must not consume the session"
    );
}

#[tokio::test]
async fn test_lsp_auth_accepts_ticket_and_consumes_it() {
    let tmp = TempDir::new().unwrap();
    let state = make_state_with_auth(tmp.path()).await;

    crate::api::rbac_http_test::seed_space(&state.pool, tmp.path(), "alpha", "private").await;
    // Issue a ticket as a real administrator with writer membership.
    let auth = register_user(state.clone(), "admin", "password12345").await;
    sakka_db::permissions::set(&state.pool, auth.user.id, "alpha", "author")
        .await
        .unwrap();
    let auth_user = AuthUser {
        id: auth.user.id,
        username: auth.user.username.clone(),
        role: auth.user.role.clone(),
    };
    let resp = lsp_ticket(
        State(state.clone()),
        Extension(auth_user),
        Json(LspTicketRequest {
            space: "alpha".into(),
        }),
    )
    .await
    .into_response();
    let body = axum::body::to_bytes(resp.into_body(), 1024).await.unwrap();
    let ticket = serde_json::from_slice::<serde_json::Value>(&body).unwrap()["ticket"]
        .as_str()
        .unwrap()
        .to_string();

    // First use accepts and must return the correct Space variant.
    match crate::api::lsp::authenticate_lsp_token(
        &state,
        crate::api::origin_from("127.0.0.1").0,
        crate::api::auth_quota::AttemptBudget(10),
        &ticket,
    )
    .await
    .unwrap()
    {
        Some(crate::api::lsp::LspAuth::Space { slug: s, .. }) => assert_eq!(s, "alpha"),
        other => panic!("expected Space(alpha), got {:?}", other),
    }
    // Second use rejects (single-use).
    assert!(
        crate::api::lsp::authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            &ticket
        )
        .await
        .unwrap()
        .is_none(),
        "ticket must be consumed on first use — replay must fail",
    );
}

#[tokio::test]
async fn test_lsp_auth_rejects_garbage_token() {
    let tmp = TempDir::new().unwrap();
    let state = make_state_with_auth(tmp.path()).await;
    assert!(
        crate::api::lsp::authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            "not-a-real-token"
        )
        .await
        .unwrap()
        .is_none()
    );
    assert!(
        crate::api::lsp::authenticate_lsp_token(
            &state,
            crate::api::origin_from("127.0.0.1").0,
            crate::api::auth_quota::AttemptBudget(10),
            ""
        )
        .await
        .unwrap()
        .is_none()
    );
}
