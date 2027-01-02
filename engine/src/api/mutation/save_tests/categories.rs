//! Category saves keep their response snapshot and mirror renamed sources.

use super::*;
use crate::api::rbac_http_test::{grant_space_role, put_request, seed_space};
use sakka_content::content::frontmatter::parse_frontmatter;
use sakka_db::categories::CategoryRow;

const SPACE: &str = "news";
const CATEGORY: &str = "articles";
const ROUTE: &str = "/spaces/news/categories/articles";
const MIRROR: &str = "fixture";
const POST_SLUGS: [&str; 4] = ["listed", "private", "draft", "refused"];
const DESCRIPTION: &str = "Short reports from the field";

async fn seed_category(state: &AppState, author: i64) {
    seed_space(&state.pool, &state.project_dir, SPACE, "public").await;
    grant_space_role(&state.pool, author, SPACE, "editor").await;
    sakka_db::categories::insert(
        &state.pool,
        &CategoryRow {
            space: SPACE.into(),
            slug: CATEGORY.into(),
            name: "Articles".into(),
            description: None,
            icon: None,
            color: None,
            sort_order: 0,
        },
    )
    .await
    .unwrap();

    let dir = state.project_dir.join("content").join(SPACE).join(CATEGORY);
    std::fs::create_dir_all(&dir).unwrap();
    for (slug, settings) in [
        ("listed", "visibility = 'public'\n"),
        ("private", "visibility = 'private'\n"),
        ("draft", "draft = true\n"),
        ("refused", "publish_at = '2020-01-01T00:00:00Z'\n"),
    ] {
        let path = dir.join(format!("{slug}.typ"));
        let source = format!("---\ntitle = '{slug}'\ndate = '2020-01-01'\n{settings}---\n= Post\n");
        std::fs::write(&path, &source).unwrap();
        let (fm, _) = parse_frontmatter(&source).unwrap();
        let row = sakka_db::posts::row_from_fm(SPACE, CATEGORY, slug, &fm, &path, Some(author));
        sakka_db::posts::upsert(&state.pool, &row).await.unwrap();
    }
    // The publication time has passed, but the scheduler lost access before it.
    sqlx::query(sakka_db::sq(
        "UPDATE posts SET access_lost_at = $1 WHERE space = $2 AND category = $3 AND slug = 'refused'",
    ))
    .bind(1_i64)
    .bind(SPACE)
    .bind(CATEGORY)
    .execute(&state.pool)
    .await
    .unwrap();
}

fn assert_category(body: &Value, slug: &str, name: &str) {
    assert_eq!(body["slug"], slug);
    assert_eq!(body["name"], name);
    assert_eq!(body["description"], DESCRIPTION);
    assert_eq!(body["post_count"], 1);
}

#[tokio::test]
async fn edited_category_answers_under_contention() {
    let (_tmp, state, author, session) = operator().await;
    seed_category(&state, author).await;
    let request = put_request(ROUTE, Some(&session), json!({"description": DESCRIPTION}));

    let (_next, body) = saved_with_next_writer(&state, request).await;
    assert_category(&body, CATEGORY, "Articles");
}

#[tokio::test]
async fn renamed_category_counts_only_listed_posts() {
    let (tmp, state, author, session) = operator().await;
    seed_category(&state, author).await;
    sqlx::query(sakka_db::sq(
        "UPDATE spaces SET git_remote = $1 WHERE slug = $2",
    ))
    .bind(MIRROR)
    .bind(SPACE)
    .execute(&state.pool)
    .await
    .unwrap();

    let sources = POST_SLUGS.map(|slug| format!("content/{SPACE}/{CATEGORY}/{slug}.typ"));
    let previous = sakka_git::commit_to_codename(
        tmp.path(),
        MIRROR,
        &sources.each_ref().map(String::as_str),
        "Seed mirror",
    )
    .unwrap()
    .unwrap();

    let request = put_request(
        ROUTE,
        Some(&session),
        json!({"name": "Field Reports", "description": DESCRIPTION}),
    );
    let (next, body) = saved_with_next_writer(&state, request).await;
    assert_category(&body, "field-reports", "Field Reports");
    assert!(
        tmp.path()
            .join("content/news/field-reports/listed.typ")
            .is_file()
    );
    assert!(!tmp.path().join("content/news/articles").exists());
    let repo = git2::Repository::open(tmp.path().join(".repos").join(MIRROR)).unwrap();
    assert_eq!(repo.head().unwrap().target(), Some(previous));
    drop(next);

    timeout(
        HANG_LIMIT,
        state.commit_queue.commit("Drain Git queue".into()),
    )
    .await
    .expect("the Git queue did not drain");
    let head = repo.head().unwrap().peel_to_commit().unwrap();
    let tree = head.tree().unwrap();
    assert_eq!(
        tree.get_path(Path::new("news/articles"))
            .err()
            .map(|error| error.code()),
        Some(git2::ErrorCode::NotFound),
        "the mirror HEAD still contains the original category folder"
    );
    for slug in POST_SLUGS {
        let path = format!("news/field-reports/{slug}.typ");
        assert!(
            sakka_git::codename_head_matches_source(tmp.path(), MIRROR, &path),
            "the mirror HEAD does not match the renamed source {path}"
        );
    }
    assert_eq!(
        head.message().unwrap(),
        "Rename category news/articles to news/field-reports"
    );
}
