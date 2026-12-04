//! The request-time read rules in `api::access`, the SQL in `sakka_db::reach`
//! and the product promise in [`may_see`] agree for every actor and every
//! seeded space, post and media file.
//!
//! The SQL leaves out private posts reachable only by a per-post grant; no
//! actor in this world holds one, so the three agree on every seeded post.

use super::fixtures::POST_KINDS;
use super::markers::{Actor, Kind, Marker, Space, may_see};
use super::walk::with_world;
use super::world::{CATEGORY, World, media_name, post_slug};
use crate::api::access::{self, SpaceScope, VisiblePost};
use crate::api::auth::AuthUser;
use sakka_content::content::post_visibility::PostVisibility;

const ACTORS: [Actor; 8] = [
    Actor::Owner,
    Actor::Anonymous,
    Actor::Outsider,
    Actor::PublicWriter,
    Actor::UnlistedAdmin,
    Actor::SiteAdmin,
    Actor::Operator,
    Actor::TokenAdmin,
];

/// Evaluate a boolean SQL expression.
async fn sql(world: &World, expression: &str, from: &str) -> bool {
    let query = format!("SELECT CAST(CASE WHEN {expression} THEN 1 ELSE 0 END AS BIGINT) {from}");
    let rows: Vec<i64> = sqlx::query_scalar(sakka_db::sq(&query))
        .fetch_all(&world.state.pool)
        .await
        .unwrap_or_else(|error| panic!("{query}: {error}"));
    assert_eq!(rows.len(), 1, "{query} matched {} rows", rows.len());
    rows[0] == 1
}

fn uid(user: Option<&AuthUser>) -> String {
    user.map_or_else(|| "NULL".to_owned(), |user| user.id.to_string())
}

/// Rust and SQL answers that differ from each other or from the promise.
fn compare(
    failures: &mut Vec<String>,
    what: String,
    actor: Actor,
    rust: bool,
    sql: bool,
    promise: Option<bool>,
) {
    if rust != sql || promise.is_some_and(|promise| promise != rust) {
        failures.push(format!(
            "{what} as {actor:?}: access.rs {rust}, reach.rs {sql}, may_see {promise:?}"
        ));
    }
}

async fn spaces(world: &World, actor: Actor, failures: &mut Vec<String>) {
    let user = world.auth_user(actor);
    for space in Space::ALL {
        let slug = space.slug();
        let rust = SpaceScope::lookup(&world.state.pool, user.as_ref(), &slug)
            .await
            .expect("space lookup")
            .is_some();
        let sql = sql(
            world,
            &sakka_db::reach::space(&uid(user.as_ref()), &format!("'{slug}'")),
            "",
        )
        .await;
        // Reading a space is reading its published content.
        let promise = may_see(actor, Marker::Item(Kind::Published, space));
        compare(
            failures,
            format!("space {space:?}"),
            actor,
            rust,
            sql,
            Some(promise),
        );
    }
}

async fn posts(world: &World, actor: Actor, failures: &mut Vec<String>) {
    let user = world.auth_user(actor);
    for space in Space::ALL {
        let mut candidates = Vec::new();
        for kind in POST_KINDS {
            let slug = post_slug(kind, space);
            let from = format!(
                "FROM posts p WHERE p.space = '{}' AND p.category = '{CATEGORY}' AND p.slug = '{slug}'",
                space.slug()
            );
            let rust = VisiblePost::resolve(
                &world.state,
                user.as_ref(),
                &space.slug(),
                CATEGORY,
                &slug,
                None,
            )
            .await
            .is_ok();
            let reach = sql(
                world,
                &sakka_db::reach::post(&uid(user.as_ref()), "p"),
                &from,
            )
            .await;
            let promise = may_see(actor, Marker::Item(kind, space));
            compare(
                failures,
                format!("post {kind:?} in {space:?}"),
                actor,
                rust,
                reach,
                Some(promise),
            );

            let key = (space.slug(), CATEGORY.to_owned(), slug.clone());
            let meta = sakka_db::posts::find_post_metadata_many(
                &world.state.pool,
                std::slice::from_ref(&key),
            )
            .await
            .expect("post metadata")
            .remove(&key)
            .expect("seeded post row");
            let unpublished = meta.draft
                || sakka_content::content::publish_at::hidden_by_publish_at(
                    meta.publish_at.as_deref(),
                );
            candidates.push((kind, slug, meta.visibility, unpublished, from));
        }
        if SpaceScope::lookup(&world.state.pool, user.as_ref(), &space.slug())
            .await
            .expect("space lookup")
            .is_none()
        {
            // Discovery runs only after the space gate passed.
            continue;
        }
        let keys: Vec<(String, String, PostVisibility, bool)> = candidates
            .iter()
            .map(|(_, slug, visibility, unpublished, _)| {
                (CATEGORY.to_owned(), slug.clone(), *visibility, *unpublished)
            })
            .collect();
        let found = access::discoverable_post_keys_in_space(
            &world.state,
            user.as_ref(),
            &space.slug(),
            &keys,
        )
        .await
        .expect("discoverable posts");
        for (kind, slug, _, _, from) in &candidates {
            let rust = found.contains(&(CATEGORY.to_owned(), slug.clone()));
            let reach = sql(
                world,
                &sakka_db::reach::discover_post(&uid(user.as_ref()), "p"),
                from,
            )
            .await;
            compare(
                failures,
                format!("discovery of {kind:?} in {space:?}"),
                actor,
                rust,
                reach,
                None,
            );
        }
    }
}

async fn media(world: &World, actor: Actor, failures: &mut Vec<String>) {
    let user = world.auth_user(actor);
    for space in Space::ALL {
        for kind in [Kind::PublicMedia, Kind::PrivateMedia] {
            let name = media_name(kind, space);
            let row = sakka_db::media::find(&world.state.pool, &name)
                .await
                .expect("media lookup")
                .expect("seeded media row");
            let rust = match user.as_ref() {
                Some(user) => {
                    access::require_media_filename_read(&world.state, user, &name, Some(&row))
                        .await
                        .is_ok()
                }
                None => {
                    SpaceScope::lookup(&world.state.pool, None, &space.slug())
                        .await
                        .expect("space lookup")
                        .is_some()
                        && (!row.is_private
                            || access::can_view_private_media(&world.state, None, &name, &row)
                                .await)
                }
            };
            let from = format!("FROM media m WHERE m.filename = '{name}'");
            let reach = sql(
                world,
                &sakka_db::reach::media(&uid(user.as_ref()), "m", &format!("'{}'", space.slug())),
                &from,
            )
            .await;
            let promise = may_see(actor, Marker::Item(kind, space));
            compare(
                failures,
                format!("media {kind:?} in {space:?}"),
                actor,
                rust,
                reach,
                Some(promise),
            );
        }
    }
}

#[test]
fn access_rules_reach_sql_and_promise_agree() {
    with_world(|world| {
        Box::pin(async move {
            let mut failures = Vec::new();
            for actor in ACTORS {
                spaces(world, actor, &mut failures).await;
                posts(world, actor, &mut failures).await;
                media(world, actor, &mut failures).await;
            }
            assert!(
                failures.is_empty(),
                "{} disagreements:\n  {}",
                failures.len(),
                failures.join("\n  ")
            );
        })
    });
}
