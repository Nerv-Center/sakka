//! Admission and account creation for the registration endpoint.
//!
//! This handler enforces setup, invitation, and network policy before
//! creating an account and its first session.

use super::*;

/// `POST /auth/register`
///
/// Creates a new user account. Allowed when:
/// - The users table is empty (bootstrap — first admin setup), OR
/// - `registration_open = true` in settings, OR
/// - A valid invitation token is provided
pub async fn register(
    State(state): State<Arc<AppState>>,
    Extension(ClientIp(ip)): Extension<ClientIp>,
    Json(body): Json<RegisterRequest>,
) -> Result<axum::response::Response, ApiError> {
    let pool = &state.pool;

    // --- Bootstrap: allow first user regardless of registration settings ---
    let user_count = sakka_db::users::count(pool).await.unwrap_or(0);
    let is_bootstrap = user_count == 0;

    // --- Input validation ---
    let username = body.username.trim();
    validate_username(username)?;
    validate_password(&body.password)?;
    let bootstrap_gate = if is_bootstrap {
        Some(crate::mutation_store::recovery::acquire(&state.project_dir, pool).await?)
    } else {
        None
    };
    if bootstrap_gate.is_some() && sakka_db::users::count(pool).await? != 0 {
        return Err(ApiError::conflict(
            "initial setup has already been completed",
        ));
    }

    // --- Bootstrap setup-token guard ---
    // Production first-admin setup requires a one-time token generated on the
    // server. Loopback is only trusted when the operator explicitly enabled
    // [server].dev_mode for local development.
    let mut setup_token_verified = false;
    if is_bootstrap {
        let config = crate::site_config::load(&state.project_dir).await?;
        let dev_local = config.server.dev_mode && is_loopback_ip(ip.as_deref());
        let token_ok =
            setup_token_matches(config.setup_token_hash.clone(), body.setup_token.as_deref()).await;
        setup_token_verified = token_ok;

        if !dev_local && !token_ok {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "initial setup requires a valid setup token generated on the server".to_string(),
            ));
        }
    }

    if is_bootstrap && body.invitation_token.is_some() {
        return Err(ApiError(
            StatusCode::BAD_REQUEST,
            "an invitation token cannot be used during initial setup".to_string(),
        ));
    }

    // --- Invitation check (before the registration_open gate) ---
    // Validate the invitation exists and is valid, but don't consume it yet.
    // The actual claim happens after user creation succeeds.
    let inv_hash = body.invitation_token.as_ref().map(|t| sha256_hex(t));
    let invitation = if let Some(ref hash) = inv_hash {
        let inv = sakka_db::invitations::find_valid(pool, hash).await?;
        if inv.is_none() {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "invitation token is invalid or expired".to_string(),
            ));
        }
        inv
    } else {
        None
    };

    // --- Identity validation for identity-based invitations ---
    if let Some(ref inv) = invitation
        && let Some(ref id_type) = inv.identity_type
        && id_type == "email"
    {
        let expected = inv.identity_value.as_deref().unwrap_or("");
        let provided = body.email.as_deref().unwrap_or("");
        if provided.is_empty() {
            return Err(ApiError(
                StatusCode::BAD_REQUEST,
                "this invitation requires an email address".to_string(),
            ));
        }
        if !provided.eq_ignore_ascii_case(expected) {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "email does not match invitation".to_string(),
            ));
        }
    }

    // --- Registration gate ---
    if !is_bootstrap && invitation.is_none() {
        let open = sakka_db::settings::registration_open(pool)
            .await
            .unwrap_or(false);
        if !open {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "registration is closed".to_string(),
            ));
        }
    }

    // --- Uniqueness check ---
    if sakka_db::users::find_by_username(pool, username)
        .await?
        .is_some()
    {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "username already taken".to_string(),
        ));
    }

    // --- Determine role ---
    // Only bootstrap and an invitation can grant a role. Open registration
    // always creates a regular user.
    let role = if is_bootstrap {
        // First user always becomes admin.
        "admin".to_string()
    } else if let Some(ref inv) = invitation {
        inv.role.clone()
    } else {
        sakka_db::users::Role::User.as_str().to_string()
    };

    let role_enum = match role.as_str() {
        "admin" => sakka_db::users::Role::Admin,
        _ => sakka_db::users::Role::User,
    };

    // Setup-token bootstrap is a separate provisioning authority. Subsequent
    // signups must pass the same role-level zone/MFA policy as login before
    // creating an account or consuming an invitation. A new account cannot
    // have a per-user MAC override yet.
    let zone = classify_ip(ip.as_deref().unwrap_or("0.0.0.0"));
    if !is_bootstrap {
        let config = sakka_db::mac::load_config(pool).await?;
        let role_config = sakka_auth::mac::MacConfig {
            roles: config.roles,
            ..Default::default()
        };
        match enforce_admin_wan_mfa(
            role_config.evaluate(0, role_enum.as_str(), zone),
            role_enum.as_str(),
            zone,
        ) {
            MacDecision::Deny => return Err(ApiError(
                StatusCode::FORBIDDEN,
                format!("login from {zone} is not allowed for this account"),
            )),
            MacDecision::Allow(MfaRequirement::Required) => return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
            )),
            MacDecision::Allow(_) => {}
        }
    }

    // --- Create user ---
    let password_for_hash = zeroize::Zeroizing::new(body.password.clone());
    let password_hash = tokio::task::spawn_blocking(move || hash_password(&password_for_hash))
        .await
        .map_err(|e| anyhow::anyhow!("spawn_blocking join error: {e}"))?
        .map_err(|e| anyhow::anyhow!("argon2 error: {e}"))?;

    #[cfg(test)]
    credential_race_tests::pause("register-open-check", username).await;

    let mutation = match bootstrap_gate {
        Some(gate) => gate,
        None => crate::mutation_store::recovery::acquire(&state.project_dir, pool).await?,
    };
    let (user_id, role) = if is_bootstrap {
        match sakka_db::users::create_first_admin(pool, username, &password_hash).await {
            Ok(Some(id)) => (id, "admin".to_string()),
            Ok(None) => {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "initial setup has already been completed".to_string(),
                ));
            }
            Err(e) if sakka_db::is_unique_violation(&e) => {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "username already taken".to_string(),
                ));
            }
            Err(e) => return Err(e.into()),
        }
    } else {
        match inv_hash.as_deref() {
            Some(hash) => match sakka_db::invitations::claim_and_create_user(
                pool,
                hash,
                &role,
                username,
                &password_hash,
                is_bootstrap,
                ip.as_deref(),
                zone,
            )
            .await
            {
                Ok(sakka_db::invitations::InvitationAdmission::Created(id, claimed)) => {
                    (id, claimed.role)
                }
                Ok(sakka_db::invitations::InvitationAdmission::Invalid) => {
                    return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "invitation token is invalid or expired".to_string(),
                    ));
                }
                Ok(sakka_db::invitations::InvitationAdmission::ZoneDenied) => {
                    return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        format!("login from {zone} is not allowed for this account"),
                    ));
                }
                Ok(sakka_db::invitations::InvitationAdmission::MfaRequired) => {
                    return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
                    ));
                }
                Err(e) if sakka_db::is_unique_violation(&e) => {
                    return Err(ApiError(
                        StatusCode::CONFLICT,
                        "username already taken".to_string(),
                    ));
                }
                Err(e) => return Err(e.into()),
            },
            None => {
                match sakka_db::users::create_if_registration_open(
                    pool, username, &password_hash, zone,
                ).await
                {
                    Ok(sakka_db::users::RegistrationAdmission::Created(id)) => (id, role),
                    Ok(sakka_db::users::RegistrationAdmission::Closed) => {
                        return Err(ApiError(
                            StatusCode::FORBIDDEN,
                            "registration is closed".to_string(),
                        ));
                    }
                    Ok(sakka_db::users::RegistrationAdmission::ZoneDenied) => return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        format!("login from {zone} is not allowed for this account"),
                    )),
                    Ok(sakka_db::users::RegistrationAdmission::MfaRequired) => return Err(ApiError(
                        StatusCode::FORBIDDEN,
                        "MFA is required for this network zone but not enrolled. Set up MFA via localhost first.".into(),
                    )),
                    // A concurrent registration can insert the same username between the
                    // uniqueness check above and this INSERT (TOCTOU). The DB unique
                    // constraint is the source of truth — surface the race as the same clean
                    // 409, never a 500.
                    Err(e) if sakka_db::is_unique_violation(&e) => {
                        return Err(ApiError(
                            StatusCode::CONFLICT,
                            "username already taken".to_string(),
                        ));
                    }
                    Err(e) => return Err(e.into()),
                }
            }
        }
    };

    // A setup token is only useful before the first admin exists. Remove it
    // after successful bootstrap so leaked old setup URLs cannot be replayed.
    let _mutation = if is_bootstrap {
        if let Err(error) = clear_setup_token(state.clone(), mutation).await {
            tracing::warn!(status = %error.status(), "Failed to clear setup token after bootstrap");
        }
        // Cleanup releases its recovered gate. Session admission starts with
        // fresh coordination and still checks the original credentials in SQL.
        crate::mutation_store::recovery::acquire(&state.project_dir, pool).await?
    } else {
        mutation
    };

    #[cfg(test)]
    credential_race_tests::pause("register", username).await;

    // --- Create session ---
    let token = generate_token();
    let admission = sakka_db::sessions::create_if_credentials_current(
        pool,
        &token,
        user_id,
        &password_hash,
        role_enum.as_str(),
        classify_ip(ip.as_deref().unwrap_or("0.0.0.0")),
        if setup_token_verified {
            sakka_db::sessions::SessionSecondFactor::VerifiedSetupToken
        } else {
            sakka_db::sessions::SessionSecondFactor::None
        },
        SESSION_TTL_SECS,
    )
    .await?;
    match admission {
        sakka_db::sessions::CredentialSessionOutcome::Created => {}
        sakka_db::sessions::CredentialSessionOutcome::CredentialsChanged => {
            return Err(ApiError(
                StatusCode::UNAUTHORIZED,
                "Credentials changed; sign in again.".into(),
            ));
        }
        sakka_db::sessions::CredentialSessionOutcome::ZoneDenied => {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "registration from this network zone is not allowed".into(),
            ));
        }
        sakka_db::sessions::CredentialSessionOutcome::MfaRequired => {
            return Err(ApiError(
                StatusCode::FORBIDDEN,
                "MFA is required for this network zone; sign in again.".into(),
            ));
        }
    }

    // Fire-and-forget audit event: new user created
    let pool_clone = state.pool.clone();
    let username_owned = username.to_string();
    tokio::spawn(async move {
        let _ = sakka_db::audit::log(
            &pool_clone,
            Some(user_id),
            sakka_db::audit::actions::USER_CREATE,
            Some("user"),
            Some(&username_owned),
            None,
            ip.as_deref(),
        )
        .await;
    });

    let cookie = session_cookie(&token, state.is_https);
    Ok((
        [(header::SET_COOKIE, HeaderValue::from_str(&cookie).unwrap())],
        Json(AuthResponse {
            token,
            user: UserInfo {
                id: user_id,
                username: username.to_string(),
                role: role.clone(),
                display_name: None,
                default_bundle: sakka_auth::default_bundle_for_role(&role),
                // Newly-registered users start opted out per privacy default.
                public_contributions: false,
            },
        }),
    )
        .into_response())
}

async fn clear_setup_token(
    state: Arc<AppState>,
    gate: crate::mutation_store::WriteGate,
) -> Result<(), ApiError> {
    crate::mutation_store::operation::run_prepared(
        state.project_dir.clone(),
        state.pool.clone(),
        gate,
        move |operation| async move {
            let mut config = crate::site_config::load(&state.project_dir).await?;
            config.setup_token_hash = None;
            let mut tx = sakka_db::begin_write(&state.pool).await?;
            operation
                .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
                .await?;
            crate::site_config::save_journaled(&config, &state.project_dir, &operation).await?;
            operation.finish(tx.commit().await).await
        },
    )
    .await
}
