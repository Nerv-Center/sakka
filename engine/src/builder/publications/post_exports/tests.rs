use super::*;
fn input(visibility: &str) -> PublishedPostInput {
    input_from(&format!(
        "---\ntitle='A'\ndate='2026-10-27'\nvisibility='{visibility}'\n---\nA"
    ))
}
fn input_from(raw: &str) -> PublishedPostInput {
    PublishedPostInput::new(
        uuid::Uuid::new_v4().to_string(),
        "1".into(),
        PostLocation {
            space: "news".into(),
            category: "articles".into(),
            slug: "entry".into(),
        },
        sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into()).unwrap(),
    )
    .unwrap()
}
fn overlay(input: PublishedPostInput) -> PublishedInputOverlay {
    PublishedInputOverlay {
        suppressed: BTreeSet::from([input.location.clone()]),
        posts: vec![input],
    }
}
#[test]
fn mirror_unknown_bytes_survive_and_exact_old_export_can_be_removed() {
    let tmp = tempfile::tempdir().unwrap();
    let source = overlay(input("public"));
    let path = checked_path(tmp.path(), &source.posts[0].location, true).unwrap();
    fs::write(&path, "unknown external data").unwrap();
    let previous = PostExportReceipt {
        overlay: source.clone(),
        exported_post_ids: BTreeSet::from([source.posts[0].post_id.clone()]),
        finalized: true,
    };
    let skipped = prepare(
        tmp.path(),
        Arc::default(),
        &Default::default(),
        Some(&previous),
        &source,
        &[],
    )
    .unwrap();
    finalize_plan(tmp.path(), skipped).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "unknown external data");
    fs::write(&path, source.posts[0].envelope.raw()).unwrap();
    let prepared = prepare(
        tmp.path(),
        Arc::default(),
        &Default::default(),
        Some(&previous),
        &source,
        &[],
    )
    .unwrap();
    finalize_plan(tmp.path(), prepared).unwrap();
    assert!(!path.exists());
}
#[test]
fn mirror_detects_external_change_after_preflight() {
    let tmp = tempfile::tempdir().unwrap();
    let source = overlay(input("public"));
    let ids = BTreeSet::from([source.posts[0].post_id.clone()]);
    let prepared = prepare(
        tmp.path(),
        Arc::new(source.clone()),
        &ids,
        None,
        &Default::default(),
        &[],
    )
    .unwrap();
    let path = checked_path(tmp.path(), &source.posts[0].location, true).unwrap();
    fs::write(&path, "external data").unwrap();
    assert!(finalize_plan(tmp.path(), prepared).is_err());
    assert_eq!(fs::read_to_string(path).unwrap(), "external data");
}
#[test]
fn mirror_rejects_windows_path_aliases() {
    let tmp = tempfile::tempdir().unwrap();
    let mut location = input("public").location;
    for slug in ["CON", "entry.", "entry ", "entry:secret", "LPT1.foo"] {
        location.slug = slug.into();
        assert!(checked_path(tmp.path(), &location, true).is_err());
    }
}
#[cfg(unix)]
#[test]
fn mirror_rejects_symlink_parent() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    fs::create_dir(tmp.path().join("content")).unwrap();
    std::os::unix::fs::symlink(outside.path(), tmp.path().join("content/news")).unwrap();
    assert!(checked_path(tmp.path(), &input("public").location, true).is_err());
    assert!(fs::read_dir(outside.path()).unwrap().next().is_none());
}

#[tokio::test]
async fn mirror_eligibility_requires_explicit_publication() {
    let pool = sakka_db::test_support::pool().await;
    let source = overlay(input("public"));
    let post = &source.posts[0].post_id;
    assert!(exported_ids(&pool, &source, None).await.unwrap().is_empty());
    assert_eq!(
        exported_ids(&pool, &source, Some(post)).await.unwrap(),
        BTreeSet::from([post.clone()])
    );
    let deleted = overlay(input_from(
        "---\ntitle='Deleted'\ndate='2026-10-27'\ndeleted_at='2026-10-28T00:00:00Z'\n---\nA",
    ));
    let post = &deleted.posts[0].post_id;
    assert!(
        exported_ids(&pool, &deleted, Some(post))
            .await
            .unwrap()
            .is_empty()
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn private_unlisted_and_draft_marked_live_copies_are_exported() {
    let pool = sakka_db::test_support::pool().await;
    let tmp = tempfile::tempdir().unwrap();
    sqlx::query("INSERT INTO spaces(slug,name) VALUES('news','News')")
        .execute(&pool)
        .await
        .unwrap();
    let owner = sakka_db::users::create(&pool, "writer", "test", sakka_db::users::Role::User)
        .await
        .unwrap();
    let mut posts = [
        ("a", "visibility='private'"),
        ("b", "visibility='unlisted'"),
        ("c", "draft=true"),
    ]
    .into_iter()
    .map(|(slug, metadata)| {
        let mut post = input_from(&format!(
            "---\ntitle='A'\ndate='2026-10-27'\n{metadata}\n---\nExact {slug}\r\n"
        ));
        post.location.slug = slug.into();
        post
    })
    .collect::<Vec<_>>();
    for post in posts.iter_mut().take(2) {
        post.post_id = sakka_db::test_support::insert_baseline_head(
            &pool,
            &post.location,
            post.envelope.raw(),
            Some(owner),
            owner,
        )
        .await;
        sqlx::query("UPDATE post_document_heads SET published_revision=1 WHERE post_id=$1")
            .bind(&post.post_id)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO post_published_sources(post_id,revision,input_json,space,category,slug) VALUES($1,1,$2,$3,$4,$5)")
            .bind(&post.post_id).bind(serde_json::to_string(post).unwrap())
            .bind(&post.location.space).bind(&post.location.category).bind(&post.location.slug)
            .execute(&pool).await.unwrap();
    }
    let source = PublishedInputOverlay {
        suppressed: posts.iter().map(|post| post.location.clone()).collect(),
        posts,
    };
    let ids = source
        .posts
        .iter()
        .map(|post| post.post_id.clone())
        .collect();
    let selected = exported_ids(&pool, &source, Some(&source.posts[2].post_id))
        .await
        .unwrap();
    assert_eq!(selected, ids);
    let prepared = prepare(
        tmp.path(),
        Arc::new(source.clone()),
        &ids,
        None,
        &Default::default(),
        &[],
    )
    .unwrap();
    finalize_plan(tmp.path(), prepared).unwrap();
    for post in &source.posts {
        assert_eq!(
            fs::read(
                tmp.path()
                    .join(format!("content/news/articles/{}.typ", post.location.slug))
            )
            .unwrap(),
            post.envelope.raw().as_bytes()
        );
    }
    sakka_db::test_support::cleanup(pool).await;
}

#[tokio::test]
async fn posts_in_private_spaces_are_exported() {
    let pool = sakka_db::test_support::pool().await;
    let mut post = input("public");
    post.location.space = "secret".into();
    let source = overlay(post);
    let id = &source.posts[0].post_id;
    assert!(
        exported_ids(&pool, &source, Some(id))
            .await
            .unwrap()
            .contains(id)
    );
    sakka_db::test_support::cleanup(pool).await;
}

#[test]
fn mirror_case_only_move_keeps_identity_and_exact_new_source() {
    let tmp = tempfile::tempdir().unwrap();
    let mut old = input("public");
    old.location.slug = "Entry".into();
    let old = overlay(old);
    let id = old.posts[0].post_id.clone();
    let old_path = checked_path(tmp.path(), &old.posts[0].location, true).unwrap();
    fs::write(&old_path, old.posts[0].envelope.raw()).unwrap();
    let mut location = old.posts[0].location.clone();
    location.slug = "entry".into();
    let new = overlay(
        PublishedPostInput::new(
            id.clone(),
            "2".into(),
            location,
            sakka_content::content::source_envelope::SourceEnvelope::parse(
                old.posts[0]
                    .envelope
                    .raw()
                    .replace("title='A'", "title='Published B'"),
            )
            .unwrap(),
        )
        .unwrap(),
    );
    let exported = BTreeSet::from([id]);
    let previous = PostExportReceipt {
        overlay: old.clone(),
        exported_post_ids: exported.clone(),
        finalized: true,
    };
    let prepared = prepare(
        tmp.path(),
        Arc::new(new.clone()),
        &exported,
        Some(&previous),
        &old,
        &[],
    )
    .unwrap();
    finalize_plan(tmp.path(), prepared).unwrap();
    let parent = old_path.parent().unwrap();
    let names: Vec<_> = fs::read_dir(parent)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["entry.typ"]);
    assert_eq!(
        fs::read_to_string(parent.join("entry.typ")).unwrap(),
        new.posts[0].envelope.raw()
    );
}

#[test]
fn mirror_accepts_valid_envelope_with_mixed_delimiter_endings() {
    let tmp = tempfile::tempdir().unwrap();
    let mut source = input("public");
    let raw = "---\rtitle='Mixed'\ndate='2026-10-27'\n---\r\n\rBody\n";
    source = PublishedPostInput::new(
        source.post_id,
        "1".into(),
        source.location,
        sakka_content::content::source_envelope::SourceEnvelope::parse(raw.into()).unwrap(),
    )
    .unwrap();
    let source = overlay(source);
    let ids = BTreeSet::from([source.posts[0].post_id.clone()]);
    let prepared = prepare(
        tmp.path(),
        Arc::new(source.clone()),
        &ids,
        None,
        &Default::default(),
        &[],
    )
    .unwrap();
    finalize_plan(tmp.path(), prepared).unwrap();
    assert_eq!(
        fs::read_to_string(tmp.path().join("content/news/articles/entry.typ")).unwrap(),
        raw
    );
}
#[test]
fn captured_case_alias_routes_fail_before_output_activation() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title='Case guard'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let first = input("public");
    let mut location = first.location.clone();
    location.slug = "ENTRY".into();
    let second = PublishedPostInput::new(
        uuid::Uuid::new_v4().to_string(),
        "1".into(),
        location,
        first.envelope.clone(),
    )
    .unwrap();
    let source = PublishedInputOverlay {
        suppressed: BTreeSet::from([first.location.clone(), second.location.clone()]),
        posts: vec![first, second],
    };
    let pre = sakka_content::content::graph::PreloadedConfig {
        spaces: Default::default(),
        categories: Default::default(),
        structure_by_theme: Default::default(),
        refused_schedules: Default::default(),
        post_inputs: Some(std::sync::Arc::new(source)),
    };
    let output = tmp.path().join("public");
    let error = crate::builder::build(
        tmp.path(),
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        Some(&pre),
        &Default::default(),
    )
    .unwrap_err();
    assert!(error.to_string().contains("conflict"), "{error:#}");
    assert!(crate::publication::Snapshot::open(&output).is_err());
}

#[test]
fn mirror_site_above_64_mib_prepares_without_copying_all_mirrors() {
    let tmp = tempfile::tempdir().unwrap();
    let mut source = PublishedInputOverlay::default();
    for index in 0..17 {
        let mut item = input("public");
        item.location.slug = format!("large-{index}");
        item = PublishedPostInput::new(
            item.post_id,
            "1".into(),
            item.location,
            sakka_content::content::source_envelope::SourceEnvelope::parse(format!(
                "---\ntitle='Large'\ndate='2026-10-27'\n---\n{}",
                "x".repeat(4 * 1024 * 1024)
            ))
            .unwrap(),
        )
        .unwrap();
        let path = checked_path(tmp.path(), &item.location, true).unwrap();
        fs::write(path, item.envelope.raw()).unwrap();
        source.suppressed.insert(item.location.clone());
        source.posts.push(item);
    }
    let ids = source.posts.iter().map(|p| p.post_id.clone()).collect();
    let source = Arc::new(source);
    // Existing exact mirrors total 68 MiB, below the 128 MiB scratch allowance.
    let prepared = prepare(tmp.path(), Arc::clone(&source), &ids, None, &source, &[]).unwrap();
    assert!(Arc::ptr_eq(&source, &prepared.overlay));
    assert!(prepared.mutations.is_empty());
    finalize_plan(tmp.path(), prepared).unwrap();
}

#[test]
fn mirror_skips_one_file_over_document_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let source = overlay(input("public"));
    let path = checked_path(tmp.path(), &source.posts[0].location, true).unwrap();
    fs::File::create(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024 + 1)
        .unwrap();
    let ids = source.posts.iter().map(|p| p.post_id.clone()).collect();
    let prepared = prepare(
        tmp.path(),
        Arc::new(source),
        &ids,
        None,
        &Default::default(),
        &[],
    )
    .unwrap();
    assert!(prepared.mutations.is_empty());
    finalize_plan(tmp.path(), prepared).unwrap();
    assert_eq!(fs::metadata(path).unwrap().len(), 8 * 1024 * 1024 + 1);
}

fn at_slug(slug: &str) -> PublishedPostInput {
    let mut item = input("public");
    item.location.slug = slug.into();
    PublishedPostInput::new(item.post_id, "1".into(), item.location, item.envelope).unwrap()
}
fn with_rejected_location() -> (PublishedInputOverlay, PublishedPostInput) {
    let good = at_slug("entry");
    let rejected = at_slug("CON");
    let too_long = at_slug(&"s".repeat(252));
    let source = PublishedInputOverlay {
        suppressed: BTreeSet::from([
            good.location.clone(),
            rejected.location.clone(),
            too_long.location.clone(),
        ]),
        posts: vec![good.clone(), rejected, too_long],
    };
    (source, good)
}
#[test]
fn mirror_stored_rejected_location_costs_only_that_post() {
    let tmp = tempfile::tempdir().unwrap();
    let (source, good) = with_rejected_location();
    let ids = source.posts.iter().map(|p| p.post_id.clone()).collect();
    let previous = PostExportReceipt {
        overlay: source.clone(),
        exported_post_ids: source.posts[1..]
            .iter()
            .map(|p| p.post_id.clone())
            .collect(),
        finalized: true,
    };
    let prepared = prepare(
        tmp.path(),
        Arc::new(source.clone()),
        &ids,
        Some(&previous),
        &source,
        &[],
    )
    .unwrap();
    assert_eq!(prepared.mutations.len(), 1);
    assert_eq!(prepared.mutations[0].location, good.location);
    finalize_plan(tmp.path(), prepared).unwrap();
    let written = checked_path(tmp.path(), &good.location, false).unwrap();
    assert_eq!(fs::read_to_string(written).unwrap(), good.envelope.raw());
}
#[test]
fn mirror_category_equal_to_a_file_costs_only_that_post() {
    let tmp = tempfile::tempdir().unwrap();
    let good = at_slug("entry");
    let mut blocked = at_slug("other");
    blocked.location.category = "notes".into();
    let space = tmp.path().join("content/news");
    fs::create_dir_all(&space).unwrap();
    fs::write(space.join("notes"), "A file, not a category").unwrap();
    let source = PublishedInputOverlay {
        suppressed: BTreeSet::from([good.location.clone(), blocked.location.clone()]),
        posts: vec![good.clone(), blocked],
    };
    let ids = source.posts.iter().map(|p| p.post_id.clone()).collect();
    let prepared = prepare(
        tmp.path(),
        Arc::new(source),
        &ids,
        None,
        &Default::default(),
        &[],
    )
    .unwrap();
    assert_eq!(prepared.mutations.len(), 1);
    assert_eq!(prepared.mutations[0].location, good.location);
}
#[test]
fn mirror_private_input_at_a_rejected_location_does_not_stop_a_later_build() {
    let tmp = tempfile::tempdir().unwrap();
    let (source, good) = with_rejected_location();
    let ids = BTreeSet::from([good.post_id.clone()]);
    let prepared = prepare(
        tmp.path(),
        Arc::new(source.clone()),
        &ids,
        None,
        &source,
        &[],
    )
    .unwrap();
    assert_eq!(prepared.mutations.len(), 1);
}
#[test]
fn mirror_build_with_a_stored_rejected_location_publishes_the_other_posts() {
    let tmp = tempfile::tempdir().unwrap();
    fs::write(
        tmp.path().join("sakka.toml"),
        "title = \"Test\"\nbase_url = \"\"\n",
    )
    .unwrap();
    crate::commands::restore_default_theme(tmp.path()).unwrap();
    let (source, _) = with_rejected_location();
    let pre = sakka_content::content::graph::PreloadedConfig {
        spaces: Default::default(),
        categories: Default::default(),
        structure_by_theme: Default::default(),
        refused_schedules: Default::default(),
        post_inputs: Some(std::sync::Arc::new(source)),
    };
    let output = tmp.path().join("public");
    crate::builder::build(
        tmp.path(),
        &output,
        false,
        &Default::default(),
        "",
        &Default::default(),
        &[],
        None,
        false,
        Some(&pre),
        &Default::default(),
    )
    .unwrap();
    let snapshot = crate::publication::Snapshot::open(&output).unwrap();
    assert!(
        snapshot
            .path()
            .join("blogs/news/articles/entry/index.html")
            .exists()
    );
    assert!(!snapshot.path().join("blogs/news/articles/con").exists());
}

/// Somebody can have put the file back, and finds it gone after the build.
#[test]
fn the_removal_of_the_file_of_a_withdrawn_post_is_logged() {
    let tmp = tempfile::tempdir().unwrap();
    let post = input("public");
    let path = checked_path(tmp.path(), &post.location, true).unwrap();
    fs::write(&path, post.envelope.raw()).unwrap();
    let withdrawn = WithdrawnFile {
        location: post.location.clone(),
        source_hash: sakka_db::post_documents::source_hash(post.envelope.raw()),
    };
    let log = crate::log_capture::LogCapture::start();
    let prepared = prepare(
        tmp.path(),
        Arc::default(),
        &Default::default(),
        None,
        &Default::default(),
        &[withdrawn],
    )
    .unwrap();
    finalize_plan(tmp.path(), prepared).unwrap();
    assert!(!path.exists());
    let logged = log.text();
    for text in [
        "removes the file",
        "space=news",
        "category=articles",
        "slug=entry",
    ] {
        assert!(logged.contains(text), "{text}: {logged}");
    }
}
