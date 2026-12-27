//! Setting or confirming the publication time of a blocked post with
//! `reschedule`, and publishing it, as the buttons of the editor do.
use super::*;
use sakka_db::users::Role;

mod accounts;

/// The form the editor sends for the post `slug`.
fn form(slug: &str, publish_at: &str) -> Value {
    json!({
        "title": slug, "body": "Body\n", "tags": [], "summary": "", "byline": "",
        "draft": false, "date": "2026-10-27", "publish_at": publish_at, "visibility": "public",
        "sticky": false, "license": "", "cover": "", "parent_category": "", "parent_slug": "",
    })
}

fn schedule(slug: &str, publish_at: &str) -> Value {
    let mut form = form(slug, publish_at);
    form["reschedule"] = json!(true);
    form
}

fn uri(space: &str, slug: &str) -> String {
    format!("/api/spaces/{space}/general/posts/{slug}")
}

impl House {
    async fn save(&self, token: &str, uri: &str, body: Value, expected: StatusCode) -> Value {
        request(&self.state, put_request(uri, Some(token), body), expected).await
    }

    /// The author, who has a role again, sees `slug` in the state `expected`.
    async fn assert_state(&self, space: &str, slug: &str, expected: &str) {
        let listed = self.listed(&self.author_token).await;
        let post = (format!("{space}/{slug}"), expected.to_owned());
        assert!(listed.contains(&post), "{post:?} in {listed:?}");
    }
}

/// The time may be another one or the blocked one. Sent without `reschedule`,
/// as each save of the text does, the blocked one stays blocked.
#[tokio::test]
async fn an_administrator_schedules_a_blocked_page_again_with_any_time() {
    for time in [DUE, NEW] {
        let house = house().await;
        let token = house.user("admin", Role::Admin, Some("editor")).await;
        for space in SPACES {
            let uri = uri(space, "blocked");
            house
                .save(&token, &uri, form("blocked", DUE), StatusCode::OK)
                .await;
            assert_eq!(house.get(&token, &uri).await["schedule_blocked"], true);

            house
                .save(&token, &uri, schedule("blocked", time), StatusCode::OK)
                .await;
            let hidden = get_request(&uri, Some(&token));
            request(&house.state, hidden, StatusCode::NOT_FOUND).await;

            grant_space_role(&house.state.pool, house.author, space, "author").await;
            let post = house.get(&house.author_token, &uri).await;
            assert_eq!(post["publish_at"], time);
            assert_eq!(post.get("schedule_blocked"), None);
            house.assert_state(space, "blocked", "scheduled").await;
        }
    }
}

#[tokio::test]
async fn an_author_with_a_role_again_confirms_the_time_of_a_blocked_page() {
    let house = house().await;
    for space in SPACES {
        grant_space_role(&house.state.pool, house.author, space, "author").await;
        house
            .assert_state(space, "blocked", "scheduleBlocked")
            .await;
        let uri = uri(space, "blocked");
        for (body, expected) in [
            (form("blocked", DUE), "scheduleBlocked"),
            (schedule("blocked", DUE), "scheduled"),
        ] {
            house
                .save(&house.author_token, &uri, body, StatusCode::OK)
                .await;
            house.assert_state(space, "blocked", expected).await;
        }
    }
}

/// A confirmed time is blocked again like a new one when the author loses
/// access once more.
#[tokio::test]
async fn a_confirmed_time_is_blocked_again_when_the_author_loses_access_again() {
    for time in [DUE, NEW] {
        let house = house().await;
        let token = house.user("admin", Role::Admin, Some("editor")).await;
        let pool = &house.state.pool;
        for space in SPACES {
            let uri = uri(space, "blocked");
            house
                .save(&token, &uri, schedule("blocked", time), StatusCode::OK)
                .await;
            grant_space_role(pool, house.author, space, "author").await;
            house.assert_state(space, "blocked", "scheduled").await;
            sakka_db::permissions::delete(pool, house.author, space)
                .await
                .unwrap();
            assert_eq!(house.get(&token, &uri).await["schedule_blocked"], true);
        }
    }
}

/// Neither a user with a role, nor an administrator without one, nor the author
/// without one changes the blocked page.
#[tokio::test]
async fn nobody_else_publishes_or_schedules_a_blocked_page() {
    let house = house().await;
    let second = house.user("second", Role::User, Some("author")).await;
    let administrator = house.user("admin", Role::Admin, None).await;
    let reader = house.user("reader", Role::Admin, Some("reader")).await;
    for space in SPACES {
        let uri = uri(space, "blocked");
        let path = format!("content/{space}/general/blocked.typ");
        let path = house.state.project_dir.join(path);
        let before = std::fs::read_to_string(&path).unwrap();
        for body in [
            form("blocked", ""),
            schedule("blocked", NEW),
            schedule("blocked", DUE),
        ] {
            for (token, expected) in [
                (&second, StatusCode::NOT_FOUND),
                (&administrator, StatusCode::NOT_FOUND),
                (&reader, StatusCode::NOT_FOUND),
                (&house.author_token, StatusCode::FORBIDDEN),
            ] {
                house.save(token, &uri, body.clone(), expected).await;
            }
        }
        assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
    }
    let token = house.user("editor", Role::Admin, Some("editor")).await;
    assert_eq!(house.listed(&token).await, all_blocked());
}

#[tokio::test]
async fn a_new_schedule_needs_a_time_and_a_post_that_is_no_draft() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    let uri = uri("wiki", "blocked");
    for body in [
        json!({"reschedule": true}),
        json!({"reschedule": true, "publish_at": ""}),
        json!({"reschedule": true, "publish_at": NEW, "draft": true}),
        json!({"reschedule": true, "publish_at": "soon"}),
    ] {
        let refused = house
            .save(&token, &uri, body.clone(), StatusCode::BAD_REQUEST)
            .await;
        assert!(refused["error"].is_string(), "{body}");
        assert_eq!(house.get(&token, &uri).await["schedule_blocked"], true);
    }
}

/// The scheduler makes a blocked page a draft when its time passes, and an
/// administrator can. A request that leaves out the draft state would keep it.
#[tokio::test]
async fn a_blocked_draft_is_scheduled_only_when_the_draft_is_turned_off() {
    for space in SPACES {
        let house = house().await;
        let token = house.user("admin", Role::Admin, Some("editor")).await;
        let uri = uri(space, "blocked");
        house
            .save(&token, &uri, json!({"draft": true}), StatusCode::OK)
            .await;
        let path = format!("content/{space}/general/blocked.typ");
        let path = house.state.project_dir.join(path);
        let before = std::fs::read_to_string(&path).unwrap();
        for time in [DUE, NEW] {
            let body = json!({"reschedule": true, "publish_at": time});
            house
                .save(&token, &uri, body, StatusCode::BAD_REQUEST)
                .await;
            let post = house.get(&token, &uri).await;
            assert_eq!(post["schedule_blocked"], true);
            assert_eq!(std::fs::read_to_string(&path).unwrap(), before);
        }

        house
            .save(
                &token,
                &uri,
                json!({"reschedule": true, "publish_at": DUE, "draft": false}),
                StatusCode::OK,
            )
            .await;
        grant_space_role(&house.state.pool, house.author, space, "author").await;
        house.assert_state(space, "blocked", "scheduled").await;
    }
}

/// Whoever cannot see the page gets the same answer as for one that does not exist.
#[tokio::test]
async fn a_refused_schedule_of_a_blocked_draft_tells_nobody_about_it() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    let second = house.user("second", Role::User, Some("author")).await;
    let page = uri("wiki", "blocked");
    house
        .save(&token, &page, json!({"draft": true}), StatusCode::OK)
        .await;
    for uri in [page, uri("wiki", "missing")] {
        let body = json!({"reschedule": true, "publish_at": NEW});
        house.save(&second, &uri, body, StatusCode::NOT_FOUND).await;
    }
}

/// The time passed while the page was open. Taken as it is, it would publish
/// the page at once.
#[tokio::test]
async fn a_time_that_has_passed_schedules_nothing() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    for space in SPACES {
        let uri = uri(space, "blocked");
        house
            .save(
                &token,
                &uri,
                schedule("blocked", "2020-01-01T00:00:00Z"),
                StatusCode::BAD_REQUEST,
            )
            .await;
        let post = house.get(&token, &uri).await;
        assert_eq!(post["schedule_blocked"], true);
        assert_eq!(post["publish_at"], DUE);
    }
}

/// The file holds a text that is no time, and the request sends it back as it is.
#[tokio::test]
async fn a_text_that_is_no_time_schedules_nothing() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    for space in SPACES {
        let path = format!("content/{space}/general/blocked.typ");
        let path = house.state.project_dir.join(path);
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(raw.contains(DUE));
        std::fs::write(&path, raw.replace(DUE, "soon")).unwrap();
        sqlx::query("UPDATE posts SET publish_at='soon' WHERE slug='blocked' AND space=$1")
            .bind(space)
            .execute(&house.state.pool)
            .await
            .unwrap();
        let uri = uri(space, "blocked");
        let refused = house
            .save(
                &token,
                &uri,
                schedule("blocked", "soon"),
                StatusCode::BAD_REQUEST,
            )
            .await;
        assert_eq!(
            refused["error"],
            sakka_content::content::publish_at::INVALID_PUBLISH_AT
        );
        assert_eq!(house.get(&token, &uri).await["schedule_blocked"], true);
    }
}

/// On a page that waits for its time, `reschedule` only sets the time.
#[tokio::test]
async fn an_author_gives_a_waiting_page_another_time() {
    let house = house().await;
    let uri = uri("wiki", "waiting");
    sqlx::query("UPDATE posts SET author_id=$1 WHERE slug='waiting'")
        .bind(house.author)
        .execute(&house.state.pool)
        .await
        .unwrap();
    grant_space_role(&house.state.pool, house.author, "wiki", "author").await;
    for time in [NEW, NEW, DUE] {
        house
            .save(
                &house.author_token,
                &uri,
                schedule("waiting", time),
                StatusCode::OK,
            )
            .await;
        assert_eq!(
            house.get(&house.author_token, &uri).await["publish_at"],
            time
        );
        house.assert_state("wiki", "waiting", "scheduled").await;
    }
}
