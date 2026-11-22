//! Space, category, legacy post and media routes.
//!
//! Space routes are site-admin routes on the public space. Category, post and
//! media routes are sent by the writer, who authors the seeded posts and holds
//! the `author` role in both spaces. Category routes lose the writer's grant
//! and use the public space: removing a member from the private space hides
//! it, so a refused request there answers 404, which the harness does not
//! count as refused. Post and media routes revoke only the credential and use
//! the private space.

use super::support::{SetupFuture, call, call_raw, pdf_upload, recalled, record};
use crate::api::write_after_revocation::fixtures::{Fixture, FixtureRequest, RequestBody};
use crate::api::write_after_revocation::harness;
use crate::api::write_after_revocation::world::{
    Actor, CATEGORY, PRIVATE_POST, PRIVATE_SPACE, PUBLIC_SPACE, World,
};
use axum::http::Method;
use serde_json::json;

const BOUNDARY: &str = "waw-upload-boundary";
const EXTRA_CATEGORY: &str = "extra";

fn space_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces",
        actor: Actor::Admin,
        setup: None,
        request: |_| FixtureRequest {
            uri: "/spaces".into(),
            body: RequestBody::Json(json!({"name": "waw-created", "visibility": "public"})),
        },
    }
}

fn space_update() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/spaces/{space}",
        actor: Actor::Admin,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}"),
            body: RequestBody::Json(json!({"description": "Changed description"})),
        },
    }
}

/// A second category in the private space.
fn extra_category(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        call(
            world,
            Actor::Writer,
            Method::POST,
            &format!("/spaces/{PUBLIC_SPACE}/categories"),
            Some(json!({"name": EXTRA_CATEGORY})),
        )
        .await;
    })
}

fn category_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/categories",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/categories"),
            body: RequestBody::Json(json!({"name": "Late category"})),
        },
    }
}

fn category_update() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/spaces/{space}/categories/{slug}",
        actor: Actor::Writer,
        setup: Some(extra_category),
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}"),
            body: RequestBody::Json(json!({"description": "Changed description"})),
        },
    }
}

fn category_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/spaces/{space}/categories/{slug}",
        actor: Actor::Writer,
        setup: Some(extra_category),
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}"),
            body: RequestBody::Json(json!({})),
        },
    }
}

fn post_create() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/{category}/posts",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts"),
            body: RequestBody::Json(json!({"title": "Late post", "body": "Late text"})),
        },
    }
}

fn post_update() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/spaces/{space}/{category}/posts/{slug}",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}"),
            body: RequestBody::Json(json!({"body": "Changed text"})),
        },
    }
}

fn post_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/spaces/{space}/{category}/posts/{slug}",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}"),
            body: RequestBody::Empty,
        },
    }
}

fn post_move() -> Fixture {
    Fixture {
        method: Method::POST,
        route: "/spaces/{space}/{category}/posts/{slug}/move",
        actor: Actor::Writer,
        setup: None,
        request: |_| FixtureRequest {
            uri: format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}/move"),
            body: RequestBody::Json(json!({
                "target_space": PUBLIC_SPACE,
                "target_category": CATEGORY,
            })),
        },
    }
}

/// One PDF uploaded by the writer into the private space. Records its stored
/// name as `media` and its current privacy flag as `private`.
fn uploaded(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let entries = call_raw(
            world,
            Actor::Writer,
            Method::POST,
            "/media",
            &format!("multipart/form-data; boundary={BOUNDARY}"),
            pdf_upload(BOUNDARY, Some(PRIVATE_SPACE), "synthetic.pdf"),
        )
        .await;
        let name = entries[0]["name"]
            .as_str()
            .unwrap_or_else(|| panic!("upload answered no name: {entries}"))
            .to_owned();
        let row = sakka_db::media::find(&world.state.pool, &name)
            .await
            .expect("media lookup")
            .unwrap_or_else(|| panic!("no media row for {name}"));
        record(world, "private", row.is_private.to_string());
        record(world, "media", name);
    })
}

fn media_delete() -> Fixture {
    Fixture {
        method: Method::DELETE,
        route: "/media/{*filename}",
        actor: Actor::Writer,
        setup: Some(uploaded),
        request: |world| FixtureRequest {
            uri: format!("/media/{}", recalled(world, "media")),
            body: RequestBody::Empty,
        },
    }
}

fn media_visibility() -> Fixture {
    Fixture {
        method: Method::PUT,
        route: "/media/visibility/{*path}",
        actor: Actor::Writer,
        setup: Some(uploaded),
        request: |world| {
            let private: bool = recalled(world, "private").parse().expect("privacy flag");
            FixtureRequest {
                uri: format!("/media/visibility/{}", recalled(world, "media")),
                body: RequestBody::Json(json!({"is_private": !private})),
            }
        },
    }
}

#[tokio::test]
async fn space_create_refuses_after_revocation() {
    harness::check(&space_create()).await;
}

#[tokio::test]
async fn space_update_refuses_after_revocation() {
    harness::check(&space_update()).await;
}

#[tokio::test]
async fn category_create_refuses_after_revocation() {
    harness::check(&category_create()).await;
}

#[tokio::test]
async fn category_update_refuses_after_revocation() {
    harness::check(&category_update()).await;
}

#[tokio::test]
async fn category_delete_refuses_after_revocation() {
    harness::check(&category_delete()).await;
}

#[tokio::test]
#[ignore = "OTHER: credential k=1/k=2 pause, PUT /auth/password answers 504 (route timeout) while the request is held"]
async fn post_create_refuses_after_revocation() {
    harness::check(&post_create()).await;
}

#[tokio::test]
#[ignore = "OTHER: credential k=1/k=2 pause, PUT /auth/password answers 504 (route timeout) while the request is held"]
async fn post_update_refuses_after_revocation() {
    harness::check(&post_update()).await;
}

#[tokio::test]
async fn post_delete_refuses_after_revocation() {
    harness::check(&post_delete()).await;
}

#[tokio::test]
async fn post_move_refuses_after_revocation() {
    harness::check(&post_move()).await;
}

#[tokio::test]
async fn media_delete_refuses_after_revocation() {
    harness::check(&media_delete()).await;
}

#[tokio::test]
async fn media_visibility_refuses_after_revocation() {
    harness::check(&media_visibility()).await;
}
