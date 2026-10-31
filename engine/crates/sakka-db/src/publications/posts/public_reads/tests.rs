//! Keep source fetches and retained metadata lookups bounded by the requested route.
use super::*;

#[tokio::test]
async fn public_alias_query_uses_indexed_route_and_source_lookups() {
    let pool = crate::test_support::pool().await;
    for (single, slug) in [(true, Some("ORIGINAL")), (false, None)] {
        let sql = format!("EXPLAIN QUERY PLAN {}", scoped_sql(single));
        let plan: Vec<(i64, i64, i64, String)> = sqlx::query_as(sq(&sql))
            .bind("news")
            .bind("GENERAL")
            .bind(slug)
            .bind("general")
            .bind(slug.map(str::to_lowercase))
            .fetch_all(&pool)
            .await
            .unwrap();
        let details: Vec<_> = plan.iter().map(|row| row.3.as_str()).collect();
        assert!(
            details
                .iter()
                .any(|line| line.contains("post_document_portable_location")),
            "{details:?}"
        );
        assert!(
            details
                .iter()
                .any(|line| line.contains("post_reservation_portable_location")),
            "{details:?}"
        );
        for table in ["h", "r", "s"] {
            assert!(
                !details.iter().any(|line| *line == format!("SCAN {table}")),
                "unbounded {table} scan: {details:?}"
            );
        }
    }
    crate::test_support::cleanup(pool).await;
}
