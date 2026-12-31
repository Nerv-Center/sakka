//! Share links whose maker loses the right to make them. A link belongs to
//! the account that made it: disabling the account, deleting it or taking
//! its system admin role away ends its links, and giving the access back
//! does not restore them.
//!
//! Each test gives two admins access to the private post, makes one link as
//! the admin that is about to lose access and one as the other, and asserts
//! that only the first stops opening the post. A link made with the instance
//! token belongs to no account, so it outlives every one of them.

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use serde_json::json;

use super::share_link::{open, share_path};
use super::{CATEGORY, POST, SPACE, seed_private_post};
use crate::api::admission_attacks::{GLOBAL_TOKEN, Harness, LOCAL, request, session_for};
use sakka_db::users::Role;

struct Links {
    maker: i64,
    of_maker: String,
    of_other_admin: String,
}

/// Make a link for the private post as `user`.
async fn make_link(h: &Harness, user: i64) -> String {
    let session = session_for(h.pool(), user).await;
    send_for_link(h, link_request(Some(&session))).await
}

/// Make a link for the private post with the instance token.
async fn make_link_with_instance_token(h: &Harness) -> String {
    let mut make = link_request(None);
    make.headers_mut().insert(
        header::AUTHORIZATION,
        format!("Bearer {GLOBAL_TOKEN}").parse().unwrap(),
    );
    send_for_link(h, make).await
}

fn link_request(session: Option<&str>) -> Request<Body> {
    request(
        Method::POST,
        &share_path(),
        LOCAL,
        session,
        Some(json!({"ttl_hours": 24})),
    )
}

async fn send_for_link(h: &Harness, make: Request<Body>) -> String {
    let reply = h.send(make).await;
    assert_eq!(
        reply.status,
        StatusCode::OK,
        "making a link: {}",
        reply.body
    );
    reply.json()["url"].as_str().expect("link url").to_owned()
}

async fn assert_opens(h: &Harness, url: &str, whose: &str) {
    let reply = open(h, url).await;
    assert!(
        reply.status == StatusCode::OK && reply.body.contains("Synthetic private post"),
        "the link of {whose} does not open the post: {} {}",
        reply.status,
        reply.body
    );
}

async fn assert_ended(h: &Harness, url: &str, when: &str) {
    let reply = open(h, url).await;
    assert!(
        matches!(reply.status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND)
            && !reply.body.contains("Synthetic private post"),
        "the maker's link still answers {when}: {} {}",
        reply.status,
        reply.body
    );
}

async fn two_links(h: &Harness) -> Links {
    seed_private_post(h).await;
    let maker = h.user("link-maker", Role::Admin).await;
    let other = h.user("other-admin", Role::Admin).await;
    for admin in [maker, other] {
        change_as_operator(
            h,
            Method::POST,
            &format!("/admin/posts/{SPACE}/{CATEGORY}/{POST}/access"),
            Some(json!({"user_id": admin})),
        )
        .await;
    }
    let links = Links {
        maker,
        of_maker: make_link(h, maker).await,
        of_other_admin: make_link(h, other).await,
    };
    assert_opens(h, &links.of_maker, "the maker").await;
    assert_other_opens(h, &links).await;
    links
}

async fn assert_other_opens(h: &Harness, links: &Links) {
    assert_opens(h, &links.of_other_admin, "another admin").await;
}

async fn change_as_operator(
    h: &Harness,
    method: Method,
    uri: &str,
    body: Option<serde_json::Value>,
) {
    let reply = h.operator(method.clone(), uri, body).await;
    assert!(
        reply.status.is_success(),
        "{method} {uri}: {} {}",
        reply.status,
        reply.body
    );
}

#[tokio::test]
async fn disabling_an_account_ends_its_share_links_for_good() {
    let h = Harness::new().await;
    let links = two_links(&h).await;
    let access = format!("/admin/users/{}/access", links.maker);

    change_as_operator(&h, Method::PATCH, &access, Some(json!({"disabled": true}))).await;
    assert_ended(&h, &links.of_maker, "after its account was disabled").await;
    assert_other_opens(&h, &links).await;

    change_as_operator(&h, Method::PATCH, &access, Some(json!({"disabled": false}))).await;
    assert_ended(&h, &links.of_maker, "after its account was enabled again").await;

    let new = make_link(&h, links.maker).await;
    assert_opens(&h, &new, "the enabled maker").await;
}

#[tokio::test]
async fn taking_the_admin_role_ends_the_share_links_an_account_made() {
    let h = Harness::new().await;
    let links = two_links(&h).await;
    let role = format!("/admin/users/{}/role", links.maker);

    change_as_operator(&h, Method::PATCH, &role, Some(json!({"role": "user"}))).await;
    assert_ended(&h, &links.of_maker, "after its admin role was removed").await;
    assert_other_opens(&h, &links).await;

    change_as_operator(&h, Method::PATCH, &role, Some(json!({"role": "admin"}))).await;
    assert_ended(&h, &links.of_maker, "after its admin role was given back").await;
}

#[tokio::test]
async fn deleting_an_account_ends_its_share_links() {
    let h = Harness::new().await;
    let links = two_links(&h).await;

    change_as_operator(
        &h,
        Method::DELETE,
        &format!("/admin/users/{}", links.maker),
        None,
    )
    .await;
    assert_ended(&h, &links.of_maker, "after its account was deleted").await;
    assert_other_opens(&h, &links).await;
}

async fn set_visibility(h: &Harness, from: &str, to: &str) {
    let changed = sqlx::query(sakka_db::sq(
        "UPDATE posts SET visibility = $1 WHERE space = $2 AND category = $3 AND slug = $4",
    ))
    .bind(to)
    .bind(SPACE)
    .bind(CATEGORY)
    .bind(POST)
    .execute(h.pool())
    .await
    .unwrap();
    assert_eq!(changed.rows_affected(), 1);
    let folder = h.state.project_dir.join("content").join(SPACE);
    let file = folder.join(CATEGORY).join(format!("{POST}.typ"));
    let text = std::fs::read_to_string(&file).unwrap();
    let (from, to) = (
        format!("visibility = \"{from}\""),
        format!("visibility = \"{to}\""),
    );
    assert!(text.contains(&from), "{text}");
    std::fs::write(&file, text.replace(&from, &to)).unwrap();
}

/// The instance token can share only a post it can read, and it can hold no
/// access to a private one. Its link matters once the post turns private.
#[tokio::test]
async fn a_share_link_made_with_the_instance_token_outlives_an_account() {
    let h = Harness::new().await;
    let links = two_links(&h).await;
    set_visibility(&h, "private", "public").await;
    let of_token = make_link_with_instance_token(&h).await;
    set_visibility(&h, "public", "private").await;
    let post = of_token.split_once('?').expect("link with a token").0;
    assert_eq!(open(&h, post).await.status, StatusCode::NOT_FOUND);
    assert_opens(&h, &of_token, "the instance token").await;
    let account = format!("/admin/users/{}", links.maker);

    let access = format!("{account}/access");
    change_as_operator(&h, Method::PATCH, &access, Some(json!({"disabled": true}))).await;
    assert_opens(&h, &of_token, "the instance token").await;

    change_as_operator(&h, Method::DELETE, &account, None).await;
    assert_ended(&h, &links.of_maker, "after its account was deleted").await;
    assert_opens(&h, &of_token, "the instance token").await;
}

/// Links made before the server stored who made them carry no maker. They
/// keep the end their token names.
#[tokio::test]
async fn a_share_link_without_a_stored_maker_still_opens_the_post() {
    let h = Harness::new().await;
    seed_private_post(&h).await;
    let nonce = sakka_db::post_access::ensure_share_nonce(h.pool(), SPACE, CATEGORY, POST)
        .await
        .unwrap();
    let token = token_without_maker(&h, &nonce, super::now() + 3600);
    let url = format!(
        "/api/spaces/{SPACE}/{}/posts/{}?token={token}",
        CATEGORY, POST
    );
    assert_opens(&h, &url, "an unknown maker").await;
}

fn token_without_maker(h: &Harness, nonce: &str, expires_at: u64) -> String {
    sakka_auth::share_token::create_share_token(
        h.state.share_secret.as_bytes(),
        &format!("{SPACE}/{}/{}", CATEGORY, POST),
        nonce,
        None,
        expires_at,
    )
}
