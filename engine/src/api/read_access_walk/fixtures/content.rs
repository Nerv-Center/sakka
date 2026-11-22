//! Public reader routes: spaces, categories, posts, tags and settings.

use super::{item, per_post, per_space};
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::{CATEGORY, OWNER_IDENTITY, post_slug};

fixtures! {
    posts_list: "/posts" => |_| vec![
        Case::shows("/posts", Actor::Owner, item(Kind::Published, Space::Public)),
        Case::shows("/posts?space=qzsspcos", Actor::Owner, item(Kind::Published, Space::Public)),
    ];
    spaces_list: "/spaces" => |_| vec![
        Case::shows("/spaces", Actor::Owner, item(Kind::Space, Space::Private)),
    ];
    section_types: "/spaces/section-types" => |_| vec![
        Case::answers("/spaces/section-types", Actor::Owner, "static section type list"),
    ];
    space_get: "/spaces/{space}" => |_| per_space(|s| format!("/spaces/{s}"), |space| Some(item(Kind::Space, space)));
    space_categories: "/spaces/{space}/categories" => |_| per_space(|s| format!("/spaces/{s}/categories"), |_| None);
    category_posts: "/spaces/{space}/{category}/posts" => |_| per_space(
        |s| format!("/spaces/{s}/{CATEGORY}/posts"),
        |space| Some(item(Kind::Published, space)),
    );
    #[ignore = "LEAKED: /spaces/{space}/{category}/posts/{slug} every attacker draft, scheduled and private post existence"]
    post_get: "/spaces/{space}/{category}/posts/{slug}" => |_| per_post(
        |s, slug| format!("/spaces/{s}/{CATEGORY}/posts/{slug}"),
        true,
    );
    #[ignore = "LEAKED: /spaces/{space}/{category}/posts/{slug}/contributors every attacker private post existence"]
    post_contributors: "/spaces/{space}/{category}/posts/{slug}/contributors" => |_| per_post(
        |s, slug| format!("/spaces/{s}/{CATEGORY}/posts/{slug}/contributors"),
        false,
    );
    post_shares: "/spaces/{space}/{category}/posts/{slug}/shares" => |_| per_post(
        |s, slug| format!("/spaces/{s}/{CATEGORY}/posts/{slug}/shares"),
        false,
    );
    space_posts_light: "/spaces/{space}/posts/light" => |_| per_space(
        |s| format!("/spaces/{s}/posts/light"),
        |space| Some(item(Kind::Published, space)),
    );
    space_posts: "/spaces/{space}/posts" => |_| per_space(
        |s| format!("/spaces/{s}/posts"),
        |space| Some(item(Kind::Published, space)),
    );
    post_backlinks: "/spaces/{space}/posts/{slug}/backlinks" => |_| Space::ALL
        .into_iter()
        .map(|space| {
            let slug = post_slug(Kind::Published, space);
            Case::shows(
                format!("/spaces/{}/posts/{slug}/backlinks", space.slug()),
                Actor::Owner,
                item(Kind::Draft, space),
            )
            .absent(item(Kind::Published, space), slug)
        })
        .collect();
    posts_readable: "/posts/readable" => |_| vec![
        Case::shows("/posts/readable", Actor::Owner, item(Kind::Draft, Space::Private)),
    ];
    tags: "/tags" => |_| vec![
        Case::shows("/tags", Actor::Owner, item(Kind::Published, Space::Public)),
    ];
    oidc_providers: "/auth/oidc/providers" => |_| vec![
        Case::answers("/auth/oidc/providers", Actor::Anonymous, "lists configured sign-in providers"),
    ];
    bootstrap: "/auth/bootstrap" => |_| vec![
        Case::answers("/auth/bootstrap", Actor::Anonymous, "reports whether setup is pending"),
    ];
    login_theme: "/auth/login-theme" => |_| vec![
        Case::answers("/auth/login-theme", Actor::Anonymous, "serves the sign-in theme"),
    ];
    invite_theme: "/auth/invite-theme" => |_| vec![
        Case::answers("/auth/invite-theme", Actor::Anonymous, "serves the invitation theme"),
    ];
    health: "/health" => |_| vec![
        Case::answers("/health", Actor::Anonymous, "reports server health"),
    ];
    invite: "/invite/{token}" => |world| Space::ALL
        .into_iter()
        .map(|space| {
            // The token is a capability: whoever holds it may see the
            // invitation and the space it leads to.
            let invitation = item(Kind::Invitation, space);
            Case::shows(
                format!("/invite/{}", world.invitation_tokens[&space]),
                Actor::Anonymous,
                invitation,
            )
            .grants(&[invitation, item(Kind::Space, space)])
        })
        .collect();
    profile: "/users/{identity}" => |_| vec![
        Case::shows(format!("/users/{OWNER_IDENTITY}"), Actor::Anonymous, item(Kind::Published, Space::Public)),
    ];
    #[ignore = "LEAKED: /settings UnlistedAdmin private space theme name"]
    settings_public: "/settings" => |_| vec![
        Case::shows("/settings", Actor::Owner, Marker::SitePublic),
    ];
}
