//! Actual-router checks that portable case aliases cannot select mutable managed exports.
use super::*;
use crate::api::rbac_http_test::{create_test_user, get_request, grant_space_role, seed_space};
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

fn route(category: &str, slug: Option<&str>) -> String {
    let mut url = url::Url::parse("http://localhost").unwrap();
    url.set_path(&match slug {
        Some(slug) => format!("/spaces/news/{category}/posts/{slug}"),
        None => format!("/spaces/news/{category}/posts"),
    });
    url.path().into()
}

#[derive(Clone, Copy)]
enum Check {
    Read,
    List,
    Write,
}

async fn check_alias(
    category: &str,
    slug: &str,
    alias_category: &str,
    alias_slug: &str,
    check: Check,
) {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    seed_space(&state.pool, tmp.path(), "news", "public").await;
    let (uid, token) =
        create_test_user(&state.pool, "alias-owner", sakka_db::users::Role::User).await;
    grant_space_role(&state.pool, uid, "news", "author").await;
    create_post_on_disk(tmp.path(), "news", category, slug);
    create_post_in_db(&state.pool, "news", category, slug, uid).await;
    let path = tmp
        .path()
        .join("content/news")
        .join(category)
        .join(format!("{slug}.typ"));
    let raw = std::fs::read_to_string(&path).unwrap();
    let actor = sakka_db::post_documents::DocumentActor::without_credential(uid);
    let location = sakka_db::post_documents::PostLocation {
        space: "news".into(),
        category: category.into(),
        slug: slug.into(),
    };
    sakka_db::post_documents::adopt_legacy_post(
        &state.pool,
        &actor,
        &location,
        &raw,
        chrono::Utc::now(),
    )
    .await
    .unwrap();
    let private = raw
        .replace("Test Post", "PRIVATE EXTERNAL B")
        .replace("= Test", "PRIVATE BODY B");
    std::fs::write(&path, &private).unwrap();
    // On a case-sensitive host this is a distinct export; portable route protection still applies.
    let alias_path = if cfg!(windows) && alias_category.ends_with(['.', ' ']) {
        // Win32 directory aliases already address the original file. Rust's
        // extended-path writes need not accept every spelling Win32 resolves.
        path.clone()
    } else {
        let alias_dir = tmp.path().join("content/news").join(alias_category);
        std::fs::create_dir_all(&alias_dir).unwrap();
        let alias_path = alias_dir.join(format!("{alias_slug}.typ"));
        std::fs::write(&alias_path, &private).unwrap();
        alias_path
    };
    let router = crate::api::router(state.clone());
    if matches!(check, Check::Read) {
        for (cat, name) in [
            (alias_category, slug),
            (category, alias_slug),
            (alias_category, alias_slug),
        ] {
            let response = router
                .clone()
                .oneshot(get_request(&route(cat, Some(name)), None))
                .await
                .unwrap();
            let status = response.status();
            let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            let text = std::str::from_utf8(&bytes).unwrap();
            assert!(
                !text.contains("PRIVATE"),
                "alias response leaked mutable bytes: {text}"
            );
            assert!(
                matches!(
                    status,
                    StatusCode::OK
                        | StatusCode::NOT_FOUND
                        | StatusCode::CONFLICT
                        | StatusCode::BAD_REQUEST
                ),
                "alias read: {status} {text}"
            );
            if status == StatusCode::OK {
                let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body["title"], "Test Post");
            }
        }
    }
    if matches!(check, Check::List) {
        let response = router
            .clone()
            .oneshot(get_request(&route(alias_category, None), None))
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
        assert!(
            !std::str::from_utf8(&bytes).unwrap().contains("PRIVATE"),
            "alias category leaked mutable metadata"
        );
        assert!(matches!(
            status,
            StatusCode::OK | StatusCode::NOT_FOUND | StatusCode::CONFLICT | StatusCode::BAD_REQUEST
        ));
    }
    if matches!(check, Check::Write) {
        for method in ["PUT", "DELETE", "POST"] {
            let uri = if method == "POST" {
                format!("{}/move", route(alias_category, Some(alias_slug)))
            } else {
                route(alias_category, Some(alias_slug))
            };
            let request = Request::builder().method(method).uri(uri)
            .header("content-type", "application/json")
            .header("cookie", format!("sakka_session={token}"))
            .body(Body::from(serde_json::json!({"title":"Changed","target_space":"news","target_category":"general"}).to_string())).unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert!(
                matches!(response.status(), StatusCode::CONFLICT)
                    || alias_category.ends_with(['.', ' '])
                        && matches!(
                            response.status(),
                            StatusCode::BAD_REQUEST | StatusCode::FORBIDDEN
                        ),
                "legacy alias {method}: {}",
                response.status()
            );
            assert_eq!(std::fs::read_to_string(&path).unwrap(), private);
            assert_eq!(std::fs::read_to_string(&alias_path).unwrap(), private);
        }
    }
}

#[tokio::test]
async fn managed_public_route_ascii_case_aliases_never_read_or_mutate_external_bytes() {
    check_alias("general", "original", "GENERAL", "ORIGINAL", Check::Read).await;
}

#[tokio::test]
async fn managed_public_route_unicode_case_aliases_never_read_or_mutate_external_bytes() {
    check_alias(
        "räksmörgås",
        "ångström",
        "RÄKSMÖRGÅS",
        "ÅNGSTRÖM",
        Check::Read,
    )
    .await;
}

#[tokio::test]
async fn managed_public_route_ascii_alias_listing_never_reads_external_metadata() {
    check_alias("general", "original", "GENERAL", "ORIGINAL", Check::List).await;
}
#[tokio::test]
async fn managed_public_route_unicode_alias_listing_never_reads_external_metadata() {
    check_alias(
        "räksmörgås",
        "ångström",
        "RÄKSMÖRGÅS",
        "ÅNGSTRÖM",
        Check::List,
    )
    .await;
}
#[tokio::test]
async fn managed_public_route_ascii_alias_legacy_mutations_are_denied() {
    check_alias("general", "original", "GENERAL", "ORIGINAL", Check::Write).await;
}
#[tokio::test]
async fn managed_public_route_unicode_alias_legacy_mutations_are_denied() {
    check_alias(
        "räksmörgås",
        "ångström",
        "RÄKSMÖRGÅS",
        "ÅNGSTRÖM",
        Check::Write,
    )
    .await;
}

#[tokio::test]
async fn managed_public_route_space_case_aliases_are_rejected_by_router_gate() {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    for (space, alias) in [("news", "NEWS"), ("räkor", "RÄKOR")] {
        seed_space(&state.pool, tmp.path(), space, "public").await;
        create_post_on_disk(tmp.path(), space, "general", "post");
        let router = crate::api::router(state.clone());
        for suffix in ["general/posts", "general/posts/post"] {
            let mut url = url::Url::parse("http://localhost").unwrap();
            url.set_path(&format!("/spaces/{alias}/{suffix}"));
            let response = router
                .clone()
                .oneshot(get_request(url.path(), None))
                .await
                .unwrap();
            assert_eq!(
                response.status(),
                StatusCode::NOT_FOUND,
                "space alias {alias}"
            );
        }
    }
}

#[tokio::test]
async fn managed_public_windows_trailing_directory_aliases_never_read_external_source() {
    for alias in ["general.", "general "] {
        check_alias("general", "original", alias, "original", Check::Read).await;
    }
}
#[tokio::test]
async fn managed_public_windows_trailing_directory_aliases_never_list_external_metadata() {
    for alias in ["general.", "general "] {
        check_alias("general", "original", alias, "original", Check::List).await;
    }
}
#[tokio::test]
async fn managed_public_windows_trailing_directory_aliases_cannot_mutate_managed_source() {
    for alias in ["general.", "general "] {
        check_alias("general", "original", alias, "original", Check::Write).await;
    }
}
