//! Administration routes: moderation, audit, invitations, users, spaces,
//! media inventory, firewall and crawler views.

use super::{item, per_post, per_space};
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::{CATEGORY, INSTANCE_PAGE, media_name};

const MEDIA_KINDS: [Kind; 2] = [Kind::PublicMedia, Kind::PrivateMedia];

fn answers(uri: &str) -> Vec<Case> {
    vec![Case::answers(
        uri,
        Actor::Owner,
        "returns instance data with no seeded marker",
    )]
}

/// One case per seeded media file, compared against a never-existing name.
fn per_media(path: impl Fn(&str) -> String, shows: bool) -> Vec<Case> {
    let mut cases = Vec::new();
    for space in Space::ALL {
        for kind in MEDIA_KINDS {
            let name = media_name(kind, space);
            let uri = path(&name);
            let case = if shows {
                Case::shows(uri, Actor::Owner, item(kind, space))
            } else {
                Case::answers(uri, Actor::Owner, "names no seeded marker")
            };
            cases.push(case.absent(item(kind, space), Marker::Item(kind, space).name()));
        }
    }
    cases
}

fixtures! {
    #[ignore = "LEAKED: /spaces/{space}/investigations Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_investigations: "/spaces/{space}/investigations" => |_| per_space(|s| format!("/spaces/{s}/investigations"), |_| None);
    investigations: "/admin/investigations" => |_| vec![
        Case::shows("/admin/investigations", Actor::Owner, item(Kind::Published, Space::Private)),
    ];
    investigation: "/admin/investigations/{id}" => |world| vec![
        Case::shows(format!("/admin/investigations/{}", world.investigation), Actor::Owner, item(Kind::Published, Space::Private)),
    ];
    investigation_content: "/admin/investigations/{id}/content" => |world| vec![
        Case::shows(format!("/admin/investigations/{}/content", world.investigation), Actor::Owner, item(Kind::Published, Space::Private)),
    ];
    settings_export: "/admin/settings/export" => |_| answers("/admin/settings/export");
    #[ignore = "LEAKED: /admin/audit SiteAdmin, Operator, TokenAdmin draft, scheduled and private post slugs"]
    audit: "/admin/audit" => |_| vec![
        Case::shows("/admin/audit", Actor::Owner, item(Kind::Published, Space::Private)),
    ];
    #[ignore = "LEAKED: /admin/audit/user/{id} SiteAdmin, Operator, TokenAdmin draft, scheduled and private post slugs"]
    audit_user: "/admin/audit/user/{id}" => |world| vec![
        Case::shows(format!("/admin/audit/user/{}", world.id(Actor::Owner)), Actor::Owner, item(Kind::Published, Space::Private)),
    ];
    #[ignore = "LEAKED: /admin/audit/resource SiteAdmin, Operator, TokenAdmin existence of draft, scheduled and private posts"]
    audit_resource: "/admin/audit/resource" => |_| per_post(
        |s, slug| format!("/admin/audit/resource?type=post&id={s}/{CATEGORY}/{slug}"),
        true,
    );
    invitations: "/admin/invitations" => |_| vec![
        Case::shows("/admin/invitations", Actor::Owner, Marker::InstanceAdmin),
        Case::shows("/admin/invitations", Actor::Owner, item(Kind::Invitation, Space::Private)),
    ];
    invitation_themes: "/admin/invitation-themes" => |_| answers("/admin/invitation-themes");
    git_remotes: "/admin/git-remotes" => |_| vec![
        Case::shows("/admin/git-remotes", Actor::Owner, Marker::InstanceOperator),
    ];
    git_remotes_status: "/admin/git-remotes/status" => |_| answers("/admin/git-remotes/status");
    stats: "/admin/stats" => |_| answers("/admin/stats");
    baitai_jobs: "/admin/baitai/jobs" => |_| answers("/admin/baitai/jobs");
    baitai_events: "/admin/baitai/events" => |_| answers("/admin/baitai/events");
    encoding_catalog: "/admin/encoding/catalog" => |_| answers("/admin/encoding/catalog");
    admin_media: "/admin/media" => |_| vec![
        Case::shows("/admin/media", Actor::Owner, item(Kind::PrivateMedia, Space::Private)),
    ];
    admin_media_usage: "/admin/media/usage/{*filename}" => |_| per_media(|name| format!("/admin/media/usage/{name}"), false);
    honeypot: "/admin/honeypot" => |_| answers("/admin/honeypot");
    firewall: "/admin/firewall" => |_| answers("/admin/firewall");
    firewall_allowlist: "/admin/firewall/allowlist" => |_| answers("/admin/firewall/allowlist");
    firewall_blocklist: "/admin/firewall/blocklist" => |_| answers("/admin/firewall/blocklist");
    firewall_log: "/admin/firewall/log" => |_| answers("/admin/firewall/log");
    robots_preview: "/admin/crawlers/robots-preview" => |_| answers("/admin/crawlers/robots-preview");
    crawler_observation: "/admin/crawlers/observation" => |_| answers("/admin/crawlers/observation");
    users: "/admin/users" => |_| vec![
        Case::shows("/admin/users", Actor::Owner, item(Kind::Member, Space::Private)),
    ];
    user_permissions: "/admin/users/{id}/permissions" => |world| Space::ALL
        .into_iter()
        .map(|space| Case::shows(
            format!("/admin/users/{}/permissions", world.member_ids[&space]),
            Actor::Owner,
            item(Kind::Space, space),
        ))
        .collect();
    permissions_me: "/spaces/{space}/permissions/me" => |_| per_space(|s| format!("/spaces/{s}/permissions/me"), |_| None);
    #[ignore = "LEAKED: /admin/spaces/{space}/permissions Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_permissions: "/admin/spaces/{space}/permissions" => |_| per_space(|s| format!("/admin/spaces/{s}/permissions"), |_| None);
    admin_spaces: "/admin/spaces" => |_| vec![
        Case::shows("/admin/spaces", Actor::Owner, item(Kind::Space, Space::Private)),
    ];
    invite_policy: "/admin/spaces/{space}/invite-policy" => |_| per_space(|s| format!("/admin/spaces/{s}/invite-policy"), |_| None);
    customization_policy: "/admin/spaces/{space}/customization-policy" => |_| per_space(|s| format!("/admin/spaces/{s}/customization-policy"), |_| None);
    space_members: "/spaces/{space}/members" => |_| per_space(
        |s| format!("/spaces/{s}/members"),
        |space| Some(item(Kind::Member, space)),
    );
    #[ignore = "LEAKED: /spaces/{space}/invitations Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_invitations: "/spaces/{space}/invitations" => |_| per_space(
        |s| format!("/spaces/{s}/invitations"),
        |space| Some(item(Kind::Invitation, space)),
    );
    space_media: "/spaces/{space}/media" => |_| per_space(
        |s| format!("/spaces/{s}/media"),
        |space| Some(item(Kind::PrivateMedia, space)),
    );
    #[ignore = "LEAKED: /admin/posts/{space}/{category}/{slug}/access SiteAdmin, Operator, TokenAdmin private post existence"]
    post_access: "/admin/posts/{space}/{category}/{slug}/access" => |_| per_post(
        |s, slug| format!("/admin/posts/{s}/{CATEGORY}/{slug}/access"),
        false,
    );
    sidebars: "/admin/sidebars" => |_| answers("/admin/sidebars");
    sidebar_editor: "/admin/sidebars/{slug}/editor" => |world| vec![
        Case::shows(format!("/admin/sidebars/{}/editor", world.sidebar), Actor::Owner, Marker::InstanceAdmin),
    ];
    sidebar_targets: "/admin/sidebars/targets" => |_| answers("/admin/sidebars/targets");
    instance_pages: "/admin/pages" => |_| answers("/admin/pages");
    instance_page_templates: "/admin/pages/templates" => |_| answers("/admin/pages/templates");
    instance_page_catalog: "/admin/pages/editor/catalog" => |_| answers("/admin/pages/editor/catalog");
    instance_page_editor: "/admin/pages/{slug}/editor" => |_| answers(&format!("/admin/pages/{INSTANCE_PAGE}/editor"));
    instance_publication: "/admin/publications/{id}" => |world| answers(&format!(
        "/admin/publications/{}",
        world.instance_publication.as_deref().unwrap_or("0")
    ));
    instance_page: "/admin/pages/{slug}" => |_| answers(&format!("/admin/pages/{INSTANCE_PAGE}"));
    #[ignore = "LEAKED: /admin/remixes/by-file/{*filename} SiteAdmin, Operator, TokenAdmin existence and label of private media remixes"]
    remixes_by_file: "/admin/remixes/by-file/{*filename}" => |_| per_media(|name| format!("/admin/remixes/by-file/{name}"), false);
    #[ignore = "LEAKED: /admin/remixes/{id} SiteAdmin, Operator, TokenAdmin private media remix label"]
    remix: "/admin/remixes/{id}" => |world| Space::ALL
        .into_iter()
        .map(|space| Case::shows(
            format!("/admin/remixes/{}", world.remixes[&space]),
            Actor::Owner,
            item(Kind::PrivateMedia, space),
        ))
        .collect();
    remix_usage: "/admin/remixes/{id}/usage" => |world| Space::ALL
        .into_iter()
        .map(|space| Case::answers(
            format!("/admin/remixes/{}/usage", world.remixes[&space]),
            Actor::Owner,
            "lists where a remix is used",
        ))
        .collect();
    #[ignore = "LEAKED: /spaces/{space}/table-sources Outsider, PublicWriter, UnlistedAdmin private space existence"]
    table_sources: "/spaces/{space}/table-sources" => |_| per_space(|s| format!("/spaces/{s}/table-sources"), |_| None);
    #[ignore = "LEAKED: /spaces/{space}/destinations SiteAdmin, Operator, TokenAdmin, UnlistedAdmin draft, scheduled, private and managed draft titles; Outsider, PublicWriter, UnlistedAdmin private space existence"]
    destinations: "/spaces/{space}/destinations" => |_| per_space(
        |s| format!("/spaces/{s}/destinations"),
        |space| Some(item(Kind::Published, space)),
    );
}
