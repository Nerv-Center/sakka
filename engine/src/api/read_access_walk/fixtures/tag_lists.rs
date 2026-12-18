//! Tag list pages and the list editor, under `/admin/tag-lists` for the
//! instance list and under each space's settings for that space's own list,
//! whose name is the space's text marker.

use super::{item, per_space};
use crate::api::read_access_walk::markers::{Actor, Kind, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::World;

/// The instance list and its tag.
fn instance(world: &World) -> (i64, i64) {
    world.tag_lists[&None]
}

fn answers(uri: String) -> Vec<Case> {
    vec![Case::answers(
        uri,
        Actor::Owner,
        "returns the instance list, which carries no seeded marker",
    )]
}

/// One case per space for a route on the list that space owns, compared
/// against a never-existing space.
fn per_own_list(world: &World, path: impl Fn(&str, i64, i64) -> String, shows: bool) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            let (list, tag) = world.tag_lists[&Some(space)];
            let uri = path(&space.slug(), list, tag);
            let case = if shows {
                Case::shows(uri, Actor::Owner, item(Kind::Space, space))
            } else {
                Case::answers(uri, Actor::Owner, "names no seeded marker")
            };
            case.absent(item(Kind::Space, space), space.slug())
        })
        .collect()
}

fixtures! {
    admin_tag_lists: "/admin/tag-lists" => |_| vec![Case::shows(
        "/admin/tag-lists",
        Actor::Owner,
        item(Kind::Space, Space::Private),
    )];
    admin_tag_list: "/admin/tag-lists/{list}" => |world| answers(
        format!("/admin/tag-lists/{}", instance(world).0),
    );
    admin_tag_list_delete_impact: "/admin/tag-lists/{list}/delete-impact" => |world| answers(
        format!("/admin/tag-lists/{}/delete-impact", instance(world).0),
    );
    admin_tag_list_tags: "/admin/tag-lists/{list}/tags" => |world| answers(
        format!("/admin/tag-lists/{}/tags", instance(world).0),
    );
    admin_tag_list_tag_impact: "/admin/tag-lists/{list}/tags/{tag}/impact" => |world| {
        let (list, tag) = instance(world);
        answers(format!("/admin/tag-lists/{list}/tags/{tag}/impact"))
    };
    admin_tag_list_spaces: "/admin/tag-lists/{list}/spaces" => |world| vec![Case::shows(
        format!("/admin/tag-lists/{}/spaces", instance(world).0),
        Actor::Owner,
        item(Kind::Space, Space::Private),
    )];
    space_tag_lists: "/settings/space/{space}/tag-lists" => |_| per_space(
        |s| format!("/settings/space/{s}/tag-lists"),
        |space| Some(item(Kind::Space, space)),
    );
    space_tag_list_attachment: "/settings/space/{space}/tag-lists/{list}/attachment" => |world| {
        let (list, _) = instance(world);
        per_space(
            move |s| format!("/settings/space/{s}/tag-lists/{list}/attachment"),
            |_| None,
        )
    };
    space_tag_list: "/settings/space/{space}/tag-lists/{list}" => |world| per_own_list(
        world,
        |s, list, _| format!("/settings/space/{s}/tag-lists/{list}"),
        true,
    );
    space_tag_list_delete_impact: "/settings/space/{space}/tag-lists/{list}/delete-impact" => |world| per_own_list(
        world,
        |s, list, _| format!("/settings/space/{s}/tag-lists/{list}/delete-impact"),
        false,
    );
    space_tag_list_tags: "/settings/space/{space}/tag-lists/{list}/tags" => |world| per_own_list(
        world,
        |s, list, _| format!("/settings/space/{s}/tag-lists/{list}/tags"),
        false,
    );
    space_tag_list_tag_impact: "/settings/space/{space}/tag-lists/{list}/tags/{tag}/impact" => |world| per_own_list(
        world,
        |s, list, tag| format!("/settings/space/{s}/tag-lists/{list}/tags/{tag}/impact"),
        false,
    );
    space_tag_list_spaces: "/settings/space/{space}/tag-lists/{list}/spaces" => |world| per_own_list(
        world,
        |s, list, _| format!("/settings/space/{s}/tag-lists/{list}/spaces"),
        false,
    );
}
