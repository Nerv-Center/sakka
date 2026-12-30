use super::*;
use sakka_content::content::{
    published_inputs::PublishedInputOverlay, source_envelope::SourceEnvelope,
};
use sakka_db::post_documents::{self, CreateDocumentRequest, PostDocumentState};
use std::collections::BTreeSet;

#[tokio::test]
async fn failed_post_export_commit_restores_files_and_receipt_state() {
    let tmp = tempfile::tempdir().unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, overlay) = captured(&pool, &actor, &first).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    let id = generation.id().to_owned();
    publications::start(&pool, &op.id, &id).await.unwrap();
    record(&pool, &id, &overlay).await;
    std::fs::write(generation.path().join("index.html"), "Accepted").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&output).unwrap();
    let mirror = tmp.path().join("content/news/articles/entry.typ");
    crate::mutation_store::test_support::fail_file_commits(&pool).await;
    assert!(
        reconcile(&pool, &next, tmp.path(), &mut Vec::new())
            .await
            .is_err()
    );
    assert!(!mirror.exists());
    assert!(
        !sakka_db::post_exports::get(&pool, &id)
            .await
            .unwrap()
            .unwrap()
            .finalized
    );
    sqlx::query("INSERT INTO fs_http_parent VALUES (999)")
        .execute(&pool)
        .await
        .unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(mirror).unwrap(),
        overlay.posts[0].envelope.raw()
    );
    assert!(
        sakka_db::post_exports::get(&pool, &id)
            .await
            .unwrap()
            .unwrap()
            .finalized
    );
}
pub(super) async fn fixture(
    project: &std::path::Path,
) -> (
    sakka_db::Pool,
    sakka_db::test_support::TestWriter,
    PostDocumentState,
) {
    std::fs::create_dir_all(project.join("content/news/articles")).unwrap();
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let actor = sakka_db::test_support::writer(
        &pool,
        sakka_db::users::create(&pool, "writer", "test", sakka_db::users::Role::User)
            .await
            .unwrap(),
    )
    .await;
    sakka_db::permissions::set(&pool, actor.user_id, "news", "author")
        .await
        .unwrap();
    let mut document = SourceEnvelope::parse(
        "---\ntitle='Captured A'\ndate='2026-10-27'\ndraft=true\n---\nBody A".into(),
    )
    .unwrap()
    .draft();
    use sakka_content::content::table_sources::*;
    let csv = canonicalize_rows(&[vec!["CAPTURED CSV A".into()]]).unwrap();
    let binding_id = uuid::Uuid::new_v4().to_string();
    document.body =
        format!("Body A\n#table(columns:1,..csv(\"/sakka-data/{binding_id}.csv\").flatten())");
    document.table_sources = vec![TableBindingV1 {
        version: 1,
        id: binding_id,
        connection_id: uuid::Uuid::new_v4().to_string(),
        connection_revision: "1".into(),
        resolution: BindingResolution::Unresolved,
        snapshot: TableSnapshotV1 {
            id: uuid::Uuid::new_v4().to_string(),
            csv_utf8: csv.csv_utf8,
            sha256: csv.sha256,
            fetched_at: "2026-10-27T00:00:00Z".into(),
        },
    }];
    let state = post_documents::create_document(
        &pool,
        actor.grant(),
        CreateDocumentRequest {
            mode: sakka_db::post_documents::SaveMode {
                kind: sakka_db::post_documents::SaveKind::Explicit,
                edit_session: None,
                schedule_version: None,
            },
            space: "news".into(),
            category: "articles".into(),
            slug: Some("entry".into()),
            title_slug: None,
            request_id: uuid::Uuid::new_v4().to_string(),
            draft_session_id: uuid::Uuid::new_v4().to_string(),
            document,
        },
    )
    .await
    .unwrap();
    (pool, actor, state)
}
pub(super) async fn captured(
    pool: &sakka_db::Pool,
    actor: &sakka_db::test_support::TestWriter,
    state: &PostDocumentState,
) -> (Operation, PublishedInputOverlay) {
    let op = publications::posts::enqueue_post(
        pool,
        actor.grant(),
        &state.post_id,
        &state.draft_revision,
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let publications::Input::Post(input) = publications::input(pool, &op).await.unwrap() else {
        panic!()
    };
    let overlay = publications::posts::list_published_inputs(pool, Some(&input))
        .await
        .unwrap();
    (op, overlay)
}
pub(super) async fn record(
    pool: &sakka_db::Pool,
    generation: &str,
    overlay: &PublishedInputOverlay,
) {
    let mut tx = pool.begin().await.unwrap();
    sakka_db::post_exports::record_in(
        &mut tx,
        generation,
        overlay,
        &overlay
            .posts
            .iter()
            .map(|i| i.post_id.clone())
            .collect::<BTreeSet<_>>(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}
#[tokio::test]
async fn activated_post_capture_recovers_without_reading_new_private_head() {
    let tmp = tempfile::tempdir().unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, overlay) = captured(&pool, &actor, &first).await;
    let mut draft = first.document.clone();
    draft.metadata.title = "SECRET B".into();
    draft.metadata.visibility = "private".into();
    draft.body = "SECRET BODY B".into();
    post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", draft, None)
        .await
        .unwrap();
    let mirror = tmp.path().join("content/news/articles/entry.typ");
    assert!(
        !mirror.exists(),
        "private saves must not write source files"
    );
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    record(&pool, generation.id(), &overlay).await;
    std::fs::write(generation.path().join("index.html"), "Captured A").unwrap();
    generation.publish().unwrap();
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&mirror).unwrap(),
        overlay.posts[0].envelope.raw()
    );
    let state = post_documents::get_document(&pool, &actor.reader(), &first.post_id)
        .await
        .unwrap();
    assert_eq!(state.document.metadata.title, "SECRET B");
    assert_eq!(state.published_revision.as_deref(), Some("1"));
    assert_eq!(
        publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap()
            .posts,
        overlay.posts
    );
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    sakka_db::test_support::cleanup(pool).await;
}
#[tokio::test]
async fn interrupted_post_before_activation_abandons_receipt_and_does_not_export() {
    let tmp = tempfile::tempdir().unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, overlay) = captured(&pool, &actor, &first).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    let id = generation.id().to_string();
    publications::start(&pool, &op.id, &id).await.unwrap();
    record(&pool, &id, &overlay).await;
    drop(generation);
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert!(
        sakka_db::post_exports::get(&pool, &id)
            .await
            .unwrap()
            .is_none()
    );
    assert!(!tmp.path().join("content/news/articles/entry.typ").exists());
    assert!(
        post_documents::get_document(&pool, &actor.reader(), &first.post_id)
            .await
            .unwrap()
            .published_revision
            .is_none()
    );
    sakka_db::test_support::cleanup(pool).await;
}
#[tokio::test]
async fn activated_post_external_mirror_change_is_preserved_and_promotion_finishes() {
    let tmp = tempfile::tempdir().unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, overlay) = captured(&pool, &actor, &first).await;
    let output = tmp.path().join("public");
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    record(&pool, generation.id(), &overlay).await;
    std::fs::write(generation.path().join("index.html"), "Captured A").unwrap();
    generation.publish().unwrap();
    let mirror = tmp.path().join("content/news/articles/entry.typ");
    std::fs::write(&mirror, "external user bytes").unwrap();
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(&mirror).unwrap(),
        "external user bytes"
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn managed_post_unrelated_build_renders_captured_source_metadata_and_csv_only() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Publication test'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (_, overlay) = captured(&pool, &actor, &first).await;
    let mut draft = first.document.clone();
    draft.metadata.title = "SECRET B".into();
    draft.metadata.visibility = "private".into();
    draft.body = "SECRET BODY B".into();
    let csv =
        sakka_content::content::table_sources::canonicalize_rows(&[vec!["SECRET CSV B".into()]])
            .unwrap();
    draft.table_sources[0].snapshot.csv_utf8 = csv.csv_utf8;
    draft.table_sources[0].snapshot.sha256 = csv.sha256;
    draft.table_sources[0].snapshot.id = uuid::Uuid::new_v4().to_string();
    post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", draft, None)
        .await
        .unwrap();
    let output = tmp.path().join("public");
    for _ in 0..2 {
        let generation = BuildGeneration::begin(&output).unwrap();
        build(
            tmp.path().to_owned(),
            generation,
            pool.clone(),
            None,
            &mut Vec::new(),
            Attempt::Final { requested: true },
        )
        .await
        .unwrap();
        let public = crate::publication::Snapshot::open(&output).unwrap();
        let page =
            std::fs::read_to_string(public.path().join("blogs/news/articles/entry/index.html"))
                .unwrap();
        assert!(
            page.contains("Captured A")
                && page.contains("Body A")
                && page.contains("CAPTURED CSV A")
        );
        for entry in walkdir::WalkDir::new(public.path()) {
            let entry = entry.unwrap();
            if !entry.file_type().is_file() {
                continue;
            }
            assert!(!matches!(
                entry.path().extension().and_then(|x| x.to_str()),
                Some("typ" | "csv")
            ));
            if matches!(
                entry.path().extension().and_then(|x| x.to_str()),
                Some("html" | "json" | "xml")
            ) {
                let text = std::fs::read_to_string(entry.path()).unwrap();
                for forbidden in [
                    "SECRET B",
                    "SECRET BODY B",
                    "SECRET CSV B",
                    "table_sources",
                    "connectionId",
                    "csvUtf8",
                ] {
                    assert!(
                        !text.contains(forbidden),
                        "{} leaked {forbidden}",
                        entry.path().display()
                    );
                }
            }
        }
        assert_eq!(
            std::fs::read_to_string(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
            overlay.posts[0].envelope.raw()
        );
    }
    assert_eq!(
        post_documents::get_document(&pool, &actor.reader(), &first.post_id)
            .await
            .unwrap()
            .document
            .metadata
            .title,
        "SECRET B"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn panic_after_post_activation_never_abandons_its_receipt() {
    let tmp = tempfile::tempdir().unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, overlay) = captured(&pool, &actor, &first).await;
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    let id = generation.id().to_owned();
    let probe = generation.activation_probe();
    let writer = generation.keep_writer();
    publications::start(&pool, &op.id, &id).await.unwrap();
    record(&pool, &id, &overlay).await;
    let failure = tokio::spawn(async move {
        std::fs::write(generation.path().join("index.html"), "A").unwrap();
        generation.publish().unwrap();
        panic!("simulated post-activation worker panic");
    })
    .await
    .unwrap_err();
    assert!(failure.is_panic());
    assert!(!abandon_failed_generation(&pool, &probe, &id).await.unwrap());
    assert!(
        sakka_db::post_exports::get(&pool, &id)
            .await
            .unwrap()
            .is_some()
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "building"
    );
    drop(writer);
    let next = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn private_post_or_space_keeps_source_mirror_out_of_public_output() {
    for private_space in [false, true] {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("sakka.toml"),
            "title='Privacy'\nbase_url='https://example.test'\n",
        )
        .unwrap();
        crate::commands::restore_default_theme(tmp.path()).unwrap();
        let (pool, actor, first) = fixture(tmp.path()).await;
        captured(&pool, &actor, &first).await;
        let output = tmp.path().join("public");
        build(
            tmp.path().to_owned(),
            BuildGeneration::begin(&output).unwrap(),
            pool.clone(),
            None,
            &mut Vec::new(),
            Attempt::Final { requested: true },
        )
        .await
        .unwrap();
        let mirror = tmp.path().join("content/news/articles/entry.typ");
        assert!(mirror.exists());
        if private_space {
            sqlx::query("UPDATE spaces SET visibility='private' WHERE slug='news'")
                .execute(&pool)
                .await
                .unwrap();
        } else {
            let mut draft = first.document.clone();
            draft.metadata.visibility = "private".into();
            draft.metadata.title = "PRIVATE TITLE".into();
            draft.body = "PRIVATE BODY".into();
            let second = post_documents::save_document(
                &pool,
                actor.grant(),
                &first.post_id,
                "1",
                draft,
                None,
            )
            .await
            .unwrap();
            captured(&pool, &actor, &second).await;
        }
        assert!(
            mirror.exists(),
            "Private save cannot rewrite the published mirror before activation"
        );
        build(
            tmp.path().to_owned(),
            BuildGeneration::begin(&output).unwrap(),
            pool.clone(),
            None,
            &mut Vec::new(),
            Attempt::Final { requested: true },
        )
        .await
        .unwrap();
        let sources = publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(&mirror).unwrap(),
            sources.posts[0].envelope.raw()
        );
        let public = crate::publication::Snapshot::open(&output).unwrap();
        assert!(
            !public
                .path()
                .join("blogs/news/articles/entry/index.html")
                .exists()
        );
        sakka_db::test_support::cleanup(pool).await;
    }
}

#[tokio::test]
async fn managed_removal_closes_public_a_on_admission_and_never_publishes_private_b() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Removal'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    captured(&pool, &actor, &first).await;
    let output = tmp.path().join("public");
    build(
        tmp.path().to_owned(),
        BuildGeneration::begin(&output).unwrap(),
        pool.clone(),
        None,
        &mut Vec::new(),
        Attempt::Final { requested: true },
    )
    .await
    .unwrap();
    let mut draft = first.document.clone();
    draft.metadata.title = "PRIVATE B".into();
    draft.metadata.visibility = "private".into();
    draft.body = "PRIVATE BODY B".into();
    post_documents::save_document(&pool, actor.grant(), &first.post_id, "1", draft, None)
        .await
        .unwrap();
    let request = uuid::Uuid::new_v4().to_string();
    let op = publications::posts::enqueue_post_removal(
        &pool,
        actor.grant(),
        &first.post_id,
        "2",
        &request,
    )
    .await
    .unwrap();
    assert_eq!(
        publications::posts::enqueue_post_removal(
            &pool,
            actor.grant(),
            &first.post_id,
            "2",
            &request
        )
        .await
        .unwrap()
        .id,
        op.id
    );
    let old = crate::publication::Snapshot::open(&output).unwrap();
    assert!(
        old.path()
            .join("blogs/news/articles/entry/index.html")
            .exists()
    );
    assert!(
        !sakka_db::build_revision::public_pages_ready(&pool)
            .await
            .unwrap()
    );
    assert!(
        publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    build(
        tmp.path().to_owned(),
        BuildGeneration::begin(&output).unwrap(),
        pool.clone(),
        None,
        &mut Vec::new(),
        Attempt::Final { requested: true },
    )
    .await
    .unwrap();
    let public = crate::publication::Snapshot::open(&output).unwrap();
    assert!(
        !public
            .path()
            .join("blogs/news/articles/entry/index.html")
            .exists()
    );
    assert!(!tmp.path().join("content/news/articles/entry.typ").exists());
    assert!(
        sakka_db::build_revision::public_pages_ready(&pool)
            .await
            .unwrap()
    );
    assert!(
        publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    let raw: String = sqlx::query_scalar(sakka_db::sq(
        "SELECT raw_post FROM post_document_revisions WHERE post_id=$1 AND revision=2",
    ))
    .bind(&first.post_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(raw.contains("PRIVATE BODY B"));
    sakka_db::test_support::cleanup(pool).await;
}
#[tokio::test]
async fn managed_removal_recovers_activated_export_cleanup_after_restart() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Removal'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    captured(&pool, &actor, &first).await;
    let output = tmp.path().join("public");
    build(
        tmp.path().to_owned(),
        BuildGeneration::begin(&output).unwrap(),
        pool.clone(),
        None,
        &mut Vec::new(),
        Attempt::Final { requested: true },
    )
    .await
    .unwrap();
    let op = publications::posts::enqueue_post_removal(
        &pool,
        actor.grant(),
        &first.post_id,
        "1",
        &uuid::Uuid::new_v4().to_string(),
    )
    .await
    .unwrap();
    let mut overlay = publications::posts::list_published_inputs(&pool, None)
        .await
        .unwrap();
    overlay.posts.clear();
    let generation = BuildGeneration::begin(&output).unwrap();
    publications::start(&pool, &op.id, generation.id())
        .await
        .unwrap();
    record(&pool, generation.id(), &overlay).await;
    std::fs::write(generation.path().join("index.html"), "Removed").unwrap();
    generation.publish().unwrap();
    assert!(tmp.path().join("content/news/articles/entry.typ").exists());
    let next = BuildGeneration::begin(&output).unwrap();
    reconcile(&pool, &next, tmp.path(), &mut Vec::new())
        .await
        .unwrap();
    assert!(!tmp.path().join("content/news/articles/entry.typ").exists());
    assert!(
        publications::posts::list_published_inputs(&pool, None)
            .await
            .unwrap()
            .posts
            .is_empty()
    );
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "succeeded"
    );
    sakka_db::test_support::cleanup(pool).await;
}

// Two names that differ only in case are one file on Windows; the export skip tests cover that case.
#[cfg(not(windows))]
#[tokio::test]
async fn managed_and_legacy_case_alias_routes_fail_before_activation() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(
        tmp.path().join("sakka.toml"),
        "title='Collision'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (pool, actor, first) = fixture(tmp.path()).await;
    let (op, _) = captured(&pool, &actor, &first).await;
    let legacy = tmp.path().join("content/news/articles/ENTRY.typ");
    let raw = "---\ntitle='Legacy'\ndate='2026-10-27'\n---\nLegacy body";
    std::fs::write(&legacy, raw).unwrap();
    let generation = BuildGeneration::begin(&tmp.path().join("public")).unwrap();
    let probe = generation.activation_probe();
    let error = build(
        tmp.path().to_owned(),
        generation,
        pool.clone(),
        None,
        &mut Vec::new(),
        Attempt::Final { requested: true },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("conflict"), "{error:#}");
    assert!(probe.active_id().unwrap().is_none());
    assert_eq!(std::fs::read_to_string(legacy).unwrap(), raw);
    assert_eq!(
        publications::get(&pool, &op.id)
            .await
            .unwrap()
            .unwrap()
            .status,
        "failed"
    );
    sakka_db::test_support::cleanup(pool).await;
}
