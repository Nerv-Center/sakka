//! Query-count regression for bounded generation reads under the writer lock.
use super::*;
use sakka_content::content::source_envelope::SourceEnvelope;

#[tokio::test]
async fn post_exports_generation_reads_use_one_source_query_and_preserve_header_order() {
    SOURCE_SELECTS
        .scope(std::cell::Cell::new(0), async {
            let pool = crate::test_support::pool().await;
            let mut overlay = PublishedInputOverlay::default();
            // Header order deliberately differs from the primary-key order.
            for index in [3, 1, 2] {
                let location = PostLocation {
                    space: "news".into(),
                    category: "articles".into(),
                    slug: format!("post-{index}"),
                };
                let input = PublishedPostInput::new(
                    format!("00000000-0000-4000-8000-{index:012}"),
                    "1".into(),
                    location.clone(),
                    SourceEnvelope::parse(format!(
                        "---\ntitle='Post {index}'\ndate='2026-10-27'\n---\nBody {index}"
                    ))
                    .unwrap(),
                )
                .unwrap();
                overlay.suppressed.insert(location);
                overlay.posts.push(input);
            }
            let mut tx = crate::begin_write(&pool).await.unwrap();
            super::super::record_in(&mut tx, "streamed", &overlay, &BTreeSet::new())
                .await
                .unwrap();
            tx.commit().await.unwrap();
            let mut conn = pool.acquire().await.unwrap();
            let receipt = get(&mut conn, "streamed").await.unwrap().unwrap();
            assert_eq!(receipt.overlay, overlay);
            assert_eq!(
                SOURCE_SELECTS.with(|count| count.replace(0)),
                1,
                "loading a generation must stream one source query"
            );
            assert_eq!(validate(&mut conn, "streamed").await.unwrap(), Some(false));
            assert_eq!(
                SOURCE_SELECTS.with(|count| count.replace(0)),
                1,
                "validation must stream one source query"
            );
            assert!(
                record(&mut conn, "streamed", &overlay, &BTreeSet::new())
                    .await
                    .unwrap()
            );
            assert_eq!(
                SOURCE_SELECTS.with(|count| count.replace(0)),
                1,
                "replay must stream one source query"
            );
            drop(conn);
            crate::test_support::cleanup(pool).await;
        })
        .await;
}
