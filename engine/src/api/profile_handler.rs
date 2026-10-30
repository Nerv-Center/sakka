//! Handler for PATCH /api/profile
//!
//! Updates the calling user's own profile preferences: `public_contributions`
//! (the wiki opt-in flag) and `display_name` (the name shown instead
//! of the username around the UI).
//!
//! Auth: requires a logged-in user (`auth_user.id != 0`).  An anonymous
//! caller gets 401.  Admin role does NOT bypass — admins can only edit
//! their own profile, not other users'.

use axum::{
    Extension, Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

use super::ApiError;
use super::auth::AuthUser;
use crate::serve::AppState;

#[derive(Debug, Deserialize)]
pub struct UpdateProfileRequest {
    /// When `Some(value)`, sets the caller's `public_contributions` flag.
    /// When `None`, leaves it unchanged.
    pub public_contributions: Option<bool>,
    /// When `Some(value)`, sets the caller's display name — trimmed, capped
    /// at 64 characters, and rejecting control characters. An empty or
    /// whitespace-only value clears it back to `NULL` (the UI then falls
    /// back to showing the username). When `None` (the key is absent, or
    /// explicitly `null`), the display name is left unchanged.
    pub display_name: Option<String>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct UpdateProfileResponse {
    pub public_contributions: bool,
    pub display_name: Option<String>,
}

/// Explicit bidi directional-formatting characters: LRE/RLE/PDF/LRO/RLO
/// (`U+202A..=U+202E`) and LRI/RLI/FSI/PDI (`U+2066..=U+2069`). These can
/// reorder how a display name *renders* without changing its content —
/// e.g. `U+202E` (RLO) turns "Admin\u{202E}nimdA" into visible "AdminAdmin"-
/// looking text, a spoofing primitive against anyone scanning a user list.
///
/// Deliberately narrower than "reject all Cf format characters": ZWJ
/// (`U+200D`, emoji sequences), ZWNJ (`U+200C`, Persian/Indic shaping), and
/// LRM/RLM (`U+200E`/`U+200F`, the standard way to fix a name's direction
/// next to Latin punctuation) are legitimate in real names and must keep
/// working — only the explicit override/embedding/isolate controls are
/// rejected.
fn is_bidi_format_control(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// Validate and normalize a display-name update.
///
/// Trims surrounding whitespace; an empty/whitespace-only result clears the
/// display name back to `NULL`. Rejects control characters (including bidi
/// override/embedding/isolate formatting characters — see
/// [`is_bidi_format_control`]) and caps the trimmed value at 64 characters —
/// both are 400 Bad Request.
fn normalize_display_name(raw: &str) -> Result<Option<String>, ApiError> {
    let trimmed = raw.trim();
    if trimmed
        .chars()
        .any(|c| c.is_control() || is_bidi_format_control(c))
    {
        return Err(ApiError::bad_request(
            "Display name cannot contain control characters",
        ));
    }
    if trimmed.chars().count() > 64 {
        return Err(ApiError::bad_request(
            "Display name must be 64 characters or fewer",
        ));
    }
    Ok(if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    })
}

pub async fn update_profile(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    Extension(auth_user): Extension<AuthUser>,
    Json(payload): Json<UpdateProfileRequest>,
) -> Result<Json<UpdateProfileResponse>, ApiError> {
    // Auth gate — anon (id=0) cannot have a profile.
    if auth_user.id == 0 {
        return Err(ApiError(
            StatusCode::UNAUTHORIZED,
            "Login required".to_string(),
        ));
    }

    // Validate display_name up front (before any writes) so invalid input
    // can't leave public_contributions half-applied.
    let display_name_update = match payload.display_name.as_deref() {
        Some(raw) => Some(normalize_display_name(raw)?),
        None => None,
    };

    let hash = super::presented_credential_hash(&headers, state.is_https)
        .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;
    let current = sakka_db::users::update_profile_with_credential(
        &state.pool,
        auth_user.id,
        &hash,
        payload.public_contributions,
        display_name_update.as_ref().map(|value| value.as_deref()),
    )
    .await
    .map_err(|e| ApiError::internal(format!("update_profile: {e}")))?
    .ok_or_else(|| ApiError(StatusCode::UNAUTHORIZED, "Credential revoked".into()))?;

    Ok(Json(UpdateProfileResponse {
        public_contributions: current.public_contributions,
        display_name: current.display_name,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::posts::tests::make_state;
    use tempfile::TempDir;

    mod inflight;

    async fn session_headers(pool: &sakka_db::Pool, id: i64) -> HeaderMap {
        if id == 0 {
            return HeaderMap::new();
        }
        let token = sakka_auth::generate_token();
        sakka_db::sessions::create(pool, &token, id, 604_800)
            .await
            .unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::COOKIE,
            format!("sakka_session={token}").parse().unwrap(),
        );
        headers
    }

    #[tokio::test]
    async fn patch_toggles_public_contributions_on() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "admin".into(),
        };

        // Default is false.
        assert!(
            !sakka_db::users::is_public_contributor(&state.pool, uid)
                .await
                .unwrap()
        );

        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: Some(true),
                display_name: None,
            }),
        )
        .await
        .expect("toggle on should succeed");

        assert!(res.0.public_contributions);
        assert!(
            sakka_db::users::is_public_contributor(&state.pool, uid)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn patch_toggles_public_contributions_off() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true)
            .await
            .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "admin".into(),
        };

        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: Some(false),
                display_name: None,
            }),
        )
        .await
        .expect("toggle off should succeed");

        assert!(!res.0.public_contributions);
        assert!(
            !sakka_db::users::is_public_contributor(&state.pool, uid)
                .await
                .unwrap()
        );
    }

    #[tokio::test]
    async fn patch_rejects_unauthenticated_caller() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = AuthUser {
            id: 0,
            username: "".into(),
            role: "".into(),
        };
        let err = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: Some(true),
                display_name: None,
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn patch_with_no_fields_is_a_noop_returning_current_state() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::Admin,
        )
        .await
        .unwrap();
        sakka_db::users::set_public_contributions(&state.pool, uid, true)
            .await
            .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "admin".into(),
        };

        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: None,
                display_name: None,
            }),
        )
        .await
        .expect("empty PATCH should be a noop");

        // Still true — unchanged.
        assert!(res.0.public_contributions);
    }

    // ── normalize_display_name (pure validation) ─────────────────────────

    #[test]
    fn normalize_display_name_trims_whitespace() {
        assert_eq!(
            normalize_display_name("  Alice W.  ").unwrap(),
            Some("Alice W.".to_string())
        );
    }

    #[test]
    fn normalize_display_name_empty_after_trim_is_none() {
        assert_eq!(normalize_display_name("").unwrap(), None);
        assert_eq!(normalize_display_name("   ").unwrap(), None);
        assert_eq!(normalize_display_name("\t\n  \t").unwrap(), None);
    }

    #[test]
    fn normalize_display_name_rejects_control_characters() {
        let err = normalize_display_name("Foo\nBar").unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn normalize_display_name_allows_exactly_64_chars() {
        let sixty_four = "a".repeat(64);
        assert_eq!(
            normalize_display_name(&sixty_four).unwrap(),
            Some(sixty_four)
        );
    }

    #[test]
    fn normalize_display_name_rejects_over_64_chars() {
        let sixty_five = "a".repeat(65);
        let err = normalize_display_name(&sixty_five).unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    #[test]
    fn normalize_display_name_allows_unicode() {
        let name = "用户-🦀-المستخدم";
        assert_eq!(
            normalize_display_name(name).unwrap(),
            Some(name.to_string())
        );
    }

    /// U+202E RIGHT-TO-LEFT OVERRIDE can visually reorder a name to spoof
    /// what it appears to say (e.g. rendering "Admin\u{202E}nimdA" as
    /// something that *looks* like "AdminAdmin") — must be rejected.
    #[test]
    fn normalize_display_name_rejects_bidi_override() {
        let err = normalize_display_name("Admin\u{202E}nimdA").unwrap_err();
        assert_eq!(err.status(), axum::http::StatusCode::BAD_REQUEST);
    }

    /// ZERO WIDTH JOINER (U+200D) sequences (e.g. multi-person family emoji)
    /// are not directional-formatting controls and must keep working.
    #[test]
    fn normalize_display_name_allows_zwj_emoji_sequence() {
        let name = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}\u{200D}\u{1F466}";
        assert_eq!(
            normalize_display_name(name).unwrap(),
            Some(name.to_string())
        );
    }

    /// RIGHT-TO-LEFT MARK (U+200F) is the standard way to fix an Arabic/
    /// Hebrew name's rendering direction next to Latin punctuation — a
    /// legitimate real-world pattern, not a spoofing tool. Must keep working.
    #[test]
    fn normalize_display_name_allows_arabic_name_with_trailing_rlm() {
        let name = "\u{0645}\u{062D}\u{0645}\u{062F}\u{200F}"; // "محمد" + RLM
        assert_eq!(
            normalize_display_name(name).unwrap(),
            Some(name.to_string())
        );
    }

    /// A combining diacritic (Unicode category Mn, not Cf) was never in
    /// scope for either the control-character or bidi-format rejection —
    /// asserted explicitly so a future over-broad tightening trips this.
    #[test]
    fn normalize_display_name_allows_combining_accent() {
        let name = "Jose\u{0301}"; // "José" via base letter + combining acute
        assert_eq!(
            normalize_display_name(name).unwrap(),
            Some(name.to_string())
        );
    }

    // ── PATCH /profile — display_name (handler + persistence) ────────────

    #[tokio::test]
    async fn patch_display_name_rejects_unauthenticated_caller() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let auth = AuthUser {
            id: 0,
            username: "".into(),
            role: "".into(),
        };
        let err = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: None,
                display_name: Some("Alice".into()),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn patch_display_name_too_long_is_rejected() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "user".into(),
        };

        let too_long = "a".repeat(65);
        let err = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: None,
                display_name: Some(too_long),
            }),
        )
        .await
        .unwrap_err();
        assert_eq!(err.0, axum::http::StatusCode::BAD_REQUEST);

        // Nothing was persisted.
        let row = sakka_db::users::find_by_id(&state.pool, uid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.display_name, None);
    }

    #[tokio::test]
    async fn patch_display_name_happy_path_persists_and_me_reflects_it() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "user".into(),
        };

        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth.clone()),
            Json(UpdateProfileRequest {
                public_contributions: None,
                display_name: Some("  Alice W.  ".into()),
            }),
        )
        .await
        .expect("valid display name should be accepted");

        assert_eq!(
            res.0.display_name.as_deref(),
            Some("Alice W."),
            "response is trimmed"
        );

        let row = sakka_db::users::find_by_id(&state.pool, uid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            row.display_name.as_deref(),
            Some("Alice W."),
            "persisted to the DB"
        );

        // /api/auth/me must reflect the new display name too.
        let me = crate::api::auth::me(State(state.clone()), Extension(auth))
            .await
            .expect("me should succeed");
        assert_eq!(me.0.display_name.as_deref(), Some("Alice W."));
    }

    #[tokio::test]
    async fn patch_display_name_empty_clears_to_null() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::users::set_display_name(&state.pool, uid, Some("Alice W."))
            .await
            .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "user".into(),
        };

        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: None,
                display_name: Some("   ".into()),
            }),
        )
        .await
        .expect("whitespace-only display name should clear, not error");

        assert_eq!(res.0.display_name, None);
        let row = sakka_db::users::find_by_id(&state.pool, uid)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.display_name, None);
    }

    #[tokio::test]
    async fn patch_display_name_omitted_leaves_existing_value_unchanged() {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let uid = sakka_db::users::create(
            &state.pool,
            "alice",
            "$2b$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz1234",
            sakka_db::users::Role::User,
        )
        .await
        .unwrap();
        sakka_db::users::set_display_name(&state.pool, uid, Some("Alice W."))
            .await
            .unwrap();
        let auth = AuthUser {
            id: uid,
            username: "alice".into(),
            role: "user".into(),
        };

        // PATCH touches only public_contributions — display_name is absent.
        let res = update_profile(
            State(state.clone()),
            session_headers(&state.pool, auth.id).await,
            Extension(auth),
            Json(UpdateProfileRequest {
                public_contributions: Some(true),
                display_name: None,
            }),
        )
        .await
        .expect("partial PATCH should succeed");

        assert_eq!(
            res.0.display_name.as_deref(),
            Some("Alice W."),
            "left unchanged"
        );
    }
}
