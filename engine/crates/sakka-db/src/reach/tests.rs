use crate::test_support::{cleanup, pool};

/// Publication times that have passed, in forms the content parser accepts,
/// and an empty one, which holds nothing back.
const DUE: &[(&str, &str)] = &[
    ("utc", "2000-01-01T00:00:00Z"),
    ("east", "2000-01-01T00:00:00+09:00"),
    ("far-east", "2000-01-01T00:00:00+23:59"),
    ("far-west", "2000-01-01T00:00:00-23:59"),
    ("minus-sign", "2000-01-01T00:00:00\u{2212}05:00"),
    ("lowercase-fraction", "2000-01-01t00:00:00.5z"),
    ("space-separator", "2000-01-01 00:00:00+00:00"),
    ("leap-day", "2000-02-29T00:00:00Z"),
    ("year-zero", "0000-01-01T00:00:00Z"),
    ("second-60", "2000-01-01T00:00:60Z"),
    ("empty", ""),
];

/// Publication times still ahead, and text the content parser refuses, which
/// keeps the post hidden until it is fixed. Each refused text would name a
/// past time if read loosely.
const NOT_DUE: &[(&str, &str)] = &[
    ("future", "9999-12-31T23:59:59Z"),
    ("future-far-west", "9999-12-31T23:59:59-23:59"),
    ("future-far-east", "9999-12-31T23:59:59+23:59"),
    (
        "future-fraction",
        "9999-12-31T23:59:59.999999999\u{2212}00:30",
    ),
    ("future-leap-day", "2096-02-29T00:00:00Z"),
    ("future-second-60", "9999-12-31T23:59:60Z"),
    ("date-only", "2000-01-01"),
    ("no-offset", "2000-01-01T00:00:00"),
    ("not-a-time", "not a time"),
    ("space-before-offset", "2000-01-01T00:00:00 +05:00"),
    ("dot-without-digits", "2000-01-01T00:00:00.Z"),
    ("text-before-offset", "2000-01-01T00:00:00junkZ"),
    ("trailing-space", "2000-01-01T00:00:00Z "),
    ("offset-without-colon", "2000-01-01T00:00:00+0500"),
    ("february-30", "2001-02-30T00:00:00Z"),
    ("february-29-in-1900", "1900-02-29T00:00:00Z"),
    ("month-13", "2000-13-01T00:00:00Z"),
    ("month-0", "2000-00-10T00:00:00Z"),
    ("day-0", "2000-01-00T00:00:00Z"),
    ("hour-24", "2000-01-01T24:00:00Z"),
    ("minute-60", "2000-01-01T00:60:00Z"),
    ("second-61", "2000-01-01T00:00:61Z"),
    ("offset-24-hours", "2000-01-01T00:00:00+24:00"),
    ("offset-minute-60", "2000-01-01T00:00:00+05:60"),
];

/// `seconds` from now as local time text with `offset` appended.
fn local_from_now(seconds: i64, offset: &str) -> String {
    let utc =
        sakka_content::dates::utc_seconds_z(sakka_content::dates::now_seconds() + seconds).unwrap();
    format!("{}{offset}", utc.trim_end_matches('Z'))
}

/// The content parser's rule, which the SQL must match: a refused text keeps
/// the post hidden, as a time still ahead does.
fn parser_due(publish_at: &str) -> bool {
    publish_at.is_empty()
        || sakka_content::dates::parse_rfc3339(publish_at)
            .is_ok_and(|time| !time.is_after(sakka_content::dates::now()))
}

/// Every stored publication time is compared without failing the query, so
/// one post cannot break a listing of every post, and each post is shown
/// exactly when the shared publication rule shows it. The two near-now posts are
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
                ManagementPost::Legacy { row, .. } => row.slug,
                ManagementPost::Managed(summary) => summary.location.slug,
            })
            .collect();
    listed.sort_unstable();
    assert_eq!(listed, due);
    cleanup(pool).await;
}

/// 2030-01-01T00:00:00.5Z, as [`super::due_at`] takes the current time.
#[cfg(feature = "sqlite")]
const HALF_PAST: &str = "CAST(strftime('%s', '2030-01-01 00:00:00.500') AS INTEGER)";
#[cfg(feature = "postgres")]
const HALF_PAST: &str = "timestamp '2030-01-01 00:00:00.5'";
/// [`HALF_PAST`] as the parser's Unix seconds and nanoseconds.
const HALF_PAST_PARTS: (i64, u32) = (1_893_456_000, 500_000_000);

/// Whether `publish_at` is due at [`HALF_PAST`] by the SQL rule.
async fn sql_due_at_half_past(pool: &crate::Pool, publish_at: &str) -> bool {
    let sql = format!("SELECT {}", super::due_at("CAST($1 AS TEXT)", HALF_PAST));
    sqlx::query_scalar(crate::sq(&sql))
        .bind(publish_at)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// A time later in the current second is not due yet. The SQL compares whole
/// seconds and rounds a fraction up, so it never counts a post due before the
/// parser does; within the second it can count one due later.
#[tokio::test]
async fn a_fraction_of_a_second_never_makes_a_post_due_early() {
    let pool = pool().await;
    for (publish_at, due) in [
        ("2030-01-01T00:00:00.900Z", false),
        ("2030-01-01T05:30:00.900+05:30", false),
        ("2030-01-01T00:00:01Z", false),
        ("2030-01-01T00:00:00.000Z", true),
        ("2030-01-01T00:00:00Z", true),
        ("2029-12-31T23:59:59.999Z", true),
        ("2029-12-31T23:59:60.9Z", true),
    ] {
        let parser_due = !sakka_content::dates::parse_rfc3339(publish_at)
            .unwrap()
            .unix_parts()
            .gt(&HALF_PAST_PARTS);
        assert_eq!(parser_due, due, "{publish_at}");
        assert_eq!(
            sql_due_at_half_past(&pool, publish_at).await,
            due,
            "{publish_at}"
        );
    }
    // Due by the parser at .5; the SQL holds them until the next second.
    for publish_at in ["2030-01-01T00:00:00.400Z", "2030-01-01T00:00:00.000000001Z"] {
        assert!(
            !sql_due_at_half_past(&pool, publish_at).await,
            "{publish_at}"
        );
    }
    cleanup(pool).await;
}
