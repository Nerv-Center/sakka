//! Space, category, legacy post and media routes.
//!
//! Space routes are site-admin routes on the public space. Category, post and
//! media routes are sent by the writer, who authors the seeded posts and holds
//! the `author` role in both spaces. Category routes use the public space;
//! post and media routes use the private space.
//! Post move and the category delete that moves a post go from the private
//! space into the public one and declare both.

use super::support::{MULTIPART, pdf_upload, setup_raw};
use crate::api::write_after_revocation::fixtures::{
    Fixture, SetupFuture, body, empty, fixture, raw, refuses, writes_nothing,
};
use crate::api::write_after_revocation::world::{
    Actor, CATEGORY, OTHER_BACKEND, PRIVATE_POST, PRIVATE_SPACE, PUBLIC_SPACE, World,
};
use axum::http::Method;
use serde_json::json;

const EXTRA_CATEGORY: &str = "extra";
const MOVING_CATEGORY: &str = "moving";

fn space_create() -> Fixture {
    fixture(Method::POST, "/spaces", Actor::Admin, None, |_| {
        body(
            "/spaces",
            json!({"name": "waw-created", "visibility": "public"}),
        )
    })
}

fn space_update() -> Fixture {
    fixture(Method::PUT, "/spaces/{space}", Actor::Admin, None, |_| {
        body(
            format!("/spaces/{PUBLIC_SPACE}"),
            json!({"description": "Changed description"}),
        )
    })
}

/// A git remote the public space can mirror to. Its URL points nowhere, so
/// the first mirror fails without reaching the network.
const REMOTE: &str = "waw-space-remote";

fn setup_git_remote(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        sakka_db::git_remotes::insert(
            &world.state.pool,
            &sakka_db::git_remotes::GitRemoteRow {
                codename: REMOTE.into(),
                remote_url: "file:///nonexistent/waw-space-remote".into(),
                auth_method: "none".into(),
                username: String::new(),
                token: String::new(),
                created_at: 1,
                updated_at: 1,
            },
        )
        .await
        .expect("git remote");
    })
}

/// Point the public space at a git remote, an instance-administrator change.
fn space_update_git_remote() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}",
        Actor::Admin,
        Some(setup_git_remote),
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}"),
                json!({"git_remote": REMOTE}),
            )
        },
    )
}

/// Move the public space's media to another backend, an
/// instance-administrator change.
fn space_update_backend() -> Fixture {
    fixture(Method::PUT, "/spaces/{space}", Actor::Admin, None, |_| {
        body(
            format!("/spaces/{PUBLIC_SPACE}"),
            json!({"backend_name": OTHER_BACKEND}),
        )
    })
}

/// A second category in the public space.
fn extra_category(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Writer,
                "POST",
                &format!("/spaces/{PUBLIC_SPACE}/categories"),
                Some(json!({"name": EXTRA_CATEGORY})),
            )
            .await;
    })
}

fn extra_category_being_deleted(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        extra_category(world).await;
        let now = sakka_content::dates::now_seconds();
        let mut tx = sakka_db::begin_write(&world.state.pool)
            .await
            .expect("begin category deletion setup");
        sakka_db::category_deletions::insert_in(
            &mut tx,
            &sakka_db::category_deletions::NewDeletion {
                space: PUBLIC_SPACE,
                category: EXTRA_CATEGORY,
                target: None,
                user_id: world.account(Actor::Writer).id,
                username: Actor::Writer.username(),
                selected: &[],
                remaining: 0,
                now,
            },
        )
        .await
        .expect("insert category deletion setup");
        tx.commit().await.expect("commit category deletion setup");
    })
}

fn extra_category_delete_stopped(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        extra_category_being_deleted(world).await;
        let now = sakka_content::dates::now_seconds();
        let mut tx = sakka_db::begin_write(&world.state.pool)
            .await
            .expect("begin stopped category deletion setup");
        sakka_db::category_deletions::stop_in(
            &mut tx,
            PUBLIC_SPACE,
            EXTRA_CATEGORY,
            Actor::Writer.username(),
            now,
        )
        .await
        .expect("stop category deletion setup");
        tx.commit()
            .await
            .expect("commit stopped category deletion setup");
    })
}

/// A category in the private space holding one post by the writer.
/// Records the post's slug as `moving_post`.
fn private_category_with_post(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Writer,
                "POST",
                &format!("/spaces/{PRIVATE_SPACE}/categories"),
                Some(json!({"name": MOVING_CATEGORY})),
            )
            .await;
        let post = world
            .setup_as(
                Actor::Writer,
                "POST",
                &format!("/spaces/{PRIVATE_SPACE}/{MOVING_CATEGORY}/posts"),
                Some(json!({"title": "Moving post", "body": "Moving text"})),
            )
            .await;
        let slug = post["slug"]
            .as_str()
            .unwrap_or_else(|| panic!("post response has no slug: {post}"));
        world.set("moving_post", slug);
    })
}

fn category_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/categories",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/categories"),
                json!({"name": "Late category"}),
            )
        },
    )
}

fn category_update() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/categories/{slug}",
        Actor::Writer,
        Some(extra_category),
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}"),
                json!({"description": "Changed description"}),
            )
        },
    )
}

fn category_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/categories/{slug}",
        Actor::Writer,
        Some(extra_category),
        |_| {
            body(
                format!("/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}"),
                json!({}),
            )
        },
    )
}

fn category_deletion_stop() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/categories/{slug}/deletion/stop",
        Actor::Writer,
        Some(extra_category_being_deleted),
        |_| {
            empty(format!(
                "/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}/deletion/stop"
            ))
        },
    )
}

fn category_deletion_resume() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/categories/{slug}/deletion/resume",
        Actor::Writer,
        Some(extra_category_delete_stopped),
        |_| {
            empty(format!(
                "/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}/deletion/resume"
            ))
        },
    )
}

fn category_deletion_keep() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/categories/{slug}/deletion/keep",
        Actor::Writer,
        Some(extra_category_delete_stopped),
        |_| {
            empty(format!(
                "/spaces/{PUBLIC_SPACE}/categories/{EXTRA_CATEGORY}/deletion/keep"
            ))
        },
    )
}

/// Deleting a category and moving its post into the other space writes
/// to both spaces.
fn category_delete_into_space() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/categories/{slug}",
        Actor::Writer,
        Some(private_category_with_post),
        |world| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/categories/{MOVING_CATEGORY}"),
                json!({
                    "selected_posts": [world.get("moving_post")],
                    "target_space": PUBLIC_SPACE,
                    "target_category": CATEGORY,
                }),
            )
        },
    )
    .also_in_space(PUBLIC_SPACE)
}

fn post_create() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/{category}/posts",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts"),
                json!({"title": "Late post", "body": "Late text"}),
            )
        },
    )
}

fn post_update() -> Fixture {
    fixture(
        Method::PUT,
        "/spaces/{space}/{category}/posts/{slug}",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}"),
                json!({"body": "Changed text"}),
            )
        },
    )
}

fn post_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/spaces/{space}/{category}/posts/{slug}",
        Actor::Writer,
        None,
        |_| {
            empty(format!(
                "/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}"
            ))
        },
    )
}

fn post_move() -> Fixture {
    fixture(
        Method::POST,
        "/spaces/{space}/{category}/posts/{slug}/move",
        Actor::Writer,
        None,
        |_| {
            body(
                format!("/spaces/{PRIVATE_SPACE}/{CATEGORY}/posts/{PRIVATE_POST}/move"),
                json!({
                    "target_space": PUBLIC_SPACE,
                    "target_category": CATEGORY,
                }),
            )
        },
    )
    .also_in_space(PUBLIC_SPACE)
}

/// One PDF uploaded by the writer into the private space. Records its stored
/// name as `media` and its current privacy flag as `private`.
fn uploaded(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let entries = setup_raw(
            world,
            Actor::Writer,
            "/media",
            MULTIPART,
            pdf_upload(Some(PRIVATE_SPACE), "synthetic.pdf"),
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
        world.set("private", row.is_private.to_string());
        world.set("media", name);
    })
}

fn media_upload() -> Fixture {
    fixture(Method::POST, "/media", Actor::Writer, None, |_| {
        raw(
            "/media",
            MULTIPART,
            pdf_upload(Some(PRIVATE_SPACE), "late.pdf"),
        )
    })
    .in_space(PRIVATE_SPACE)
}

fn media_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/media/{*filename}",
        Actor::Writer,
        Some(uploaded),
        |world| empty(format!("/media/{}", world.get("media"))),
    )
    .in_space(PRIVATE_SPACE)
}

fn media_visibility() -> Fixture {
    fixture(
        Method::PUT,
        "/media-visibility/{*path}",
        Actor::Writer,
        Some(uploaded),
        |world| {
            let private: bool = world.get("private").parse().expect("privacy flag");
            body(
                format!("/media-visibility/{}", world.get("media")),
                json!({"is_private": !private}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

fn media_metadata() -> Fixture {
    fixture(
        Method::PUT,
        "/media-metadata/{*path}",
        Actor::Writer,
        Some(uploaded),
        |world| {
            body(
                format!("/media-metadata/{}", world.get("media")),
                json!({"alt_text": "Revocation check"}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

/// [`uploaded`], then the Rating list's `general` tag id as `rating`.
fn uploaded_with_rating(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        uploaded(world).await;
        let mut conn = world.state.pool.acquire().await.expect("connection");
        let general = sakka_db::tag_lists::rating_options(&mut conn, "en")
            .await
            .expect("Rating options")
            .into_iter()
            .find(|option| option.canonical == "general")
            .expect("Rating has its general tag");
        world.set("rating", general.tag.0.to_string());
    })
}

fn media_tags() -> Fixture {
    fixture(
        Method::PUT,
        "/media-tags/{*path}",
        Actor::Writer,
        Some(uploaded_with_rating),
        |world| {
            let rating: i64 = world.get("rating").parse().expect("Rating tag id");
            body(
                format!("/media-tags/{}", world.get("media")),
                json!({"add": [rating]}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

fn media_tag_options() -> Fixture {
    fixture(
        Method::POST,
        "/media-tag-options",
        Actor::Writer,
        Some(uploaded),
        |world| {
            body(
                "/media-tag-options",
                json!({"filenames": [world.get("media")], "q": "a"}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        space_create(),
        space_update(),
        space_update_git_remote(),
        space_update_backend(),
        category_create(),
        category_update(),
        category_delete(),
        category_deletion_stop(),
        category_deletion_resume(),
        category_deletion_keep(),
        category_delete_into_space(),
        post_create(),
        post_update(),
        post_delete(),
        post_move(),
        media_upload(),
        media_delete(),
        media_visibility(),
        media_metadata(),
        media_tags(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![media_tag_options()]
}

refuses! {
    space_create_refuses_after_revocation => space_create,
    space_update_refuses_after_revocation => space_update,
    space_update_git_remote_refuses_after_revocation => space_update_git_remote,
    space_update_backend_refuses_after_revocation => space_update_backend,
    category_create_refuses_after_revocation => category_create,
    category_update_refuses_after_revocation => category_update,
    category_delete_refuses_after_revocation => category_delete,
    category_deletion_stop_refuses_after_revocation => category_deletion_stop,
    category_deletion_resume_refuses_after_revocation => category_deletion_resume,
    category_deletion_keep_refuses_after_revocation => category_deletion_keep,
    category_delete_into_space_refuses_after_revocation => category_delete_into_space,
    post_create_refuses_after_revocation => post_create,
    post_update_refuses_after_revocation => post_update,
    post_delete_refuses_after_revocation => post_delete,
    post_move_refuses_after_revocation => post_move,
    media_upload_refuses_after_revocation => media_upload,
    media_delete_refuses_after_revocation => media_delete,
    media_visibility_refuses_after_revocation => media_visibility,
    media_metadata_refuses_after_revocation => media_metadata,
    media_tags_refuses_after_revocation => media_tags,
}

writes_nothing! {
    media_tag_options_makes_no_lasting_write => media_tag_options,
}
