use super::*;
mod address_tests;
mod file_edit_tests;
mod first_save_tests;
use crate::test_support::{cleanup, pool, reject_write};
use sakka_content::content::source_envelope::SourceEnvelope;
const RAW: &str = "---\r\ntitle = \"Original\" # keep\r\ndate = \"2026-10-27\"\r\ncustom = 17\n[extra]\nvalue = \"untouched\"\r\n---\r\n\nHello\r\n";
async fn fixture() -> (crate::Pool, crate::test_support::TestWriter) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News'),('other','Other')")
        .execute(&p)
        .await
        .unwrap();
    let id = crate::users::create(&p, "owner", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, id, "news", "author")
        .await
        .unwrap();
    let actor = crate::test_support::writer(&p, id).await;
    (p, actor)
}
fn request() -> CreateDocumentRequest {
    CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
            schedule_version: None,
        },
        space: "news".into(),
        category: "articles".into(),
        slug: Some("original".into()),
        title_slug: None,
        request_id: uuid::Uuid::new_v4().to_string(),
        draft_session_id: uuid::Uuid::new_v4().to_string(),
        document: SourceEnvelope::parse(RAW.into()).unwrap().draft(),
    }
}
async fn count(p: &crate::Pool) -> i64 {
    sqlx::query_scalar("SELECT COUNT(*) FROM post_document_revisions")
        .fetch_one(p)
        .await
        .unwrap()
}
#[tokio::test]
async fn post_documents_noop_header_cas_and_private_indexes() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    assert_eq!(first.draft_revision, "1");
    assert_eq!(count(&p).await, 1);
    let same = save_document(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        first.document.clone(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(first, same);
    assert_eq!(count(&p).await, 1);
    let mut d = first.document.clone();
    d.body.push('B');
    let saved = save_document(&p, a.grant(), &first.post_id, "1", d, None)
        .await
        .unwrap();
    assert_eq!(saved.draft_revision, "2");
    assert_eq!(saved.document.frontmatter, first.document.frontmatter);
    assert!(matches!(
        save_document(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            first.document.clone(),
            None
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    let mut bad = saved.document.clone();
    bad.frontmatter.raw = bad.frontmatter.raw.replace("custom = 17", "custom = 99");
    assert!(matches!(
        save_document(&p, a.grant(), &first.post_id, "2", bad, None).await,
        Err(DocumentError::Conflict)
    ));
    let public: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts WHERE draft=FALSE")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(public, 0);
    assert_eq!(
        history(&p, &a.reader(), &first.post_id).await.unwrap()[0].raw_post,
        RAW
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_create_retry_returns_captured_revision_after_later_save() {
    let (p, a) = fixture().await;
    let r = request();
    let first = create_document(&p, a.grant(), r.clone()).await.unwrap();
    let mut d = first.document.clone();
    d.body = "Later".into();
    save_document(&p, a.grant(), &first.post_id, "1", d, None)
        .await
        .unwrap();
    assert_eq!(
        create_document(&p, a.grant(), r.clone()).await.unwrap(),
        first
    );
    let mut changed = r;
    changed.document.body = "Changed request".into();
    assert!(matches!(
        create_document(&p, a.grant(), changed).await,
        Err(DocumentError::Conflict)
    ));
    assert_eq!(count(&p).await, 2);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_snapshot_and_head_failures_roll_back() {
    for (table, event) in [
        ("post_document_revisions", "INSERT"),
        ("post_document_heads", "UPDATE"),
    ] {
        let (p, a) = fixture().await;
        let first = create_document(&p, a.grant(), request()).await.unwrap();
        reject_write(&p, table, event).await;
        let mut d = first.document.clone();
        d.body = "Rejected".into();
        assert!(
            save_document(&p, a.grant(), &first.post_id, "1", d, None)
                .await
                .is_err()
        );
        assert_eq!(
            get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
            first
        );
        assert_eq!(count(&p).await, 1);
        cleanup(p).await;
    }
}
#[tokio::test]
async fn post_documents_fresh_permission_owner_and_admin_policy() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let other = crate::users::create(&p, "other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "space-admin")
        .await
        .unwrap();
    assert!(matches!(
        get_document(&p, &DocumentReader::new(other), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    crate::permissions::delete(&p, a.user_id, "news")
        .await
        .unwrap();
    assert!(matches!(
        save_document(
            &p,
            a.grant(),
            &first.post_id,
            "1",
            first.document.clone(),
            None
        )
        .await,
        Err(DocumentError::Denied)
    ));
    let admin = crate::users::create(&p, "admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    let actor = crate::test_support::writer(&p, admin).await;
    assert!(matches!(
        get_document(&p, &actor.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    crate::permissions::set(&p, admin, "news", "author")
        .await
        .unwrap();
    assert!(
        get_document(&p, &actor.reader(), &first.post_id)
            .await
            .is_ok()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_first_save_keeps_null_owner_and_requires_a_reload() {
    let (p, a) = fixture().await;
    let loc = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    assert!(matches!(
        crate::test_support::post_from_file(&p, a.grant(), &loc, RAW).await,
        Err(DocumentError::Denied)
    ));
    let id = crate::users::create(&p, "admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, id, "news", "author")
        .await
        .unwrap();
    let admin = crate::test_support::writer(&p, id).await;
    let first = crate::test_support::post_from_file(&p, admin.grant(), &loc, RAW)
        .await
        .unwrap();
    let row: (Option<i64>, Option<i64>, Option<String>) = sqlx::query_as(
        "SELECT owner_id,legacy_baseline_revision,legacy_baseline_hash FROM post_document_heads",
    )
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(row.0, None);
    assert_eq!(row.1, None);
    assert_eq!(row.2, None);
    assert_eq!(first.published_revision.as_deref(), Some("1"));
    assert_eq!(first.live_version, Some(1));
    let mut d = first.document.clone();
    d.metadata.draft = true;
    d.body = "Private".into();
    save_document(&p, admin.grant(), &first.post_id, "1", d, None)
        .await
        .unwrap();
    assert!(matches!(
        crate::test_support::post_from_file(&p, admin.grant(), &loc, RAW).await,
        Err(DocumentError::Conflict)
    ));
    let h = history(&p, &admin.reader(), &first.post_id).await.unwrap();
    assert_eq!(h[0].raw_post, RAW);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_first_save_keeps_original_source_and_due_time() {
    let (p, a) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let raw = RAW.replace(
        "date = \"2026-10-27\"",
        "date = \"2026-10-27\"\npublish_at = \"2030-01-01T12:00:00Z\"",
    );
    let loc = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "future".into(),
    };
    let first = crate::test_support::post_from_file(&p, a.grant(), &loc, &raw)
        .await
        .unwrap();
    assert!(first.schedule.is_none());
    assert_eq!(
        first.status.scheduled_for.as_deref(),
        Some("2030-01-01T12:00:00Z")
    );
    let baseline: Option<i64> =
        sqlx::query_scalar("SELECT legacy_baseline_revision FROM post_document_heads")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(baseline, None);
    let mut d = first.document.clone();
    d.metadata.publish_at = None;
    d.body = "B".into();
    let next = save_document_once(
        &p,
        a.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
        d,
        SaveMode {
            kind: SaveKind::Automatic,
            edit_session: Some("later".into()),
            schedule_version: None,
        },
        None,
    )
    .await
    .unwrap();
    assert_eq!(next.schedule, first.schedule);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_two_cas_writers_only_one_commits() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let mut b = first.document.clone();
    b.body = "B".into();
    let mut c = first.document.clone();
    c.body = "C".into();
    let (x, y) = tokio::join!(
        save_document(&p, a.grant(), &first.post_id, "1", b, None),
        save_document(&p, a.grant(), &first.post_id, "1", c, None)
    );
    assert_ne!(x.is_ok(), y.is_ok());
    assert_eq!(count(&p).await, 2);
    cleanup(p).await;
}

fn binding(
    resolution: sakka_content::content::table_sources::BindingResolution,
) -> sakka_content::content::table_sources::TableBindingV1 {
    use sakka_content::content::table_sources::*;
    let table = canonicalize_rows(&[vec!["001".into(), "😀\nline".into()]]).unwrap();
    TableBindingV1 {
        version: 1,
        id: "11111111-1111-4111-8111-111111111111".into(),
        connection_id: "22222222-2222-4222-8222-222222222222".into(),
        connection_revision: "1".into(),
        resolution,
        snapshot: TableSnapshotV1 {
            id: "33333333-3333-4333-8333-333333333333".into(),
            csv_utf8: table.csv_utf8,
            sha256: table.sha256,
            fetched_at: "2026-10-27T12:00:00Z".into(),
        },
    }
}
#[tokio::test]
async fn post_documents_saved_body_metadata_unknown_toml_and_csv_are_one_revision() {
    use sakka_content::content::{
        source_envelope::compile_inputs, table_sources::BindingResolution,
    };
    let (p, a) = fixture().await;
    let mut r = request();
    r.document.table_sources = vec![binding(BindingResolution::Unresolved)];
    let first = create_document(&p, a.grant(), r).await.unwrap();
    let mut d = first.document.clone();
    d.metadata.title = "Edited".into();
    d.body = "Changed\r\nbody".into();
    let canonical =
        sakka_content::content::table_sources::canonicalize_rows(&[vec!["0007".into()]]).unwrap();
    d.table_sources[0].snapshot.id = uuid::Uuid::new_v4().to_string();
    d.table_sources[0].snapshot.csv_utf8 = canonical.csv_utf8.clone();
    d.table_sources[0].snapshot.sha256 = canonical.sha256;
    let second = save_document(&p, a.grant(), &first.post_id, "1", d.clone(), None)
        .await
        .unwrap();
    assert_eq!(second.document.body, d.body);
    assert_eq!(second.document.metadata.title, "Edited");
    let h = history(&p, &a.reader(), &first.post_id).await.unwrap();
    let old = SourceEnvelope::parse(h[0].raw_post.clone()).unwrap();
    let new = SourceEnvelope::parse(h[1].raw_post.clone()).unwrap();
    assert_eq!(old.draft().body, first.document.body);
    assert!(
        new.raw()
            .contains("custom = 17\n[extra]\nvalue = \"untouched\"\r\n")
    );
    assert!(new.raw().contains("# keep"));
    let input = compile_inputs(&new).unwrap();
    assert_eq!(input.body, d.body);
    assert_eq!(input.data[0].bytes, canonical.csv_utf8.as_bytes());
    assert_ne!(
        compile_inputs(&old).unwrap().data[0].bytes,
        input.data[0].bytes
    );
    let (restored, operation) = restore_revision(&p, a.grant(), &first.post_id, "2", "1")
        .await
        .unwrap();
    assert_eq!(restored.document, first.document);
    assert!(operation.is_none());
    assert_eq!(restored.draft_revision, "3");
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_forged_linked_snapshot_rejects_and_leaves_no_identity() {
    use sakka_content::content::table_sources::BindingResolution;
    let (p, a) = fixture().await;
    let mut r = request();
    r.document.table_sources = vec![binding(BindingResolution::Linked)];
    assert!(matches!(
        create_document(&p, a.grant(), r).await,
        Err(DocumentError::Denied)
    ));
    assert_eq!(count(&p).await, 0);
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_retained_binding_proof_is_article_and_exact_snapshot_scoped() {
    use sakka_content::content::table_sources::BindingResolution;
    let (p, a) = fixture().await;
    let mut d = request().document;
    d.table_sources = vec![binding(BindingResolution::Linked)];
    let envelope = super::create_envelope(&d).unwrap();
    let h = super::Head {
        post_id: uuid::Uuid::new_v4().to_string(),
        space: "news".into(),
        category: "articles".into(),
        slug: "trusted".into(),
        owner_id: Some(a.user_id),
        draft_revision: 1,
        revision_counter: 1,
        published_revision: None,
        legacy_baseline_revision: None,
        live_version: None,
        base_version: None,
        address_follows_title: false,
        draft_publish_hash: None,
        file_removed: false,
        deleted_at: None,
    };
    // Simulate the trusted candidate service admitting captured source and proof together.
    let mut tx = crate::begin_write(&p).await.unwrap();
    sqlx::query(crate::sq("INSERT INTO post_document_heads(post_id,space,category,slug,owner_id,draft_revision,revision_counter,created_at) VALUES($1,'news','articles','trusted',$2,1,1,0)")).bind(&h.post_id).bind(a.user_id).execute(&mut **tx).await.unwrap();
    super::insert_revision(
        &mut tx,
        &h,
        1,
        &envelope,
        &WriteActor::stored_requester(a.user_id),
        0,
    )
    .await
    .unwrap();
    crate::post_documents::slots::add_server_slot_in(
        &mut tx,
        &h.post_id,
        1,
        true,
        Some(a.user_id),
        0,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let first = get_document(&p, &a.reader(), &h.post_id).await.unwrap();
    let mut removed = first.document.clone();
    removed.table_sources.clear();
    let second = save_document(&p, a.grant(), &h.post_id, "1", removed, None)
        .await
        .unwrap();
    let mut restored = second.document;
    restored.table_sources = first.document.table_sources.clone();
    let third = save_document(&p, a.grant(), &h.post_id, "2", restored, None)
        .await
        .unwrap();
    assert_eq!(third.document.table_sources, first.document.table_sources);
    let mut changed = third.document.clone();
    changed.table_sources[0].snapshot.fetched_at = "2026-10-27T12:00:01Z".into();
    assert!(matches!(
        save_document(&p, a.grant(), &h.post_id, "3", changed, None).await,
        Err(DocumentError::Denied)
    ));
    assert_eq!(count(&p).await, 3);
    let mut copied = request();
    copied.slug = Some("copy".into());
    copied.document.table_sources = first.document.table_sources;
    assert!(matches!(
        create_document(&p, a.grant(), copied).await,
        Err(DocumentError::Denied)
    ));
    assert_eq!(count(&p).await, 3);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_owner_policy_survives_index_removal_and_first_save() {
    let (p, a) = fixture().await;
    sqlx::query(crate::sq("INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id) VALUES('news','articles','legacy','Legacy','2026-10-27',0,$1)")).bind(a.user_id).execute(&p).await.unwrap();
    let loc = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let first = crate::test_support::post_from_file(&p, a.grant(), &loc, RAW)
        .await
        .unwrap();
    sqlx::query("DELETE FROM posts").execute(&p).await.unwrap();
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        first
    );
    let other = crate::users::create(&p, "other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "editor")
        .await
        .unwrap();
    assert!(matches!(
        crate::test_support::post_from_file(
            &p,
            crate::test_support::writer(&p, other).await.grant(),
            &loc,
            RAW
        )
        .await,
        Err(DocumentError::Conflict)
    ));
    assert!(matches!(
        get_document(&p, &DocumentReader::new(other), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    let mut cross = request();
    cross.space = "other".into();
    assert!(matches!(
        create_document(&p, a.grant(), cross).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_move_tombstone_and_recreate_keep_distinct_identities() {
    let (p, a) = fixture().await;
    let r = request();
    let first = create_document(&p, a.grant(), r.clone()).await.unwrap();
    crate::test_support::move_record(
        &p,
        &first.post_id,
        &PostLocation {
            slug: "renamed".into(),
            ..first.location.clone()
        },
    )
    .await
    .unwrap();
    let moved = get_document(&p, &a.reader(), &first.post_id).await.unwrap();
    assert_eq!(first.post_id, moved.post_id);
    assert_eq!(moved.draft_revision, first.draft_revision);
    assert_eq!(
        history(&p, &a.reader(), &first.post_id).await.unwrap()[0].location,
        first.location
    );
    assert_eq!(create_document(&p, a.grant(), r).await.unwrap(), first);
    assert!(
        find_by_location(&p, &a.reader(), &first.location)
            .await
            .unwrap()
            .is_none()
    );
    tombstone_document(&p, a.grant(), &first.post_id, &moved.draft_revision)
        .await
        .unwrap();
    assert!(matches!(
        get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    let mut r = request();
    r.slug = Some("renamed".into());
    let recreated = create_document(&p, a.grant(), r).await.unwrap();
    assert_ne!(recreated.post_id, first.post_id);
    assert_eq!(count(&p).await, 2);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_schema_enforces_immutable_revisions_and_owned_pointers() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    assert!(
        sqlx::query("UPDATE post_document_revisions SET raw_post='overwritten'")
            .execute(&p)
            .await
            .is_err()
    );
    let mut r = request();
    r.slug = Some("second".into());
    let second = create_document(&p, a.grant(), r).await.unwrap();
    // A source hash from another article cannot satisfy a frozen baseline FK.
    let rawhash: String = sqlx::query_scalar(crate::sq(
        "SELECT source_hash FROM post_document_revisions WHERE post_id=$1",
    ))
    .bind(&second.post_id)
    .fetch_one(&p)
    .await
    .unwrap();
    let mut tx = p.begin().await.unwrap();
    sqlx::query(crate::sq("UPDATE post_document_heads SET legacy_baseline_revision=2,legacy_baseline_hash=$1 WHERE post_id=$2")).bind(rawhash).bind(&first.post_id).execute(&mut *tx).await.unwrap();
    assert!(tx.commit().await.is_err());
    assert_eq!(
        get_document(&p, &a.reader(), &first.post_id).await.unwrap(),
        first
    );
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_new_header_factory_and_invalid_legacy_are_explicit() {
    let (p, a) = fixture().await;
    let mut r = request();
    r.document.frontmatter.raw.clear();
    r.document.frontmatter.body_separator.clear();
    let created = create_document(&p, a.grant(), r).await.unwrap();
    assert_eq!(created.document.metadata.title, "Original");
    assert!(!created.document.frontmatter.raw.is_empty());
    let mut d = created.document.clone();
    d.frontmatter.raw.clear();
    assert!(matches!(
        save_document(&p, a.grant(), &created.post_id, "1", d, None).await,
        Err(DocumentError::Conflict)
    ));
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let loc = PostLocation {
        slug: "broken".into(),
        ..created.location
    };
    assert!(matches!(
        create_from_file(
            &p,
            a.grant(),
            CreateFromFileRequest {
                draft_session_id: uuid::Uuid::new_v4().to_string(),
                location: loc,
                file_raw: "---\ntitle = [\n---\nbody".into(),
                expected_source_hash: source_hash("---\ntitle = [\n---\nbody"),
                request_id: uuid::Uuid::new_v4().to_string(),
                mode: SaveMode::default(),
                document: created.document.clone()
            }
        )
        .await,
        Err(DocumentError::UnsupportedSource(_))
    ));
    assert_eq!(count(&p).await, 1);
    for rev in ["0", "01", "-1", "9223372036854775808"] {
        assert!(matches!(
            save_document(
                &p,
                a.grant(),
                &created.post_id,
                rev,
                created.document.clone(),
                None
            )
            .await,
            Err(DocumentError::Invalid(_))
        ));
    }
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_upgrade_does_not_depend_on_public_index_identity() {
    let p = crate::test_support::pool_at_version(104).await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&p)
        .await
        .unwrap();
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles','legacy','Legacy','2026-10-27',0)").execute(&p).await.unwrap();
    crate::test_support::finish_migrations(&p).await;
    let public: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM posts")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(public, 1);
    assert_eq!(count(&p).await, 0);
    cleanup(p).await;
}

#[tokio::test]
async fn post_documents_creation_receipt_failure_rolls_back_source_and_identity() {
    let (p, a) = fixture().await;
    reject_write(&p, "post_document_creation_receipts", "INSERT").await;
    assert!(create_document(&p, a.grant(), request()).await.is_err());
    assert_eq!(count(&p).await, 0);
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_null_owner_does_not_grant_adopter_ownership() {
    let (p, a) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    let loc = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "legacy".into(),
    };
    let first = crate::test_support::post_from_file(&p, a.grant(), &loc, RAW)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET role='user'")
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        get_document(&p, &a.reader(), &first.post_id).await,
        Err(DocumentError::Missing)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_counter_overflow_and_noop_at_limit() {
    let (p, a) = fixture().await;
    let first = create_document(&p, a.grant(), request()).await.unwrap();
    let mut tx = crate::begin_write(&p).await.unwrap();
    let h = super::maintenance_head(&mut tx, &first.post_id)
        .await
        .unwrap();
    let e = super::envelope_at(&mut tx, &first.post_id, 1)
        .await
        .unwrap();
    super::insert_revision(
        &mut tx,
        &h,
        i64::MAX,
        &e,
        &WriteActor::stored_requester(a.user_id),
        0,
    )
    .await
    .unwrap();
    sqlx::query(crate::sq(
        "UPDATE post_document_heads SET draft_revision=$1,revision_counter=$1 WHERE post_id=$2",
    ))
    .bind(i64::MAX)
    .bind(&first.post_id)
    .execute(&mut **tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let max = i64::MAX.to_string();
    let noop = save_document(
        &p,
        a.grant(),
        &first.post_id,
        &max,
        first.document.clone(),
        None,
    )
    .await
    .unwrap();
    assert_eq!(noop.draft_revision, max);
    let mut d = noop.document;
    d.body = "Overflow".into();
    assert!(matches!(
        save_document(&p, a.grant(), &first.post_id, &max, d, None).await,
        Err(DocumentError::Limit)
    ));
    assert_eq!(count(&p).await, 2);
    cleanup(p).await;
}
#[tokio::test]
async fn post_documents_first_save_captures_due_private_and_draft_files() {
    let (p, a) = fixture().await;
    sqlx::query("UPDATE users SET role='admin'")
        .execute(&p)
        .await
        .unwrap();
    for (index, added) in [
        (0, "publish_at = \"2026-10-27T12:00:00Z\"\n"),
        (1, "draft = true\n"),
        (2, "visibility = \"private\"\n"),
    ] {
        let raw = RAW.replacen("title =", &format!("{added}title ="), 1);
        let loc = PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: format!("legacy-{index}"),
        };
        let state = crate::test_support::post_from_file(&p, a.grant(), &loc, &raw)
            .await
            .unwrap();
        let baseline: Option<i64> = sqlx::query_scalar(crate::sq(
            "SELECT legacy_baseline_revision FROM post_document_heads WHERE post_id=$1",
        ))
        .bind(state.post_id)
        .fetch_one(&p)
        .await
        .unwrap();
        assert_eq!(baseline, None);
        assert_eq!(state.live_version, Some(1));
        assert_eq!(state.published_revision.as_deref(), Some("1"));
        assert!(state.schedule.is_none());
    }
    cleanup(p).await;
}

#[tokio::test]
async fn post_documents_history_loads_a_bounded_page() {
    let (p, a) = fixture().await;
    let mut state = create_document(&p, a.grant(), request()).await.unwrap();
    for n in 0..11 {
        let mut d = state.document;
        d.body = format!("Revision {n}");
        state = save_document(
            &p,
            a.grant(),
            &state.post_id,
            &state.draft_revision,
            d,
            None,
        )
        .await
        .unwrap();
        // Published versions retain enough source rows to exercise the page limit.
        let envelope = SourceEnvelope::from_draft(&state.document).unwrap();
        sqlx::query(crate::sq("INSERT INTO post_document_versions(post_id,version,revision,raw_post,source_hash,publish_hash,origin,draft,published_at,published_by) SELECT post_id,revision,revision,raw_post,source_hash,$3,'editor',FALSE,created_at,created_by FROM post_document_revisions WHERE post_id=$1 AND revision=$2"))
            .bind(&state.post_id)
            .bind(state.draft_revision.parse::<i64>().unwrap())
            .bind(storage::publish_hash(&envelope).unwrap())
            .execute(&p).await.unwrap();
    }
    assert_eq!(
        history(&p, &a.reader(), &state.post_id)
            .await
            .unwrap()
            .len(),
        10
    );
    let rest = history_page(&p, &a.reader(), &state.post_id, Some("10"), 10)
        .await
        .unwrap();
    assert_eq!(rest.len(), 2);
    assert_eq!(rest[0].revision, "11");
    assert_eq!(rest[1].revision, "12");
    assert!(matches!(
        history_page(&p, &a.reader(), &state.post_id, None, 11).await,
        Err(DocumentError::Invalid(_))
    ));
    cleanup(p).await;
}

mod identity_tests;
mod slot_tests;
mod storage_tests;
mod version_read_tests;
mod version_tests;

mod location_tests;
#[cfg(feature = "postgres")]
mod lock_order_tests;
mod media_use_tests;

mod retained_tests;

mod write_answers_tests;

mod upgrade_tests;
mod write_paths;

#[tokio::test]
async fn non_blog_space_answers_invalid_from_document_store() {
    let (p, a) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    let location = PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "original".into(),
    };
    assert!(matches!(
        find_by_location(&p, &a.reader(), &location).await,
        Err(DocumentError::Invalid(_))
    ));
    crate::permissions::set(&p, a.user_id, "news", "reader")
        .await
        .unwrap();
    assert!(matches!(
        find_by_location(&p, &a.reader(), &location).await,
        Err(DocumentError::Denied)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn global_token_write_gets_no_grant_answer() {
    let (p, _) = fixture().await;
    sqlx::query("UPDATE spaces SET visibility='public' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='other'")
        .execute(&p)
        .await
        .unwrap();
    assert!(matches!(
        create_document(&p, GrantActor::GlobalToken, request()).await,
        Err(DocumentError::Denied)
    ));
    let private = CreateDocumentRequest {
        space: "other".into(),
        ..request()
    };
    assert!(matches!(
        create_document(&p, GrantActor::GlobalToken, private).await,
        Err(DocumentError::Missing)
    ));
    assert_eq!(count(&p).await, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn first_save_at_a_used_address_reports_address_in_use() {
    let (p, a) = fixture().await;
    sqlx::query("INSERT INTO posts(space,category,slug,title,date,file_mtime) VALUES('news','articles','legacy','Legacy','2026-10-27',0)").execute(&p).await.unwrap();
    let legacy = CreateDocumentRequest {
        slug: Some("legacy".into()),
        ..request()
    };
    let result = create_document(&p, a.grant(), legacy).await;
    assert!(
        matches!(result, Err(DocumentError::AddressInUse)),
        "{result:?}"
    );
    create_document(&p, a.grant(), request()).await.unwrap();
    let result = create_document(&p, a.grant(), request()).await;
    assert!(
        matches!(result, Err(DocumentError::AddressInUse)),
        "{result:?}"
    );
    // A case variant is a different row but the same public route.
    let route = CreateDocumentRequest {
        slug: Some("ORIGINAL".into()),
        ..request()
    };
    let result = create_document(&p, a.grant(), route).await;
    assert!(
        matches!(result, Err(DocumentError::AddressInUse)),
        "{result:?}"
    );
    assert_eq!(count(&p).await, 1);
    cleanup(p).await;
}
