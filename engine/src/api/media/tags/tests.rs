use axum::body::to_bytes;
use axum::http::StatusCode;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::auth::AuthUser;
use crate::api::policy::AuthLevel;
use crate::api::rbac_http_test::{
    create_test_user, get_request, grant_space_role, make_state, post_request, put_request,
    seed_space,
};
use crate::api::write_authority::WriteAuthority;
use crate::serve::AppState;
use sakka_db::tag_lists::{ListId, Owner, TagId};
use sakka_db::users::Role;

async fn seed_file(state: &AppState, name: &str, uploaded_by: Option<i64>, is_private: bool) {
    let bytes = b"tags test bytes";
    state
        .backend("local")
        .unwrap()
        .upload(name, bytes, "image/png")
        .await
        .unwrap();
    sakka_db::media::upsert(
        &state.pool,
        &sakka_db::media::MediaRow {
            filename: name.to_string(),
            content_type: "image/png".to_string(),
            size: bytes.len() as i64,
            sha256: Sha256::digest(bytes)
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect(),
            uploaded_at: 1,
            uploaded_by,
            backend: "local".to_string(),
            is_private,
            probe_json: None,
        },
    )
    .await
    .unwrap();
}

async fn response_json(response: axum::response::Response) -> (StatusCode, Value) {
    let status = response.status();
    let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    let value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()));
    (status, value)
}

async fn get_tags(
    state: &std::sync::Arc<AppState>,
    path: &str,
    token: &str,
) -> (StatusCode, Value) {
    let response = crate::api::router(state.clone())
        .oneshot(get_request(&format!("/media-tags/{path}"), Some(token)))
        .await
        .unwrap();
    response_json(response).await
}

async fn put_tags(
    state: &std::sync::Arc<AppState>,
    path: &str,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::api::router(state.clone())
        .oneshot(put_request(
            &format!("/media-tags/{path}"),
            Some(token),
            body,
        ))
        .await
        .unwrap();
    response_json(response).await
}

async fn post_options(
    state: &std::sync::Arc<AppState>,
    token: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = crate::api::router(state.clone())
        .oneshot(post_request("/media-tag-options", Some(token), body))
        .await
        .unwrap();
    response_json(response).await
}

/// A write under the global token, which holds every authority the tag list
/// store asks for, opened the way an instance admin route opens it.
async fn admin_write(state: &AppState) -> sakka_db::authorized::Authorized {
    let operator = AuthUser {
        id: 0,
        username: "operator".into(),
        role: "admin".into(),
    };
    WriteAuthority::for_test(operator, None, AuthLevel::Admin, None)
        .begin(state)
        .await
        .unwrap()
}

/// An instance list offered to `space` and added by it.
async fn instance_list_in(state: &AppState, name: &str, space: &str) -> ListId {
    let mut write = admin_write(state).await;
    let list = sakka_db::tag_lists::create_list(&mut write, &Owner::Instance, name, "en")
        .await
        .unwrap();
    sakka_db::tag_lists::offer(&mut write, list, space)
        .await
        .unwrap();
    sakka_db::tag_lists::add_to_space(&mut write, list, space, None)
        .await
        .unwrap();
    write.commit().await.unwrap();
    list
}

/// A list owned by `space`.
async fn space_list(state: &AppState, name: &str, space: &str) -> ListId {
    let mut write = admin_write(state).await;
    let list =
        sakka_db::tag_lists::create_list(&mut write, &Owner::Space(space.to_owned()), name, "en")
            .await
            .unwrap();
    write.commit().await.unwrap();
    list
}

/// A tag of `list`'s General kind.
async fn general_tag(state: &AppState, list: ListId, name: &str) -> TagId {
    let kind = {
        let mut conn = state.pool.acquire().await.unwrap();
        sakka_db::tag_lists::kinds(&mut conn, list, "en")
            .await
            .unwrap()
            .into_iter()
            .find(|kind| kind.key == "general")
            .expect("a new list has its General kind")
            .id
    };
    let mut write = admin_write(state).await;
    let tag = sakka_db::tag_lists::create_tag(&mut write, list, kind, name, "en")
        .await
        .unwrap();
    write.commit().await.unwrap();
    tag
}

async fn alias(state: &AppState, list: ListId, tag: TagId, name: &str) {
    let mut write = admin_write(state).await;
    sakka_db::tag_lists::add_alias(&mut write, list, tag, name, "en")
        .await
        .unwrap();
    write.commit().await.unwrap();
}

/// The Rating tag with `canonical` name.
async fn rating_tag(pool: &sakka_db::Pool, canonical: &str) -> i64 {
    let mut conn = pool.acquire().await.unwrap();
    sakka_db::tag_lists::rating_options(&mut conn, "en")
        .await
        .unwrap()
        .into_iter()
        .find(|option| option.canonical == canonical)
        .unwrap_or_else(|| panic!("no Rating tag {canonical}"))
        .tag
        .0
}

/// Tag ids stored on `filename`, Rating included.
async fn stored_tags(pool: &sakka_db::Pool, filename: &str) -> Vec<i64> {
    let mut conn = pool.acquire().await.unwrap();
    sakka_db::tag_lists::media_tags_for(&mut conn, filename, "en")
        .await
        .unwrap()
        .into_iter()
        .map(|tag| tag.tag.0)
        .collect()
}

fn ids(values: &Value, field: &str) -> Vec<i64> {
    values
        .as_array()
        .unwrap_or_else(|| panic!("not an array: {values}"))
        .iter()
        .map(|value| value[field].as_i64().unwrap())
        .collect()
}

#[tokio::test]
async fn space_writer_tags_media() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-author", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;

    let (status, body) = put_tags(&state, "s/a.png", &token, json!({"add": [cat.0]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["tags"], "id"), vec![cat.0]);
    assert_eq!(body["can_edit"], true);

    let (status, body) = get_tags(&state, "s/a.png", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["tags"], "id"), vec![cat.0]);
    assert_eq!(body["tags"][0]["name"], "cat");
    assert_eq!(body["tags"][0]["list"], list.0);
    assert_eq!(body["tags"][0]["hue"], "grey");
    assert!(body["rating"].is_null());
    assert_eq!(body["rating_options"].as_array().unwrap().len(), 4);
    assert_eq!(stored_tags(&state.pool, "s/a.png").await, vec![cat.0]);
}

#[tokio::test]
async fn a_file_another_server_took_over_keeps_its_tags() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-author", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;

    let change = put_request("/media-tags/s/a.png", Some(&token), json!({"add": [cat.0]}));
    crate::api::media::tests::taken_over::assert_stopped(
        &state,
        ("media-tags-final", "tags-author"),
        change,
        "s/a.png",
    )
    .await;
    assert!(stored_tags(&state.pool, "s/a.png").await.is_empty());
}

#[tokio::test]
async fn space_reader_cannot_tag_media() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (reader, reader_token) = create_test_user(&state.pool, "tags-reader", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    grant_space_role(&state.pool, reader, "s", "reader").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;

    let (status, body) = put_tags(&state, "s/a.png", &reader_token, json!({"add": [cat.0]})).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert!(stored_tags(&state.pool, "s/a.png").await.is_empty());

    let (status, body) = get_tags(&state, "s/a.png", &reader_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_edit"], false);
}

#[tokio::test]
async fn non_member_of_public_space_cannot_read_tags() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (_, outsider_token) = create_test_user(&state.pool, "tags-outsider", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;

    let (hidden_status, hidden_body) = get_tags(&state, "s/a.png", &outsider_token).await;
    let (missing_status, missing_body) = get_tags(&state, "s/missing.png", &outsider_token).await;
    assert_eq!(hidden_status, StatusCode::NOT_FOUND);
    assert_eq!(missing_status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_body, missing_body);
}

#[tokio::test]
async fn instance_admin_reads_tags_in_public_space() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (_, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    instance_list_in(&state, "Topics", "s").await;

    let (status, body) = get_tags(&state, "s/a.png", &admin_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_edit"], false);
    // No edit right on the file, so no list to add from.
    assert_eq!(body["editable_lists"], json!([]));
}

#[tokio::test]
async fn instance_admin_cannot_read_tags_of_private_file_without_role() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (_, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), true).await;

    let (status, body) = get_tags(&state, "s/a.png", &admin_token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body, json!({"error": "Media file not found"}));
}

#[tokio::test]
async fn root_file_tags_read_by_uploader_and_admin_only() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, uploader_token) = create_test_user(&state.pool, "tags-a", Role::User).await;
    let (_, other_token) = create_test_user(&state.pool, "tags-b", Role::User).await;
    let (_, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    seed_file(&state, "root.png", Some(uploader), false).await;

    let (status, body) = get_tags(&state, "root.png", &uploader_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_edit"], true);
    let (status, body) = get_tags(&state, "root.png", &admin_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = get_tags(&state, "root.png", &other_token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

#[tokio::test]
async fn tag_from_list_space_does_not_use_is_404_without_list_id() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    seed_space(&state.pool, tmp.path(), "t", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-author", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let other = space_list(&state, "Characters", "t").await;
    let tag = general_tag(&state, other, "hero").await;

    let (status, body) = put_tags(&state, "s/a.png", &token, json!({"add": [tag.0]})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, json!({"error": "Tag not found"}));
    assert!(stored_tags(&state.pool, "s/a.png").await.is_empty());
}

#[tokio::test]
async fn rating_select_replaces_rating() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, token) = create_test_user(&state.pool, "tags-rater", Role::User).await;
    seed_file(&state, "rated.png", Some(uploader), false).await;
    let general = rating_tag(&state.pool, "general").await;
    let explicit = rating_tag(&state.pool, "explicit").await;

    let (status, body) = put_tags(&state, "rated.png", &token, json!({"add": [general]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rating"], general);
    let (status, body) = put_tags(&state, "rated.png", &token, json!({"add": [explicit]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (status, body) = get_tags(&state, "rated.png", &token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rating"], explicit);
    assert_eq!(body["tags"], json!([]));
    assert_eq!(
        ids(&body["rating_options"], "id"),
        vec![
            general,
            rating_tag(&state.pool, "sensitive").await,
            rating_tag(&state.pool, "questionable").await,
            explicit,
        ]
    );
    assert_eq!(stored_tags(&state.pool, "rated.png").await, vec![explicit]);
}

#[tokio::test]
async fn tag_options_match_alias() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-author", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let long_hair = general_tag(&state, list, "long hair").await;
    alias(&state, list, long_hair, "very long hair").await;

    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png"], "q": "very"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["options"], "tag"), vec![long_hair.0]);
    let option = &body["options"][0];
    assert_eq!(option["alias"], "very long hair");
    assert_eq!(option["name"], "long hair");
    assert_eq!(option["list"], list.0);
    assert_eq!(option["list_name"], "Topics");
    assert_eq!(option["hue"], "grey");

    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png"], "q": "   "}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"options": []}));
}

#[tokio::test]
async fn tag_options_only_from_editable_files() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    seed_space(&state.pool, tmp.path(), "t", "public").await;
    let (user, token) = create_test_user(&state.pool, "tags-mixed", Role::User).await;
    grant_space_role(&state.pool, user, "s", "author").await;
    grant_space_role(&state.pool, user, "t", "reader").await;
    seed_file(&state, "s/a.png", Some(user), false).await;
    seed_file(&state, "t/b.png", Some(user), false).await;
    let s_list = space_list(&state, "Cats of s", "s").await;
    let t_list = space_list(&state, "Cats of t", "t").await;
    let s_cat = general_tag(&state, s_list, "cat").await;
    general_tag(&state, t_list, "cat").await;

    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png", "t/b.png", "s/missing.png"], "q": "cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["options"], "tag"), vec![s_cat.0]);
    assert_eq!(ids(&body["options"], "list"), vec![s_list.0]);

    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["t/b.png"], "q": "cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"options": []}));
}

#[tokio::test]
async fn tag_options_leave_out_tags_every_file_has() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-carried", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    seed_file(&state, "s/b.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let mut longs = Vec::new();
    for n in 0..21 {
        longs.push(general_tag(&state, list, &format!("long {n:02}")).await.0);
    }
    let (status, body) = put_tags(&state, "s/a.png", &token, json!({"add": &longs[..20]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // a.png carries the first 20 matches, so the 21st is still offered.
    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png"], "q": "long"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["options"], "tag"), vec![longs[20]]);

    // b.png carries none of them, so each tag adds to one of the files.
    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png", "s/b.png"], "q": "long"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["options"], "tag"), longs[..20].to_vec());
}

#[tokio::test]
async fn tag_options_count_only_files_the_caller_can_edit() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    seed_space(&state.pool, tmp.path(), "t", "public").await;
    let (user, token) = create_test_user(&state.pool, "tags-reader", Role::User).await;
    grant_space_role(&state.pool, user, "s", "author").await;
    grant_space_role(&state.pool, user, "t", "reader").await;
    seed_file(&state, "s/a.png", Some(user), false).await;
    seed_file(&state, "t/b.png", None, false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;
    let (status, body) = put_tags(&state, "s/a.png", &token, json!({"add": [cat.0]})).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // t/b.png lacks "cat" but the caller cannot edit it, so it does not
    // count: offering "cat" would tell them what t/b.png carries.
    let (status, body) = post_options(
        &state,
        &token,
        json!({"filenames": ["s/a.png", "t/b.png"], "q": "cat"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!({"options": []}));
}

#[tokio::test]
async fn media_tags_put_body_limits() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, token) = create_test_user(&state.pool, "tags-limits", Role::User).await;
    seed_file(&state, "limits.png", Some(uploader), false).await;
    let general = rating_tag(&state.pool, "general").await;
    let too_many: Vec<i64> = (1..=101).collect();

    for body in [
        json!({"add": &too_many}),
        json!({"remove": &too_many}),
        json!({"add": [0]}),
        json!({"remove": [-3]}),
        json!({"add": [general], "remove": [general]}),
    ] {
        let (status, answer) = put_tags(&state, "limits.png", &token, body.clone()).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {answer}");
        assert_eq!(answer, json!({"error": "invalid tag change"}), "{body}");
    }
    assert!(stored_tags(&state.pool, "limits.png").await.is_empty());

    let (status, body) = put_tags(&state, "limits.png", &token, json!({})).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["rating"].is_null());
}

#[tokio::test]
async fn editable_lists_name_owner_space_only_for_space_admins() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (space_admin, space_admin_token) =
        create_test_user(&state.pool, "tags-space-admin", Role::User).await;
    let (author, author_token) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (admin, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    grant_space_role(&state.pool, space_admin, "s", "space-admin").await;
    grant_space_role(&state.pool, author, "s", "author").await;
    // Tagging needs a write role in the file's space, for instance admins too.
    grant_space_role(&state.pool, admin, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let places = space_list(&state, "Places", "s").await;
    let topics = instance_list_in(&state, "Topics", "s").await;

    let (status, body) = get_tags(&state, "s/a.png", &space_admin_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(ids(&body["editable_lists"], "id"), vec![places.0]);
    assert_eq!(body["editable_lists"][0]["name"], "Places");
    assert_eq!(body["editable_lists"][0]["space"], "s");

    let (status, body) = get_tags(&state, "s/a.png", &author_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["editable_lists"], json!([]));

    let (status, body) = get_tags(&state, "s/a.png", &admin_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lists = body["editable_lists"].as_array().unwrap();
    let topics_entry = lists
        .iter()
        .find(|list| list["id"] == topics.0)
        .unwrap_or_else(|| panic!("instance admin is offered Topics: {body}"));
    assert!(topics_entry["space"].is_null());
    assert!(
        lists.iter().all(|list| list["name"] != "Rating"),
        "Rating is never an editable list: {body}"
    );
}

#[tokio::test]
async fn space_reader_cannot_read_private_file_tags() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (reader, reader_token) = create_test_user(&state.pool, "tags-reader", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    grant_space_role(&state.pool, reader, "s", "reader").await;
    seed_file(&state, "s/private.png", Some(author), true).await;

    let (status, body) = get_tags(&state, "s/private.png", &reader_token).await;
    let (_, missing) = get_tags(&state, "s/missing.png", &reader_token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body, missing);
}

#[tokio::test]
async fn private_root_file_tags_hidden_from_instance_admin() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, uploader_token) = create_test_user(&state.pool, "tags-a", Role::User).await;
    let (_, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    seed_file(&state, "private.png", Some(uploader), true).await;

    let (status, body) = get_tags(&state, "private.png", &admin_token).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let (status, body) = get_tags(&state, "private.png", &uploader_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn editable_lists_leave_out_lists_of_unseen_spaces() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    seed_space(&state.pool, tmp.path(), "u", "unlisted").await;
    let (admin, admin_token) = create_test_user(&state.pool, "tags-admin", Role::Admin).await;
    grant_space_role(&state.pool, admin, "s", "author").await;
    seed_file(&state, "s/a.png", Some(admin), false).await;
    let topics = instance_list_in(&state, "Topics", "s").await;
    let hidden = space_list(&state, "Unlisted", "u").await;
    let mut write = admin_write(&state).await;
    sakka_db::tag_lists::offer(&mut write, hidden, "s")
        .await
        .unwrap();
    sakka_db::tag_lists::add_to_space(&mut write, hidden, "s", None)
        .await
        .unwrap();
    write.commit().await.unwrap();

    let (status, body) = get_tags(&state, "s/a.png", &admin_token).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["can_edit"], true);
    assert_eq!(ids(&body["editable_lists"], "id"), vec![topics.0]);
    assert!(!body.to_string().contains("\"u\""), "{body}");
}

#[tokio::test]
async fn non_member_put_answers_hidden_and_missing_alike() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "private").await;
    let (author, _) = create_test_user(&state.pool, "tags-author", Role::User).await;
    let (_, outsider_token) = create_test_user(&state.pool, "tags-outsider", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/a.png", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;

    let change = json!({"add": [cat.0]});
    let (hidden_status, hidden) =
        put_tags(&state, "s/a.png", &outsider_token, change.clone()).await;
    let (missing_status, missing) =
        put_tags(&state, "s/missing.png", &outsider_token, change).await;
    assert_eq!(hidden_status, StatusCode::NOT_FOUND, "{hidden}");
    assert_eq!(missing_status, StatusCode::NOT_FOUND, "{missing}");
    assert_eq!(hidden, missing);
    assert!(stored_tags(&state.pool, "s/a.png").await.is_empty());
}

#[tokio::test]
async fn tag_change_and_search_limits_at_the_boundary() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, token) = create_test_user(&state.pool, "tags-limits", Role::User).await;
    seed_file(&state, "limits.png", Some(uploader), false).await;

    // 100 ids pass the size check; unknown ids then answer 404.
    let hundred: Vec<i64> = (1_000_001..=1_000_100).collect();
    let (status, body) = put_tags(&state, "limits.png", &token, json!({"add": &hundred})).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");

    let invalid = json!({"error": "invalid tag search"});
    let too_many: Vec<String> = (0..5_001).map(|index| format!("f{index}.png")).collect();
    let most: Vec<String> = (0..5_000).map(|index| format!("f{index}.png")).collect();
    for body in [
        json!({"filenames": [], "q": "cat"}),
        json!({"filenames": &too_many, "q": "cat"}),
        json!({"filenames": ["limits.png"], "q": "x".repeat(201)}),
    ] {
        let (status, answer) = post_options(&state, &token, body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{answer}");
        assert_eq!(answer, invalid);
    }
    let (status, answer) = post_options(
        &state,
        &token,
        json!({"filenames": &most, "q": "x".repeat(200)}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer, json!({"options": []}));
}

#[tokio::test]
async fn a_video_keeps_its_encodes_when_its_tags_change() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "s", "public").await;
    let (author, token) = create_test_user(&state.pool, "tags-film", Role::User).await;
    grant_space_role(&state.pool, author, "s", "author").await;
    seed_file(&state, "s/clip.mov", Some(author), false).await;
    let list = instance_list_in(&state, "Topics", "s").await;
    let cat = general_tag(&state, list, "cat").await;
    sakka_db::test_support::baitai_jobs::finish_video(&state.pool, "s/clip.mov", "local")
        .await
        .unwrap();

    for change in [json!({"add": [cat.0]}), json!({"remove": [cat.0]})] {
        let (status, body) = put_tags(&state, "s/clip.mov", &token, change.clone()).await;
        assert_eq!(status, StatusCode::OK, "{change}: {body}");
        let encode = sakka_db::baitai_jobs::video_variant(&state.pool, "s/clip.mov")
            .await
            .unwrap();
        assert_eq!(encode, Some(true), "{change}");
    }
}

#[tokio::test]
async fn a_video_keeps_its_encodes_when_a_tag_change_is_refused() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (uploader, token) = create_test_user(&state.pool, "tags-film", Role::User).await;
    seed_file(&state, "clip.mov", Some(uploader), false).await;
    sakka_db::test_support::baitai_jobs::finish_video(&state.pool, "clip.mov", "local")
        .await
        .unwrap();

    let deleted_tag = i64::from(i32::MAX);
    let (status, body) = put_tags(&state, "clip.mov", &token, json!({"add": [deleted_tag]})).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let encode = sakka_db::baitai_jobs::video_variant(&state.pool, "clip.mov")
        .await
        .unwrap();
    assert_eq!(encode, Some(true));
}

#[tokio::test]
async fn a_database_error_in_a_tag_change_leaves_the_file_readable() {
    use sakka_db::media::uploads;
    for used_before in [false, true] {
        let tmp = TempDir::new().unwrap();
        let state = make_state(tmp.path()).await;
        let pool = &state.pool;
        seed_space(pool, tmp.path(), "s", "public").await;
        let (author, token) = create_test_user(pool, "tags-author", Role::User).await;
        grant_space_role(pool, author, "s", "author").await;
        seed_file(&state, "s/a.mov", Some(author), false).await;
        sakka_db::test_support::baitai_jobs::finish_video(pool, "s/a.mov", "local")
            .await
            .unwrap();
        let list = instance_list_in(&state, "Topics", "s").await;
        let cat = general_tag(&state, list, "cat").await;
        if used_before {
            // The record a move to another storage leaves on the name.
            sqlx::query(
                "INSERT INTO media_uploads
                 (filename, token, uploaded_by, pending, verified, retain_authority)
                 VALUES ('s/a.mov', 'earlier', $1, FALSE, TRUE, TRUE)",
            )
            .bind(author)
            .execute(pool)
            .await
            .unwrap();
        }
        let encodes = "automatic_video_variants";
        sakka_db::test_support::reject_write(pool, encodes, "UPDATE").await;
        let change = json!({"add": [cat.0]});
        let (status, body) = put_tags(&state, "s/a.mov", &token, change.clone()).await;
        assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
        assert!(stored_tags(pool, "s/a.mov").await.is_empty());

        // The claim is ended in a task of its own.
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            while uploads::read_blocked(pool, "s/a.mov").await.unwrap() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("the file stays blocked, used before: {used_before}"));
        sakka_db::test_support::allow_write(pool, encodes, "UPDATE").await;
        let (status, body) = put_tags(&state, "s/a.mov", &token, change).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
}
