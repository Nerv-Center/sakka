//! Fixtures for the tag list routes: the instance list editor as a site
//! admin, and a space's lists and list editor in the public space as its
//! space administrator.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses};
use super::world::{Actor, PRIVATE_SPACE, PUBLIC_SPACE, World};
use axum::http::Method;
use serde_json::json;

const ADMIN_LISTS: &str = "/admin/tag-lists";

/// The public space's tag lists.
fn space_lists() -> String {
    format!("/settings/space/{PUBLIC_SPACE}/tag-lists")
}

/// Creates a list under `prefix` as `actor` with the tags `first` and
/// `second` of its General kind, and records `list`, `kind`, `tag` (first)
/// and `other_tag` (second).
async fn create_list(world: &World, actor: Actor, prefix: &str) {
    let list = world
        .setup_as(
            actor,
            "POST",
            prefix,
            Some(json!({"name": "Revocation list"})),
        )
        .await["id"]
        .as_i64()
        .expect("list id");
    let editor = world
        .setup_as(actor, "GET", &format!("{prefix}/{list}"), None)
        .await;
    let kind = editor["kinds"][0]["id"].as_i64().expect("kind id");
    let mut tags = Vec::new();
    for name in ["first", "second"] {
        let tag = world
            .setup_as(
                actor,
                "POST",
                &format!("{prefix}/{list}/tags"),
                Some(json!({"name": name, "kind": kind})),
            )
            .await["id"]
            .as_i64()
            .expect("tag id");
        tags.push(tag);
    }
    world.set("list", list.to_string());
    world.set("kind", kind.to_string());
    world.set("tag", tags[0].to_string());
    world.set("other_tag", tags[1].to_string());
}

fn setup_instance_list(world: &World) -> SetupFuture<'_> {
    Box::pin(async move { create_list(world, Actor::Admin, ADMIN_LISTS).await })
}

fn setup_instance_offer(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_list(world, Actor::Admin, ADMIN_LISTS).await;
        let list = world.get("list");
        world
            .setup_as(
                Actor::Admin,
                "POST",
                &format!("{ADMIN_LISTS}/{list}/offers/{PUBLIC_SPACE}"),
                None,
            )
            .await;
    })
}

fn setup_instance_attachment(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_instance_offer(world).await;
        let list = world.get("list");
        world
            .setup_as(
                Actor::SpaceAdmin,
                "POST",
                &format!("{}/{list}/attachment", space_lists()),
                None,
            )
            .await;
    })
}

fn setup_space_list(world: &World) -> SetupFuture<'_> {
    Box::pin(async move { create_list(world, Actor::SpaceAdmin, &space_lists()).await })
}

fn setup_space_offer(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        create_list(world, Actor::SpaceAdmin, &space_lists()).await;
        let list = world.get("list");
        world
            .setup_as(
                Actor::SpaceAdmin,
                "POST",
                &format!("{}/{list}/offers/{PRIVATE_SPACE}", space_lists()),
                None,
            )
            .await;
    })
}

/// `{prefix}/{list}{tail}` for the recorded list.
fn list_path(world: &World, prefix: &str, tail: &str) -> String {
    format!("{prefix}/{}{tail}", world.get("list"))
}

fn kind_path(world: &World, prefix: &str) -> String {
    list_path(world, prefix, &format!("/kinds/{}", world.get("kind")))
}

fn tag_path(world: &World, prefix: &str, tail: &str) -> String {
    list_path(world, prefix, &format!("/tags/{}{tail}", world.get("tag")))
}

fn other_tag(world: &World) -> i64 {
    world.get("other_tag").parse().expect("recorded tag id")
}

fn kind(world: &World) -> i64 {
    world.get("kind").parse().expect("recorded kind id")
}

fn admin_list_create() -> Fixture {
    fixture(Method::POST, "/admin/tag-lists", Actor::Admin, None, |_| {
        body(ADMIN_LISTS, json!({"name": "Revocation list"}))
    })
}

fn admin_list_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/admin/tag-lists/{list}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                list_path(world, ADMIN_LISTS, ""),
                json!({"name": "Renamed list"}),
            )
        },
    )
}

fn admin_list_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/tag-lists/{list}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| empty(list_path(world, ADMIN_LISTS, "")),
    )
}

fn admin_kind_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/tag-lists/{list}/kinds",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                list_path(world, ADMIN_LISTS, "/kinds"),
                json!({"name": "Second kind", "cardinality": "many"}),
            )
        },
    )
}

fn admin_kind_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/admin/tag-lists/{list}/kinds/{kind}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                kind_path(world, ADMIN_LISTS),
                json!({"name": "Renamed kind"}),
            )
        },
    )
}

fn admin_tag_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/tag-lists/{list}/tags",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                list_path(world, ADMIN_LISTS, "/tags"),
                json!({"name": "third", "kind": kind(world)}),
            )
        },
    )
}

fn admin_tag_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/admin/tag-lists/{list}/tags/{tag}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| body(tag_path(world, ADMIN_LISTS, ""), json!({"name": "renamed"})),
    )
}

fn admin_tag_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/tag-lists/{list}/tags/{tag}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| empty(tag_path(world, ADMIN_LISTS, "")),
    )
}

fn admin_tag_merge() -> Fixture {
    fixture(
        Method::POST,
        "/admin/tag-lists/{list}/tags/{tag}/merge",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                tag_path(world, ADMIN_LISTS, "/merge"),
                json!({"into": other_tag(world)}),
            )
        },
    )
}

fn admin_offer() -> Fixture {
    fixture(
        Method::POST,
        "/admin/tag-lists/{list}/offers/{target}",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            empty(list_path(
                world,
                ADMIN_LISTS,
                &format!("/offers/{PUBLIC_SPACE}"),
            ))
        },
    )
}

fn admin_withdraw() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/tag-lists/{list}/offers/{target}",
        Actor::Admin,
        Some(setup_instance_offer),
        |world| {
            empty(list_path(
                world,
                ADMIN_LISTS,
                &format!("/offers/{PUBLIC_SPACE}"),
            ))
        },
    )
}

fn admin_offered_to_all() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/tag-lists/{list}/offered-to-all",
        Actor::Admin,
        Some(setup_instance_list),
        |world| {
            body(
                list_path(world, ADMIN_LISTS, "/offered-to-all"),
                json!({"on": true}),
            )
        },
    )
}

fn space_list_create() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists",
        Actor::SpaceAdmin,
        None,
        |_| body(space_lists(), json!({"name": "Revocation list"})),
    )
}

fn space_attach() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists/{list}/attachment",
        Actor::SpaceAdmin,
        Some(setup_instance_offer),
        |world| empty(list_path(world, &space_lists(), "/attachment")),
    )
}

fn space_detach() -> Fixture {
    fixture(
        Method::DELETE,
        "/settings/space/{space}/tag-lists/{list}/attachment",
        Actor::SpaceAdmin,
        Some(setup_instance_attachment),
        |world| empty(list_path(world, &space_lists(), "/attachment")),
    )
}

fn space_list_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/settings/space/{space}/tag-lists/{list}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                list_path(world, &space_lists(), ""),
                json!({"name": "Renamed list"}),
            )
        },
    )
}

fn space_list_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/settings/space/{space}/tag-lists/{list}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| empty(list_path(world, &space_lists(), "")),
    )
}

fn space_kind_create() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists/{list}/kinds",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                list_path(world, &space_lists(), "/kinds"),
                json!({"name": "Second kind", "cardinality": "one"}),
            )
        },
    )
}

fn space_kind_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/settings/space/{space}/tag-lists/{list}/kinds/{kind}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                kind_path(world, &space_lists()),
                json!({"name": "Renamed kind"}),
            )
        },
    )
}

fn space_tag_create() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists/{list}/tags",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                list_path(world, &space_lists(), "/tags"),
                json!({"name": "third", "kind": kind(world)}),
            )
        },
    )
}

fn space_tag_update() -> Fixture {
    fixture(
        Method::PATCH,
        "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                tag_path(world, &space_lists(), ""),
                json!({"add_aliases": ["alias"]}),
            )
        },
    )
}

fn space_tag_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/settings/space/{space}/tag-lists/{list}/tags/{tag}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| empty(tag_path(world, &space_lists(), "")),
    )
}

fn space_tag_merge() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists/{list}/tags/{tag}/merge",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            body(
                tag_path(world, &space_lists(), "/merge"),
                json!({"into": other_tag(world)}),
            )
        },
    )
}

fn space_offer() -> Fixture {
    fixture(
        Method::POST,
        "/settings/space/{space}/tag-lists/{list}/offers/{target}",
        Actor::SpaceAdmin,
        Some(setup_space_list),
        |world| {
            empty(list_path(
                world,
                &space_lists(),
                &format!("/offers/{PRIVATE_SPACE}"),
            ))
        },
    )
}

fn space_withdraw() -> Fixture {
    fixture(
        Method::DELETE,
        "/settings/space/{space}/tag-lists/{list}/offers/{target}",
        Actor::SpaceAdmin,
        Some(setup_space_offer),
        |world| {
            empty(list_path(
                world,
                &space_lists(),
                &format!("/offers/{PRIVATE_SPACE}"),
            ))
        },
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        admin_list_create(),
        admin_list_update(),
        admin_list_delete(),
        admin_kind_create(),
        admin_kind_update(),
        admin_tag_create(),
        admin_tag_update(),
        admin_tag_delete(),
        admin_tag_merge(),
        admin_offer(),
        admin_withdraw(),
        admin_offered_to_all(),
        space_list_create(),
        space_attach(),
        space_detach(),
        space_list_update(),
        space_list_delete(),
        space_kind_create(),
        space_kind_update(),
        space_tag_create(),
        space_tag_update(),
        space_tag_delete(),
        space_tag_merge(),
        space_offer(),
        space_withdraw(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    Vec::new()
}

refuses! {
    admin_tag_list_create_refuses_after_revocation => admin_list_create,
    admin_tag_list_update_refuses_after_revocation => admin_list_update,
    admin_tag_list_delete_refuses_after_revocation => admin_list_delete,
    admin_tag_kind_create_refuses_after_revocation => admin_kind_create,
    admin_tag_kind_update_refuses_after_revocation => admin_kind_update,
    admin_tag_create_refuses_after_revocation => admin_tag_create,
    admin_tag_update_refuses_after_revocation => admin_tag_update,
    admin_tag_delete_refuses_after_revocation => admin_tag_delete,
    admin_tag_merge_refuses_after_revocation => admin_tag_merge,
    admin_tag_list_offer_refuses_after_revocation => admin_offer,
    admin_tag_list_withdraw_refuses_after_revocation => admin_withdraw,
    admin_tag_list_offered_to_all_refuses_after_revocation => admin_offered_to_all,
    space_tag_list_create_refuses_after_revocation => space_list_create,
    space_tag_list_attach_refuses_after_revocation => space_attach,
    space_tag_list_detach_refuses_after_revocation => space_detach,
    space_tag_list_update_refuses_after_revocation => space_list_update,
    space_tag_list_delete_refuses_after_revocation => space_list_delete,
    space_tag_kind_create_refuses_after_revocation => space_kind_create,
    space_tag_kind_update_refuses_after_revocation => space_kind_update,
    space_tag_create_refuses_after_revocation => space_tag_create,
    space_tag_update_refuses_after_revocation => space_tag_update,
    space_tag_delete_refuses_after_revocation => space_tag_delete,
    space_tag_merge_refuses_after_revocation => space_tag_merge,
    space_tag_list_offer_refuses_after_revocation => space_offer,
    space_tag_list_withdraw_refuses_after_revocation => space_withdraw,
}
