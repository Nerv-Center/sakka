use super::candidates::*;
use crate::test_support::{cleanup, pool, reject_write};
use sakka_content::content::{source_envelope::SourceEnvelope, table_sources::*};
// Creating a document checks snapshot expiry against the real clock, so issue
// snapshots from the same clock instead of a fixed date.
static NOW: std::sync::LazyLock<i64> = std::sync::LazyLock::new(sakka_content::dates::now_seconds);
async fn acting(pool: &crate::Pool, id: i64) -> crate::test_support::TestWriter {
    crate::test_support::writer(pool, id).await
}
const CONN: &str = "22222222-2222-4222-8222-222222222222";
const BIND: &str = "11111111-1111-4111-8111-111111111111";
async fn fixture() -> (crate::Pool, i64) {
    let p = pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News'),('other','Other')")
        .execute(&p)
        .await
        .unwrap();
    let a = crate::users::create(&p, "actor", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, a, "news", "space-admin")
        .await
        .unwrap();
    super::create(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        "Source",
        "https://example.com/data.csv",
        &TableMappingV1::Csv {
            delimiter: CsvDelimiter::Comma,
            header: false,
        },
    )
    .await
    .unwrap();
    (p, a)
}
fn request() -> SnapshotRequest {
    SnapshotRequest {
        target: SourceTarget::Draft {
            draft_session_id: uuid::Uuid::new_v4().to_string(),
        },
        binding_id: BIND.into(),
        expected_connection_revision: "1".into(),
        starting_snapshot: None,
    }
}
fn table() -> CanonicalTable {
    canonicalize_rows(&[vec!["001".into(), "value".into()]]).unwrap()
}
async fn fetch(p: &crate::Pool, a: i64, r: SnapshotRequest) -> SnapshotCandidate {
    let prep = prepare_snapshot(p, acting(p, a).await.grant(), "news", CONN, r, *NOW)
        .await
        .unwrap();
    issue_snapshot(p, acting(p, a).await.grant(), "news", prep, &table(), *NOW)
        .await
        .unwrap()
}
fn binding(c: &SnapshotCandidate) -> TableBindingV1 {
    TableBindingV1 {
        version: 1,
        id: c.binding_id.clone(),
        connection_id: c.connection_id.clone(),
        connection_revision: c.connection_revision.clone(),
        resolution: BindingResolution::Linked,
        snapshot: c.snapshot.clone(),
    }
}
fn create(c: &SnapshotCandidate) -> crate::post_documents::CreateDocumentRequest {
    let SourceTarget::Draft { draft_session_id } = c.target.clone() else {
        panic!()
    };
    let mut document =
        SourceEnvelope::parse("---\ntitle = \"Draft\"\ndate = \"2026-10-27\"\n---\nBody".into())
            .unwrap()
            .draft();
    document.table_sources = vec![binding(c)];
    crate::post_documents::CreateDocumentRequest {
        mode: crate::post_documents::SaveMode {
            kind: crate::post_documents::SaveKind::Explicit,
            edit_session: None,
            schedule_version: None,
        },
        space: "news".into(),
        category: "articles".into(),
        slug: Some("draft".into()),
        title_slug: None,
        draft_session_id,
        request_id: uuid::Uuid::new_v4().to_string(),
        document,
    }
}
#[tokio::test]
async fn candidates_fetch_claims_session_without_post_and_exact_preview_proof() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    assert_eq!(c.connection_revision, "1");
    validate_preview(
        &p,
        acting(&p, a).await.grant(),
        "news",
        &c.target,
        &[binding(&c)],
        *NOW,
    )
    .await
    .unwrap();
    let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(n, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_create_adopts_session_and_receipt_atomically() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    let r = create(&c);
    let actor = crate::test_support::writer(&p, a).await;
    let first = crate::post_documents::create_document(&p, actor.grant(), r.clone())
        .await
        .unwrap();
    assert_eq!(
        crate::post_documents::create_document(&p, actor.grant(), r)
            .await
            .unwrap(),
        first
    );
    let adopted: Option<String> =
        sqlx::query_scalar("SELECT adopted_post_id FROM authoring_sessions")
            .fetch_one(&p)
            .await
            .unwrap();
    assert_eq!(adopted, Some(first.post_id.clone()));
    assert!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "news",
            &c.target,
            &[binding(&c)],
            *NOW
        )
        .await
        .is_err()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_first_save_from_a_file_adopts_its_draft_session() {
    let (p, a) = fixture().await;
    let candidate = fetch(&p, a, request()).await;
    let mut request = create(&candidate);
    let raw = "---\ntitle = \"Draft\"\ndate = \"2026-10-27\"\n---\nBody";
    let location = crate::post_documents::PostLocation {
        space: "news".into(),
        category: "articles".into(),
        slug: "file".into(),
    };
    sqlx::query(crate::sq("INSERT INTO posts(space,category,slug,title,date,file_mtime,author_id) VALUES('news','articles','file','Draft','2026-10-27',0,$1)"))
        .bind(a).execute(&p).await.unwrap();
    request.document.body =
        format!("#table(columns: 2, ..csv(\"/sakka-data/{BIND}.csv\").flatten())");
    let target: (Option<String>, Option<String>) = sqlx::query_as(crate::sq(
        "SELECT post_id,draft_session_id FROM table_source_candidates WHERE id=$1",
    ))
    .bind(&candidate.snapshot.id)
    .fetch_one(&p)
    .await
    .unwrap();
    assert_eq!(target, (None, Some(request.draft_session_id.clone())));
    let actor = acting(&p, a).await;
    let result = crate::post_documents::create_from_file(
        &p,
        actor.grant(),
        crate::post_documents::CreateFromFileRequest {
            draft_session_id: request.draft_session_id.clone(),
            location,
            file_raw: raw.into(),
            expected_source_hash: crate::post_documents::source_hash(raw),
            request_id: request.request_id,
            mode: request.mode,
            document: request.document.clone(),
        },
    )
    .await;
    assert!(
        result.is_ok(),
        "first save should adopt its draft session: {result:?}"
    );
    let saved = result.unwrap();
    assert_eq!(saved.document.body, request.document.body);
    assert_eq!(saved.document.table_sources, vec![binding(&candidate)]);
    let adopted: Option<String> = sqlx::query_scalar(crate::sq("SELECT adopted_post_id FROM authoring_sessions WHERE owner_id=$1 AND space_slug='news' AND draft_session_id=$2"))
        .bind(a).bind(&request.draft_session_id).fetch_one(&p).await.unwrap();
    assert_eq!(adopted, Some(saved.post_id));
    cleanup(p).await;
}

#[tokio::test]
async fn candidates_issue_rechecks_config_and_access_after_fetch() {
    for mode in 0..4 {
        let (p, a) = fixture().await;
        let actor = acting(&p, a).await;
        let prep = prepare_snapshot(&p, actor.grant(), "news", CONN, request(), *NOW)
            .await
            .unwrap();
        match mode {
            0 => {
                crate::permissions::delete(&p, a, "news").await.unwrap();
            }
            1 => {
                super::disable(&p, actor.grant(), "news", CONN, 1)
                    .await
                    .unwrap();
            }
            3 => {
                sqlx::query(crate::sq("DELETE FROM users WHERE id=$1"))
                    .bind(a)
                    .execute(&p)
                    .await
                    .unwrap();
            }
            _ => {
                super::update(
                    &p,
                    actor.grant(),
                    "news",
                    CONN,
                    1,
                    "Changed",
                    "https://example.com/changed.csv",
                    &TableMappingV1::Csv {
                        delimiter: CsvDelimiter::Comma,
                        header: false,
                    },
                )
                .await
                .unwrap();
            }
        }
        let result = issue_snapshot(&p, actor.grant(), "news", prep, &table(), *NOW).await;
        if mode == 3 {
            assert!(matches!(result, Err(CandidateError::CredentialRevoked)));
        } else {
            assert!(result.is_err());
        }
        cleanup(p).await;
    }
}
#[tokio::test]
async fn candidates_issue_refuses_a_preparation_from_another_user() {
    let (p, a) = fixture().await;
    // A site administrator passes the target check on another user's post, so only
    // the comparison with the preparing user can refuse this.
    let admin = crate::users::create(&p, "site-admin", "test", crate::users::Role::Admin)
        .await
        .unwrap();
    crate::permissions::set(&p, admin, "news", "space-admin")
        .await
        .unwrap();
    let admin = acting(&p, admin).await;
    let owner = acting(&p, a).await;
    let c = fetch(&p, a, request()).await;
    let first = crate::post_documents::create_document(&p, owner.grant(), create(&c))
        .await
        .unwrap();
    let r = SnapshotRequest {
        target: SourceTarget::Post {
            post_id: first.post_id,
        },
        binding_id: BIND.into(),
        expected_connection_revision: "1".into(),
        starting_snapshot: Some(StartingSnapshot {
            id: c.snapshot.id.clone(),
            sha256: c.snapshot.sha256.clone(),
        }),
    };
    let theirs = prepare_snapshot(&p, owner.grant(), "news", CONN, r.clone(), *NOW)
        .await
        .unwrap();
    let own = prepare_snapshot(&p, admin.grant(), "news", CONN, r, *NOW)
        .await
        .unwrap();
    assert!(matches!(
        issue_snapshot(&p, admin.grant(), "news", theirs, &table(), *NOW).await,
        Err(CandidateError::Denied)
    ));
    assert!(
        issue_snapshot(&p, admin.grant(), "news", own, &table(), *NOW)
            .await
            .is_ok()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_complete_proof_rejects_every_relabel_and_expiry() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    for n in 0..7 {
        let mut b = binding(&c);
        match n {
            0 => b.id = uuid::Uuid::new_v4().to_string(),
            1 => b.connection_id = uuid::Uuid::new_v4().to_string(),
            2 => b.connection_revision = "2".into(),
            3 => b.snapshot.id = uuid::Uuid::new_v4().to_string(),
            4 => b.snapshot.fetched_at = "2026-10-27T12:00:01Z".into(),
            5 => b.snapshot.csv_utf8 = "changed\n".into(),
            _ => b.snapshot.sha256 = "0".repeat(64),
        }
        assert!(
            validate_preview(
                &p,
                acting(&p, a).await.grant(),
                "news",
                &c.target,
                &[b],
                *NOW
            )
            .await
            .is_err(),
            "dimension {n}"
        );
    }
    assert!(matches!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "news",
            &c.target,
            &[binding(&c)],
            *NOW + 86400
        )
        .await,
        Err(CandidateError::Expired)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_quota_is_atomic_and_expiration_prunes_staging() {
    let (p, a) = fixture().await;
    let r = request();
    for _ in 0..15 {
        fetch(&p, a, r.clone()).await;
    }
    let x = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        request(),
        *NOW,
    )
    .await
    .unwrap();
    let y = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        request(),
        *NOW,
    )
    .await
    .unwrap();
    let t = table();
    let actor = acting(&p, a).await;
    let (x, y) = tokio::join!(
        issue_snapshot(&p, actor.grant(), "news", x, &t, *NOW),
        issue_snapshot(&p, actor.grant(), "news", y, &t, *NOW)
    );
    assert_ne!(x.is_ok(), y.is_ok());
    let prep = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        r,
        *NOW + 86401,
    )
    .await
    .unwrap();
    issue_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        prep,
        &t,
        *NOW + 86401,
    )
    .await
    .unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM table_source_candidates")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(count, 1);
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_failed_create_rolls_back_adoption() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    reject_write(&p, "post_document_revisions", "INSERT").await;
    let actor = crate::test_support::writer(&p, a).await;
    assert!(
        crate::post_documents::create_document(&p, actor.grant(), create(&c))
            .await
            .is_err()
    );
    let adopted: Option<String> =
        sqlx::query_scalar("SELECT adopted_post_id FROM authoring_sessions")
            .fetch_one(&p)
            .await
            .unwrap();
    assert!(adopted.is_none());
    validate_preview(
        &p,
        acting(&p, a).await.grant(),
        "news",
        &c.target,
        &[binding(&c)],
        *NOW,
    )
    .await
    .unwrap();
    cleanup(p).await;
}

#[tokio::test]
async fn candidates_actor_space_target_scope_and_preview_claim_are_enforced() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    let other = crate::users::create(&p, "other", "test", crate::users::Role::User)
        .await
        .unwrap();
    crate::permissions::set(&p, other, "news", "author")
        .await
        .unwrap();
    assert!(matches!(
        validate_preview(
            &p,
            acting(&p, other).await.grant(),
            "news",
            &c.target,
            &[binding(&c)],
            *NOW
        )
        .await,
        Err(CandidateError::Denied)
    ));
    crate::permissions::set(&p, a, "other", "author")
        .await
        .unwrap();
    assert!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "other",
            &c.target,
            &[binding(&c)],
            *NOW
        )
        .await
        .is_err()
    );
    let changed = SourceTarget::Draft {
        draft_session_id: uuid::Uuid::new_v4().to_string(),
    };
    assert!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "news",
            &changed,
            &[binding(&c)],
            *NOW
        )
        .await
        .is_err()
    );
    let fresh = request().target;
    validate_preview(&p, acting(&p, a).await.grant(), "news", &fresh, &[], *NOW)
        .await
        .unwrap();
    let heads: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
        .fetch_one(&p)
        .await
        .unwrap();
    assert_eq!(heads, 0);
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_current_config_required_until_saved_then_history_survives_disable() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    let actor = crate::test_support::writer(&p, a).await;
    let first = crate::post_documents::create_document(&p, actor.grant(), create(&c))
        .await
        .unwrap();
    super::disable(&p, acting(&p, a).await.grant(), "news", CONN, 1)
        .await
        .unwrap();
    let mut d = first.document.clone();
    d.body = "After disable".into();
    let second =
        crate::post_documents::save_document(&p, actor.grant(), &first.post_id, "1", d, None)
            .await
            .unwrap();
    assert_eq!(second.document.table_sources, first.document.table_sources);
    sqlx::query(crate::sq(
        "DELETE FROM table_source_connections WHERE id=$1",
    ))
    .bind(CONN)
    .execute(&p)
    .await
    .unwrap();
    let mut d = second.document;
    d.body = "After deletion".into();
    crate::post_documents::save_document(&p, actor.grant(), &first.post_id, "2", d, None)
        .await
        .unwrap();
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_post_starting_snapshot_matches_saved_binding_and_prepared_is_opaque() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    let actor = crate::test_support::writer(&p, a).await;
    let first = crate::post_documents::create_document(&p, actor.grant(), create(&c))
        .await
        .unwrap();
    let r = SnapshotRequest {
        target: SourceTarget::Post {
            post_id: first.post_id.clone(),
        },
        binding_id: BIND.into(),
        expected_connection_revision: "1".into(),
        starting_snapshot: Some(StartingSnapshot {
            id: c.snapshot.id.clone(),
            sha256: c.snapshot.sha256.clone(),
        }),
    };
    let prep = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        r.clone(),
        *NOW,
    )
    .await
    .unwrap();
    assert_eq!(prep.config().revision, 1);
    assert_eq!(prep.request(), &r);
    let next = issue_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        prep,
        &canonicalize_rows(&[vec!["Next".into()]]).unwrap(),
        *NOW,
    )
    .await
    .unwrap();
    let mut d = first.document.clone();
    d.table_sources = vec![binding(&next)];
    let second =
        crate::post_documents::save_document(&p, actor.grant(), &first.post_id, "1", d, None)
            .await
            .unwrap();
    assert_eq!(second.document.table_sources[0].snapshot, next.snapshot);
    assert!(matches!(
        prepare_snapshot(
            &p,
            acting(&p, a).await.grant(),
            "news",
            CONN,
            r.clone(),
            *NOW
        )
        .await,
        Err(CandidateError::Conflict)
    ));
    let mut null = r;
    null.starting_snapshot = None;
    assert!(matches!(
        prepare_snapshot(&p, acting(&p, a).await.grant(), "news", CONN, null, *NOW).await,
        Err(CandidateError::Conflict)
    ));
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_revised_disabled_or_revoked_proof_cannot_enter_first_save() {
    for mode in 0..3 {
        let (p, a) = fixture().await;
        let c = fetch(&p, a, request()).await;
        match mode {
            0 => {
                super::disable(&p, acting(&p, a).await.grant(), "news", CONN, 1)
                    .await
                    .unwrap();
            }
            1 => {
                super::update(
                    &p,
                    acting(&p, a).await.grant(),
                    "news",
                    CONN,
                    1,
                    "New",
                    "https://example.com/new.csv",
                    &TableMappingV1::Csv {
                        delimiter: CsvDelimiter::Comma,
                        header: false,
                    },
                )
                .await
                .unwrap();
            }
            _ => crate::permissions::delete(&p, a, "news").await.unwrap(),
        };
        let actor = crate::test_support::writer(&p, a).await;
        assert!(
            crate::post_documents::create_document(&p, actor.grant(), create(&c))
                .await
                .is_err()
        );
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM post_document_heads")
            .fetch_one(&p)
            .await
            .unwrap();
        assert_eq!(count, 0);
        cleanup(p).await;
    }
}

#[tokio::test]
async fn candidates_cross_post_copy_and_changed_retained_bytes_are_denied() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    let actor = crate::test_support::writer(&p, a).await;
    let first = crate::post_documents::create_document(&p, actor.grant(), create(&c))
        .await
        .unwrap();
    let mut r = create(&c);
    r.slug = Some("another".into());
    r.request_id = uuid::Uuid::new_v4().to_string();
    r.draft_session_id = uuid::Uuid::new_v4().to_string();
    r.document.table_sources.clear();
    let other = crate::post_documents::create_document(&p, actor.grant(), r)
        .await
        .unwrap();
    assert!(matches!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "news",
            &SourceTarget::Post {
                post_id: other.post_id
            },
            &first.document.table_sources,
            *NOW
        )
        .await,
        Err(CandidateError::Denied)
    ));
    let mut changed = first.document.table_sources;
    changed[0].snapshot.csv_utf8 = "Different\n".into();
    assert!(
        validate_preview(
            &p,
            acting(&p, a).await.grant(),
            "news",
            &SourceTarget::Post {
                post_id: first.post_id
            },
            &changed,
            *NOW
        )
        .await
        .is_err()
    );
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_canonical_ids_revisions_and_schema_target_constraints() {
    let (p, a) = fixture().await;
    for value in ["0", "01", "-1", "9223372036854775808"] {
        let mut r = request();
        r.expected_connection_revision = value.into();
        assert!(matches!(
            prepare_snapshot(&p, acting(&p, a).await.grant(), "news", CONN, r, *NOW).await,
            Err(CandidateError::Invalid(_))
        ));
    }
    let mut r = request();
    r.binding_id = "11111111111141118111111111111111".into();
    assert!(matches!(
        prepare_snapshot(&p, acting(&p, a).await.grant(), "news", CONN, r, *NOW).await,
        Err(CandidateError::Invalid(_))
    ));
    let c = fetch(&p, a, request()).await;
    assert!(
        sqlx::query("UPDATE table_source_candidates SET draft_session_id=NULL")
            .execute(&p)
            .await
            .is_err()
    );
    assert!(
        sqlx::query("UPDATE table_source_candidates SET space_slug='other'")
            .execute(&p)
            .await
            .is_err()
    );
    let original: Option<String> =
        sqlx::query_scalar("SELECT draft_session_id FROM table_source_candidates")
            .fetch_one(&p)
            .await
            .unwrap();
    let SourceTarget::Draft { draft_session_id } = c.target else {
        panic!()
    };
    assert_eq!(original, Some(draft_session_id));
    cleanup(p).await;
}
#[tokio::test]
async fn candidates_quota_counts_utf8_bytes_and_protected_preparation_scope() {
    let (p, a) = fixture().await;
    let rows = vec![vec![format!("{}a", "é".repeat(8191))]; 64];
    let t = canonicalize_rows(&rows).unwrap();
    assert_eq!(t.csv_utf8.len(), 1024 * 1024);
    let prep = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        request(),
        *NOW,
    )
    .await
    .unwrap();
    let c = issue_snapshot(&p, acting(&p, a).await.grant(), "news", prep, &t, *NOW)
        .await
        .unwrap();
    assert_eq!(c.snapshot.csv_utf8.len(), 1024 * 1024);
    let prep = prepare_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        CONN,
        request(),
        *NOW,
    )
    .await
    .unwrap();
    assert!(matches!(
        issue_snapshot(
            &p,
            acting(&p, a).await.grant(),
            "other",
            prep,
            &table(),
            *NOW
        )
        .await,
        Err(CandidateError::Denied)
    ));
    cleanup(p).await;
}

#[tokio::test]
async fn candidates_expired_create_fails_but_receipt_replay_keeps_captured_response() {
    let (p, a) = fixture().await;
    let c = fetch(&p, a, request()).await;
    sqlx::query("UPDATE table_source_candidates SET expires_at=0")
        .execute(&p)
        .await
        .unwrap();
    let actor = crate::test_support::writer(&p, a).await;
    assert!(matches!(
        crate::post_documents::create_document(&p, actor.grant(), create(&c)).await,
        Err(crate::post_documents::DocumentError::Expired)
    ));
    let c = fetch(&p, a, request()).await;
    let r = create(&c);
    let first = crate::post_documents::create_document(&p, actor.grant(), r.clone())
        .await
        .unwrap();
    let mut d = first.document.clone();
    d.body = "Later edit".into();
    crate::post_documents::save_document(&p, actor.grant(), &first.post_id, "1", d, None)
        .await
        .unwrap();
    sqlx::query("UPDATE table_source_candidates SET expires_at=0")
        .execute(&p)
        .await
        .unwrap();
    super::disable(&p, acting(&p, a).await.grant(), "news", CONN, 1)
        .await
        .unwrap();
    assert_eq!(
        crate::post_documents::create_document(&p, actor.grant(), r)
            .await
            .unwrap(),
        first
    );
    assert_eq!(
        crate::post_documents::get_document(&p, &actor.reader(), &first.post_id)
            .await
            .unwrap()
            .draft_revision,
        "2"
    );
    cleanup(p).await;
}

#[tokio::test]
async fn candidates_retained_bindings_load_each_immutable_revision_once() {
    let (p, a) = fixture().await;
    let r = request();
    let first = fetch(&p, a, r.clone()).await;
    let mut second_request = r;
    second_request.binding_id = uuid::Uuid::new_v4().to_string();
    let second = fetch(&p, a, second_request).await;
    let actor = crate::test_support::writer(&p, a).await;
    let mut create_request = create(&first);
    create_request.document.table_sources.push(binding(&second));
    let saved = crate::post_documents::create_document(&p, actor.grant(), create_request)
        .await
        .unwrap();
    let target = SourceTarget::Post {
        post_id: saved.post_id.clone(),
    };
    assert_eq!(
        super::candidates::retained_source_read_count(
            &p,
            a,
            "news",
            &target,
            &saved.document.table_sources,
            *NOW
        )
        .await
        .unwrap(),
        1
    );
    // A newer snapshot may live in a different immutable revision. Cache keys
    // must retain the revision as well as the article identity.
    let refresh = SnapshotRequest {
        target: target.clone(),
        binding_id: second.binding_id.clone(),
        expected_connection_revision: "1".into(),
        starting_snapshot: Some(StartingSnapshot {
            id: second.snapshot.id.clone(),
            sha256: second.snapshot.sha256.clone(),
        }),
    };
    let prep = prepare_snapshot(&p, acting(&p, a).await.grant(), "news", CONN, refresh, *NOW)
        .await
        .unwrap();
    let newer = issue_snapshot(
        &p,
        acting(&p, a).await.grant(),
        "news",
        prep,
        &canonicalize_rows(&[vec!["New snapshot".into()]]).unwrap(),
        *NOW,
    )
    .await
    .unwrap();
    let mut d = saved.document;
    d.table_sources[1] = binding(&newer);
    let updated =
        crate::post_documents::save_document(&p, actor.grant(), &saved.post_id, "1", d, None)
            .await
            .unwrap();
    assert_eq!(
        super::candidates::retained_source_read_count(
            &p,
            a,
            "news",
            &target,
            &updated.document.table_sources,
            *NOW
        )
        .await
        .unwrap(),
        2
    );
    // A later call performs its own scoped validation; there is no global cache.
    assert_eq!(
        super::candidates::retained_source_read_count(
            &p,
            a,
            "news",
            &target,
            &updated.document.table_sources[..1],
            *NOW
        )
        .await
        .unwrap(),
        1
    );
    let mut relabelled = updated.document.table_sources;
    relabelled[1].snapshot = relabelled[0].snapshot.clone();
    assert!(
        super::candidates::retained_source_read_count(&p, a, "news", &target, &relabelled, *NOW)
            .await
            .is_err()
    );
    cleanup(p).await;
}

#[tokio::test]
async fn non_blog_space_answers_denied_from_candidates() {
    let (p, a) = fixture().await;
    sqlx::query("UPDATE spaces SET space_type='wiki' WHERE slug='news'")
        .execute(&p)
        .await
        .unwrap();
    let target = SourceTarget::Draft {
        draft_session_id: uuid::Uuid::new_v4().to_string(),
    };
    assert!(matches!(
        validate_preview(&p, acting(&p, a).await.grant(), "news", &target, &[], *NOW).await,
        Err(CandidateError::Denied)
    ));
    cleanup(p).await;
}
