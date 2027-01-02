//! Moves of a post that was taken off the site by a withdrawal whose build
//! failed. Its live copy and its file still say that it is public.
use super::*;
use crate::api::rbac_http_test::get_request;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Withdrawal {
    Unpublished,
    MadePrivate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Move {
    Category,
    Slug,
}

struct Site {
    tmp: TempDir,
    state: Arc<AppState>,
    token: String,
    post: PostDocumentState,
    /// No build starts while it lives.
    builds: Option<crate::publication::BuildGeneration>,
}

impl Site {
    /// A post that readers found until `withdrawal`, whose build failed.
    async fn new(withdrawal: Withdrawal) -> Self {
        let tmp = TempDir::new().unwrap();
        let (state, owner, token, first) = fixture(&tmp, "public", false).await;
        sqlx::query("INSERT INTO categories(space,slug,name) VALUES('news','extra','Extra')")
            .execute(&state.pool)
            .await
            .unwrap();
        std::fs::create_dir_all(tmp.path().join("content/news/extra")).unwrap();
        let builds = crate::publication::BuildGeneration::begin(&state.output_dir).unwrap();
        let mut public = first.document.clone();
        public.metadata.title = "Withdrawn title".into();
        public.metadata.summary = "Withdrawn summary".into();
        public.metadata.tags = vec!["withdrawn-tag".into()];
        let post = save(&state, owner, &first, public).await;
        publish_record(&state, owner, &post).await;
        let site = Self {
            tmp,
            state,
            token,
            post,
            builds: Some(builds),
        };
        assert!(site.readers_find().await.contains("Withdrawn title"));
        assert!(site.readers_find().await.contains("withdrawn-tag"));

        let actor = sakka_db::test_support::writer(&site.state.pool, owner).await;
        let request = uuid::Uuid::new_v4().to_string();
        let operation = match withdrawal {
            Withdrawal::Unpublished => sakka_db::publications::posts::enqueue_unpublish(
                &site.state.pool,
                actor.grant(),
                &site.post.post_id,
                1,
                &request,
            )
            .await
            .unwrap(),
            Withdrawal::MadePrivate => {
                let mut private = site.post.document.clone();
                private.metadata.visibility = "private".into();
                let post = save(&site.state, owner, &site.post, private).await;
                let revision = post.draft_revision.clone();
                sakka_db::publications::posts::enqueue_post(
                    &site.state.pool,
                    actor.grant(),
                    &post.post_id,
                    &revision,
                    &request,
                )
                .await
                .unwrap()
            }
        };
        sakka_db::publications::terminal(&site.state.pool, &operation.id, "failed", "test")
            .await
            .unwrap();
        let post = post_documents::get_document(
            &site.state.pool,
            &post_documents::DocumentReader::new(owner),
            &site.post.post_id,
        )
        .await
        .unwrap();
        let site = Self { post, ..site };
        site.assert_hidden("after the withdrawal").await;
        assert!(site.file("general/entry").is_file());
        site
    }

    fn file(&self, address: &str) -> std::path::PathBuf {
        self.tmp.path().join(format!("content/news/{address}.typ"))
    }

    /// The posts and the tags that somebody without a login is given.
    async fn readers_find(&self) -> String {
        let mut answers = String::new();
        for path in ["/posts", "/tags"] {
            let response = crate::api::router(self.state.clone())
                .oneshot(get_request(path, None))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
            answers += std::str::from_utf8(&bytes).unwrap();
        }
        answers
    }

    async fn assert_hidden(&self, case: &str) {
        let found = self.readers_find().await;
        for text in ["Withdrawn", "withdrawn-tag", "entry", "moved"] {
            assert!(!found.contains(text), "{case}: {found}");
        }
    }

    async fn relocate(&self, to: Move) -> Response {
        let request = match to {
            Move::Category => post_request(
                "/spaces/news/general/posts/entry/move",
                Some(&self.token),
                serde_json::json!({"target_space":"news","target_category":"extra"}),
            ),
            Move::Slug => location_request(&self.token, &self.post, "moved"),
        };
        crate::api::router(self.state.clone())
            .oneshot(request)
            .await
            .unwrap()
    }

    async fn retirements(&self) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM post_public_retirements WHERE post_id=$1")
            .bind(&self.post.post_id)
            .fetch_one(&self.state.pool)
            .await
            .unwrap()
    }
}

async fn save(
    state: &AppState,
    owner: i64,
    post: &PostDocumentState,
    next: sakka_content::content::source_envelope::DocumentDraft,
) -> PostDocumentState {
    let actor = sakka_db::test_support::writer(&state.pool, owner).await;
    post_documents::save_document(
        &state.pool,
        actor.grant(),
        &post.post_id,
        &post.draft_revision,
        next,
        None,
    )
    .await
    .unwrap()
}

/// The file with the public text goes, because no build looks for it at the new
/// address and the old one no longer belongs to the post.
#[tokio::test]
async fn a_withdrawn_post_stays_hidden_when_it_is_moved() {
    for withdrawal in [Withdrawal::Unpublished, Withdrawal::MadePrivate] {
        for to in [Move::Category, Move::Slug] {
            let case = format!("{withdrawal:?} {to:?}");
            let site = Site::new(withdrawal).await;
            let response = site.relocate(to).await;
            assert_eq!(response.status(), StatusCode::OK, "{case}");
            let answer = json(response).await;
            if to == Move::Category {
                let state = match withdrawal {
                    Withdrawal::Unpublished => "draft",
                    Withdrawal::MadePrivate => "published",
                };
                assert_eq!(answer["status"]["state"], state, "{case}");
                if withdrawal == Withdrawal::MadePrivate {
                    assert_eq!(answer["visibility"], "private", "{case}");
                }
            }
            site.assert_hidden(&case).await;

            let at = PostLocation {
                space: "news".into(),
                category: if to == Move::Category {
                    "extra"
                } else {
                    "general"
                }
                .into(),
                slug: if to == Move::Slug { "moved" } else { "entry" }.into(),
            };
            let head: (String, String) =
                sqlx::query_as("SELECT category,slug FROM post_document_heads WHERE post_id=$1")
                    .bind(&site.post.post_id)
                    .fetch_one(&site.state.pool)
                    .await
                    .unwrap();
            assert_eq!(head, (at.category.clone(), at.slug.clone()), "{case}");
            for address in ["general/entry", "extra/entry", "general/moved"] {
                assert!(!site.file(address).exists(), "{case} {address}");
            }
            assert_eq!(site.retirements().await, 1, "{case}");

            let content = site.tmp.path().join("content");
            sakka_db::posts::sync_from_dir(&site.state.pool, &content)
                .await
                .unwrap();
            site.assert_hidden(&format!("{case} synced")).await;
            let rows: Vec<(String, String)> = sqlx::query_as("SELECT category,slug FROM posts")
                .fetch_all(&site.state.pool)
                .await
                .unwrap();
            assert_eq!(rows, [(at.category, at.slug)], "{case}");
        }
    }
}

/// Deleting the file would lose what somebody wrote outside the site, and moving
/// it would leave the text where no build looks.
#[tokio::test]
async fn a_file_that_somebody_changed_stops_the_move_of_a_withdrawn_post() {
    for to in [Move::Category, Move::Slug] {
        let site = Site::new(Withdrawal::Unpublished).await;
        let file = site.file("general/entry");
        let changed = std::fs::read_to_string(&file)
            .unwrap()
            .replace("Body", "Of somebody else");
        std::fs::write(&file, &changed).unwrap();
        let response = site.relocate(to).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{to:?}");
        assert_eq!(
            json(response).await["error"],
            "“entry.typ” was changed on the server. Remove it before moving this post."
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), changed);
        assert!(!site.file("extra/entry").exists());
        assert!(!site.file("general/moved").exists());
        let slug: String =
            sqlx::query_scalar("SELECT slug FROM posts WHERE space='news' AND category='general'")
                .fetch_one(&site.state.pool)
                .await
                .unwrap();
        assert_eq!(slug, "entry");
        site.assert_hidden(&format!("{to:?}")).await;

        std::fs::remove_file(&file).unwrap();
        let response = site.relocate(to).await;
        assert_eq!(response.status(), StatusCode::OK, "{to:?}");
        site.assert_hidden(&format!("{to:?} without the file"))
            .await;
    }
}

#[tokio::test]
async fn the_mirror_of_the_space_loses_the_file_of_a_withdrawn_post_that_is_moved() {
    let site = Site::new(Withdrawal::Unpublished).await;
    sqlx::query("UPDATE spaces SET git_remote='mirror' WHERE slug='news'")
        .execute(&site.state.pool)
        .await
        .unwrap();
    crate::api::commit_to_space(
        &site.state.pool,
        &site.state.commit_queue,
        "news",
        vec!["content/news/general/entry.typ".into()],
        "Publish news/general/entry".into(),
    )
    .await;
    let mirror = site.tmp.path().join(".repos/mirror/news");
    assert!(mirror.join("general/entry.typ").is_file());
    let response = site.relocate(Move::Category).await;
    assert_eq!(response.status(), StatusCode::OK);
    tokio::time::timeout(
        sakka_db::test_support::HANG_LIMIT,
        site.state.commit_queue.commit("Drain Git queue".into()),
    )
    .await
    .unwrap();
    assert!(!mirror.join("general/entry.typ").exists());
    assert!(!mirror.join("extra/entry.typ").exists());
    let history =
        sakka_git::codename_file_history(site.tmp.path(), "mirror", "news/general/entry.typ", 10)
            .unwrap();
    assert!(
        history[0].message.starts_with("Move "),
        "{}",
        history[0].message
    );
}

/// The check of the file and its removal are apart, and the text that somebody
/// saves on the server in between is not in the site.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_file_that_is_saved_while_a_withdrawn_post_is_moved_is_kept() {
    let site = Arc::new(Site::new(Withdrawal::Unpublished).await);
    let (reached, resume) = crate::api::auth::credential_race_tests::install("post-move", "owner");
    let moving = tokio::spawn({
        let site = site.clone();
        async move { site.relocate(Move::Category).await }
    });
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, reached)
        .await
        .unwrap()
        .unwrap();
    let file = site.file("general/entry");
    std::fs::write(&file, "Saved in between").unwrap();
    resume.send(()).unwrap();

    let response = moving.await.unwrap();
    assert_eq!(response.status(), StatusCode::CONFLICT);
    assert_eq!(
        json(response).await["error"],
        "“entry.typ” was changed on the server. Remove it before moving this post."
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "Saved in between");
    let category: String = sqlx::query_scalar("SELECT category FROM post_document_heads")
        .fetch_one(&site.state.pool)
        .await
        .unwrap();
    assert_eq!(category, "general");
}

/// A build that waits replaces the file, so nobody has to remove it by hand.
#[tokio::test]
async fn moving_a_withdrawn_post_that_is_published_again_requests_the_build() {
    for to in [Move::Category, Move::Slug] {
        let mut site = Site::new(Withdrawal::Unpublished).await;
        let owner: i64 = sqlx::query_scalar("SELECT id FROM users WHERE username='owner'")
            .fetch_one(&site.state.pool)
            .await
            .unwrap();
        let actor = sakka_db::test_support::writer(&site.state.pool, owner).await;
        sakka_db::publications::posts::enqueue_post(
            &site.state.pool,
            actor.grant(),
            &site.post.post_id,
            &site.post.draft_revision,
            &uuid::Uuid::new_v4().to_string(),
        )
        .await
        .unwrap();
        std::fs::write(site.file("general/entry"), "Of somebody else").unwrap();
        drop(site.builds.take());

        let response = site.relocate(to).await;
        assert_eq!(response.status(), StatusCode::CONFLICT, "{to:?}");
        let answer = json(response).await;
        assert_eq!(
            answer["error"], "This post is being published. Try again in a moment.",
            "{to:?}"
        );
        if to == Move::Slug {
            assert_eq!(answer["code"], "publishing_in_progress");
        }
        site.state.build_queue.idle().await;
        let waiting: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM publication_operations WHERE status IN ('queued','building')",
        )
        .fetch_one(&site.state.pool)
        .await
        .unwrap();
        assert_eq!(waiting, 0, "{to:?}");
    }
}
