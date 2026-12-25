//! Scheduled publication after the scheduling author lost write access,
//! driven through `post_schedules::run_tick`, the function the server's
//! timer calls.

use super::*;
use sakka_content::content::source_envelope::SourceEnvelope;

const NEWS: &str = "news";

fn request_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

fn document() -> Value {
    let raw = "---\ntitle = \"Scheduled\"\ndate = \"2026-10-27\"\n---\nBody\n".to_string();
    serde_json::to_value(SourceEnvelope::parse(raw).unwrap().draft()).unwrap()
}

/// `news` has a keeper (space admin) and an author.
struct Newsroom {
    h: Harness,
    keeper: (i64, String),
    author: (i64, String),
}

async fn newsroom() -> Newsroom {
    let h = Harness::new().await;
    h.space(NEWS, "public").await;
    let keeper = h.admin("news-keeper").await;
    let author = h.user("news-author").await;
    h.grant(keeper.0, NEWS, "space-admin").await;
    h.grant(author.0, NEWS, "author").await;
    Newsroom { h, keeper, author }
}

impl Newsroom {
    /// The author creates a managed post and schedules it for tomorrow.
    async fn schedule_managed(&self) -> String {
        let (status, created) = self
            .h
            .json(
                "POST",
                &format!("/spaces/{NEWS}/post-documents"),
                Credential::Session(&self.author.1),
                json!({
                    "requestId": request_id(),
                    "draftSessionId": request_id(),
                    "category": "general",
                    "slug": "scheduled",
                    "document": document(),
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "create: {created}");
        let post = created["postId"].as_str().unwrap().to_string();
        let due = sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + 86_400)
            .unwrap();
        let (status, schedule) = self
            .h
            .json(
                "PUT",
                &format!("/post-documents/{post}/schedule"),
                Credential::Session(&self.author.1),
                json!({
                    "expectedRevision": "1",
                    "expectedScheduleVersion": null,
                    "dueAt": due,
                    "requestId": request_id(),
                }),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "schedule: {schedule}");
        post
    }

    /// One timer tick two days from now, when every schedule is due.
    async fn tick(&self) {
        let project = self.h.state.project_dir.clone();
        let queue = crate::builder::BuildQueue::new(
            project.clone(),
            project.join("output"),
            self.h.pool().clone(),
        );
        let later = sakka_content::dates::now()
            .checked_add(jiff::SignedDuration::from_hours(48))
            .unwrap();
        // The tick may fail after admission or rewrite (no Git repository or
        // theme in this project); only what it did to the schedule matters.
        let _ = crate::post_schedules::run_tick(
            &project,
            self.h.pool(),
            &queue,
            &Default::default(),
            later,
        )
        .await;
    }

    async fn schedule_state(&self, post: &str) -> (String, i64) {
        let state: String =
            sqlx::query_scalar("SELECT state FROM post_document_schedules WHERE post_id = $1")
                .bind(post)
                .fetch_one(self.h.pool())
                .await
                .unwrap();
        let operations: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM post_document_schedules s \
             JOIN publication_operations o ON o.id = s.operation_id WHERE s.post_id = $1",
        )
        .bind(post)
        .fetch_one(self.h.pool())
        .await
        .unwrap();
        (state, operations)
    }
}

#[tokio::test]
async fn managed_schedule_does_not_publish_after_author_loses_space_grant() {
    let n = newsroom().await;
    let post = n.schedule_managed().await;
    n.h.remove_grant(&n.keeper.1, NEWS, n.author.0).await;

    n.tick().await;
    let (state, operations) = n.schedule_state(&post).await;
    assert_eq!(
        (state.as_str(), operations),
        ("blocked", 0),
        "schedule admitted publication for an author without access"
    );
}

impl Newsroom {
    /// Write and index a file post by the author, due tomorrow.
    async fn schedule_legacy(&self) -> std::path::PathBuf {
        let due = sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + 86_400)
            .unwrap();
        let content = self.h.state.project_dir.join("content");
        let source = content.join(NEWS).join("general").join("legacy.typ");
        let raw = format!(
            "---\ntitle = \"Legacy\"\ndate = \"2026-10-27\"\npublish_at = \"{due}\"\n---\nBody\n"
        );
        std::fs::write(&source, &raw).unwrap();
        sakka_db::posts::sync_from_dir(self.h.pool(), &content)
            .await
            .unwrap();
        sqlx::query("UPDATE posts SET author_id = $1 WHERE space = $2 AND slug = 'legacy'")
            .bind(self.author.0)
            .bind(NEWS)
            .execute(self.h.pool())
            .await
            .unwrap();
        source
    }

    async fn legacy_row_is_draft(&self) -> bool {
        sqlx::query_scalar("SELECT draft FROM posts WHERE space = $1 AND slug = 'legacy'")
            .bind(NEWS)
            .fetch_one(self.h.pool())
            .await
            .unwrap()
    }
}

/// A legacy file post by the author, due for publication, after the author
/// was removed from the space.
#[tokio::test]
async fn legacy_schedule_does_not_publish_after_author_loses_space_grant() {
    let n = newsroom().await;
    let source = n.schedule_legacy().await;
    n.h.remove_grant(&n.keeper.1, NEWS, n.author.0).await;

    n.tick().await;
    let after = std::fs::read_to_string(&source).unwrap();
    assert!(
        after.contains("publish_at"),
        "legacy post of an author without access was published; source now:\n{after}"
    );
}

#[tokio::test]
async fn managed_schedule_does_not_publish_after_its_author_is_disabled() {
    let n = newsroom().await;
    let post = n.schedule_managed().await;
    for disabled in [true, false] {
        n.h.set_disabled(&n.keeper.1, n.author.0, disabled).await;
        n.tick().await;
        let (state, operations) = n.schedule_state(&post).await;
        assert_eq!(
            (state.as_str(), operations),
            ("blocked", 0),
            "disabled: {disabled}"
        );
    }
}

/// The file post becomes a draft, so neither a later tick nor its passed
/// publish time shows it once the author is enabled again.
#[tokio::test]
async fn legacy_schedule_does_not_publish_after_its_author_is_disabled() {
    let n = newsroom().await;
    let source = n.schedule_legacy().await;
    for disabled in [true, false] {
        n.h.set_disabled(&n.keeper.1, n.author.0, disabled).await;
        n.tick().await;
        let raw = std::fs::read_to_string(&source).unwrap();
        let (frontmatter, body) =
            sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
        assert!(
            frontmatter.draft,
            "disabled: {disabled}; source now:\n{raw}"
        );
        assert!(frontmatter.publish_at.is_some(), "disabled: {disabled}");
        assert_eq!(body.trim(), "Body");
        assert!(n.legacy_row_is_draft().await, "disabled: {disabled}");
    }
}

/// Only its author sees a scheduled post, so the author moves it. Losing the old
/// space afterwards takes nothing from the post in the new one.
#[tokio::test]
async fn a_moved_post_publishes_on_time_after_its_author_loses_the_old_space() {
    const MAGAZINE: &str = "magazine";
    let n = newsroom().await;
    n.schedule_legacy().await;
    n.h.space(MAGAZINE, "public").await;
    n.h.grant(n.author.0, MAGAZINE, "author").await;
    let (status, moved) =
        n.h.json(
            "POST",
            &format!("/spaces/{NEWS}/general/posts/legacy/move"),
            Credential::Session(&n.author.1),
            json!({"target_space": MAGAZINE, "target_category": "general"}),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "move: {moved}");
    n.h.remove_grant(&n.keeper.1, NEWS, n.author.0).await;

    n.tick().await;
    let source =
        n.h.state
            .project_dir
            .join("content")
            .join(MAGAZINE)
            .join("general/legacy.typ");
    let raw = std::fs::read_to_string(source).unwrap();
    let (frontmatter, _) = sakka_content::content::frontmatter::parse_frontmatter(&raw).unwrap();
    assert!(!frontmatter.draft, "{raw}");
    assert_eq!(frontmatter.publish_at, None, "{raw}");
}
