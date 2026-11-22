//! Authoring routes: managed posts, space pages, navigation, portal, Git
//! history, trash, media, settings and the caller's own account.

use super::{item, per_post, per_space};
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::{CATEGORY, World, post_slug};
use std::collections::HashMap;

const MANAGED: [Kind; 2] = [Kind::ManagedDraft, Kind::ManagedLive];
/// A well-formed post id no post has.
const ABSENT_ID: &str = "00000000-0000-4000-8000-00000000f00d";

fn answers(uri: &str) -> Vec<Case> {
    vec![Case::answers(
        uri,
        Actor::Owner,
        "returns the caller's own data",
    )]
}

/// One case per managed post, compared against a never-existing post id.
fn per_managed(world: &World, path: impl Fn(&str) -> String, shows: bool) -> Vec<Case> {
    let mut cases = Vec::new();
    for space in Space::ALL {
        for kind in MANAGED {
            let id = &world.managed_posts[&(kind, space)];
            let case = if shows {
                Case::shows(path(id), Actor::Owner, item(kind, space))
            } else {
                Case::answers(
                    path(id),
                    Actor::Owner,
                    "reads the managed post the URI names",
                )
            };
            cases.push(case.absent_as(item(kind, space), id.clone(), ABSENT_ID));
        }
    }
    cases
}

/// One case per space page.
fn per_page(world: &World, path: impl Fn(&str, &str) -> String, shows: bool) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            let uri = path(&space.slug(), &world.page_keys[&space]);
            let case = if shows {
                Case::shows(uri, Actor::Owner, item(Kind::Page, space))
            } else {
                Case::answers(uri, Actor::Owner, "reads the page the URI names")
            };
            case.absent(item(Kind::Space, space), space.slug())
        })
        .collect()
}

fn git_old(world: &World, verb: &str) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            let slug = post_slug(Kind::Published, space);
            Case::shows(
                format!(
                    "/git/{verb}/{}/{}/{CATEGORY}/{slug}",
                    world.old_commits[&space],
                    space.slug()
                ),
                Actor::Owner,
                item(Kind::OldVersion, space),
            )
            .absent(item(Kind::Published, space), slug)
        })
        .collect()
}

/// One case per space for a navigation or portal publication status.
fn publications(area: &str, ids: &HashMap<Space, String>) -> Vec<Case> {
    Space::ALL
        .into_iter()
        .map(|space| {
            Case::answers(
                format!(
                    "/spaces/{}/{area}/publications/{}",
                    space.slug(),
                    ids[&space]
                ),
                Actor::Owner,
                "reports a publication status",
            )
            .absent(item(Kind::Space, space), space.slug())
        })
        .collect()
}

fixtures! {
    capabilities: "/auth/capabilities" => |_| answers("/auth/capabilities");
    auth_me: "/auth/me" => |_| answers("/auth/me");
    passkeys: "/auth/passkeys" => |_| answers("/auth/passkeys");
    tokens: "/auth/tokens" => |_| vec![
        Case::shows("/auth/tokens", Actor::Owner, Marker::OwnerPersonal),
    ];
    totp_status: "/auth/totp/status" => |_| answers("/auth/totp/status");
    user_settings: "/settings/user" => |_| answers("/settings/user");
    #[ignore = "LEAKED: /settings/space/{space} Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_settings: "/settings/space/{space}" => |_| per_space(|s| format!("/settings/space/{s}"), |space| Some(item(Kind::Space, space)));
    media_list: "/media" => |_| vec![
        Case::shows("/media", Actor::Owner, item(Kind::PrivateMedia, Space::Private)),
    ];
    trash: "/trash" => |_| vec![
        Case::shows("/trash", Actor::Owner, item(Kind::Trashed, Space::Private)),
    ];
    #[ignore = "LEAKED: /git/history/{space}/{category}/{slug} signed-in attackers draft, scheduled and private post existence"]
    git_history: "/git/history/{space}/{category}/{slug}" => |_| per_post(
        |s, slug| format!("/git/history/{s}/{CATEGORY}/{slug}"),
        true,
    );
    git_version: "/git/version/{commit_id}/{space}/{category}/{slug}" => |world| git_old(world, "version");
    git_diff: "/git/diff/{commit_id}/{space}/{category}/{slug}" => |world| git_old(world, "diff");
    #[ignore = "LEAKED: /spaces/{space}/post-documents Outsider, PublicWriter, UnlistedAdmin private space existence"]
    post_documents_list: "/spaces/{space}/post-documents" => |_| per_space(
        |s| format!("/spaces/{s}/post-documents"),
        |space| Some(item(Kind::ManagedDraft, space)),
    );
    #[ignore = "LEAKED: /post-documents/{postId} every signed-in attacker managed draft existence by post id"]
    post_document: "/post-documents/{postId}" => |world| per_managed(world, |id| format!("/post-documents/{id}"), true);
    #[ignore = "LEAKED: /post-documents/{postId}/history every signed-in attacker managed draft existence by post id"]
    post_document_history: "/post-documents/{postId}/history" => |world| per_managed(world, |id| format!("/post-documents/{id}/history"), false);
    #[ignore = "LEAKED: /post-documents/{postId}/versions every signed-in attacker managed draft existence by post id"]
    post_document_versions: "/post-documents/{postId}/versions" => |world| per_managed(world, |id| format!("/post-documents/{id}/versions"), false);
    post_document_published: "/post-documents/{postId}/versions/published/{version}" => |world| Space::ALL
        .into_iter()
        .map(|space| {
            let id = &world.managed_posts[&(Kind::ManagedLive, space)];
            Case::shows(format!("/post-documents/{id}/versions/published/1"), Actor::Owner, item(Kind::ManagedLive, space))
                .absent_as(item(Kind::ManagedLive, space), id.clone(), ABSENT_ID)
        })
        .collect();
    #[ignore = "LEAKED: /post-documents/{postId}/versions/drafts/{slot} every signed-in attacker managed draft existence by post id"]
    post_document_draft_slot: "/post-documents/{postId}/versions/drafts/{slot}" => |world| per_managed(world, |id| format!("/post-documents/{id}/versions/drafts/1"), true);
    post_document_live: "/post-documents/{postId}/live" => |world| Space::ALL
        .into_iter()
        .map(|space| {
            let id = &world.managed_posts[&(Kind::ManagedLive, space)];
            Case::shows(format!("/post-documents/{id}/live"), Actor::Owner, item(Kind::ManagedLive, space))
                .absent_as(item(Kind::ManagedLive, space), id.clone(), ABSENT_ID)
        })
        .collect();
    #[ignore = "LEAKED: /post-documents/{postId}/history/{revision} every signed-in attacker managed draft existence by post id"]
    post_document_revision: "/post-documents/{postId}/history/{revision}" => |world| per_managed(world, |id| format!("/post-documents/{id}/history/1"), true);
    #[ignore = "LEAKED: /post-documents/{postId}/history/{revision}/document every signed-in attacker managed draft existence by post id"]
    post_document_revision_document: "/post-documents/{postId}/history/{revision}/document" => |world| per_managed(world, |id| format!("/post-documents/{id}/history/1/document"), true);
    #[ignore = "LEAKED: /post-documents/{postId}/export every signed-in attacker managed draft existence by post id"]
    post_document_export: "/post-documents/{postId}/export" => |world| per_managed(world, |id| format!("/post-documents/{id}/export?revision=1"), true);
    post_document_publication: "/post-documents/{postId}/publications/{operationId}" => |world| Space::ALL
        .into_iter()
        .map(|space| {
            let id = &world.managed_posts[&(Kind::ManagedLive, space)];
            Case::answers(
                format!("/post-documents/{id}/publications/{}", world.managed_publications[&space]),
                Actor::Owner,
                "reports a publication status",
            )
            .absent_as(item(Kind::ManagedLive, space), id.clone(), ABSENT_ID)
        })
        .collect();
    post_document_resolve: "/spaces/{space}/post-documents/resolve/{category}/{slug}" => |_| per_post(
        |s, slug| format!("/spaces/{s}/post-documents/resolve/{CATEGORY}/{slug}"),
        true,
    );
    post_document_resolve_source: "/spaces/{space}/post-documents/resolve/{category}/{slug}/source" => |_| per_post(
        |s, slug| format!("/spaces/{s}/post-documents/resolve/{CATEGORY}/{slug}/source"),
        true,
    );
    #[ignore = "LEAKED: /spaces/{space}/post-documents/preview-context Outsider, PublicWriter, UnlistedAdmin private space existence"]
    post_document_preview_context: "/spaces/{space}/post-documents/preview-context" => |_| per_space(
        |s| format!("/spaces/{s}/post-documents/preview-context"),
        |_| None,
    );
    #[ignore = "LEAKED: /spaces/{space}/pages Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_pages: "/spaces/{space}/pages" => |_| per_space(|s| format!("/spaces/{s}/pages"), |space| Some(item(Kind::Page, space)));
    #[ignore = "LEAKED: /spaces/{space}/pages/templates Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_page_templates: "/spaces/{space}/pages/templates" => |_| per_space(|s| format!("/spaces/{s}/pages/templates"), |_| None);
    #[ignore = "LEAKED: /spaces/{space}/pages/{key}/editor Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_page_editor: "/spaces/{space}/pages/{key}/editor" => |world| per_page(world, |s, key| format!("/spaces/{s}/pages/{key}/editor"), true);
    #[ignore = "LEAKED: /spaces/{space}/pages/{key}/catalog Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_page_catalog: "/spaces/{space}/pages/{key}/catalog" => |world| per_page(world, |s, key| format!("/spaces/{s}/pages/{key}/catalog"), false);
    #[ignore = "LEAKED: /spaces/{space}/pages/{key}/publications/{id} Outsider, PublicWriter, UnlistedAdmin private space existence"]
    space_page_publication: "/spaces/{space}/pages/{key}/publications/{id}" => |world| Space::ALL
        .into_iter()
        .map(|space| Case::answers(
            format!(
                "/spaces/{}/pages/{}/publications/{}",
                space.slug(),
                world.page_keys[&space],
                world.page_publications.get(&space).map_or("0", String::as_str)
            ),
            Actor::Owner,
            "reports a publication status",
        )
        .absent(item(Kind::Space, space), space.slug()))
        .collect();
    #[ignore = "LEAKED: /spaces/{space}/navigation/publications/{id} Outsider, PublicWriter, UnlistedAdmin private space existence"]
    navigation_publication: "/spaces/{space}/navigation/publications/{id}" => |world| publications(
        "navigation",
        &world.navigation_publications,
    );
    #[ignore = "LEAKED: /spaces/{space}/portal/publications/{id} Outsider, PublicWriter, UnlistedAdmin private space existence"]
    portal_publication: "/spaces/{space}/portal/publications/{id}" => |world| publications(
        "portal",
        &world.portal_publications,
    );
    #[ignore = "LEAKED: /spaces/{space}/navigation/editor Outsider, PublicWriter, UnlistedAdmin private space existence"]
    navigation_editor: "/spaces/{space}/navigation/editor" => |_| per_space(|s| format!("/spaces/{s}/navigation/editor"), |_| None);
    #[ignore = "LEAKED: /spaces/{space}/navigation/catalog Outsider, PublicWriter, UnlistedAdmin private space existence"]
    navigation_catalog: "/spaces/{space}/navigation/catalog" => |_| per_space(|s| format!("/spaces/{s}/navigation/catalog"), |_| None);
    build_status: "/build/{id}" => |world| answers(&format!("/build/{}", world.build_id));
    #[ignore = "LEAKED: /spaces/{space}/portal/editor Outsider, PublicWriter, UnlistedAdmin private space existence"]
    portal_editor: "/spaces/{space}/portal/editor" => |_| per_space(|s| format!("/spaces/{s}/portal/editor"), |_| None);
    #[ignore = "LEAKED: /spaces/{space}/portal/catalog Outsider, PublicWriter, UnlistedAdmin private space existence"]
    portal_catalog: "/spaces/{space}/portal/catalog" => |_| per_space(|s| format!("/spaces/{s}/portal/catalog"), |space| Some(item(Kind::Published, space)));
    #[ignore = "LEAKED: /spaces/{space}/destinations/{key}/sections Outsider, PublicWriter, UnlistedAdmin private space existence"]
    destination_sections: "/spaces/{space}/destinations/{key}/sections" => |world| per_page(world, |s, key| format!("/spaces/{s}/destinations/{key}/sections"), false);
}
