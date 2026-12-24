//! A save that names the state its sender last read is stored only while the
//! post still has that state.
use super::*;
use sakka_db::users::Role;

const CHANGED: &str = "The post has changed in the meantime. Your changes are not saved yet.";

fn uri(space: &str, slug: &str) -> String {
    format!("/api/spaces/{space}/general/posts/{slug}")
}

/// The state of the post `blocked` in a new [`house`], for somebody who is told
/// about the block.
fn blocked_state() -> Value {
    json!({"draft": false, "publish_at": DUE, "visibility": "public", "schedule_blocked": true})
}

/// A save of the text by an editor that knows the post as `known`.
fn save_text(known: &Value) -> Value {
    json!({
        "title": "Edited", "body": "Edited\n", "draft": known["draft"],
        "publish_at": known["publish_at"], "visibility": known["visibility"],
        "expected_state": known,
    })
}

type Stored = (String, Option<i64>, String, bool, String, i64);

impl House {
    async fn send(&self, token: &str, uri: &str, body: &Value) -> (StatusCode, Value) {
        let response = axum::Router::new()
            .nest("/api", crate::api::router(self.state.clone()))
            .oneshot(put_request(uri, Some(token), body.clone()))
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    /// The file of the post `blocked` and its row with the block and the version.
    async fn stored(&self, space: &str) -> (String, Stored) {
        let path = format!("content/{space}/general/blocked.typ");
        let file = std::fs::read_to_string(self.state.project_dir.join(path)).unwrap();
        let row = sqlx::query_as(
            "SELECT title,access_lost_at,publish_at,draft,visibility,file_mtime \
             FROM posts WHERE space=$1 AND slug='blocked'",
        )
        .bind(space)
        .fetch_one(&self.state.pool)
        .await
        .unwrap();
        (file, row)
    }
}

#[tokio::test]
async fn a_save_is_stored_only_when_all_four_fields_are_as_expected() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    for space in SPACES {
        grant_space_role(&house.state.pool, house.author, space, "author").await;
        let before = house.stored(space).await;
        for (field, value) in [
            ("draft", json!(true)),
            ("publish_at", json!(NEW)),
            ("publish_at", json!("")),
            ("publish_at", json!("2099-01-01T01:00:00+01:00")),
            ("visibility", json!("unlisted")),
            ("schedule_blocked", json!(false)),
        ] {
            let mut known = blocked_state();
            known[field] = value;
            for sender in [&house.author_token, &token] {
                let answer = house
                    .send(sender, &uri(space, "blocked"), &save_text(&known))
                    .await;
                let expected = json!({"code": "post_changed", "error": CHANGED});
                assert_eq!(answer, (StatusCode::CONFLICT, expected), "{known}");
                assert_eq!(house.stored(space).await, before, "{known}");
            }
        }
        for sender in [&house.author_token, &token] {
            let (status, saved) = house
                .send(sender, &uri(space, "blocked"), &save_text(&blocked_state()))
                .await;
            assert_eq!(status, StatusCode::OK, "{saved}");
            assert_eq!(saved["schedule_blocked"], true);
        }
        let (file, row) = house.stored(space).await;
        assert!(file.contains("Edited"));
        assert_eq!((row.1, &row.2), (before.1.1, &before.1.2));
    }
}

/// Whoever may not change the post is told so, and nothing about its state.
#[tokio::test]
async fn a_missing_permission_is_answered_before_the_state() {
    let house = house().await;
    let second = house.user("second", Role::User, Some("author")).await;
    let administrator = house.user("admin", Role::Admin, None).await;
    let mut wrong = blocked_state();
    wrong["draft"] = json!(true);
    for space in SPACES {
        for (token, expected) in [
            (&second, StatusCode::NOT_FOUND),
            (&administrator, StatusCode::NOT_FOUND),
            (&house.author_token, StatusCode::FORBIDDEN),
        ] {
            let mut answers = Vec::new();
            for known in [&wrong, &blocked_state()] {
                let body = save_text(known);
                answers.push(house.send(token, &uri(space, "blocked"), &body).await);
            }
            assert_eq!(answers[0].0, expected);
            assert_eq!(answers[0], answers[1]);
        }
    }
}

/// Somebody else changed the page in a way that a limit of the request would
/// refuse. The answer names the change and not the limit.
#[tokio::test]
async fn an_administrator_learns_of_a_change_before_any_limit() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    house.set_visibility("unlisted", true).await;
    let page = uri("wiki", "blocked");
    let (status, answer) = house
        .send(&token, &page, &save_text(&blocked_state()))
        .await;
    assert_eq!(
        (status, &answer["code"]),
        (StatusCode::CONFLICT, &json!("post_changed"))
    );

    let mut known = blocked_state();
    known["visibility"] = json!("unlisted");
    let (status, answer) = house.send(&token, &page, &json!({"draft": true})).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    let mut schedule = save_text(&known);
    schedule["publish_at"] = json!(NEW);
    schedule["reschedule"] = json!(true);
    let (status, answer) = house.send(&token, &page, &schedule).await;
    assert_eq!(
        (status, &answer["code"]),
        (StatusCode::CONFLICT, &json!("post_changed"))
    );
}

#[tokio::test]
async fn one_of_two_saves_that_expect_the_same_state_is_stored() {
    let house = house().await;
    grant_space_role(&house.state.pool, house.author, "blog", "author").await;
    let uri = uri("blog", "blocked");
    let [private, unlisted] = ["private", "unlisted"].map(|visibility| {
        let mut body = save_text(&blocked_state());
        body["visibility"] = json!(visibility);
        body
    });
    let (first, second) = tokio::join!(
        house.send(&house.author_token, &uri, &private),
        house.send(&house.author_token, &uri, &unlisted)
    );
    let (stored, refused) = if first.0 == StatusCode::OK {
        (first, second)
    } else {
        (second, first)
    };
    assert_eq!(
        (stored.0, refused.0),
        (StatusCode::OK, StatusCode::CONFLICT)
    );
    assert_eq!(refused.1["code"], "post_changed");
    assert_eq!(house.stored("blog").await.1.4, stored.1["visibility"]);
}

/// The author loses access after the state was compared, before the save has
/// the publication queue.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_block_that_comes_while_the_save_waits_is_seen() {
    let tmp = TempDir::new().unwrap();
    let pool = sakka_db::test_support::concurrent_pool(tmp.path()).await;
    let state = Arc::new(crate::serve::test_app_state(tmp.path(), pool).await);
    seed_space(&state.pool, tmp.path(), "blog", "public").await;
    let (author, token) = create_test_user(&state.pool, "author", Role::User).await;
    grant_space_role(&state.pool, author, "blog", "author").await;
    let path = tmp.path().join("content/blog/general/post.typ");
    let file = format!(
        "---\ntitle = \"post\"\ndate = \"2026-10-27\"\npublish_at = \"{DUE}\"\n---\nBody\n"
    );
    std::fs::write(&path, &file).unwrap();
    sakka_db::posts::sync_from_dir(&state.pool, &tmp.path().join("content"))
        .await
        .unwrap();
    sqlx::query("UPDATE posts SET author_id=$1")
        .bind(author)
        .execute(&state.pool)
        .await
        .unwrap();

    let (reached, resume) = crate::api::auth::credential_race_tests::install("post-save", "author");
    let known = json!({"draft": false, "publish_at": DUE, "visibility": "public"});
    let save = tokio::spawn({
        let state = state.clone();
        async move {
            let request = put_request(&uri("blog", "post"), Some(&token), save_text(&known));
            axum::Router::new()
                .nest("/api", crate::api::router(state))
                .oneshot(request)
                .await
                .unwrap()
                .status()
        }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached)
        .await
        .unwrap()
        .unwrap();
    sqlx::query("UPDATE posts SET access_lost_at=1")
        .execute(&state.pool)
        .await
        .unwrap();
    resume.send(()).unwrap();

    assert_eq!(save.await.unwrap(), StatusCode::CONFLICT);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), file);
}

/// The time the post has is not left out when the draft is turned off, which
/// without one publishes the post at once.
#[tokio::test]
async fn turning_a_draft_off_keeps_the_time_it_has() {
    let house = house().await;
    let pool = &house.state.pool;
    for space in SPACES {
        grant_space_role(pool, house.author, space, "author").await;
        let uri = uri(space, "draft");
        let known = json!({"draft": true, "publish_at": DUE, "visibility": "public"});
        let mut body = save_text(&known);
        body["draft"] = json!(false);
        let (status, saved) = house.send(&house.author_token, &uri, &body).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved["publish_at"], DUE);
        assert_eq!(saved["draft"], false);
        assert_eq!(saved.get("schedule_blocked"), None);
    }
}

/// The answer names the block as long as the post has it.
#[tokio::test]
async fn the_answer_says_whether_the_post_is_still_blocked() {
    let house = house().await;
    let token = house.user("admin", Role::Admin, Some("editor")).await;
    for space in SPACES {
        let uri = uri(space, "blocked");
        let mut body = save_text(&blocked_state());
        let (_, saved) = house.send(&token, &uri, &body).await;
        assert_eq!(saved["schedule_blocked"], true);
        body["reschedule"] = json!(true);
        let (status, saved) = house.send(&token, &uri, &body).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        assert_eq!(saved.get("schedule_blocked"), None);
    }
}

/// The author loses access right after the save is stored. The answer names the
/// state that was stored, and the next save learns of the change.
#[tokio::test]
async fn the_answer_names_the_state_the_save_stored() {
    let house = house().await;
    let pool = &house.state.pool;
    grant_space_role(pool, house.author, "blog", "author").await;
    let trigger = if cfg!(feature = "postgres") {
        "CREATE FUNCTION lose_access() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN UPDATE posts SET access_lost_at=1; RETURN NEW; END; $$; \
         CREATE TRIGGER lose_access AFTER INSERT ON post_contributors \
         FOR EACH ROW EXECUTE FUNCTION lose_access();"
    } else {
        "CREATE TRIGGER lose_access AFTER INSERT ON post_contributors \
         BEGIN UPDATE posts SET access_lost_at=1; END;"
    };
    sqlx::raw_sql(trigger).execute(pool).await.unwrap();
    let uri = uri("blog", "draft");
    let known = json!({"draft": true, "publish_at": DUE, "visibility": "public"});
    let mut body = save_text(&known);
    body["draft"] = json!(false);
    let (status, saved) = house.send(&house.author_token, &uri, &body).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(saved.get("schedule_blocked"), None);

    let known = json!({"draft": false, "publish_at": DUE, "visibility": "public"});
    let text = save_text(&known);
    let (status, _) = house.send(&house.author_token, &uri, &text).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

/// A save that publishes a draft and does not send the visibility keeps it.
#[tokio::test]
async fn publishing_a_draft_without_its_visibility_keeps_the_stored_one() {
    let house = house().await;
    grant_space_role(&house.state.pool, house.author, "blog", "author").await;
    let uri = uri("blog", "draft");
    let private = json!({"visibility": "private"});
    let (status, _) = house.send(&house.author_token, &uri, &private).await;
    assert_eq!(status, StatusCode::OK);
    let known = json!({"draft": true, "publish_at": DUE, "visibility": "private"});
    let publish = json!({"draft": false, "publish_at": "", "expected_state": known});
    let (status, saved) = house.send(&house.author_token, &uri, &publish).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    assert_eq!(
        (&saved["draft"], &saved["visibility"]),
        (&json!(false), &json!("private"))
    );
}
