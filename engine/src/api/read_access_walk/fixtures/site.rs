//! Public site paths: the built pages, feeds, sitemap and search index, and
//! media URLs, requested through the reader routes. Only readable spaces are
//! built, so these cases cover the public and unlisted spaces; the output
//! scan in `public_output.rs` covers what must be absent.

use super::item;
use crate::api::read_access_walk::markers::{Actor, Kind, Marker, Space};
use crate::api::read_access_walk::walk::Case;
use crate::api::read_access_walk::world::{CATEGORY, media_name, post_slug};

const BUILT: [Space; 2] = [Space::Unlisted, Space::Public];

fn anonymous(uri: String, marker: Marker) -> Case {
    Case::shows(uri, Actor::Anonymous, marker)
}

fixtures! {
    site_home: "site:/" => |_| vec![anonymous("site:/".into(), Marker::SitePublic)];
    site_blogs: "site:/blogs/" => |_| vec![anonymous("site:/blogs/".into(), item(Kind::Space, Space::Public))];
    site_space: "site:/blogs/{space}/" => |_| BUILT
        .into_iter()
        .map(|space| anonymous(format!("site:/blogs/{}/", space.slug()), item(Kind::Space, space)))
        .collect();
    site_category: "site:/blogs/{space}/{category}/" => |_| BUILT
        .into_iter()
        .map(|space| anonymous(format!("site:/blogs/{}/{CATEGORY}/", space.slug()), item(Kind::Published, space)))
        .collect();
    site_post: "site:/blogs/{space}/{category}/{slug}/" => |_| BUILT
        .into_iter()
        .flat_map(|space| [Kind::Published, Kind::ManagedLive].map(|kind| anonymous(
            format!("site:/blogs/{}/{CATEGORY}/{}/", space.slug(), post_slug(kind, space)),
            item(kind, space),
        )))
        .collect();
    site_tag: "site:/blogs/{space}/tags/{tag}/" => |_| BUILT
        .into_iter()
        .map(|space| {
            let tag = post_slug(Kind::Published, space);
            anonymous(format!("site:/blogs/{}/tags/{tag}/", space.slug()), item(Kind::Published, space))
        })
        .collect();
    site_space_feed: "site:/blogs/{space}/feed.xml" => |_| BUILT
        .into_iter()
        .map(|space| anonymous(format!("site:/blogs/{}/feed.xml", space.slug()), item(Kind::Published, space)))
        .collect();
    site_feed: "site:/feed.xml" => |_| vec![anonymous("site:/feed.xml".into(), item(Kind::Published, Space::Public))];
    site_sitemap: "site:/sitemap.xml" => |_| vec![anonymous("site:/sitemap.xml".into(), item(Kind::Published, Space::Public))];
    site_search: "site:/search-index.json" => |_| vec![anonymous("site:/search-index.json".into(), item(Kind::Published, Space::Public))];
    site_media: "site:/media/{*path}" => |_| Space::ALL
        .into_iter()
        .flat_map(|space| [Kind::PublicMedia, Kind::PrivateMedia].map(|kind| {
            let marker = item(kind, space);
            Case::shows(format!("site:/media/{}", media_name(kind, space)), Actor::Owner, marker)
                .absent(marker, marker.name())
        }))
        .collect();
}
