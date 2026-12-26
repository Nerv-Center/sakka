//! Posts that are shown because their publication time has passed.

use crate::{Pool, reach, sq};

/// How many posts their publication time released after `built` and by `now`,
/// both to the second. A build that read the posts at `built` hides them; the
/// next one shows them. Without `built`, every post whose time has passed
/// counts. A draft and a refused time release nothing.
pub async fn released_since(
    pool: &Pool,
    built: Option<jiff::Timestamp>,
    now: jiff::Timestamp,
) -> anyhow::Result<usize> {
    let mut sql = format!(
        "SELECT COUNT(*) FROM posts p WHERE p.draft=FALSE AND p.publish_at<>'' AND {} AND NOT {}",
        reach::due_by("p.publish_at", now.as_second()),
        reach::refused_schedule("p"),
    );
    if let Some(built) = built {
        let shown = reach::due_by("p.publish_at", built.as_second());
        sql.push_str(&format!(" AND NOT {shown}"));
    }
    let count: i64 = sqlx::query_scalar(sq(&sql)).fetch_one(pool).await?;
    Ok(usize::try_from(count)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{cleanup, pool};

    #[tokio::test]
    async fn counts_the_posts_that_a_build_did_not_show_yet() {
        let pool = pool().await;
        sqlx::query("INSERT INTO spaces(slug,name,space_type) VALUES('docs','Docs','wiki')")
            .execute(&pool)
            .await
            .unwrap();
        for (slug, publish_at, draft, access_lost_at) in [
            ("early", Some("2026-01-01T09:00:00Z"), false, None),
            ("late", Some("2026-01-01T12:00:00+02:00"), false, None),
            // The end of the second in which the next build may start.
            ("fraction", Some("2026-01-01T10:00:10.7Z"), false, None),
            ("future", Some("2026-01-01T11:00:00Z"), false, None),
            ("draft", Some("2026-01-01T10:00:00Z"), true, None),
            // Its author lost access at 09:30, before the time.
            (
                "refused",
                Some("2026-01-01T10:00:00Z"),
                false,
                Some(1_767_259_800_i64),
            ),
            ("unreadable", Some("soon"), false, None),
            ("empty", Some(""), false, None),
            ("plain", None, false, None),
        ] {
            sqlx::query(sq(
                "INSERT INTO posts(space,category,slug,title,date,file_mtime,publish_at,draft,access_lost_at) \
                 VALUES('docs','general',$1,$1,'2026-01-01',0,$2,$3,$4)",
            ))
            .bind(slug)
            .bind(publish_at)
            .bind(draft)
            .bind(access_lost_at)
            .execute(&pool)
            .await
            .unwrap();
        }
        let now = "2026-01-01T10:00:30Z".parse().unwrap();
        for (built, expected) in [
            (None, 3),
            (Some("2026-01-01T08:59:59Z"), 3),
            (Some("2026-01-01T09:00:00Z"), 2),
            (Some("2026-01-01T09:59:59.9Z"), 2),
            (Some("2026-01-01T10:00:00Z"), 1),
            (Some("2026-01-01T10:00:10.3Z"), 1),
            (Some("2026-01-01T10:00:11Z"), 0),
        ] {
            let since = built.map(|built| built.parse().unwrap());
            let count = released_since(&pool, since, now).await.unwrap();
            assert_eq!(count, expected, "{built:?}");
        }
        cleanup(pool).await;
    }
}
