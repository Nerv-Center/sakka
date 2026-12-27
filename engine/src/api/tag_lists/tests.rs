//! Tag list routes through the real router and database. Lists, kinds,
//! tags, offers and attachments are made through the routes themselves;
//! files carry tags through the media tag store. Every check that a refused
//! request changed nothing reads the rows back from the database.

use std::sync::Arc;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::rbac_http_test::{create_test_user, grant_space_role, make_state, seed_space};
use crate::serve::AppState;
use sakka_db::tag_lists::{ListId, ListRef, TagId};
use sakka_db::users::Role;

mod deletes;
mod editor;
mod lists;
#[cfg(feature = "postgres")]
mod locks;

/// A public space.
const SHOP: &str = "shop";
/// A second public space.
const TEA: &str = "tea";
/// A private space; only users with a role in it see it.
const VAULT: &str = "vault-hidden";

/// A site with the spaces above and no lists but Rating.
async fn setup() -> (TempDir, Arc<AppState>) {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), SHOP, "public").await;
    seed_space(&state.pool, tmp.path(), TEA, "public").await;
    seed_space(&state.pool, tmp.path(), VAULT, "private").await;
    (tmp, state)
}

/// The instance prefix of the list routes.
const ADMIN: &str = "/admin/tag-lists";

/// The space prefix of the list routes.
fn in_space(space: &str) -> String {
    format!("/settings/space/{space}/tag-lists")
}

/// One response, read in full.
struct Reply {
    status: StatusCode,
    json: Value,
    text: String,
}

async fn send(
    state: &Arc<AppState>,
    method: Method,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> Reply {
    let builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, format!("sakka_session={token}"));
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .unwrap();
    let response = crate::api::router(state.clone())
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    Reply {
        status,
        json: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        text: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

async fn get(state: &Arc<AppState>, uri: &str, token: &str) -> Reply {
    send(state, Method::GET, uri, token, None).await
}

async fn post(state: &Arc<AppState>, uri: &str, token: &str, body: Value) -> Reply {
    send(state, Method::POST, uri, token, Some(body)).await
}

async fn patch(state: &Arc<AppState>, uri: &str, token: &str, body: Value) -> Reply {
    send(state, Method::PATCH, uri, token, Some(body)).await
}

async fn put(state: &Arc<AppState>, uri: &str, token: &str, body: Value) -> Reply {
    send(state, Method::PUT, uri, token, Some(body)).await
}

async fn delete(state: &Arc<AppState>, uri: &str, token: &str) -> Reply {
    send(state, Method::DELETE, uri, token, None).await
}

/// Panics unless `reply` is a 2xx; its JSON otherwise.
fn ok(reply: Reply, what: &str) -> Value {
    assert!(
        reply.status.is_success(),
        "{what} answered {}: {}",
        reply.status,
        reply.text
    );
    reply.json
}

/// The session of a new instance admin with no space role.
async fn admin(state: &AppState, name: &str) -> String {
    create_test_user(&state.pool, name, Role::Admin).await.1
}

/// The session of a new plain user who is space admin of `space`.
async fn space_admin(state: &AppState, name: &str, space: &str) -> String {
    let (id, token) = create_test_user(&state.pool, name, Role::User).await;
    grant_space_role(&state.pool, id, space, "space-admin").await;
    token
}

/// The session of a new instance admin who is also space admin of `space`.
async fn admin_of(state: &AppState, name: &str, space: &str) -> String {
    let (id, token) = create_test_user(&state.pool, name, Role::Admin).await;
    grant_space_role(&state.pool, id, space, "space-admin").await;
    token
}

/// A list under `prefix` (`ADMIN` or `in_space(..)`), created through the
/// route as `token`.
async fn create_list(state: &Arc<AppState>, prefix: &str, token: &str, name: &str) -> i64 {
    let created = ok(
        post(state, prefix, token, json!({ "name": name })).await,
        "create list",
    );
    created["id"].as_i64().expect("list id")
}

/// The id of `list`'s first kind: General, for a new list.
async fn general_kind(state: &AppState, list: i64) -> i64 {
    let mut conn = state.pool.acquire().await.unwrap();
    sakka_db::tag_lists::kinds(&mut conn, ListId(list), "en")
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("a new list has its General kind")
        .id
        .0
}

/// A tag of `list`'s General kind, created through the route.
async fn create_tag(
    state: &Arc<AppState>,
    prefix: &str,
    token: &str,
    list: i64,
    name: &str,
) -> i64 {
    let kind = general_kind(state, list).await;
    let created = ok(
        post(
            state,
            &format!("{prefix}/{list}/tags"),
            token,
            json!({ "name": name, "kind": kind }),
        )
        .await,
        "create tag",
    );
    created["id"].as_i64().expect("tag id")
}

/// Offers `list` to `target` through the route.
async fn offer(state: &Arc<AppState>, prefix: &str, token: &str, list: i64, target: &str) {
    ok(
        send(
            state,
            Method::POST,
            &format!("{prefix}/{list}/offers/{target}"),
            token,
            None,
        )
        .await,
        "offer",
    );
}

/// Adds `list` to `space` through the route.
async fn attach(state: &Arc<AppState>, token: &str, space: &str, list: i64) {
    ok(
        send(
            state,
            Method::POST,
            &format!("{}/{list}/attachment", in_space(space)),
            token,
            None,
        )
        .await,
        "attach",
    );
}

/// A media row for `filename`.
async fn media_file(state: &AppState, filename: &str) {
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: filename.to_string(),
            content_type: "image/png".to_string(),
            size: 3,
            sha256: Sha256::digest(filename.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by: None,
            backend: "local".to_string(),
            is_private: false,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

/// A media row for `filename` carrying `tags`.
async fn tagged_file(state: &AppState, filename: &str, tags: &[i64]) {
    media_file(state, filename).await;
    let add: Vec<TagId> = tags.iter().copied().map(TagId).collect();
    let mut tx = sakka_db::begin_write(&state.pool).await.unwrap();
    sakka_db::tag_lists::set_media_tags_in(&mut tx, filename, &add, &[], None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// Every tag stored on `filename`, hidden ones included, by id.
async fn stored_tags(state: &AppState, filename: &str) -> Vec<i64> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT tag_id FROM media_tags WHERE filename = $1 ORDER BY tag_id",
    ))
    .bind(filename)
    .fetch_all(&state.pool)
    .await
    .unwrap()
}

/// The list row, read from the database.
async fn stored_list(state: &AppState, list: i64) -> Option<ListRef> {
    let mut conn = state.pool.acquire().await.unwrap();
    sakka_db::tag_lists::find_list(&mut conn, ListId(list))
        .await
        .unwrap()
}

/// The spaces `list` is offered to, read from the database.
async fn stored_offers(state: &AppState, list: i64) -> Vec<String> {
    let mut conn = state.pool.acquire().await.unwrap();
    sakka_db::tag_lists::offers(&mut conn, ListId(list))
        .await
        .unwrap()
}

/// The spaces that added `list`, read from the database.
async fn stored_attachments(state: &AppState, list: i64) -> Vec<String> {
    let mut conn = state.pool.acquire().await.unwrap();
    sakka_db::tag_lists::attachments(&mut conn, ListId(list))
        .await
        .unwrap()
}

/// The names of `list`'s tags, read from the database.
async fn stored_tag_names(state: &AppState, list: i64) -> Vec<String> {
    let mut conn = state.pool.acquire().await.unwrap();
    let page = sakka_db::tag_lists::search_tags(
        &mut conn,
        ListId(list),
        "en",
        sakka_db::tag_lists::TagQuery {
            q: "",
            kind: None,
            offset: 0,
            limit: 100,
        },
    )
    .await
    .unwrap();
    let mut names: Vec<String> = page.tags.into_iter().map(|tag| tag.name).collect();
    names.sort();
    names
}

/// The aliases of the tag named `name` in `list`, read from the database.
async fn stored_aliases(state: &AppState, list: i64, name: &str) -> Vec<String> {
    let mut conn = state.pool.acquire().await.unwrap();
    let page = sakka_db::tag_lists::search_tags(
        &mut conn,
        ListId(list),
        "en",
        sakka_db::tag_lists::TagQuery {
            q: "",
            kind: None,
            offset: 0,
            limit: 100,
        },
    )
    .await
    .unwrap();
    page.tags
        .into_iter()
        .find(|tag| tag.name == name)
        .map(|tag| tag.aliases)
        .unwrap_or_default()
}

/// `list`'s kinds as (id, name, cardinality), read from the database.
async fn stored_kinds(state: &AppState, list: i64) -> Vec<(i64, String, String)> {
    let mut conn = state.pool.acquire().await.unwrap();
    sakka_db::tag_lists::kinds(&mut conn, ListId(list), "en")
        .await
        .unwrap()
        .into_iter()
        .map(|kind| (kind.id.0, kind.name, kind.cardinality.as_str().to_owned()))
        .collect()
}

/// The row of `list` in a list page's `rows`.
fn row(rows: &Value, list: i64) -> &Value {
    rows.as_array()
        .unwrap_or_else(|| panic!("not an array: {rows}"))
        .iter()
        .find(|row| row["id"] == list)
        .unwrap_or_else(|| panic!("no row {list} in {rows}"))
}

/// Whether a list page's `rows` holds `list`.
fn has_row(rows: &Value, list: i64) -> bool {
    rows.as_array()
        .unwrap_or_else(|| panic!("not an array: {rows}"))
        .iter()
        .any(|row| row["id"] == list)
}
