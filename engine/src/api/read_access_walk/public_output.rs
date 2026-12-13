//! Public output: the site build run through `POST /build`, its output folder
//! searched for markers anonymous may not see, and its pages requested
//! through the reader routes. Each transition below is a change that must
//! withdraw content: the output served before the next build and the output
//! of that build must both lose it.

use super::captured::restored_world;
use super::markers::{Actor, Kind, Marker, Space, may_see};
use super::world::{CATEGORY, World, media_name, post_slug};
use axum::http::Method;
use serde_json::json;
use std::path::{Path, PathBuf};

fn files(directory: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            files(&path, found);
        } else {
            found.push(path);
        }
    }
}

fn contains(text: &str, marker: Marker) -> bool {
    let text = without_broken_links(text, &marker.name());
    text.contains(&marker.text()) || text.contains(&marker.name())
}

/// A link the build cannot resolve renders as
/// `<a href="#broken-wikilink-SLUG" ...>SLUG</a>`. The slug there is the
/// linking author's own text, and a hidden target renders exactly like a
/// missing one, so it is not the target's data.
fn without_broken_links(text: &str, name: &str) -> String {
    let name = regex::escape(name);
    let pattern = format!("<a href=\"#broken-wikilink-{name}\"[^>]*>{name}</a>");
    regex::Regex::new(&pattern)
        .expect("broken link pattern")
        .replace_all(text, "")
        .into_owned()
}

/// The generation the server currently serves. Older generations stay on
/// disk but are not served.
fn served_generation(world: &World) -> PathBuf {
    let publication = world.state.output_dir.join(".sakka-public");
    let pointer: serde_json::Value = serde_json::from_slice(
        &std::fs::read(publication.join("current.json")).expect("current generation pointer"),
    )
    .expect("generation pointer JSON");
    publication
        .join("generations")
        .join(pointer["current"].as_str().expect("current generation"))
}

/// Files of the served generation, relative to it, that contain `marker`.
/// Compressed copies (`.br`, `.gz`) are skipped; they mirror the plain file.
fn output_files_with(world: &World, marker: Marker) -> Vec<String> {
    let root = &served_generation(world);
    let mut all = Vec::new();
    files(root, &mut all);
    all.retain(|path| {
        !matches!(
            path.extension().and_then(|extension| extension.to_str()),
            Some("br" | "gz")
        )
    });
    all.into_iter()
        .filter(|path| {
            let text =
                String::from_utf8_lossy(&std::fs::read(path).unwrap_or_default()).to_lowercase();
            contains(&text, marker)
        })
        .map(|path| {
            path.strip_prefix(root.as_path())
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

/// Every marker anonymous may not see, other than `except`, found in the
/// output folder: `file: marker`.
fn forbidden_in_output(world: &World, except: &[Marker]) -> Vec<String> {
    Marker::all()
        .into_iter()
        .filter(|marker| !may_see(Actor::Anonymous, *marker) && !except.contains(marker))
        .flat_map(|marker| {
            output_files_with(world, marker)
                .into_iter()
                .map(move |file| format!("{file}: {} ({})", marker.text(), marker.label()))
        })
        .collect()
}

/// The URL path that serves an output file.
fn url_of(file: &str) -> String {
    let path = file.strip_suffix("index.html").unwrap_or(file);
    format!("site:/{path}")
}

/// Requests every given output page as anonymous and reports the ones whose
/// response still holds `marker`.
async fn served_with(world: &World, pages: &[String], marker: Marker) -> Vec<String> {
    let mut found = Vec::new();
    for page in pages {
        let uri = url_of(page);
        let reply = world.call(Actor::Anonymous, Method::GET, &uri, None).await;
        if contains(&reply.text().to_lowercase(), marker) {
            found.push(format!(
                "{uri} answered {} with {}",
                reply.status,
                marker.text()
            ));
        }
    }
    found
}

async fn owner(world: &World, method: Method, uri: &str, body: serde_json::Value) {
    let reply = world
        .call(Actor::Owner, method.clone(), uri, Some(body))
        .await;
    assert!(
        reply.status.is_success(),
        "{method} {uri} answered {}: {}",
        reply.status,
        reply.text()
    );
}

/// Runs `change`, then checks that `gone` is no longer served from the old
/// output and is absent from the next build's output.
async fn withdraws(
    world: &mut World,
    gone: &[Marker],
    except: &[Marker],
    change: impl AsyncFnOnce(&World),
) {
    let mut pages = Vec::new();
    for marker in gone {
        let found = output_files_with(world, *marker);
        assert!(
            !found.is_empty(),
            "control: the first build does not hold {}",
            marker.text()
        );
        pages.extend(found);
    }
    pages.sort();
    pages.dedup();
    change(&*world).await;
    let mut failures = Vec::new();
    for marker in gone {
        failures.extend(served_with(world, &pages, *marker).await);
    }
    world.build_site().await;
    for marker in gone {
        for file in output_files_with(world, *marker) {
            failures.push(format!("rebuilt output {file} holds {}", marker.text()));
        }
        failures.extend(served_with(world, &pages, *marker).await);
    }
    failures.extend(forbidden_in_output(world, except));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn item(kind: Kind, space: Space) -> Marker {
    Marker::Item(kind, space)
}

fn post_uri(kind: Kind, space: Space) -> String {
    format!(
        "/spaces/{}/{CATEGORY}/posts/{}",
        space.slug(),
        post_slug(kind, space)
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn site_build_holds_only_what_anonymous_may_see() {
    let world = restored_world().await;
    for control in [
        Marker::SitePublic,
        item(Kind::Published, Space::Public),
        item(Kind::Published, Space::Unlisted),
    ] {
        assert!(
            !output_files_with(&world, control).is_empty(),
            "control: the build does not hold {}",
            control.text()
        );
    }
    // Drafts, scheduled posts before their time, private posts, private
    // spaces and private media must all be absent.
    let failures = forbidden_in_output(&world, &[]);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn post_made_private_leaves_public_output() {
    let mut world = restored_world().await;
    let marker = item(Kind::Published, Space::Public);
    withdraws(&mut world, &[marker], &[], async |world| {
        owner(
            world,
            Method::PUT,
            &post_uri(Kind::Published, Space::Public),
            json!({"visibility": "private"}),
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn trashed_post_leaves_public_output() {
    let mut world = restored_world().await;
    let marker = item(Kind::Published, Space::Public);
    withdraws(&mut world, &[marker], &[], async |world| {
        let reply = world
            .call(
                Actor::Owner,
                Method::DELETE,
                &post_uri(Kind::Published, Space::Public),
                None,
            )
            .await;
        assert!(reply.status.is_success(), "trash: {}", reply.text());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deleted_page_leaves_public_output() {
    let mut world = restored_world().await;
    let marker = item(Kind::Page, Space::Public);
    withdraws(&mut world, &[marker], &[], async |world| {
        let uri = format!(
            "/spaces/{}/pages/{}",
            Space::Public.slug(),
            world.page_keys[&Space::Public]
        );
        let reply = world.call(Actor::Owner, Method::DELETE, &uri, None).await;
        assert!(reply.status.is_success(), "page delete: {}", reply.text());
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn space_made_private_leaves_public_output() {
    let mut world = restored_world().await;
    let space = Space::Unlisted;
    let gone = [
        item(Kind::Published, space),
        item(Kind::ManagedLive, space),
        item(Kind::Page, space),
    ];
    withdraws(&mut world, &gone, &[], async |world| {
        owner(
            world,
            Method::PUT,
            &format!("/spaces/{}", space.slug()),
            json!({"visibility": "private"}),
        )
        .await;
    })
    .await;
    // Every item of the now private space must be gone, its name included.
    let remaining: Vec<String> = Kind::ALL
        .into_iter()
        .map(|kind| item(kind, space))
        .flat_map(|marker| output_files_with(&world, marker))
        .collect();
    assert!(
        remaining.is_empty(),
        "items of the now private space: {remaining:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn git_restore_to_a_private_version_leaves_public_output() {
    let mut world = restored_world().await;
    let space = Space::Public;
    let marker = item(Kind::PrivatePost, space);
    // Publish the post that was created private, so its first Git version
    // is the private one.
    owner(
        &world,
        Method::PUT,
        &post_uri(Kind::PrivatePost, space),
        json!({"visibility": "public"}),
    )
    .await;
    world.build_site().await;
    let history = world
        .call(
            Actor::Owner,
            Method::GET,
            &format!(
                "/git/history/{}/{CATEGORY}/{}",
                space.slug(),
                post_slug(Kind::PrivatePost, space)
            ),
            None,
        )
        .await
        .json();
    let first = history
        .as_array()
        .and_then(|commits| commits.last())
        .and_then(|commit| commit["full_id"].as_str())
        .expect("first version")
        .to_owned();
    withdraws(&mut world, &[marker], &[], async |world| {
        owner(
            world,
            Method::POST,
            "/git/restore",
            json!({
                "space": space.slug(),
                "category": CATEGORY,
                "slug": post_slug(Kind::PrivatePost, space),
                "version_id": first,
            }),
        )
        .await;
    })
    .await;
}

/// The managed live post of `space`, its current draft revision and its live
/// version, as the owner reads them.
async fn managed_live(world: &World, space: Space) -> (String, serde_json::Value) {
    let id = world.managed_posts[&(Kind::ManagedLive, space)].clone();
    let document = world
        .call(
            Actor::Owner,
            Method::GET,
            &format!("/post-documents/{id}"),
            None,
        )
        .await;
    assert!(
        document.status.is_success(),
        "managed read: {}",
        document.text()
    );
    (id, document.json())
}

/// Sends a publication request as the owner and waits until it finished.
async fn publication(world: &World, id: &str, action: &str, body: serde_json::Value) {
    let reply = world
        .call(
            Actor::Owner,
            Method::POST,
            &format!("/post-documents/{id}/{action}"),
            Some(body),
        )
        .await;
    assert!(reply.status.is_success(), "{action}: {}", reply.text());
    let operation = reply.json()["id"]
        .as_str()
        .expect("operation id")
        .to_owned();
    world
        .wait_until_done(&format!("/post-documents/{id}/publications/{operation}"))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn unpublished_managed_post_leaves_public_output() {
    let mut world = restored_world().await;
    let marker = item(Kind::ManagedLive, Space::Public);
    withdraws(&mut world, &[marker], &[], async |world| {
        let (id, _) = managed_live(world, Space::Public).await;
        publication(
            world,
            &id,
            "unpublish",
            json!({"requestId": uuid::Uuid::new_v4().to_string(), "expectedLiveVersion": 1}),
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn managed_post_made_private_leaves_public_output() {
    let mut world = restored_world().await;
    let space = Space::Public;
    let marker = item(Kind::ManagedLive, space);
    withdraws(&mut world, &[marker], &[], async |world| {
        let (id, state) = managed_live(world, space).await;
        let mut draft = state["document"].clone();
        draft["metadata"]["visibility"] = json!("private");
        let saved = world
            .call(
                Actor::Owner,
                Method::PUT,
                &format!("/post-documents/{id}"),
                Some(json!({
                    "requestId": uuid::Uuid::new_v4().to_string(),
                    "expectedRevision": state["draftRevision"],
                    "document": draft,
                })),
            )
            .await;
        assert!(saved.status.is_success(), "save: {}", saved.text());
        publication(
            world,
            &id,
            "publish",
            json!({
                "expectedRevision": saved.json()["draftRevision"],
                "requestId": uuid::Uuid::new_v4().to_string(),
            }),
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn post_moved_to_a_private_space_leaves_public_output() {
    let mut world = restored_world().await;
    let marker = item(Kind::Published, Space::Public);
    withdraws(&mut world, &[marker], &[], async |world| {
        owner(
            world,
            Method::POST,
            &format!("{}/move", post_uri(Kind::Published, Space::Public)),
            json!({"target_space": Space::Private.slug(), "target_category": CATEGORY}),
        )
        .await;
    })
    .await;
}

/// Deleting a category moves its posts; one moved into a private space must
/// leave the output.
#[tokio::test(flavor = "multi_thread")]
async fn category_delete_moving_a_post_to_a_private_space_leaves_public_output() {
    let mut world = restored_world().await;
    let space = Space::Public;
    let marker = item(Kind::Published, space);
    let category = "walk-removed-category";
    owner(
        &world,
        Method::POST,
        &format!("/spaces/{}/categories", space.slug()),
        json!({"name": category}),
    )
    .await;
    owner(
        &world,
        Method::POST,
        &format!("{}/move", post_uri(Kind::Published, space)),
        json!({"target_space": space.slug(), "target_category": category}),
    )
    .await;
    world.build_site().await;
    withdraws(&mut world, &[marker], &[], async |world| {
        owner(
            world,
            Method::DELETE,
            &format!("/spaces/{}/categories/{category}", space.slug()),
            json!({
                "selected_posts": [post_slug(Kind::Published, space)],
                "target_space": Space::Private.slug(),
                "target_category": CATEGORY,
            }),
        )
        .await;
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn media_made_private_leaves_the_reader() {
    let mut world = restored_world().await;
    let space = Space::Public;
    let marker = item(Kind::PublicMedia, space);
    let uri = format!("site:/media/{}", media_name(Kind::PublicMedia, space));
    let before = world.call(Actor::Anonymous, Method::GET, &uri, None).await;
    assert!(
        contains(&before.text().to_lowercase(), marker),
        "control: {uri} answered {} without {}",
        before.status,
        marker.text()
    );
    owner(
        &world,
        Method::PUT,
        &format!("/media/visibility/{}", media_name(Kind::PublicMedia, space)),
        json!({"is_private": true}),
    )
    .await;
    let mut failures = Vec::new();
    for stage in ["before the next build", "after the next build"] {
        if stage == "after the next build" {
            world.build_site().await;
            failures.extend(
                output_files_with(&world, marker)
                    .into_iter()
                    .map(|file| format!("rebuilt output {file} holds {}", marker.text())),
            );
        }
        let reply = world.call(Actor::Anonymous, Method::GET, &uri, None).await;
        if contains(&reply.text().to_lowercase(), marker) {
            failures.push(format!(
                "{stage}: {uri} answered {} with {}",
                reply.status,
                marker.text()
            ));
        }
    }
    failures.extend(forbidden_in_output(&world, &[]));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
