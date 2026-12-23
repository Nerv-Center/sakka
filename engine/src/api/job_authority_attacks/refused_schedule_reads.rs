//! What readers get from a scheduled post whose author lost access before its
//! publication time, once that time has passed. The schedule tick never runs in
//! these tests, so they cover the time before the next one.

use super::*;
use std::collections::BTreeSet;

const NEWS: &str = "news";
const PICTURE: &str = "news/picture.png";
const CONTRIBUTOR: &str = "helper@example.invalid";

/// How the author of `due-refused` lost access.
#[derive(Clone, Copy, Debug)]
enum Cause {
    AccountDisabled,
    RoleRemoved,
}

struct Desk {
    h: Harness,
    keeper: (i64, String),
    author: (i64, String),
    reader: (i64, String),
}

/// A space with `target`, a plain post, and two due posts that link to it:
/// `due-kept` by an author in good standing and `due-refused` by one who lost
/// access before it was due, by `cause`.
async fn desk(cause: Cause) -> Desk {
    let h = Harness::new().await;
    h.space(NEWS, "public").await;
    crate::commands::restore_default_theme(&h.state.project_dir).unwrap();
    let keeper = h.admin("desk-keeper").await;
    let kept = h.user("desk-kept").await;
    let author = h.user("desk-refused").await;
    let reader = h.user("desk-reader").await;
    h.grant(keeper.0, NEWS, "space-admin").await;
    h.grant(kept.0, NEWS, "author").await;
    h.grant(author.0, NEWS, "author").await;
    h.grant(reader.0, NEWS, "author").await;
    sakka_db::categories::insert(
        h.pool(),
        &sakka_db::categories::CategoryRow {
            space: NEWS.into(),
            slug: "general".into(),
            name: "General".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();
    h.media(PICTURE, PNG, Some(kept.0), false).await;

    let content = h.state.project_dir.join("content");
    let due = "publish_at = \"2020-01-01T00:00:00Z\"\n";
    for (slug, time) in [("target", ""), ("due-kept", due), ("due-refused", due)] {
        let body = if time.is_empty() {
            "Body".to_owned()
        } else {
            format!("See [[target]].\n\n#media(\"{PICTURE}\")")
        };
        std::fs::write(
            content.join(NEWS).join("general").join(format!("{slug}.typ")),
            format!(
                "---\ntitle = \"{slug}\"\ndate = \"2026-01-01\"\ntags = [\"{slug}\"]\n{time}---\n{body}\n"
            ),
        )
        .unwrap();
    }
    sakka_db::posts::sync_from_dir(h.pool(), &content)
        .await
        .unwrap();
    for (slug, owner) in [
        ("target", kept.0),
        ("due-kept", kept.0),
        ("due-refused", author.0),
    ] {
        sqlx::query(sakka_db::sq("UPDATE posts SET author_id=$1 WHERE slug=$2"))
            .bind(owner)
            .bind(slug)
            .execute(h.pool())
            .await
            .unwrap();
        sakka_db::post_contributors::record_edit_from_git(
            h.pool(),
            NEWS,
            "general",
            slug,
            CONTRIBUTOR,
            Some("Helper"),
            1,
            1,
            1,
        )
        .await
        .unwrap();
    }
    sakka_db::test_support::lose_access_before_due(h.pool(), async {
        match cause {
            Cause::AccountDisabled => h.set_disabled(&keeper.1, author.0, true).await,
            Cause::RoleRemoved => h.remove_grant(&keeper.1, NEWS, author.0).await,
        }
    })
    .await;
    Desk {
        h,
        keeper,
        author,
        reader,
    }
}

impl Desk {
    async fn get(&self, credential: Credential<'_>, uri: &str) -> (StatusCode, Value) {
        self.h.json("GET", uri, credential, Value::Null).await
    }

    /// The sorted `field` values of the items `uri` lists for `credential`.
    async fn listed(&self, credential: Credential<'_>, uri: &str, field: &str) -> Vec<String> {
        let (status, body) = self.get(credential, uri).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        values(&body, field)
    }
}

fn values(items: &Value, field: &str) -> Vec<String> {
    let found: BTreeSet<String> = items
        .as_array()
        .unwrap_or_else(|| panic!("not a list: {items}"))
        .iter()
        .map(|item| item[field].as_str().unwrap().to_owned())
        .collect();
    found.into_iter().collect()
}

const CAUSES: [Cause; 2] = [Cause::AccountDisabled, Cause::RoleRemoved];

#[tokio::test]
async fn a_refused_due_post_answers_like_a_missing_one() {
    for cause in CAUSES {
        let desk = desk(cause).await;
        for (slug, expected) in [
            ("due-kept", StatusCode::OK),
            ("due-refused", StatusCode::NOT_FOUND),
        ] {
            for credential in [Credential::None, Credential::Session(&desk.reader.1)] {
                for route in ["", "/contributors"] {
                    let uri = format!("/spaces/{NEWS}/general/posts/{slug}{route}");
                    let (status, body) = desk.get(credential, &uri).await;
                    assert_eq!(status, expected, "{cause:?} {uri}: {body}");
                }
            }
        }
    }
}

#[tokio::test]
async fn public_lists_and_counts_leave_out_a_refused_due_post() {
    for cause in CAUSES {
        let desk = desk(cause).await;
        let shown = ["due-kept", "target"];
        for uri in ["/posts".to_owned(), format!("/spaces/{NEWS}/general/posts")] {
            let slugs = desk.listed(Credential::None, &uri, "slug").await;
            assert_eq!(slugs, shown, "{cause:?} {uri}");
        }
        let (status, tags) = desk.get(Credential::None, "/tags").await;
        assert_eq!(status, StatusCode::OK, "{tags}");
        let tags = tags.to_string();
        assert!(tags.contains("due-kept"), "{cause:?}: {tags}");
        assert!(!tags.contains("due-refused"), "{cause:?}: {tags}");
        let (status, categories) = desk
            .get(Credential::None, &format!("/spaces/{NEWS}/categories"))
            .await;
        assert_eq!(status, StatusCode::OK, "{categories}");
        assert_eq!(categories[0]["post_count"], 2, "{cause:?}: {categories}");
    }
}

#[tokio::test]
async fn member_lists_and_backlinks_leave_out_a_refused_due_post() {
    for cause in CAUSES {
        let desk = desk(cause).await;
        let reader = Credential::Session(&desk.reader.1);
        for uri in [
            "/posts/readable".to_owned(),
            format!("/spaces/{NEWS}/posts"),
            format!("/spaces/{NEWS}/posts/light"),
        ] {
            let slugs = desk.listed(reader, &uri, "slug").await;
            assert_eq!(slugs, ["due-kept", "target"], "{cause:?} {uri}");
        }
        let uri = format!("/spaces/{NEWS}/posts/target/backlinks");
        let slugs = desk.listed(reader, &uri, "slug").await;
        assert_eq!(slugs, ["due-kept"], "{cause:?} {uri}");
        for (slug, expected) in [
            ("due-kept", StatusCode::OK),
            ("due-refused", StatusCode::NOT_FOUND),
        ] {
            let uri = format!("/spaces/{NEWS}/posts/{slug}/backlinks");
            let (status, body) = desk.get(reader, &uri).await;
            assert_eq!(status, expected, "{cause:?} {uri}: {body}");
        }
    }
}

#[tokio::test]
async fn profiles_and_media_usage_leave_out_a_refused_due_post() {
    for cause in CAUSES {
        let desk = desk(cause).await;
        let (status, profile) = desk
            .get(Credential::None, &format!("/users/{CONTRIBUTOR}"))
            .await;
        assert_eq!(status, StatusCode::OK, "{profile}");
        assert_eq!(
            values(&profile["posts_contributed"], "slug"),
            ["due-kept", "target"],
            "{cause:?}"
        );
        let slugs = desk
            .listed(
                Credential::Session(&desk.keeper.1),
                &format!("/admin/media/usage/{PICTURE}"),
                "slug",
            )
            .await;
        assert_eq!(slugs, ["due-kept"], "{cause:?}");
    }
}

/// The article picker of the space's portal editor offers what a build shows.
#[tokio::test]
async fn the_portal_editor_does_not_offer_a_refused_due_post() {
    for cause in CAUSES {
        let desk = desk(cause).await;
        let (status, catalog) = desk
            .get(
                Credential::Session(&desk.keeper.1),
                &format!("/spaces/{NEWS}/portal/catalog"),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{catalog}");
        assert_eq!(
            values(&catalog["posts"], "slug"),
            ["due-kept", "target"],
            "{cause:?}"
        );
    }
}

/// The author reads their own post as they would read its draft.
#[tokio::test]
async fn an_author_removed_from_the_space_still_reads_their_own_due_post() {
    let desk = desk(Cause::RoleRemoved).await;
    let author = Credential::Session(&desk.author.1);
    let uri = format!("/spaces/{NEWS}/general/posts/due-refused");
    let (status, body) = desk.get(author, &uri).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let slugs = desk
        .listed(author, &format!("/spaces/{NEWS}/posts/light"), "slug")
        .await;
    assert_eq!(slugs, ["due-kept", "due-refused", "target"]);
}

/// A post and one in the document store are read by the same rule: a loss of
/// access after the publication time hides neither, one before it hides both.
#[tokio::test]
async fn a_due_post_is_hidden_only_when_the_loss_came_first() {
    for managed in [false, true] {
        let desk = desk(Cause::AccountDisabled).await;
        let pool = desk.h.pool();
        let author: i64 = sqlx::query_scalar("SELECT author_id FROM posts WHERE slug='due-kept'")
            .fetch_one(pool)
            .await
            .unwrap();
        if managed {
            let writer = sakka_db::test_support::writer(pool, author).await;
            let file = desk
                .h
                .state
                .project_dir
                .join("content/news/general/due-kept.typ");
            sakka_db::test_support::post_from_file(
                pool,
                writer.grant(),
                &sakka_db::post_documents::PostLocation {
                    space: NEWS.into(),
                    category: "general".into(),
                    slug: "due-kept".into(),
                },
                &std::fs::read_to_string(file).unwrap(),
            )
            .await
            .unwrap();
        }
        desk.h.set_disabled(&desk.keeper.1, author, true).await;
        for lost_first in [false, true] {
            if lost_first {
                desk.h.set_disabled(&desk.keeper.1, author, false).await;
                let disable = desk.h.set_disabled(&desk.keeper.1, author, true);
                sakka_db::test_support::lose_access_before_due(pool, disable).await;
                desk.h.set_disabled(&desk.keeper.1, author, false).await;
            }
            let case = format!("managed: {managed}, lost first: {lost_first}");
            let uri = format!("/spaces/{NEWS}/general/posts/due-kept");
            let (status, body) = desk.get(Credential::None, &uri).await;
            let expected = if lost_first {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::OK
            };
            assert_eq!(status, expected, "{case}: {body}");
            for uri in ["/posts".to_owned(), format!("/spaces/{NEWS}/general/posts")] {
                let slugs = desk.listed(Credential::None, &uri, "slug").await;
                assert_eq!(
                    slugs.contains(&"due-kept".to_owned()),
                    !lost_first,
                    "{case} {uri}: {slugs:?}"
                );
            }
        }
    }
}
