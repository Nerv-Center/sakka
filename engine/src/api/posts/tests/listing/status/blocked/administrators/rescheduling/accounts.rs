//! Whoever sets or confirms the time of a post counts like its author from then
//! on: disabling that account blocks the post.
use super::*;
use sakka_db::{
    grant_authority::GrantActor,
    users::{AccessUpdate, set_disabled_authorized},
};

async fn account(state: &AppState, name: &str) -> i64 {
    sqlx::query_scalar("SELECT id FROM users WHERE username=$1")
        .bind(name)
        .fetch_one(&state.pool)
        .await
        .unwrap()
}

async fn disable(state: &AppState, name: &str, disabled: bool) {
    let id = account(state, name).await;
    let update = set_disabled_authorized(&state.pool, id, disabled, GrantActor::GlobalToken)
        .await
        .unwrap();
    assert_eq!(update, AccessUpdate::Applied, "{name}");
}

/// The name of the account that set the time of `slug` in `space`.
async fn scheduled_by(state: &AppState, space: &str, slug: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT u.username FROM posts p LEFT JOIN users u ON u.id=p.scheduled_by \
         WHERE p.space=$1 AND p.slug=$2",
    )
    .bind(space)
    .bind(slug)
    .fetch_one(&state.pool)
    .await
    .unwrap()
}

/// An article, a wiki page and a note: an administrator confirms the blocked
/// time and is disabled, then the author confirms it, then another
/// administrator does and is disabled, then the author publishes.
#[tokio::test]
async fn a_page_is_blocked_when_the_account_that_confirmed_its_time_is_disabled() {
    for space in SPACES {
        let house = house().await;
        let pool = &house.state.pool;
        // The last administrator cannot be disabled.
        house.user("last", Role::Admin, None).await;
        let first = house.user("first", Role::Admin, Some("editor")).await;
        let second = house.user("second", Role::Admin, Some("editor")).await;
        let uri = uri(space, "blocked");
        let confirm = |token: String| {
            let (house, uri) = (&house, &uri);
            async move {
                house
                    .save(&token, uri, schedule("blocked", DUE), StatusCode::OK)
                    .await;
            }
        };
        confirm(first).await;
        grant_space_role(pool, house.author, space, "author").await;
        house.assert_state(space, "blocked", "scheduled").await;

        disable(&house.state, "first", true).await;
        house
            .assert_state(space, "blocked", "scheduleBlocked")
            .await;
        disable(&house.state, "first", false).await;
        house
            .assert_state(space, "blocked", "scheduleBlocked")
            .await;

        confirm(house.author_token.clone()).await;
        house.assert_state(space, "blocked", "scheduled").await;
        disable(&house.state, "first", true).await;
        house.assert_state(space, "blocked", "scheduled").await;

        sakka_db::permissions::delete(pool, house.author, space)
            .await
            .unwrap();
        confirm(second).await;
        grant_space_role(pool, house.author, space, "author").await;
        house.assert_state(space, "blocked", "scheduled").await;
        disable(&house.state, "second", true).await;
        house
            .assert_state(space, "blocked", "scheduleBlocked")
            .await;

        let publish = form("blocked", "");
        house
            .save(&house.author_token, &uri, publish, StatusCode::OK)
            .await;
        house.assert_state(space, "blocked", "published").await;
    }
}

/// Setting, changing or confirming a time names the account, and removing the
/// time drops it. A save that keeps the time, and a file that brings one, name
/// nobody.
#[tokio::test]
async fn a_time_names_the_account_that_set_it() {
    let house = house().await;
    let state = &house.state;
    grant_space_role(&state.pool, house.author, "wiki", "author").await;
    let author = Some("author".to_owned());
    let mut page = form("fresh", DUE);
    page["slug"] = json!("fresh");
    let mut plain = form("plain", "");
    plain["slug"] = json!("plain");
    for page in [page, plain] {
        let create = crate::api::rbac_http_test::post_request(
            "/api/spaces/wiki/general/posts",
            Some(&house.author_token),
            page,
        );
        request(state, create, StatusCode::OK).await;
    }
    assert_eq!(scheduled_by(state, "wiki", "fresh").await, author);
    assert_eq!(scheduled_by(state, "wiki", "plain").await, None);

    assert_eq!(scheduled_by(state, "wiki", "blocked").await, None);
    for (body, expected) in [
        (form("blocked", DUE), None),
        (schedule("blocked", DUE), author.clone()),
        (json!({"title": "Edited"}), author.clone()),
        (json!({"publish_at": ""}), None),
        (json!({"publish_at": NEW}), author.clone()),
    ] {
        let uri = uri("wiki", "blocked");
        house
            .save(&house.author_token, &uri, body.clone(), StatusCode::OK)
            .await;
        assert_eq!(
            scheduled_by(state, "wiki", "blocked").await,
            expected,
            "{body}"
        );
    }

    let content = state.project_dir.join("content");
    let file = content.join("wiki/general/blocked.typ");
    let raw = std::fs::read_to_string(&file).unwrap();
    assert!(raw.contains(NEW));
    std::fs::write(&file, raw.replace(NEW, DUE)).unwrap();
    sqlx::query("UPDATE posts SET file_mtime=0")
        .execute(&state.pool)
        .await
        .unwrap();
    sakka_db::posts::sync_from_dir(&state.pool, &content)
        .await
        .unwrap();
    assert_eq!(scheduled_by(state, "wiki", "blocked").await, None);
}

/// A draft waits for no time, so its time names nobody. Whoever turns the draft
/// off while the time is still to come makes it count.
#[tokio::test]
async fn a_draft_names_nobody_until_it_is_scheduled() {
    const PASSED: &str = "2020-01-01T00:00:00Z";
    let house = house().await;
    let state = &house.state;
    grant_space_role(&state.pool, house.author, "wiki", "author").await;
    let author = Some("author".to_owned());
    let mut page = form("fresh", DUE);
    page["slug"] = json!("fresh");
    page["draft"] = json!(true);
    let create = crate::api::rbac_http_test::post_request(
        "/api/spaces/wiki/general/posts",
        Some(&house.author_token),
        page,
    );
    request(state, create, StatusCode::OK).await;
    assert_eq!(scheduled_by(state, "wiki", "fresh").await, None);
    for (body, expected) in [
        (json!({"draft": false, "publish_at": DUE}), author.clone()),
        (json!({"draft": true}), None),
        (json!({"publish_at": NEW}), None),
        (json!({"draft": false, "publish_at": NEW}), author.clone()),
        (json!({"draft": true, "publish_at": DUE}), None),
        (json!({"publish_at": PASSED}), None),
        (json!({"draft": false, "publish_at": PASSED}), None),
    ] {
        let uri = uri("wiki", "fresh");
        house
            .save(&house.author_token, &uri, body.clone(), StatusCode::OK)
            .await;
        assert_eq!(
            scheduled_by(state, "wiki", "fresh").await,
            expected,
            "{body}"
        );
    }
}

/// The same for a post of the new editor, whose schedule names the account that
/// asked for it: its author is disabled, an administrator schedules it again and
/// is disabled, and the author, enabled again, schedules it.
#[tokio::test]
async fn an_editor_post_is_blocked_when_the_account_that_scheduled_it_is_disabled() {
    let mut desk = desk().await;
    desk.expect("edited", "scheduleBlocked").await;
    // The last administrator cannot be disabled.
    create_test_user(&desk.state.pool, "last", Role::Admin).await;
    let (admin_id, admin) = create_test_user(&desk.state.pool, "admin", Role::Admin).await;
    grant_space_role(&desk.state.pool, admin_id, "news", "editor").await;
    let uri = format!("/api/post-documents/{}", desk.record.post_id);
    let name: String = sqlx::query_scalar("SELECT username FROM users WHERE id=$1")
        .bind(desk.owner)
        .fetch_one(&desk.state.pool)
        .await
        .unwrap();

    let version = desk.get(Some(&admin), &uri).await["schedule"]["version"].clone();
    let author = std::mem::replace(&mut desk.token, admin);
    desk.schedule(version.as_str(), DUE).await;
    desk.token = author;
    desk.expect("edited", "scheduled").await;

    disable(&desk.state, "admin", true).await;
    desk.expect("edited", "scheduleBlocked").await;
    let version = desk.get(Some(&desk.token), &uri).await["schedule"]["version"].clone();
    desk.schedule(version.as_str(), DUE).await;
    desk.expect("edited", "scheduled").await;

    disable(&desk.state, &name, true).await;
    let state: String =
        sqlx::query_scalar("SELECT state FROM post_document_schedules WHERE post_id=$1")
            .bind(&desk.record.post_id)
            .fetch_one(&desk.state.pool)
            .await
            .unwrap();
    assert_eq!(state, "blocked");
}
