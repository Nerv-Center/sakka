//! Withdrawal exports live text as a draft and removes its public page.
//! Source files and rendered output stay inside the temporary project.
use crate::builder::publications::tests::file_edits::{build, fixture, page, path, publish};
use axum::http::StatusCode;
use sakka_content::content::source_envelope::SourceEnvelope;

#[tokio::test]
async fn unpublish_writes_draft_to_the_file_and_removes_the_page() {
    let (tmp, pool, actor, first) = fixture().await;
    publish(tmp.path(), &pool, &actor, &first).await;
    let state = sakka_db::post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    sakka_db::publications::posts::enqueue_unpublish(
        &pool,
        actor.grant(),
        &first.post_id,
        state.live_version.unwrap(),
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    build(tmp.path(), &pool).await;
    let source = SourceEnvelope::parse(std::fs::read_to_string(path(tmp.path())).unwrap()).unwrap();
    assert!(source.metadata().draft);
    assert_eq!(page(tmp.path(), "entry").await.0, StatusCode::NOT_FOUND);
}
