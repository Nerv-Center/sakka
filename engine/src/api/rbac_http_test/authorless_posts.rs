//! Deleting an account that authored posts keeps the posts without an author.
use super::*;

fn delete_request(uri: &str, token: &str) -> Request<Body> {
    Request::builder()
        .method("DELETE")
        .uri(uri)
        .header("cookie", format!("sakka_session={token}"))
        .body(Body::empty())
        .unwrap()
}

async fn author_of(pool: &sakka_db::Pool, space: &str, slug: &str) -> Option<Option<i64>> {
    sqlx::query_scalar(sakka_db::sq(
        "SELECT author_id FROM posts WHERE space=$1 AND category='general' AND slug=$2",
    ))
    .bind(space)
    .bind(slug)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn admin_deletes_account_that_authored_posts() {
    let tmp = TempDir::new().unwrap();
    let state = make_state(tmp.path()).await;
    let (_, admin) = create_test_user(
        &state.pool,
        "authorless-admin",
        sakka_db::users::Role::Admin,
    )
    .await;
    let (writer, _) = create_test_user(
        &state.pool,
        "authorless-writer",
        sakka_db::users::Role::User,
    )
    .await;
    seed_space(&state.pool, tmp.path(), "authorless", "public").await;
    grant_space_role(&state.pool, writer, "authorless", "author").await;
    for slug in ["first-post", "second-post"] {
        seed_post_with_file(
            &state.pool,
            tmp.path(),
            "authorless",
            "general",
            slug,
            writer,
            false,
            "public",
        )
        .await;
    }

    let resp = router(state.clone())
        .oneshot(delete_request(&format!("/admin/users/{writer}"), &admin))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(
        sakka_db::users::find_by_id(&state.pool, writer)
            .await
            .unwrap()
            .is_none()
    );
    for slug in ["first-post", "second-post"] {
        assert_eq!(
            author_of(&state.pool, "authorless", slug).await,
            Some(None),
            "{slug} must stay with no author"
        );
    }
}

const SPACE: &str = "authorless-reads";
const WRITER: &str = "vanished-writer";
const WRITER_NAME: &str = "Zebulon Quillfeather";

/// A space with one public post by a writer whose account was then deleted.
async fn authorless_site(tmp: &TempDir) -> (Arc<crate::serve::AppState>, i64, String) {
    let state = make_state(tmp.path()).await;
    let (admin_id, admin) =
        create_test_user(&state.pool, "reads-admin", sakka_db::users::Role::Admin).await;
    let (writer, _) = create_test_user(&state.pool, WRITER, sakka_db::users::Role::User).await;
    sqlx::query(sakka_db::sq("UPDATE users SET display_name=$1 WHERE id=$2"))
        .bind(WRITER_NAME)
        .bind(writer)
        .execute(&state.pool)
        .await
        .unwrap();
    seed_space(&state.pool, tmp.path(), SPACE, "public").await;
    grant_space_role(&state.pool, admin_id, SPACE, "space-admin").await;
    grant_space_role(&state.pool, writer, SPACE, "author").await;
    seed_post_with_file(
        &state.pool,
        tmp.path(),
        SPACE,
        "general",
        "orphan",
        writer,
        false,
        "public",
    )
    .await;
    let resp = router(state.clone())
        .oneshot(delete_request(&format!("/admin/users/{writer}"), &admin))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    (state, admin_id, admin)
}

async fn read(state: &Arc<crate::serve::AppState>, uri: &str, token: Option<&str>) -> String {
    let resp = router(state.clone())
        .oneshot(get_request(uri, token))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "GET {uri}");
    String::from_utf8(body_bytes(resp).await.to_vec()).unwrap()
}

/// The post of a deleted account stays on every list and page that showed it,
/// and public responses carry no name of the deleted account.
#[tokio::test]
async fn authorless_post_stays_listed_without_author_name() {
    let tmp = TempDir::new().unwrap();
    let (state, _, admin) = authorless_site(&tmp).await;
    let public = [
        format!("/spaces/{SPACE}/general/posts/orphan"),
        format!("/spaces/{SPACE}/general/posts/orphan/contributors"),
        format!("/spaces/{SPACE}/general/posts"),
        "/posts".to_string(),
    ];
    for uri in &public {
        let body = read(&state, uri, None).await;
        if !uri.ends_with("/contributors") {
            assert!(
                body.contains("orphan"),
                "GET {uri} leaves out the post: {body}"
            );
        }
        assert!(
            !body.contains(WRITER) && !body.contains(WRITER_NAME),
            "GET {uri} names the deleted account: {body}"
        );
    }
    for uri in [
        format!("/spaces/{SPACE}/posts"),
        format!("/spaces/{SPACE}/posts/light"),
        "/posts/readable".to_string(),
    ] {
        let body = read(&state, &uri, Some(&admin)).await;
        assert!(
            body.contains("orphan"),
            "admin GET {uri} leaves out the post: {body}"
        );
    }
}

/// No author matches a NULL author: a space author who did not write the post
/// cannot edit it, an administrator can.
#[tokio::test]
async fn only_admin_edits_authorless_post() {
    let tmp = TempDir::new().unwrap();
    let (state, _, admin) = authorless_site(&tmp).await;
    let (other, other_token) =
        create_test_user(&state.pool, "other-author", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, other, SPACE, "author").await;
    let uri = format!("/spaces/{SPACE}/general/posts/orphan");

    let refused = router(state.clone())
        .oneshot(put_request(
            &uri,
            Some(&other_token),
            serde_json::json!({ "title": "Taken over" }),
        ))
        .await
        .unwrap();
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let file = tmp
        .path()
        .join(format!("content/{SPACE}/general/orphan.typ"));
    assert!(
        !std::fs::read_to_string(&file)
            .unwrap()
            .contains("Taken over")
    );

    let edited = router(state.clone())
        .oneshot(put_request(
            &uri,
            Some(&admin),
            serde_json::json!({ "title": "Kept by admin" }),
        ))
        .await
        .unwrap();
    assert_eq!(edited.status(), StatusCode::OK);
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .contains("Kept by admin")
    );
    assert_eq!(author_of(&state.pool, SPACE, "orphan").await, Some(None));
}
