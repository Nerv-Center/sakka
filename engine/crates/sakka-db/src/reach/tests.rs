use crate::test_support::{cleanup, pool};

/// Publication times that have passed, in forms the content parser accepts,
/// and text it cannot read, which publishes the post at once.
const DUE: &[(&str, &str)] = &[
    ("utc", "2000-01-01T00:00:00Z"),
    ("east", "2000-01-01T00:00:00+09:00"),
    ("far-east", "2000-01-01T00:00:00+23:59"),
    ("far-west", "2000-01-01T00:00:00-23:59"),
    ("minus-sign", "2000-01-01T00:00:00\u{2212}05:00"),
    ("lowercase-fraction", "2000-01-01t00:00:00.5z"),
    ("space-separator", "2000-01-01 00:00:00+00:00"),
    ("date-only", "9999-12-31"),
    ("no-offset", "9999-12-31T23:59:59"),
    ("not-a-time", "not a time"),
];

/// Publication times still ahead.
const NOT_DUE: &[(&str, &str)] = &[
    ("future", "9999-12-31T23:59:59Z"),
    ("future-far-west", "9999-12-31T23:59:59-23:59"),
    ("future-far-east", "9999-12-31T23:59:59+23:59"),
    (
        "future-fraction",
        "9999-12-31T23:59:59.999999999\u{2212}00:30",
    ),
];

/// `seconds` from now as local time text with `offset` appended.
fn local_from_now(seconds: i64, offset: &str) -> String {
    let utc =
        sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + seconds).unwrap();
    format!("{}{offset}", utc.trim_end_matches('Z'))
}

/// The content parser's rule, which the SQL must match.
fn parser_due(publish_at: &str) -> bool {
    !sakka_content::dates::parse_rfc3339(publish_at)
        .is_ok_and(|time| time.is_after(sakka_content::dates::now()))
}

/// Every stored publication time is compared without failing the query, so
/// one post cannot break a listing of every post, and each post is shown
/// exactly when the content parser publishes it. The two near-now posts are
/// due only when the offset is subtracted: 12 hours ahead at +23:00 is 11
/// hours ago, and 12 hours back at -23:00 is 11 hours ahead.
#[tokio::test]
async fn a_post_is_due_by_its_publication_time_in_any_offset() {
    let pool = pool().await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES('news','News','public')",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let near: [(&str, String, bool); 2] = [
        ("near-east", local_from_now(12 * 3600, "+23:00"), true),
        ("near-west", local_from_now(-12 * 3600, "-23:00"), false),
    ];
    let posts = DUE
        .iter()
        .map(|(slug, at)| (*slug, (*at).to_owned(), true))
        .chain(
            NOT_DUE
                .iter()
                .map(|(slug, at)| (*slug, (*at).to_owned(), false)),
        )
        .chain(near);
    let mut due = Vec::new();
    for (slug, publish_at, is_due) in posts {
        assert_eq!(parser_due(&publish_at), is_due, "{slug}: {publish_at}");
        sqlx::query(crate::sq(
            "INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,publish_at) \
             VALUES('news','general',$1,$1,'2026-01-01','blog',0,$2)",
        ))
        .bind(slug)
        .bind(&publish_at)
        .execute(&pool)
        .await
        .unwrap();
        if is_due {
            due.push(slug);
        }
    }
    let sql = format!(
        "SELECT p.slug FROM posts p WHERE {}",
        super::post("NULL", "p")
    );
    let mut shown: Vec<String> = sqlx::query_scalar(crate::sq(&sql))
        .fetch_all(&pool)
        .await
        .unwrap();
    shown.sort_unstable();
    due.sort_unstable();
    assert_eq!(shown, due);
    cleanup(pool).await;
}

/// The tags column holding one tag, `$1`.
#[cfg(feature = "sqlite")]
const ONE_TAG: &str = "json_array($1)";
#[cfg(feature = "postgres")]
const ONE_TAG: &str = "ARRAY[CAST($1 AS TEXT)]";

/// One public post in the public space `news` per publication time in
/// [`DUE`] and [`NOT_DUE`], each tagged with its own slug. Returns the due
/// slugs, sorted.
async fn seed_publication_times(pool: &crate::Pool) -> Vec<&'static str> {
    sqlx::query(crate::sq(
        "INSERT INTO spaces(slug,name,visibility) VALUES('news','News','public')",
    ))
    .execute(pool)
    .await
    .unwrap();
    let insert = format!(
        "INSERT INTO posts(space,category,slug,title,date,content_type,file_mtime,publish_at,tags) \
         VALUES('news','general',$1,$1,'2026-01-01','blog',0,$2,{ONE_TAG})"
    );
    for (slug, at) in DUE.iter().chain(NOT_DUE) {
        sqlx::query(crate::sq(&insert))
            .bind(*slug)
            .bind(*at)
            .execute(pool)
            .await
            .unwrap();
    }
    let mut due: Vec<&str> = DUE.iter().map(|(slug, _)| *slug).collect();
    due.sort_unstable();
    due
}

/// The anonymous post feed lists a post exactly when its publication time
/// is due, and no stored time fails the query.
#[tokio::test]
async fn the_public_feed_lists_posts_by_their_publication_time() {
    let pool = pool().await;
    let due = seed_publication_times(&pool).await;
    let mut listed: Vec<String> = crate::posts::list_public(&pool, 100, 0)
        .await
        .unwrap()
        .into_iter()
        .map(|row| row.slug)
        .collect();
    listed.sort_unstable();
    assert_eq!(listed, due);
    cleanup(pool).await;
}

/// The anonymous tag list counts a post's tags exactly when its publication
/// time is due, and no stored time fails the query.
#[tokio::test]
async fn the_public_tag_list_counts_posts_by_their_publication_time() {
    let pool = pool().await;
    let due = seed_publication_times(&pool).await;
    let mut tags: Vec<String> = crate::posts::list_tags_public(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|(tag, count)| {
            assert_eq!(count, 1, "{tag}");
            tag
        })
        .collect();
    tags.sort_unstable();
    assert_eq!(tags, due);
    cleanup(pool).await;
}

/// The management list shows a reader who did not write the posts exactly the
/// due ones, and no stored time fails the query.
#[tokio::test]
async fn the_management_list_shows_others_posts_by_their_publication_time() {
    use crate::post_documents::{DocumentReader, ManagementPost, list_management_posts};
    let pool = pool().await;
    let due = seed_publication_times(&pool).await;
    let mut listed: Vec<String> =
        list_management_posts(&pool, &DocumentReader::new(1), None, 100, 0)
            .await
            .unwrap()
            .into_iter()
            .map(|post| match post {
                ManagementPost::Legacy(row) => row.slug,
                ManagementPost::Managed(summary) => summary.location.slug,
            })
            .collect();
    listed.sort_unstable();
    assert_eq!(listed, due);
    cleanup(pool).await;
}
