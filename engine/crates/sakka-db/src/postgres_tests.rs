//! Seeded PostgreSQL upgrades preserve data and the Rust storage contracts.
//! Fixtures start at the last schema before the width and boolean repair.

use crate::test_support;

async fn legacy_pool() -> crate::Pool {
    let mut migrations = sqlx::migrate!("./migrations-pg");
    migrations.migrations = migrations
        .iter()
        .filter(|migration| migration.version <= 85)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    test_support::postgres_pool(migrations).await
}

async fn upgrade(pool: &crate::Pool) {
    let mut migrations = sqlx::migrate!("./migrations-pg");
    migrations.set_locking(false).run(pool).await.unwrap();
    crate::content_references::backfill(pool).await.unwrap();
}

#[tokio::test]
async fn upgrade_preserves_post_flags_native_tags_and_contributor_privacy() {
    let pool = legacy_pool().await;
    sqlx::raw_sql(
        "INSERT INTO spaces(slug,name) VALUES('legacy','Legacy');
         INSERT INTO users(id,username,password_hash,role,created_at,updated_at,public_contributions)
         VALUES(1,'writer','hash','user',1,1,1),(2,'private','hash','user',1,1,0);
         INSERT INTO posts(space,category,slug,title,date,draft,sticky,tags,file_mtime,bit_index)
         VALUES('legacy','news','draft','Draft','2026-01-01',1,0,ARRAY['rust','日本語'],1,17),
               ('legacy','news','public','Public','2026-01-02',0,1,ARRAY['rust'],1,18);
         INSERT INTO post_contributors(space,category,slug,identity,user_id,first_seen,last_seen,edit_count)
         VALUES('legacy','news','public','writer@localhost',1,10,20,7);
         INSERT INTO post_shares(space_slug,category_slug,post_slug,user_id)
         VALUES('legacy','news','public',1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    upgrade(&pool).await;

    assert_eq!(
        crate::post_shares::list_users_for_post(&pool, "legacy", "news", "public")
            .await
            .unwrap(),
        vec![(1, "writer".to_string())]
    );
    sqlx::query("INSERT INTO users(id,username,password_hash,role,created_at,updated_at) VALUES(2147483648,'wide-user','hash','user',1,1)")
        .execute(&pool).await.unwrap();
    crate::post_shares::add(&pool, "legacy", "news", "public", 2_147_483_648)
        .await
        .unwrap();
    let shares = crate::post_shares::list_users_for_post(&pool, "legacy", "news", "public")
        .await
        .unwrap();
    assert!(shares.contains(&(2_147_483_648, "wide-user".to_string())));

    let posts = crate::posts::list_all(&pool, 10, 0).await.unwrap();
    let draft = posts.iter().find(|post| post.slug == "draft").unwrap();
    assert!(draft.draft);
    assert!(!draft.sticky);
    assert_eq!(
        serde_json::from_str::<Vec<String>>(&draft.tags).unwrap(),
        ["rust", "日本語"]
    );
    let published = posts.iter().find(|post| post.slug == "public").unwrap();
    assert!(!published.draft);
    assert!(published.sticky);
    assert_eq!(
        crate::posts::list_public(&pool, 10, 0).await.unwrap().len(),
        1
    );
    assert_eq!(
        crate::posts::list_tags(&pool)
            .await
            .unwrap()
            .into_iter()
            .collect::<std::collections::HashMap<_, _>>()["rust"],
        2
    );
    assert_eq!(
        crate::post_access::get_bit_index(&pool, "legacy", "news", "draft")
            .await
            .unwrap(),
        Some(17)
    );
    let writer = crate::users::find_by_id(&pool, 1).await.unwrap().unwrap();
    assert!(writer.public_contributions);
    assert_eq!((writer.created_at, writer.updated_at), (1, 1));
    assert!(
        !crate::users::find_by_id(&pool, 2)
            .await
            .unwrap()
            .unwrap()
            .public_contributions
    );
    crate::users::set_public_contributions(&pool, 2, true)
        .await
        .unwrap();
    assert!(crate::users::is_public_contributor(&pool, 2).await.unwrap());
    crate::users::set_public_contributions(&pool, 1, false)
        .await
        .unwrap();
    assert!(!crate::users::is_public_contributor(&pool, 1).await.unwrap());

    let contributors = crate::post_contributors::list_for_post(&pool, "legacy", "news", "public")
        .await
        .unwrap();
    assert_eq!(contributors[0].edit_count, 7);
    assert_eq!(
        (contributors[0].first_seen, contributors[0].last_seen),
        (10, 20)
    );
    crate::post_contributors::record_edit(
        &pool,
        "legacy",
        "news",
        "public",
        "writer@localhost",
        Some(1),
        None,
        30,
    )
    .await
    .unwrap();
    let edited = &crate::post_contributors::list_for_post(&pool, "legacy", "news", "public")
        .await
        .unwrap()[0];
    assert_eq!(
        (edited.edit_count, edited.first_seen, edited.last_seen),
        (8, 10, 30)
    );

    let mut changed = published.clone();
    changed.tags = serde_json::to_string(&["rust", "new"]).unwrap();
    changed.draft = true;
    changed.sticky = false;
    crate::posts::upsert(&pool, &changed).await.unwrap();
    assert!(
        crate::posts::list_public(&pool, 10, 0)
            .await
            .unwrap()
            .is_empty()
    );
    let native_tags: Vec<String> = sqlx::query_scalar("SELECT tags FROM posts WHERE slug='public'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(native_tags, ["rust", "new"]);
    assert!(
        sqlx::query("UPDATE posts SET bit_index=17 WHERE slug='public'")
            .execute(&pool)
            .await
            .unwrap_err()
            .as_database_error()
            .unwrap()
            .is_unique_violation()
    );
    test_support::cleanup(pool).await;
}

#[tokio::test]
async fn upgrade_preserves_media_invitation_and_job_values() {
    let pool = legacy_pool().await;
    sqlx::raw_sql(
        "INSERT INTO media(filename,content_type,size,sha256,uploaded_at,is_private)
         VALUES('private.png','image/png',123,'hash',1,1),('public.png','image/png',456,'hash',1,0);
         INSERT INTO invitations(token_hash,created_at,expires_at,max_uses,use_count)
         VALUES('legacy-invite',1,4102444800,9,3);
         INSERT INTO baitai_jobs(id,media_filename,backend,kind,quality,progress,attempts,status,created_at)
         VALUES(1,'private.png','local','avif',82,37,2,'processing',1);",
    )
    .execute(&pool)
    .await
    .unwrap();
    upgrade(&pool).await;

    let mut media = crate::media::find(&pool, "private.png")
        .await
        .unwrap()
        .unwrap();
    assert!(media.is_private);
    assert_eq!((media.size, media.uploaded_at), (123, 1));
    assert!(
        !crate::media::find(&pool, "public.png")
            .await
            .unwrap()
            .unwrap()
            .is_private
    );
    media.size = i64::from(i32::MAX) + 100;
    crate::media::upsert(&pool, &media).await.unwrap();
    assert_eq!(
        crate::media::find(&pool, "private.png")
            .await
            .unwrap()
            .unwrap()
            .size,
        media.size
    );
    crate::media::set_visibility(&pool, "private.png", false)
        .await
        .unwrap();
    assert!(
        !crate::media::find(&pool, "private.png")
            .await
            .unwrap()
            .unwrap()
            .is_private
    );
    crate::media::set_visibility(&pool, "public.png", true)
        .await
        .unwrap();
    assert!(
        crate::media::find(&pool, "public.png")
            .await
            .unwrap()
            .unwrap()
            .is_private
    );

    let invitation = crate::invitations::find_by_token_hash(&pool, "legacy-invite")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((invitation.max_uses, invitation.use_count), (9, 3));
    assert_eq!(
        (invitation.created_at, invitation.expires_at),
        (1, 4102444800)
    );
    let claimed = crate::invitations::claim(&pool, "legacy-invite")
        .await
        .unwrap()
        .unwrap();
    assert_eq!((claimed.max_uses, claimed.use_count), (9, 4));
    let job = crate::baitai_jobs::get(&pool, 1).await.unwrap().unwrap();
    assert_eq!((job.quality, job.progress, job.attempts), (82, 37, 2));
    assert_eq!(job.created_at, 1);
    crate::baitai_jobs::set_progress(&pool, 1, 66)
        .await
        .unwrap();
    assert_eq!(
        crate::baitai_jobs::get(&pool, 1)
            .await
            .unwrap()
            .unwrap()
            .progress,
        66
    );
    test_support::cleanup(pool).await;
}

#[tokio::test]
async fn upgrade_preserves_page_remix_references_and_widens_sequences() {
    let pool = legacy_pool().await;
    sqlx::raw_sql(
        "INSERT INTO pages(id,slug,title,created_at,updated_at) VALUES(41,'legacy','Legacy',1,1);
         INSERT INTO media_remixes(id,filename,label,created_at,updated_at) VALUES(51,'cover.png','Legacy cover',1,1);
         INSERT INTO spaces(slug,name,cover_remix_id) VALUES('legacy','Legacy',51);",
    )
    .execute(&pool)
    .await
    .unwrap();
    upgrade(&pool).await;
    assert_eq!(
        crate::pages::get_by_slug(&pool, "legacy")
            .await
            .unwrap()
            .unwrap()
            .id,
        41
    );
    assert_eq!(
        crate::media_remixes::get(&pool, 51)
            .await
            .unwrap()
            .unwrap()
            .label,
        "Legacy cover"
    );
    assert_eq!(
        crate::spaces::get(&pool, "legacy")
            .await
            .unwrap()
            .unwrap()
            .cover_remix_id,
        Some(51)
    );
    assert_eq!(
        crate::media_remixes::spaces_using_remix(&pool, 51)
            .await
            .unwrap(),
        ["legacy"]
    );

    // Advancing the real sequences proves SERIAL's old i32 ceiling is gone.
    sqlx::query("SELECT setval(pg_get_serial_sequence('pages','id'),2147483647), setval(pg_get_serial_sequence('media_remixes','id'),2147483647)")
        .execute(&pool).await.unwrap();
    let page_id = crate::pages::create(
        &pool, "large", "Large", "block", "[]", "default", true, 0, None,
    )
    .await
    .unwrap();
    let remix_id = crate::media_remixes::create(&pool, "cover.png", "Large", "{}")
        .await
        .unwrap();
    assert_eq!(page_id, i64::from(i32::MAX) + 1);
    assert_eq!(remix_id, i64::from(i32::MAX) + 1);
    assert_eq!(
        crate::pages::get_by_slug(&pool, "large")
            .await
            .unwrap()
            .unwrap()
            .id,
        page_id
    );
    let mut space = crate::spaces::get(&pool, "legacy").await.unwrap().unwrap();
    space.cover_remix_id = Some(remix_id);
    // The existing space API takes the full row and keeps the reference typed.
    crate::spaces::update(&pool, "legacy", &space)
        .await
        .unwrap();
    assert_eq!(
        crate::spaces::get(&pool, "legacy")
            .await
            .unwrap()
            .unwrap()
            .cover_remix_id,
        Some(remix_id)
    );
    assert!(
        sqlx::query(
            "INSERT INTO pages(slug,title,created_at,updated_at) VALUES('legacy','Duplicate',1,1)"
        )
        .execute(&pool)
        .await
        .unwrap_err()
        .as_database_error()
        .unwrap()
        .is_unique_violation()
    );
    test_support::cleanup(pool).await;
}

#[tokio::test]
async fn a_nul_character_is_told_apart_from_other_failures() {
    let pool = test_support::pool().await;
    let failure = async |sql: &'static str, value: &str| {
        let result = sqlx::query(sql).bind(value).execute(&pool).await;
        anyhow::Error::from(result.expect_err(sql)).context("save a post")
    };
    for (sql, value) in [
        ("SELECT CAST($1 AS TEXT)", "one\0two"),
        (
            "SELECT CAST(CAST($1 AS TEXT) AS JSONB)",
            r#"{"title": "one\u0000two"}"#,
        ),
    ] {
        let error = failure(sql, value).await;
        assert!(crate::is_unstorable_text(&error), "{sql}: {error:#}");
    }
    let other = failure("SELECT CAST(CAST($1 AS TEXT) AS JSONB)", "{").await;
    assert!(!crate::is_unstorable_text(&other), "{other:#}");
    test_support::cleanup(pool).await;
}
