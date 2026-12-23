//! Disabling the account of a post's author or taking its role in the space
//! changes nothing in the post, so an open investigation of it goes on.
//! Deleting the account ends it, because the post loses its author.

use super::*;

#[derive(Clone, Copy, Debug)]
enum Loss {
    AccountDisabled,
    RoleRemoved,
}

#[tokio::test]
async fn an_investigation_of_a_scheduled_post_outlives_its_authors_access() {
    for loss in [Loss::AccountDisabled, Loss::RoleRemoved] {
        investigate_across(loss).await;
    }
}

async fn investigate_across(loss: Loss) {
    let f = Fixture::new().await;
    // Only an administrator of the private space may take a role in it.
    let (keeper, keeper_token) = create_test_user(&f.state.pool, "keeper", Role::User).await;
    sakka_db::permissions::set(&f.state.pool, keeper, "vault", "space-admin")
        .await
        .unwrap();
    sqlx::query("UPDATE posts SET publish_at='2999-01-01T00:00:00Z' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let grant = f.grant("/blogs/vault/general/secret/").await;
    let content = format!(
        "/admin/investigations/{}/content",
        grant["id"].as_str().unwrap()
    );
    let author: i64 = sqlx::query_scalar("SELECT author_id FROM posts WHERE slug='secret'")
        .fetch_one(&f.state.pool)
        .await
        .unwrap();

    let (token, method, path, body) = match loss {
        Loss::AccountDisabled => (
            &f.token,
            "PATCH",
            format!("/admin/users/{author}/access"),
            serde_json::json!({"disabled": true}),
        ),
        Loss::RoleRemoved => (
            &keeper_token,
            "DELETE",
            format!("/admin/spaces/vault/permissions/{author}"),
            serde_json::Value::Null,
        ),
    };
    let (status, _, body) = f.send(Some(token), method, &path, body).await;
    assert!(
        status.is_success(),
        "{loss:?}: {status} {}",
        String::from_utf8_lossy(&body)
    );
    let blocked: bool =
        sqlx::query_scalar("SELECT access_lost_at IS NOT NULL FROM posts WHERE slug='secret'")
            .fetch_one(&f.state.pool)
            .await
            .unwrap();
    assert!(blocked, "{loss:?}: the post is not blocked");

    let view = || f.send(Some(&f.token), "GET", &content, serde_json::json!({}));
    assert_eq!(view().await.0, StatusCode::OK, "{loss:?}");

    sqlx::query("UPDATE posts SET title='Changed' WHERE slug='secret'")
        .execute(&f.state.pool)
        .await
        .unwrap();
    assert_eq!(
        view().await.0,
        StatusCode::GONE,
        "{loss:?}, then a change to the post"
    );
}
