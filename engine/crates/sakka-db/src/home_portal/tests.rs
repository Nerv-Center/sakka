use super::*;
use crate::test_support::{cleanup, pool, rule_writer, seed};
use sakka_content::home_portal::HomePortalDraft;
use sakka_content::page_document::{PageDocument, PageSectionProps};
use serde_json::json;

fn draft(css: &str) -> HomePortalDraft {
    HomePortalDraft {
        document: PageDocument {
            css: css.into(),
            ..Default::default()
        },
    }
}

async fn save(
    pool: &crate::Pool,
    draft: &HomePortalDraft,
    expected: i64,
) -> anyhow::Result<Option<crate::home_portal::StoredHomePortal>> {
    let mut writer = rule_writer(pool).await;
    let saved = writer.save_home_portal(draft, expected).await?;
    writer.commit().await?;
    Ok(saved)
}

async fn enqueue(
    pool: &crate::Pool,
    expected: i64,
    request: &str,
) -> anyhow::Result<Option<crate::publications::Operation>> {
    let mut writer = rule_writer(pool).await;
    let operation = writer
        .enqueue_home_portal_publication(expected, request)
        .await?;
    writer.commit().await?;
    Ok(operation)
}

#[tokio::test]
async fn saving_is_compare_and_swap_and_does_not_publish() {
    let pool = pool().await;
    assert!(get(&pool).await.unwrap().is_none());
    let r0 = crate::build_revision::read(&pool).await.unwrap();

    let first = save(&pool, &draft("& {color:red}"), 0)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.revision, 1);
    assert_eq!(first.published_revision, None);

    assert!(save(&pool, &draft(""), 0).await.unwrap().is_none());

    let second = save(&pool, &draft("& {color:blue}"), 1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(second.revision, 2);
    assert_eq!(second.published_revision, None);

    assert!(save(&pool, &draft(""), 1).await.unwrap().is_none());

    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.revision, 2);
    assert_eq!(state.published_revision, None);
    assert_eq!(state.draft.document.css, "& {color:blue}");
    assert!(published(&pool).await.unwrap().is_none());
    assert_eq!(crate::build_revision::read(&pool).await.unwrap(), r0);
    cleanup(pool).await;
}

#[tokio::test]
async fn saving_refuses_an_invalid_draft() {
    let pool = pool().await;
    let mut invalid = draft("");
    invalid.document.theme = Some("vanilla-base".into());

    let error = save(&pool, &invalid, 0).await.unwrap_err();
    assert_eq!(
        error.to_string(),
        "The home Portal cannot set a theme or a space"
    );
    assert!(get(&pool).await.unwrap().is_none());
    cleanup(pool).await;
}

#[tokio::test]
async fn migration_converts_home_sections_once_and_deletes_the_key() {
    let pool = pool().await;
    crate::settings::set(
        &pool,
        crate::settings::HOME_SECTIONS,
        r#"[{"type":"text","title":"Hello","body":"<b>Hi</b>"},{"type":"spaces","count":6}]"#,
    )
    .await
    .unwrap();
    let r0 = crate::build_revision::read(&pool).await.unwrap();

    assert_eq!(
        migrate_home_sections(&pool).await.unwrap(),
        Some(vec!["Home section 2 (spaces): dropped count = 6".into()])
    );
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.revision, 1);
    assert_eq!(state.published_revision, Some(1));
    assert_eq!(state.draft.document.sections.len(), 2);
    assert_eq!(state.draft.document.sections[0].id, "section-1");
    match &state.draft.document.sections[0].props {
        PageSectionProps::Text { body, .. } => assert_eq!(body, "&lt;b&gt;Hi&lt;/b&gt;"),
        other => panic!("expected a text section, got {other:?}"),
    }
    let snapshot = published(&pool).await.unwrap().unwrap();
    assert_eq!(snapshot.revision, 1);
    assert_eq!(
        serde_json::to_value(&snapshot.draft).unwrap(),
        serde_json::to_value(&state.draft).unwrap()
    );
    assert!(
        crate::settings::get(&pool, crate::settings::HOME_SECTIONS)
            .await
            .unwrap()
            .is_none()
    );
    assert!(crate::build_revision::read(&pool).await.unwrap() > r0);

    crate::settings::set(
        &pool,
        crate::settings::HOME_SECTIONS,
        r#"[{"type":"text"}]"#,
    )
    .await
    .unwrap();
    assert!(migrate_home_sections(&pool).await.unwrap().is_none());
    let unchanged = get(&pool).await.unwrap().unwrap();
    assert_eq!(unchanged.revision, 1);
    assert_eq!(unchanged.draft.document.sections.len(), 2);
    assert_eq!(
        crate::settings::get(&pool, crate::settings::HOME_SECTIONS)
            .await
            .unwrap(),
        None
    );
    cleanup(pool).await;
}

#[tokio::test]
async fn migration_deletes_a_leftover_setting_once_the_home_is_published() {
    let pool = pool().await;
    let json = serde_json::to_string(&draft("& {color:red}")).unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO home_portal (id,draft_json,revision,published_json,published_revision) VALUES (1,$1,2,$1,1)",
    ))
    .bind(&json)
    .execute(&pool)
    .await
    .unwrap();
    crate::settings::set(
        &pool,
        crate::settings::HOME_SECTIONS,
        r#"[{"type":"text","title":"Leftover","body":"Legacy home"}]"#,
    )
    .await
    .unwrap();

    assert!(migrate_home_sections(&pool).await.unwrap().is_none());
    assert!(
        crate::settings::get(&pool, crate::settings::HOME_SECTIONS)
            .await
            .unwrap()
            .is_none()
    );
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.revision, 2);
    assert_eq!(state.published_revision, Some(1));
    cleanup(pool).await;
}

#[tokio::test]
async fn migration_keeps_the_setting_while_the_home_is_unpublished() {
    let pool = pool().await;
    let json = serde_json::to_string(&draft("& {color:blue}")).unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO home_portal (id,draft_json,revision,published_json,published_revision) VALUES (1,$1,1,NULL,NULL)",
    ))
    .bind(&json)
    .execute(&pool)
    .await
    .unwrap();
    let setting = r#"[{"type":"text","title":"Draft","body":"Legacy home"}]"#;
    crate::settings::set(&pool, crate::settings::HOME_SECTIONS, setting)
        .await
        .unwrap();

    assert!(migrate_home_sections(&pool).await.unwrap().is_none());
    assert_eq!(
        crate::settings::get(&pool, crate::settings::HOME_SECTIONS)
            .await
            .unwrap()
            .as_deref(),
        Some(setting)
    );
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.revision, 1);
    assert_eq!(state.published_revision, None);
    cleanup(pool).await;
}

#[tokio::test]
async fn migration_without_a_setting_uses_the_default_spaces_section() {
    let pool = pool().await;
    sqlx::query(crate::sq("DELETE FROM settings WHERE key=$1"))
        .bind(crate::settings::HOME_SECTIONS)
        .execute(&pool)
        .await
        .unwrap();

    assert_eq!(migrate_home_sections(&pool).await.unwrap(), Some(vec![]));
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.draft.document.sections.len(), 1);
    match &state.draft.document.sections[0].props {
        PageSectionProps::Spaces { count, .. } => assert!(count.is_none()),
        other => panic!("expected a spaces section, got {other:?}"),
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn migration_replaces_an_unparseable_setting_with_the_default() {
    let pool = pool().await;
    crate::settings::set(&pool, crate::settings::HOME_SECTIONS, "not json")
        .await
        .unwrap();

    assert_eq!(
        migrate_home_sections(&pool).await.unwrap(),
        Some(vec![
            "Home sections are not a JSON array; using the default spaces section".into()
        ])
    );
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.draft.document.sections.len(), 1);
    match &state.draft.document.sections[0].props {
        PageSectionProps::Spaces { count, .. } => assert!(count.is_none()),
        other => panic!("expected a spaces section, got {other:?}"),
    }
    cleanup(pool).await;
}

#[tokio::test]
async fn the_legacy_document_converts_the_setting_without_writing() {
    let pool = pool().await;
    let value = r#"[{"type":"text","title":"Hello","body":"Hi"}]"#;
    crate::settings::set(&pool, crate::settings::HOME_SECTIONS, value)
        .await
        .unwrap();
    let r0 = crate::build_revision::read(&pool).await.unwrap();
    let document = legacy_document(&pool).await.unwrap();
    assert_eq!(document.sections.len(), 1);
    assert_eq!(document.sections[0].id, "section-1");
    assert!(matches!(
        &document.sections[0].props,
        PageSectionProps::Text { body, .. } if body == "Hi"
    ));
    assert!(get(&pool).await.unwrap().is_none());
    assert_eq!(
        crate::settings::get(&pool, crate::settings::HOME_SECTIONS)
            .await
            .unwrap()
            .as_deref(),
        Some(value)
    );
    assert_eq!(crate::build_revision::read(&pool).await.unwrap(), r0);

    let default =
        serde_json::to_value(legacy_home_document(&[json!({"type": "spaces"})]).0).unwrap();
    crate::settings::delete(&pool, crate::settings::HOME_SECTIONS)
        .await
        .unwrap();
    let missing = legacy_document(&pool).await.unwrap();
    assert_eq!(serde_json::to_value(missing).unwrap(), default);
    crate::settings::set(&pool, crate::settings::HOME_SECTIONS, "not json")
        .await
        .unwrap();
    let unparseable = legacy_document(&pool).await.unwrap();
    assert_eq!(serde_json::to_value(unparseable).unwrap(), default);
    assert!(get(&pool).await.unwrap().is_none());
    cleanup(pool).await;
}

#[tokio::test]
async fn the_upgrade_keeps_post_publication_claims_and_their_trigger() {
    let pool = crate::test_support::pool_at_version(127).await;
    sqlx::query(crate::sq(
        "INSERT INTO spaces(slug,name) VALUES('news','News')",
    ))
    .execute(&pool)
    .await
    .unwrap();

    let mut tx = crate::begin_write(&pool).await.unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO post_document_heads(post_id,space,category,slug,draft_revision,created_at) VALUES('post-a','news','notes','hello',1,0)",
    ))
    .execute(&mut **tx)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO post_document_revisions(post_id,revision,space,category,slug,raw_post,source_hash,created_by,created_at) VALUES('post-a',1,'news','notes','hello','body','hash',0,0)",
    ))
    .execute(&mut **tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();

    sqlx::query(crate::sq(
        "INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES('op-a','request-a','post',7,1,'{}','queued',1,1)",
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "INSERT INTO post_publication_claims (operation_id,post_id,requested_by,space,category,slug,note) VALUES('op-a','post-a',3,'news','notes','hello','First issue')",
    ))
    .execute(&pool)
    .await
    .unwrap();

    crate::test_support::finish_migrations(&pool).await;
    let claims: Vec<(String, String, i64, String, String, String, Option<String>)> =
        sqlx::query_as(crate::sq(
            "SELECT operation_id,post_id,requested_by,space,category,slug,note FROM post_publication_claims",
        ))
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        claims,
        vec![(
            "op-a".into(),
            "post-a".into(),
            3,
            "news".into(),
            "notes".into(),
            "hello".into(),
            Some("First issue".into()),
        )]
    );

    let error = sqlx::query(crate::sq(
        "UPDATE publication_operations SET snapshot_json='{\"changed\":true}' WHERE id='op-a'",
    ))
    .execute(&pool)
    .await
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("Post publication inputs are immutable")
    );

    assert!(sqlx::query(crate::sq(
        "INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES('op-b','request-b','post',7,1,'{}','queued',2,2)",
    ))
    .execute(&pool)
    .await
    .is_err());

    sqlx::query(crate::sq(
        "INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES('op-c','request-c','home_portal',1,1,'{}','queued',3,3)",
    ))
    .execute(&pool)
    .await
    .unwrap();
    assert!(sqlx::query(crate::sq(
        "INSERT INTO publication_operations (id,request_id,resource_kind,resource_id,revision,snapshot_json,status,created_at,updated_at) VALUES('op-d','request-d','unknown_kind',1,1,'{}','queued',4,4)",
    ))
    .execute(&pool)
    .await
    .is_err());

    #[cfg(feature = "sqlite")]
    const PENDING_INDEX: &str =
        "SELECT COUNT(*) FROM sqlite_master WHERE type='index' AND name='publication_pending'";
    #[cfg(feature = "postgres")]
    const PENDING_INDEX: &str = "SELECT COUNT(*) FROM pg_indexes WHERE schemaname=current_schema() AND indexname='publication_pending'";
    let index_count: i64 = sqlx::query_scalar(crate::sq(PENDING_INDEX))
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(index_count, 1);

    sqlx::query(crate::sq(
        "DELETE FROM publication_operations WHERE id='op-a'",
    ))
    .execute(&pool)
    .await
    .unwrap();
    let claim_count: i64 =
        sqlx::query_scalar(crate::sq("SELECT COUNT(*) FROM post_publication_claims"))
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(claim_count, 0);
    cleanup(pool).await;
}

#[tokio::test]
async fn publication_captures_one_revision_and_promotes_it() {
    let pool = pool().await;
    migrate_home_sections(&pool).await.unwrap();
    save(&pool, &draft("& {color:blue}"), 1)
        .await
        .unwrap()
        .unwrap();
    let r0 = crate::build_revision::read(&pool).await.unwrap();

    let first = enqueue(&pool, 2, "request-a").await.unwrap().unwrap();
    assert_eq!(first.resource_kind, "home_portal");
    assert_eq!(first.resource_id, 1);
    assert_eq!(first.revision, 2);
    assert_eq!(first.status, "queued");
    let second = enqueue(&pool, 2, "request-a").await.unwrap().unwrap();
    assert_eq!(second.id, first.id);
    assert!(enqueue(&pool, 3, "request-a").await.unwrap().is_none());

    let latest = crate::publications::latest_home_portal(&pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(latest.id, first.id);
    let input = crate::publications::input(&pool, &latest).await.unwrap();
    let crate::publications::Input::HomePortal(snapshot) = input else {
        panic!("expected a home Portal input");
    };
    assert_eq!(snapshot.revision, 2);
    assert_eq!(snapshot.draft.document.css, "& {color:blue}");
    assert_eq!(crate::build_revision::read(&pool).await.unwrap(), r0);

    save(&pool, &draft("& {color:green}"), 2)
        .await
        .unwrap()
        .unwrap();
    crate::publications::start(&pool, &first.id, "generation-a")
        .await
        .unwrap();
    assert!(
        crate::publications::succeed(&pool, &first.id)
            .await
            .unwrap()
            .is_none()
    );
    let snapshot = published(&pool).await.unwrap().unwrap();
    assert_eq!(snapshot.revision, 2);
    assert_eq!(snapshot.draft.document.css, "& {color:blue}");
    let state = get(&pool).await.unwrap().unwrap();
    assert_eq!(state.revision, 3);
    assert_eq!(state.published_revision, Some(2));
    assert_eq!(state.draft.document.css, "& {color:green}");
    assert!(crate::build_revision::read(&pool).await.unwrap() > r0);

    let retry = enqueue(&pool, 3, "request-b").await.unwrap().unwrap();
    crate::publications::terminal(&pool, &retry.id, "failed", "Build failed.")
        .await
        .unwrap();
    assert_eq!(published(&pool).await.unwrap().unwrap().revision, 2);
    cleanup(pool).await;
}

#[tokio::test]
async fn publication_records_and_promotes_link_dependencies() {
    let pool = pool().await;
    seed(&pool).await;
    let key: String = sqlx::query_scalar(crate::sq(
        "SELECT key FROM content_references WHERE kind='space' AND slug='game' AND state=0",
    ))
    .fetch_one(&pool)
    .await
    .unwrap();
    let linked = HomePortalDraft {
        document: serde_json::from_value(json!({
            "version": 3,
            "sections": [{
                "id": "links",
                "name": "Links",
                "type": "buttons",
                "items": [{
                    "label": "Game",
                    "target": {"kind": "portal", "scope": {"kind": "space", "key": key}}
                }]
            }]
        }))
        .unwrap(),
    };
    save(&pool, &linked, 0).await.unwrap().unwrap();
    let operation = enqueue(&pool, 1, "links").await.unwrap().unwrap();
    let pending: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT source_owner,phase FROM content_dependencies WHERE source_kind='home_portal' AND source_id=1",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(pending, vec![(String::new(), "pending".into())]);
    crate::publications::start(&pool, &operation.id, "generation-links")
        .await
        .unwrap();
    crate::publications::succeed(&pool, &operation.id)
        .await
        .unwrap();
    let published_dependencies: Vec<(String, String)> = sqlx::query_as(crate::sq(
        "SELECT source_owner,phase FROM content_dependencies WHERE source_kind='home_portal' AND source_id=1",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        published_dependencies,
        vec![(String::new(), "published".into())]
    );

    let contextual = HomePortalDraft {
        document: serde_json::from_value(json!({
            "version": 3,
            "sections": [{
                "id": "links",
                "name": "Links",
                "type": "buttons",
                "items": [{
                    "label": "Context",
                    "target": {"kind": "portal", "scope": {"kind": "this_space"}}
                }]
            }]
        }))
        .unwrap(),
    };
    save(&pool, &contextual, 1).await.unwrap().unwrap();
    let error = enqueue(&pool, 2, "contextual").await.unwrap_err();
    assert_eq!(error.to_string(), "This link requires an owning space");
    assert_eq!(
        crate::publications::latest_home_portal(&pool)
            .await
            .unwrap()
            .unwrap()
            .id,
        operation.id
    );
    cleanup(pool).await;
}
