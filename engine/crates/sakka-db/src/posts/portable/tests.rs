//! Migration and writer coverage for Unicode route metadata, independent of source parsing.
use super::*;
use crate::post_documents::*;

#[tokio::test]
async fn post_portable_keys_upgrade_backfills_multiple_metadata_batches() {
    let pool = crate::test_support::pool_at_version(110).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    for index in 0..260 {
        let post = uuid::Uuid::new_v4().to_string();
        let slug = format!("Å{index}");
        sqlx::query(sq("INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,created_at) VALUES($1,'news',$2,$3,1,0)"))
            .bind(&post).bind("RÄKOR").bind(&slug).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES($1,1,'news',$2,$3,'intentionally not parsed','hash',0,0)"))
            .bind(&post).bind("RÄKOR").bind(&slug).execute(&mut **tx).await.unwrap();
        sqlx::query(sq("INSERT INTO post_route_reservations(space,category,slug,post_id) VALUES('news',$1,$2,$3)"))
            .bind("RÄKOR").bind(&slug).bind(post).execute(&mut **tx).await.unwrap();
    }
    tx.commit().await.unwrap();
    crate::test_support::finish_migrations(&pool).await;
    backfill(&pool).await.unwrap();
    backfill(&pool).await.unwrap();
    for table in ["post_document_heads", "post_route_reservations"] {
        let sql = format!(
            "SELECT COUNT(*) FROM {table} WHERE category_key='räkor' AND slug_key IS NOT NULL"
        );
        // Only fixed table identifiers and a fixed test literal are interpolated here.
        let count: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 260);
    }
    let overlay =
        crate::publications::posts::read_public_inputs(&pool, "news", "räkor", Some("å259"))
            .await
            .unwrap();
    assert!(overlay.posts.is_empty());
    assert_eq!(overlay.suppressed.len(), 1);
    assert_eq!(overlay.suppressed.iter().next().unwrap().slug, "Å259");
    let category = crate::publications::posts::read_public_inputs(&pool, "news", "räkor", None)
        .await
        .unwrap();
    assert_eq!(category.suppressed.len(), 260);
    crate::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn post_portable_keys_current_moves_and_reservations_reject_alias_claims() {
    let pool = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let user = crate::users::create(&pool, "portable-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, user, "news", "author")
        .await
        .unwrap();
    let actor = crate::test_support::writer(&pool, user).await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(
        "---\ntitle = \"A\"\ndate = \"2026-01-01\"\n---\nA".into(),
    )
    .unwrap()
    .draft();
    let request = || CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
            schedule_version: None,
        },
        space: "news".into(),
        category: "general".into(),
        slug: Some("ANGSTROM".into()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: document.clone(),
    };
    let first = create_document(&pool, actor.grant(), request())
        .await
        .unwrap();
    // New addresses must be ASCII identifiers, so the post is moved to the
    // Unicode spellings that stored rows written before that rule can have.
    let stored = PostLocation {
        space: "news".into(),
        category: "RÄKOR".into(),
        slug: "ANGSTROM".into(),
    };
    crate::test_support::move_record(&pool, &first.post_id, &stored)
        .await
        .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    crate::sidebars::lock_queue(&mut tx).await.unwrap();
    crate::publications::posts::reserve_route(&mut tx, &first.post_id, &stored)
        .await
        .unwrap();
    tx.commit().await.unwrap();

    // A new write cannot claim a case alias of the stored category: the
    // category itself breaks the identifier rule.
    let mut alias = request();
    alias.category = "räkor".into();
    alias.slug = Some("angstrom".into());
    assert!(matches!(
        create_document(&pool, actor.grant(), alias).await,
        Err(DocumentError::Invalid(_))
    ));
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        crate::posts::managed_at_in(&mut conn, "news", "räkor", "angstrom")
            .await
            .unwrap()
            .as_deref(),
        Some(first.post_id.as_str())
    );
    drop(conn);
    crate::test_support::move_record(
        &pool,
        &first.post_id,
        &PostLocation {
            space: "news".into(),
            category: "ÖVRIGT".into(),
            slug: "ÄNDRAD".into(),
        },
    )
    .await
    .unwrap();
    let mut conn = pool.acquire().await.unwrap();
    assert_eq!(
        crate::posts::managed_at_in(&mut conn, "news", "övrigt", "ändrad")
            .await
            .unwrap()
            .as_deref(),
        Some(first.post_id.as_str())
    );
    assert_eq!(
        crate::posts::managed_at_in(&mut conn, "news", "räkor", "angstrom")
            .await
            .unwrap()
            .as_deref(),
        Some(first.post_id.as_str())
    );
    assert!(
        crate::posts::guard_category_in(&mut conn, "news", "räkor")
            .await
            .is_ok()
    );
    assert!(
        crate::posts::guard_legacy_in(&mut conn, "news", "övrigt", "ändrad")
            .await
            .is_err()
    );
    drop(conn);
    crate::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_new_post_cannot_claim_a_case_alias_of_a_reserved_route() {
    let pool = crate::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let user = crate::users::create(&pool, "alias-owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&pool, user, "news", "author")
        .await
        .unwrap();
    let actor = crate::test_support::writer(&pool, user).await;
    let document = sakka_content::content::source_envelope::SourceEnvelope::parse(
        "---\ntitle = \"A\"\ndate = \"2026-01-01\"\n---\nA".into(),
    )
    .unwrap()
    .draft();
    let request = |category: &str, slug: &str| CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
            schedule_version: None,
        },
        space: "news".into(),
        category: category.into(),
        slug: Some(slug.into()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: document.clone(),
    };
    let first = create_document(&pool, actor.grant(), request("General", "ANGSTROM"))
        .await
        .unwrap();
    let mut tx = begin_write(&pool).await.unwrap();
    crate::sidebars::lock_queue(&mut tx).await.unwrap();
    crate::publications::posts::reserve_route(&mut tx, &first.post_id, &first.location)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // The post moves away, so only its reservation still holds the route.
    crate::test_support::move_record(
        &pool,
        &first.post_id,
        &PostLocation {
            space: "news".into(),
            category: "other".into(),
            slug: "moved".into(),
        },
    )
    .await
    .unwrap();
    assert!(matches!(
        create_document(&pool, actor.grant(), request("general", "angstrom")).await,
        Err(DocumentError::AddressInUse)
    ));
    crate::test_support::cleanup(pool).await;
}
