//! Supply real sessions to older direct-handler post tests.
//!
//! Router regressions use middleware; these unit tests call the same handler
//! functions directly and need an actual presenting credential for the final
//! content-write transaction.

use super::super::*;

pub(crate) async fn seed_space(state: &AppState, slug: &str) {
    sqlx::query("INSERT INTO spaces (slug,name,visibility) VALUES ($1,$2,'public') ON CONFLICT (slug) DO NOTHING")
        .bind(slug)
        .bind(slug)
        .execute(&state.pool)
        .await
        .unwrap();
}

pub(crate) async fn headers(state: &AppState, user: &AuthUser) -> HeaderMap {
    let token = sakka_auth::generate_token();
    sakka_db::sessions::create(&state.pool, &token, user.id, 3600)
        .await
        .expect("create direct-handler test session");
    let mut headers = HeaderMap::new();
    headers.insert(
        axum::http::header::AUTHORIZATION,
        format!("Bearer {token}").parse().unwrap(),
    );
    headers
}

pub(crate) async fn create(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    path: Path<(String, String)>,
    body: Json<CreatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    let headers = headers(&state, &user).await;
    super::super::mutations::create(State(state), Extension(user), path, headers, body).await
}

pub(crate) async fn update(
    State(state): State<Arc<AppState>>,
    Extension(user): Extension<AuthUser>,
    path: Path<(String, String, String)>,
    body: Json<UpdatePost>,
) -> Result<Json<PostInfo>, ApiError> {
    let headers = headers(&state, &user).await;
    let answer =
        super::super::mutations::update(State(state), Extension(user), path, headers, body).await?;
    match answer {
        SaveAnswer::Stored(post) => Ok(Json(post.info)),
        SaveAnswer::Changed => panic!("a save that expects nothing is always stored"),
    }
}
