//! Site administrators who may write in a space find the blocked posts of its
//! other authors in their lists, and no other posts that are not public.
use super::*;

mod expected_state;
mod opening;
mod rescheduling;

/// One space of each type, named after it.
const SPACES: [&str; 3] = ["blog", "wiki", "notes"];
/// The posts of each space: two whose authors lost access, the second with its
/// account, one that waits for its time and a draft.
const POSTS: [(&str, bool); 4] = [
    ("blocked", false),
    ("orphan", false),
    ("waiting", false),
    ("draft", true),
];

struct House {
    _tmp: TempDir,
    state: Arc<AppState>,
    /// The author of `blocked`, who has no role in the spaces any more.
    author: i64,
    author_token: String,
}

async fn house() -> House {
    let tmp = TempDir::new().unwrap();
    let state = crate::api::rbac_http_test::make_state(tmp.path()).await;
    let pool = &state.pool;
    let content = tmp.path().join("content");
    let user = sakka_db::users::Role::User;
    let (author, author_token) = create_test_user(pool, "author", user).await;
    let (leaver, _) = create_test_user(pool, "leaver", user).await;
    let (colleague, _) = create_test_user(pool, "colleague", user).await;
    for space in SPACES {
        seed_space(pool, tmp.path(), space, "public").await;
        sqlx::query("UPDATE spaces SET space_type=$1 WHERE slug=$1")
            .bind(space)
            .execute(pool)
            .await
            .unwrap();
        for id in [author, leaver, colleague] {
            grant_space_role(pool, id, space, "author").await;
        }
        for (slug, draft) in POSTS {
            std::fs::write(
                content.join(format!("{space}/general/{slug}.typ")),
                format!(
                    "---\ntitle = \"{slug}\"\ndate = \"2026-10-27\"\ndraft = {draft}\npublish_at = \"{DUE}\"\n---\nBody\n"
                ),
            )
            .unwrap();
        }
    }
    sakka_db::posts::sync_from_dir(pool, &content)
        .await
        .unwrap();
    for (slug, writer) in [
        ("blocked", author),
        ("orphan", leaver),
        ("waiting", colleague),
        ("draft", author),
    ] {
        sqlx::query("UPDATE posts SET author_id=$1 WHERE slug=$2")
            .bind(writer)
            .bind(slug)
            .execute(pool)
            .await
            .unwrap();
    }
    for space in SPACES {
        sakka_db::permissions::delete(pool, author, space)
            .await
            .unwrap();
    }
    sakka_db::users::delete(pool, leaver).await.unwrap();
    House {
        _tmp: tmp,
        state,
        author,
        author_token,
    }
}

impl House {
    /// The token of a new user with `role` in every space.
    async fn user(&self, name: &str, site: sakka_db::users::Role, role: Option<&str>) -> String {
        let (id, token) = create_test_user(&self.state.pool, name, site).await;
        for space in SPACES {
            if let Some(role) = role {
                grant_space_role(&self.state.pool, id, space, role).await;
            }
        }
        token
    }

    /// Store `visibility` as the visibility of every post, in its file and in
    /// its index row or only in its file.
    async fn set_visibility(&self, visibility: &str, indexed: bool) {
        use sakka_content::content::post_visibility::PostVisibility;
        for space in SPACES {
            for (slug, _) in POSTS {
                let path = self
                    .state
                    .project_dir
                    .join(format!("content/{space}/general/{slug}.typ"));
                let file = std::fs::read_to_string(&path).unwrap();
                let kept: Vec<_> = file
                    .lines()
                    .filter(|line| !line.starts_with("visibility = "))
                    .collect();
                let changed = kept.join("\n").replacen(
                    "title = ",
                    &format!("visibility = \"{visibility}\"\ntitle = "),
                    1,
                );
                std::fs::write(&path, changed + "\n").unwrap();
            }
        }
        if indexed {
            sqlx::query("UPDATE posts SET visibility=$1")
                .bind(PostVisibility::from_stored(visibility).as_str())
                .execute(&self.state.pool)
                .await
                .unwrap();
        }
    }

    async fn get(&self, token: &str, uri: &str) -> Value {
        request(&self.state, get_request(uri, Some(token)), StatusCode::OK).await
    }

    /// Each post the lists give the user of `token`, with its state. The lists
    /// of the spaces and the list of all spaces agree, and so do the filter and
    /// the count of blocked posts.
    async fn listed(&self, token: &str) -> BTreeSet<(String, String)> {
        let mut results = Vec::new();
        for filter in ["", "?status=scheduleBlocked"] {
            let all = states(
                &self
                    .get(token, &format!("/api/posts/readable{filter}"))
                    .await,
            );
            let mut by_space = BTreeSet::new();
            for space in SPACES {
                let uri = format!("/api/spaces/{space}/posts{filter}");
                by_space.extend(states(&self.get(token, &uri).await));
            }
            assert_eq!(all, by_space, "{filter:?}");
            results.push(all);
        }
        let blocked = results.pop().unwrap();
        let listed = results.pop().unwrap();
        let of_all: BTreeSet<_> = listed
            .iter()
            .filter(|(_, state)| state == "scheduleBlocked")
            .cloned()
            .collect();
        assert_eq!(blocked, of_all);
        let count = "/api/posts/readable/count?status=scheduleBlocked";
        assert_eq!(
            self.get(token, count).await,
            json!({"count": blocked.len()})
        );
        listed
    }
}

fn states(rows: &Value) -> BTreeSet<(String, String)> {
    let rows = rows.as_array().unwrap();
    let found: BTreeSet<_> = rows
        .iter()
        .map(|row| {
            let text = |value: &Value| value.as_str().unwrap().to_owned();
            let address = format!("{}/{}", text(&row["space"]), text(&row["slug"]));
            (address, text(&row["status"]["state"]))
        })
        .collect();
    assert_eq!(found.len(), rows.len());
    found
}

/// The posts `slug` of `spaces`, blocked.
fn blocked_in(slug: &str, spaces: &[&str]) -> BTreeSet<(String, String)> {
    spaces
        .iter()
        .map(|space| (format!("{space}/{slug}"), "scheduleBlocked".to_owned()))
        .collect()
}

/// The blocked posts of every space.
fn all_blocked() -> BTreeSet<(String, String)> {
    let mut all = blocked_in("blocked", &SPACES);
    all.extend(blocked_in("orphan", &SPACES));
    all
}

#[tokio::test]
async fn only_a_site_administrator_who_may_write_finds_blocked_posts_of_others() {
    use sakka_db::users::Role;
    let house = house().await;
    for role in ["author", "editor", "space-admin"] {
        let token = house
            .user(&format!("admin-{role}"), Role::Admin, Some(role))
            .await;
        assert_eq!(house.listed(&token).await, all_blocked(), "{role}");
        let token = house
            .user(&format!("user-{role}"), Role::User, Some(role))
            .await;
        assert_eq!(house.listed(&token).await, BTreeSet::new(), "{role}");
    }
    for role in [None, Some("reader")] {
        for site in [Role::Admin, Role::User] {
            let name = format!("{site:?}-{}", role.unwrap_or("none")).to_lowercase();
            let token = house.user(&name, site, role).await;
            assert_eq!(house.listed(&token).await, BTreeSet::new(), "{name}");
        }
    }
}

/// Only its author and those it is shared with could read a private post after
/// its publication, so it is not in the lists and counts of an administrator.
#[tokio::test]
async fn a_private_blocked_post_is_not_listed_for_an_administrator() {
    let house = house().await;
    let admin = sakka_db::users::Role::Admin;
    let token = house.user("admin", admin, Some("space-admin")).await;
    for (visibility, listed) in [
        ("public", true),
        ("private", false),
        ("unlisted", true),
        ("", false),
    ] {
        house.set_visibility(visibility, true).await;
        let expected = if listed {
            all_blocked()
        } else {
            BTreeSet::new()
        };
        assert_eq!(house.listed(&token).await, expected, "{visibility:?}");
    }
}

/// Once the author of a blocked post gives it a new time, it is hidden from the
/// administrator like any other.
#[tokio::test]
async fn a_blocked_post_leaves_the_list_of_the_administrator_with_a_new_time() {
    let house = house().await;
    let admin = sakka_db::users::Role::Admin;
    let token = house.user("admin", admin, Some("editor")).await;
    assert_eq!(house.listed(&token).await, all_blocked());
    for (done, space) in SPACES.iter().enumerate() {
        let uri = format!("/api/spaces/{space}/general/posts/blocked");
        grant_space_role(&house.state.pool, house.author, space, "author").await;
        let new_time = put_request(&uri, Some(&house.author_token), json!({"publish_at": NEW}));
        request(&house.state, new_time, StatusCode::OK).await;
        let mut left = blocked_in("orphan", &SPACES);
        left.extend(blocked_in("blocked", &SPACES[done + 1..]));
        assert_eq!(house.listed(&token).await, left, "{space}");
    }
}

/// A post its author makes a draft again is hidden from the administrator. One
/// the scheduler made a draft, because its time does not publish it, is not.
#[tokio::test]
async fn a_draft_of_the_author_leaves_the_list_of_the_administrator() {
    let house = house().await;
    let pool = &house.state.pool;
    let admin = sakka_db::users::Role::Admin;
    let token = house.user("admin", admin, Some("editor")).await;
    let mut tx = pool.begin().await.unwrap();
    for (space, slug) in [("blog", "orphan"), ("wiki", "blocked")] {
        sakka_db::post_schedules::block_file_post(&mut tx, space, "general", slug)
            .await
            .unwrap();
    }
    tx.commit().await.unwrap();
    assert_eq!(house.listed(&token).await, all_blocked());

    grant_space_role(pool, house.author, "blog", "author").await;
    let draft = put_request(
        "/api/spaces/blog/general/posts/blocked",
        Some(&house.author_token),
        json!({"draft": true}),
    );
    request(&house.state, draft, StatusCode::OK).await;
    let mut left = blocked_in("orphan", &SPACES);
    left.extend(blocked_in("blocked", &["wiki", "notes"]));
    assert_eq!(house.listed(&token).await, left);
}
