//! Draft media lookups show a draft only to readers who may open it.

use super::*;

#[tokio::test]
async fn a_draft_naming_a_file_is_hidden_from_another_author() {
    let (pool, author_a) = fixture().await;
    let author_b_id =
        crate::users::create(&pool, "another-author", "test", crate::users::Role::User)
            .await
            .unwrap();
    crate::permissions::set(&pool, author_b_id, "news", "author")
        .await
        .unwrap();
    let author_b = crate::test_support::writer(&pool, author_b_id).await;
    let mut draft = request();
    draft.document.body = "#media(\"b.png\")".into();
    let post = create_document(&pool, author_a.grant(), draft)
        .await
        .unwrap();

    let owner_uses = drafts_using(&pool, &author_a.reader(), "b.png")
        .await
        .unwrap();
    assert_eq!(owner_uses, vec![post.location.clone()]);
    let other_uses = drafts_using(&pool, &author_b.reader(), "b.png")
        .await
        .unwrap();
    assert_eq!(other_uses, Vec::<PostLocation>::new());
    let texts = draft_texts(&pool, &author_b.reader(), None).await.unwrap();
    assert!(!texts.iter().any(|(location, _)| location == &post.location));
    cleanup(pool).await;
}
