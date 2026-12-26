//! Posts whose schedule does not publish them: what the Posts list says until
//! they get a new time or are published, and who sees it.
use super::*;

mod administrators;

const DUE: &str = "2099-01-01T00:00:00Z";
const NEW: &str = "2100-01-01T00:00:00Z";
const PASSED: &str = "2020-01-01T00:00:00Z";

struct Desk {
    _tmp: TempDir,
    state: Arc<AppState>,
    owner: i64,
    token: String,
    /// Another author of the space, who may not see the posts of `owner`.
    colleague: String,
    stranger: String,
    stranger_id: i64,
    /// The post scheduled in the editor and never published.
    record: PostDocumentState,
}

/// A file post `filed` and an editor post `edited`, both scheduled for `DUE` by
/// an author who then lost the role in the space and got it back.
async fn desk() -> Desk {
    let tmp = TempDir::new().unwrap();
    let (state, owner, token) = fixture(&tmp).await;
    let user = sakka_db::users::Role::User;
    let (colleague_id, colleague) = create_test_user(&state.pool, "colleague", user).await;
    let (stranger_id, stranger) = create_test_user(&state.pool, "stranger", user).await;
    grant_space_role(&state.pool, colleague_id, "news", "author").await;
    let content = tmp.path().join("content");
    std::fs::write(
        content.join("news/general/filed.typ"),
        format!(
            "---\ntitle = \"Filed\"\ndate = \"2026-10-27\"\npublish_at = \"{DUE}\"\n---\nBody\n"
        ),
    )
    .unwrap();
    sakka_db::posts::sync_from_dir(&state.pool, &content)
        .await
        .unwrap();
    sqlx::query("UPDATE posts SET author_id=$1 WHERE slug='filed'")
        .bind(owner)
        .execute(&state.pool)
        .await
        .unwrap();
    let record = create_record(&state, owner, "edited").await;
    let desk = Desk {
        _tmp: tmp,
        state,
        owner,
        token,
        colleague,
        stranger,
        stranger_id,
        record,
    };
    desk.schedule(None, DUE).await;
    desk.expect("filed", "scheduled").await;
    desk.expect("edited", "scheduled").await;
    sakka_db::permissions::delete(&desk.state.pool, owner, "news")
        .await
        .unwrap();
    grant_space_role(&desk.state.pool, owner, "news", "author").await;
    desk
}

impl Desk {
    async fn schedule(&self, version: Option<&str>, due: &str) {
        let uri = format!("/api/post-documents/{}/schedule", self.record.post_id);
        let body = json!({
            "expectedRevision": self.record.draft_revision,
            "expectedScheduleVersion": version,
            "dueAt": due,
            "requestId": uuid::Uuid::new_v4().to_string(),
        });
        request(
            &self.state,
            put_request(&uri, Some(&self.token), body),
            StatusCode::OK,
        )
        .await;
    }

    /// Take back the schedule that waits.
    async fn unschedule(&self) {
        let uri = format!("/api/post-documents/{}", self.record.post_id);
        let version = self.get(Some(&self.token), &uri).await["schedule"]["version"].clone();
        let mut cancel = put_request(
            &format!("{uri}/schedule"),
            Some(&self.token),
            json!({"expectedScheduleVersion": version}),
        );
        *cancel.method_mut() = axum::http::Method::DELETE;
        request(&self.state, cancel, StatusCode::OK).await;
    }

    async fn update_file(&self, body: Value) {
        let uri = "/api/spaces/news/general/posts/filed";
        request(
            &self.state,
            put_request(uri, Some(&self.token), body),
            StatusCode::OK,
        )
        .await;
    }

    /// Make the file post a draft in its file, which leaves it blocked.
    async fn draft_in_file(&self) {
        let file = self
            .state
            .project_dir
            .join("content/news/general/filed.typ");
        let raw = std::fs::read_to_string(&file).unwrap();
        let time = format!("publish_at = \"{DUE}\"\n");
        assert!(raw.contains(&time));
        std::fs::write(&file, raw.replace(&time, &format!("{time}draft = true\n"))).unwrap();
        sqlx::query("UPDATE posts SET draft=TRUE WHERE slug='filed'")
            .execute(&self.state.pool)
            .await
            .unwrap();
    }

    /// Share the draft of the file post with the stranger.
    async fn share_file(&self) {
        let pool = &self.state.pool;
        sakka_db::post_shares::add(pool, "news", "general", "filed", self.stranger_id)
            .await
            .unwrap();
    }

    /// How many people the draft of the file post is shared with, and how many
    /// times the audit log says that it was published.
    async fn shares_and_publications(&self) -> (i64, usize) {
        let pool = &self.state.pool;
        let shares = sqlx::query_scalar("SELECT COUNT(*) FROM post_shares WHERE post_slug='filed'")
            .fetch_one(pool)
            .await
            .unwrap();
        let entries = sakka_db::audit::list_for_resource(pool, "post", "news/general/filed")
            .await
            .unwrap();
        let published = sakka_db::audit::actions::POST_PUBLISH;
        let publications = entries.iter().filter(|entry| entry.action == published);
        (shares, publications.count())
    }

    /// The blocked time of the file post has passed.
    async fn pass_time(&self) {
        let file = self
            .state
            .project_dir
            .join("content/news/general/filed.typ");
        let raw = std::fs::read_to_string(&file).unwrap();
        assert!(raw.contains(DUE));
        std::fs::write(&file, raw.replace(DUE, PASSED)).unwrap();
        sqlx::query("UPDATE posts SET publish_at=$1,access_lost_at=0 WHERE slug='filed'")
            .bind(PASSED)
            .execute(&self.state.pool)
            .await
            .unwrap();
    }

    async fn get(&self, token: Option<&str>, uri: &str) -> Value {
        request(&self.state, get_request(uri, token), StatusCode::OK).await
    }

    /// The slugs of the blocked posts the user of `token` is given, which are
    /// as many as the count says.
    async fn blocked(&self, token: &str) -> Vec<String> {
        let count = "/api/posts/readable/count?status=scheduleBlocked";
        let total = self.get(Some(token), count).await;
        let mut lists = Vec::new();
        for list in ["/api/spaces/news/posts", "/api/posts/readable"] {
            let uri = format!("{list}?status=scheduleBlocked");
            let rows = self.get(Some(token), &uri).await;
            let mut slugs: Vec<String> = rows
                .as_array()
                .unwrap()
                .iter()
                .map(|row| {
                    assert_eq!(row["status"]["state"], "scheduleBlocked", "{uri}");
                    row["slug"].as_str().unwrap().to_owned()
                })
                .collect();
            slugs.sort_unstable();
            assert_eq!(total, json!({"count": slugs.len()}), "{list}");
            lists.push(slugs);
        }
        assert_eq!(lists[0], lists[1]);
        lists.remove(0)
    }

    /// The author sees the post `slug` in the state `expected`, and the filter
    /// and the count agree.
    async fn expect(&self, slug: &str, expected: &str) {
        for uri in ["/api/spaces/news/posts", "/api/posts/readable"] {
            let rows = self.get(Some(&self.token), uri).await;
            let row = rows
                .as_array()
                .unwrap()
                .iter()
                .find(|row| row["slug"] == slug)
                .unwrap_or_else(|| panic!("missing {slug} in {uri}: {rows}"));
            assert_eq!(row["status"]["state"], expected, "{slug} in {uri}");
        }
        let blocked = self.blocked(&self.token).await;
        assert_eq!(
            blocked.iter().any(|blocked| blocked == slug),
            expected == "scheduleBlocked",
            "{slug} in {blocked:?}"
        );
    }

    /// The time the post list of the author gives for `slug`.
    async fn time(&self, slug: &str) -> i64 {
        let row = listed(&self.state, &self.token, slug).await;
        let at = row["status"]["scheduledFor"].as_str().unwrap();
        sakka_content::dates::parse_rfc3339(at)
            .unwrap()
            .unix_parts()
            .0
    }
}

fn seconds(at: &str) -> i64 {
    sakka_content::dates::parse_rfc3339(at)
        .unwrap()
        .unix_parts()
        .0
}

#[tokio::test]
async fn a_file_post_is_blocked_until_it_gets_a_new_time_or_is_published() {
    let desk = desk().await;
    desk.expect("filed", "scheduleBlocked").await;
    assert_eq!(desk.time("filed").await, seconds(DUE));
    desk.update_file(json!({"title": "Renamed"})).await;
    desk.expect("filed", "scheduleBlocked").await;
    desk.update_file(json!({"publish_at": NEW})).await;
    desk.expect("filed", "scheduled").await;
    assert_eq!(desk.time("filed").await, seconds(NEW));
    desk.update_file(json!({"publish_at": ""})).await;
    desk.expect("filed", "published").await;
}

/// Turning the draft off publishes the post when its time has passed. Before
/// that the post stays blocked, which is no publication: the edit that gives it
/// another time, or none, is.
#[tokio::test]
async fn turning_the_draft_off_publishes_a_blocked_post_only_after_its_time() {
    for (time, next, state) in [(None, NEW, "scheduled"), (Some(DUE), "", "published")] {
        let desk = desk().await;
        desk.draft_in_file().await;
        desk.share_file().await;
        let mut change = json!({"draft": false});
        if let Some(time) = time {
            change["publish_at"] = time.into();
        }
        desk.update_file(change).await;
        desk.expect("filed", "scheduleBlocked").await;
        assert_eq!(desk.time("filed").await, seconds(DUE), "{time:?}");
        assert_eq!(desk.shares_and_publications().await, (1, 0), "{time:?}");
        desk.update_file(json!({"publish_at": next})).await;
        desk.expect("filed", state).await;
        assert_eq!(desk.shares_and_publications().await, (0, 1), "{state}");
    }

    let desk = desk().await;
    desk.draft_in_file().await;
    desk.share_file().await;
    desk.pass_time().await;
    desk.expect("filed", "scheduleBlocked").await;
    desk.update_file(json!({"draft": false})).await;
    desk.expect("filed", "published").await;
    assert_eq!(desk.shares_and_publications().await, (0, 1));
}

/// A blocked post that a person makes a draft is a draft like any other: its
/// old time can be set again.
#[tokio::test]
async fn a_blocked_post_made_a_draft_is_not_blocked_any_more() {
    let desk = desk().await;
    desk.update_file(json!({"draft": true})).await;
    desk.expect("filed", "draft").await;
    let filed = "/api/spaces/news/general/posts/filed";
    let post = desk.get(Some(&desk.token), filed).await;
    assert_eq!(post.get("schedule_blocked"), None);
    desk.update_file(json!({"draft": false, "publish_at": DUE}))
        .await;
    desk.expect("filed", "scheduled").await;
    assert_eq!(desk.time("filed").await, seconds(DUE));
}

#[tokio::test]
async fn an_editor_post_is_blocked_until_it_gets_a_new_time_or_is_published() {
    let desk = desk().await;
    desk.expect("edited", "scheduleBlocked").await;
    assert_eq!(desk.time("edited").await, seconds(DUE));
    let uri = format!("/api/post-documents/{}", desk.record.post_id);
    let document = desk.get(Some(&desk.token), &uri).await;
    assert_eq!(document["status"]["state"], "scheduleBlocked");
    let version = document["schedule"]["version"].as_str().unwrap();
    desk.schedule(Some(version), NEW).await;
    desk.expect("edited", "scheduled").await;
    assert_eq!(desk.time("edited").await, seconds(NEW));
    desk.unschedule().await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    desk.expect("edited", "published").await;
}

/// A publish ends the blocked schedule for good: after a later unpublish the
/// post is a draft.
#[tokio::test]
async fn publishing_an_editor_post_ends_its_blocked_schedule() {
    let desk = desk().await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    desk.expect("edited", "published").await;
    let state: String =
        sqlx::query_scalar("SELECT state FROM post_document_schedules WHERE post_id=$1")
            .bind(&desk.record.post_id)
            .fetch_one(&desk.state.pool)
            .await
            .unwrap();
    assert_eq!(state, "cancelled");
}

/// A publish ends a schedule that waits, so nothing publishes the post again later.
#[tokio::test]
async fn publishing_an_editor_post_ends_its_waiting_schedule() {
    let desk = desk().await;
    let uri = format!("/api/post-documents/{}", desk.record.post_id);
    let blocked = desk.get(Some(&desk.token), &uri).await;
    desk.schedule(blocked["schedule"]["version"].as_str(), NEW)
        .await;
    desk.expect("edited", "scheduled").await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    let document = desk.get(Some(&desk.token), &uri).await;
    assert_eq!(document["schedule"]["state"], "cancelled");
    assert_eq!(document["status"]["state"], "published");
    assert_eq!(document["status"]["scheduledFor"], Value::Null);
    desk.expect("edited", "published").await;
}

/// Each of `changes` to `edited` is refused and changes nothing.
async fn refuses_edits(desk: &Desk, changes: &[Value]) {
    let publications_before = publications(desk).await;
    let document = format!("/api/post-documents/{}", desk.record.post_id);
    let before = desk.get(Some(&desk.token), &document).await;
    for change in changes {
        let edit = put_request(
            "/api/spaces/news/general/posts/edited",
            Some(&desk.token),
            change.clone(),
        );
        assert_eq!(
            request(&desk.state, edit, StatusCode::CONFLICT).await["error"],
            "Open this post in the editor to publish or schedule it.",
            "{change}"
        );
        let after = desk.get(Some(&desk.token), &document).await;
        assert_eq!(after, before, "{change}");
    }
    assert_eq!(publications(desk).await, publications_before);
}

async fn publications(desk: &Desk) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM publication_operations WHERE resource_kind='post'")
        .fetch_one(&desk.state.pool)
        .await
        .unwrap()
}

/// The post list publishes an editor post at once, so it refuses to turn the
/// draft off while the post has a time to come.
#[tokio::test]
async fn turning_the_draft_off_publishes_an_editor_post_only_after_its_time() {
    let early = [
        json!({"draft": false}),
        json!({"draft": false, "title": "Renamed"}),
        json!({"draft": false, "publish_at": NEW}),
    ];
    for state in ["scheduleBlocked", "scheduled"] {
        for change in [
            json!({"draft": false}),
            json!({"draft": false, "publish_at": ""}),
        ] {
            let desk = desk().await;
            if state == "scheduled" {
                let uri = format!("/api/post-documents/{}", desk.record.post_id);
                let document = desk.get(Some(&desk.token), &uri).await;
                let version = document["schedule"]["version"].as_str().unwrap();
                desk.schedule(Some(version), NEW).await;
            }
            desk.expect("edited", state).await;
            refuses_edits(&desk, &early).await;
            if change.get("publish_at").is_none() {
                sqlx::query("UPDATE post_document_schedules SET due_at=$1 WHERE post_id=$2")
                    .bind(PASSED)
                    .bind(&desk.record.post_id)
                    .execute(&desk.state.pool)
                    .await
                    .unwrap();
            }
            let uri = "/api/spaces/news/general/posts/edited";
            let edit = put_request(uri, Some(&desk.token), change.clone());
            request(&desk.state, edit, StatusCode::OK).await;
            assert_eq!(publications(&desk).await, 1, "{state} {change}");
        }
    }
}

/// Only the editor schedules an editor post, so the post list refuses to change
/// or remove the time of one that waits or is blocked. A client may send back
/// the time it read.
#[tokio::test]
async fn an_editor_post_with_a_schedule_changes_its_time_only_in_the_editor() {
    for (state, due) in [("scheduleBlocked", DUE), ("scheduled", NEW)] {
        let desk = desk().await;
        let uri = format!("/api/post-documents/{}", desk.record.post_id);
        if state == "scheduled" {
            let document = desk.get(Some(&desk.token), &uri).await;
            desk.schedule(document["schedule"]["version"].as_str(), NEW)
                .await;
        }
        desk.expect("edited", state).await;
        let other = "2098-01-01T00:00:00Z";
        let times = [
            json!({"publish_at": other}),
            json!({"publish_at": PASSED}),
            json!({"publish_at": ""}),
            json!({"publish_at": other, "title": "Renamed"}),
            json!({"publish_at": other, "draft": true}),
            json!({"publish_at": "", "draft": true}),
            json!({"publish_at": due, "reschedule": true}),
            json!({"publish_at": other, "reschedule": true, "draft": false}),
        ];
        refuses_edits(&desk, &times).await;
        assert_eq!(due_at(&desk).await, seconds(due), "{state}");
        let shown = desk.get(Some(&desk.token), &uri).await["status"]["scheduledFor"].clone();
        for change in [
            json!({"title": "Renamed"}),
            json!({"draft": true}),
            json!({"publish_at": shown, "title": "Sent back"}),
            json!({"publish_at": shown}),
        ] {
            let edit = put_request(
                "/api/spaces/news/general/posts/edited",
                Some(&desk.token),
                change.clone(),
            );
            request(&desk.state, edit, StatusCode::OK).await;
            desk.expect("edited", state).await;
            assert_eq!(due_at(&desk).await, seconds(due), "{state} {change}");
        }
        assert_eq!(publications(&desk).await, 0);
    }
}

/// The stored time of the schedule of `edited`.
async fn due_at(desk: &Desk) -> i64 {
    let due: String =
        sqlx::query_scalar("SELECT due_at FROM post_document_schedules WHERE post_id=$1")
            .bind(&desk.record.post_id)
            .fetch_one(&desk.state.pool)
            .await
            .unwrap();
    seconds(&due)
}

/// The same holds for a post that is a draft again in its file and waits for a
/// new time.
#[tokio::test]
async fn turning_the_draft_off_keeps_the_new_time_of_an_unpublished_editor_post() {
    let mut desk = desk().await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    let raw = "---\ntitle='Live title'\ndate='2026-11-13'\ndraft=true\n---\nBody";
    let file = desk
        .state
        .project_dir
        .join("content/news/general/edited.typ");
    std::fs::write(file, raw).unwrap();
    documents::record_file_edit(&desk.state.pool, &desk.record.location, raw, None)
        .await
        .unwrap();
    let uri = format!("/api/post-documents/{}", desk.record.post_id);
    let document = desk.get(Some(&desk.token), &uri).await;
    assert_eq!(document["status"]["state"], "draft");
    desk.record.draft_revision = document["draftRevision"].as_str().unwrap().to_owned();
    desk.schedule(document["schedule"]["version"].as_str(), NEW)
        .await;
    desk.expect("edited", "scheduled").await;
    refuses_edits(&desk, &[json!({"draft": false})]).await;
}

/// A post readers have a version of stays published when a later schedule of
/// it is blocked.
#[tokio::test]
async fn a_live_editor_post_stays_published() {
    let desk = desk().await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    sqlx::query("UPDATE post_document_schedules SET state='blocked' WHERE post_id=$1")
        .bind(&desk.record.post_id)
        .execute(&desk.state.pool)
        .await
        .unwrap();
    desk.expect("edited", "published").await;
}

/// An unpublished post keeps its file as it is: a change goes to the draft.
#[tokio::test]
async fn an_edit_of_a_blocked_post_without_a_public_version_changes_the_draft() {
    let desk = desk().await;
    publish_record(&desk.state, desk.owner, &desk.record).await;
    for sql in [
        "UPDATE post_document_versions SET draft=TRUE WHERE post_id=$1",
        "UPDATE post_document_schedules SET state='blocked' WHERE post_id=$1",
    ] {
        sqlx::query(sql)
            .bind(&desk.record.post_id)
            .execute(&desk.state.pool)
            .await
            .unwrap();
    }
    desk.expect("edited", "scheduleBlocked").await;
    let file = desk
        .state
        .project_dir
        .join("content/news/general/edited.typ");
    let before = std::fs::read_to_string(&file).unwrap();
    request(
        &desk.state,
        put_request(
            "/api/spaces/news/general/posts/edited",
            Some(&desk.token),
            json!({"title": "Renamed"}),
        ),
        StatusCode::OK,
    )
    .await;
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
    let uri = format!("/api/post-documents/{}", desk.record.post_id);
    let document = desk.get(Some(&desk.token), &uri).await;
    assert_eq!(document["document"]["metadata"]["title"], "Renamed");
}

/// The address read tells only the author, and no one else finds the post.
#[tokio::test]
async fn only_the_author_is_told_that_a_schedule_is_blocked() {
    let desk = desk().await;
    let filed = "/api/spaces/news/general/posts/filed";
    let post = desk.get(Some(&desk.token), filed).await;
    assert_eq!(post["schedule_blocked"], true);
    assert_eq!(post.get("limited_editing"), None);
    for token in [None, Some(&*desk.colleague), Some(&*desk.stranger)] {
        request(
            &desk.state,
            get_request(filed, token),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    for token in [&desk.colleague, &desk.stranger] {
        for uri in ["/api/spaces/news/posts", "/api/posts/readable"] {
            assert_eq!(desk.get(Some(token), uri).await, json!([]), "{uri}");
        }
    }
    assert_eq!(desk.get(None, "/api/posts").await, json!([]));
    desk.update_file(json!({"publish_at": NEW})).await;
    let post = desk.get(Some(&desk.token), filed).await;
    assert_eq!(post.get("schedule_blocked"), None);
}

/// Somebody a blocked draft is shared with sees a draft, unless they are a site
/// administrator who may write in the space.
#[tokio::test]
async fn a_shared_draft_does_not_tell_that_its_schedule_is_blocked() {
    let desk = desk().await;
    desk.draft_in_file().await;
    desk.share_file().await;
    desk.expect("filed", "scheduleBlocked").await;
    for uri in ["/api/spaces/news/posts", "/api/posts/readable"] {
        let rows = desk.get(Some(&desk.stranger), uri).await;
        assert_eq!(rows.as_array().unwrap().len(), 1, "{uri}");
        assert_eq!(rows[0]["status"]["state"], "draft", "{uri}");
        assert_eq!(rows[0]["status"]["scheduledFor"], Value::Null, "{uri}");
    }
    assert_eq!(desk.blocked(&desk.stranger).await, Vec::<String>::new());
    let filed = "/api/spaces/news/general/posts/filed";
    let post = desk.get(Some(&desk.stranger), filed).await;
    assert_eq!(post.get("schedule_blocked"), None);

    sqlx::query("UPDATE users SET role='admin' WHERE id=$1")
        .bind(desk.stranger_id)
        .execute(&desk.state.pool)
        .await
        .unwrap();
    grant_space_role(&desk.state.pool, desk.stranger_id, "news", "author").await;
    let post = desk.get(Some(&desk.stranger), filed).await;
    assert_eq!(post["schedule_blocked"], true);
}

/// The filter applies before the page is cut, so no page is short.
#[tokio::test]
async fn a_page_of_blocked_posts_holds_only_blocked_posts() {
    let desk = desk().await;
    for slug in ["newer", "newest"] {
        create_record(&desk.state, desk.owner, slug).await;
    }
    assert_eq!(desk.blocked(&desk.token).await, ["edited", "filed"]);
    let mut slugs = Vec::new();
    for offset in 0..3 {
        let uri = format!("/api/posts/readable?status=scheduleBlocked&limit=1&offset={offset}");
        for row in desk.get(Some(&desk.token), &uri).await.as_array().unwrap() {
            slugs.push((offset, row["slug"].as_str().unwrap().to_owned()));
        }
    }
    assert_eq!(slugs, [(0, "edited".to_owned()), (1, "filed".to_owned())]);
}

#[tokio::test]
async fn no_one_else_can_filter_or_count_a_blocked_post() {
    let desk = desk().await;
    assert_eq!(desk.blocked(&desk.token).await, ["edited", "filed"]);
    for token in [&desk.colleague, &desk.stranger] {
        assert_eq!(desk.blocked(token).await, Vec::<String>::new());
    }
    let count = "/api/posts/readable/count?status=scheduleBlocked";
    let response = axum::Router::new()
        .nest("/api", crate::api::router(desk.state.clone()))
        .oneshot(get_request(count, None))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}
