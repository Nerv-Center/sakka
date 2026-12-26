//! `admit`: credential, reach and in-flight limit checked in the write that
//! queues the job.

use super::fixture::{avif, grant, media, session, space, submit_key, user};
use super::*;

async fn jobs(pool: &Pool) -> usize {
    list_recent(pool, 5000).await.unwrap().len()
}

#[tokio::test]
async fn uploader_job_records_authority_and_the_files_space() {
    let pool = test_database().await;
    space(&pool, "news", "private").await;
    let author = user(&pool, "author", false).await;
    grant(&pool, author, "news", "author").await;
    media(&pool, "news/photo.png", Some(author), true).await;
    let presented = session(&pool, author).await;

    let outcome = admit(
        &pool,
        avif(
            JobAuthority::Uploader(author),
            Some(&presented),
            "news/photo.png",
        ),
    )
    .await
    .unwrap();
    let Admit::Admitted(id) = outcome else {
        panic!("uploader with a write role was refused: {outcome:?}");
    };
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(row.authority(), Some(JobAuthority::Uploader(author)));
    assert_eq!(row.space.as_deref(), Some("news"));
    assert!(row.source_version.is_some());
}

#[tokio::test]
async fn uploader_without_a_write_role_is_hidden_and_nothing_is_queued() {
    let pool = test_database().await;
    space(&pool, "news", "public").await;
    let reader = user(&pool, "reader", false).await;
    grant(&pool, reader, "news", "reader").await;
    media(&pool, "news/photo.png", None, false).await;
    let presented = session(&pool, reader).await;

    let outcome = admit(
        &pool,
        avif(
            JobAuthority::Uploader(reader),
            Some(&presented),
            "news/photo.png",
        ),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Admit::Hidden);
    assert_eq!(jobs(&pool).await, 0);
}

#[tokio::test]
async fn revoked_credential_and_demoted_admin_are_refused() {
    let pool = test_database().await;
    let admin = user(&pool, "admin", true).await;
    media(&pool, "photo.png", None, false).await;

    let outcome = admit(
        &pool,
        avif(
            JobAuthority::Admin(admin),
            Some("not-a-session"),
            "photo.png",
        ),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Admit::Revoked(Revocation::Credential));

    let presented = session(&pool, admin).await;
    sqlx::query(crate::sq("UPDATE users SET role = 'user' WHERE id = $1"))
        .bind(admin)
        .execute(&pool)
        .await
        .unwrap();
    let outcome = admit(
        &pool,
        avif(JobAuthority::Admin(admin), Some(&presented), "photo.png"),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Admit::Revoked(Revocation::Authority));
    assert_eq!(jobs(&pool).await, 0);
}

#[tokio::test]
async fn uploader_limit_counts_inside_the_admission() {
    let pool = test_database().await;
    let author = user(&pool, "busy", false).await;
    media(&pool, "own.png", Some(author), false).await;
    let presented = session(&pool, author).await;
    for _ in 0..UPLOADER_IN_FLIGHT_LIMIT {
        let outcome = admit(
            &pool,
            avif(JobAuthority::Uploader(author), Some(&presented), "own.png"),
        )
        .await
        .unwrap();
        assert!(matches!(outcome, Admit::Admitted(_)), "{outcome:?}");
    }
    let outcome = admit(
        &pool,
        avif(JobAuthority::Uploader(author), Some(&presented), "own.png"),
    )
    .await
    .unwrap();
    assert_eq!(outcome, Admit::OverQuota);
    assert_eq!(jobs(&pool).await as i64, UPLOADER_IN_FLIGHT_LIMIT);
}

#[tokio::test]
async fn submit_key_reaches_only_what_its_owner_reads_and_its_scope_lists() {
    let pool = test_database().await;
    space(&pool, "open", "public").await;
    space(&pool, "vault", "private").await;
    let owner = user(&pool, "key-owner", false).await;
    media(&pool, "open/pic.png", None, false).await;
    media(&pool, "vault/secret.png", None, true).await;
    media(&pool, "loose.png", None, false).await;
    let (key, hash) = submit_key(&pool, owner, &["open", "vault"], false).await;
    let submit = |filename| avif(JobAuthority::SubmitKey(key), Some(&hash), filename);

    assert!(matches!(
        admit(&pool, submit("open/pic.png")).await.unwrap(),
        Admit::Admitted(_)
    ));
    // Listed, but the owner holds no role in the private space.
    assert_eq!(
        admit(&pool, submit("vault/secret.png")).await.unwrap(),
        Admit::Hidden
    );
    // The owner can read it, but the key does not reach instance media.
    assert_eq!(
        admit(&pool, submit("loose.png")).await.unwrap(),
        Admit::Hidden
    );

    grant(&pool, owner, "vault", "reader").await;
    assert!(matches!(
        admit(&pool, submit("vault/secret.png")).await.unwrap(),
        Admit::Admitted(_)
    ));
}

#[tokio::test]
async fn key_without_owner_is_hidden_and_revoked_key_is_refused() {
    let pool = test_database().await;
    space(&pool, "open", "public").await;
    media(&pool, "open/pic.png", None, false).await;
    let ownerless = crate::baitai_api_keys::create(&pool, "ownerless", "submit", "old")
        .await
        .unwrap();
    assert_eq!(
        admit(
            &pool,
            avif(
                JobAuthority::SubmitKey(ownerless),
                Some("ownerless"),
                "open/pic.png"
            )
        )
        .await
        .unwrap(),
        Admit::Hidden
    );

    let owner = user(&pool, "key-owner", false).await;
    let (key, hash) = submit_key(&pool, owner, &["open"], false).await;
    sqlx::query(crate::sq(
        "UPDATE baitai_api_keys SET revoked = TRUE WHERE id = $1",
    ))
    .bind(key)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(
        admit(
            &pool,
            avif(JobAuthority::SubmitKey(key), Some(&hash), "open/pic.png")
        )
        .await
        .unwrap(),
        Admit::Revoked(Revocation::Credential)
    );
    assert_eq!(jobs(&pool).await, 0);
}

#[tokio::test]
async fn a_key_whose_owner_is_disabled_is_refused() {
    let pool = test_database().await;
    let owner = user(&pool, "key-owner", false).await;
    media(&pool, "loose.png", None, false).await;
    let (key, hash) = submit_key(&pool, owner, &[], true).await;
    let submit = || avif(JobAuthority::SubmitKey(key), Some(&hash), "loose.png");
    assert!(matches!(
        admit(&pool, submit()).await.unwrap(),
        Admit::Admitted(_)
    ));

    sqlx::query("UPDATE users SET disabled = TRUE")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        admit(&pool, submit()).await.unwrap(),
        Admit::Revoked(Revocation::Credential)
    );
    assert_eq!(jobs(&pool).await, 1);
}

#[tokio::test]
async fn retry_requeues_only_a_failed_job_and_attributes_it_to_the_retrier() {
    let pool = test_database().await;
    let admin = user(&pool, "retrier", true).await;
    let presented = session(&pool, admin).await;
    media(&pool, "photo.png", None, false).await;
    let params = r#"{"crf":23,"_encoding":{"variant_id":"stable"}}"#;
    let id = enqueue_with_refs(
        &pool,
        "photo.png",
        None,
        "local",
        "video",
        80,
        Some(params),
        None,
        None,
        Some("expired-source-cap"),
        Some("expired-output-caps"),
    )
    .await
    .unwrap();
    let retry = || super::Admission {
        retry_of: Some(id),
        params_json: Some("ignored on retry"),
        ..avif(JobAuthority::Admin(admin), Some(&presented), "photo.png")
    };

    assert_eq!(admit(&pool, retry()).await.unwrap(), Admit::Hidden);
    sqlx::query(crate::sq(
        "UPDATE baitai_jobs SET status = 'failed', attempts = 3 WHERE id = $1",
    ))
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(admit(&pool, retry()).await.unwrap(), Admit::Admitted(id));
    let row = get(&pool, id).await.unwrap().unwrap();
    assert_eq!(row.status, "pending");
    assert_eq!(row.attempts, 0);
    assert_eq!(row.authority(), Some(JobAuthority::Admin(admin)));
    assert_eq!(row.params_json.as_deref(), Some(params));
    assert_eq!(row.kind, "video");
    assert!(row.download_url.is_none() && row.outputs_json.is_none());
}

#[tokio::test]
async fn unknown_or_inconsistent_authority_parses_to_a_refusal() {
    let pool = test_database().await;
    let id = enqueue(&pool, "photo.png", None, "local", "avif", 80, None)
        .await
        .unwrap();
    for (authority, created_by) in [
        ("unrecorded", None),
        ("admin", None),
        ("system", Some(1)),
        ("Admin", Some(1)),
    ] {
        sqlx::query(crate::sq(
            "UPDATE baitai_jobs SET authority = $1, created_by = $2 WHERE id = $3",
        ))
        .bind(authority)
        .bind(created_by)
        .bind(id)
        .execute(&pool)
        .await
        .unwrap();
        let row = get(&pool, id).await.unwrap().unwrap();
        assert_eq!(row.authority(), None, "{authority} {created_by:?}");
    }
}

/// An unversioned source is stamped by the admission that queues its job,
/// and only once the credential holds: a refused admission leaves no
/// revision row behind.
#[tokio::test]
async fn unversioned_source_is_stamped_only_by_an_admitted_job() {
    let pool = test_database().await;
    space(&pool, "news", "private").await;
    let author = user(&pool, "author", false).await;
    grant(&pool, author, "news", "author").await;
    media(&pool, "news/photo.png", Some(author), true).await;
    sqlx::query(crate::sq("DELETE FROM media_versions WHERE filename = $1"))
        .bind("news/photo.png")
        .execute(&pool)
        .await
        .unwrap();

    let refused = admit(
        &pool,
        avif(
            JobAuthority::Uploader(author),
            Some("not-a-presented-credential"),
            "news/photo.png",
        ),
    )
    .await
    .unwrap();
    assert_eq!(refused, Admit::Revoked(Revocation::Credential));
    assert_eq!(
        crate::media::versions::get(&pool, "news/photo.png")
            .await
            .unwrap(),
        None
    );

    let presented = session(&pool, author).await;
    let Admit::Admitted(id) = admit(
        &pool,
        avif(
            JobAuthority::Uploader(author),
            Some(&presented),
            "news/photo.png",
        ),
    )
    .await
    .unwrap() else {
        panic!("the author's job was not admitted");
    };
    let stamped = crate::media::versions::get(&pool, "news/photo.png")
        .await
        .unwrap();
    assert!(stamped.is_some());
    assert_eq!(
        get(&pool, id).await.unwrap().unwrap().source_version,
        stamped
    );
}

/// A job checked against one source revision is not queued once the source
/// has another.
#[tokio::test]
async fn admission_refuses_a_source_whose_revision_moved() {
    let pool = test_database().await;
    space(&pool, "news", "private").await;
    let author = user(&pool, "author", false).await;
    grant(&pool, author, "news", "author").await;
    media(&pool, "news/photo.png", Some(author), true).await;
    let presented = session(&pool, author).await;

    let outcome = admit(
        &pool,
        Admission {
            expected_version: Some("an-earlier-revision"),
            ..avif(
                JobAuthority::Uploader(author),
                Some(&presented),
                "news/photo.png",
            )
        },
    )
    .await;
    assert!(
        outcome.is_err(),
        "admitted against a moved revision: {outcome:?}"
    );
    assert_eq!(jobs(&pool).await, 0);
}

/// A revoked credential is refused as revoked even when the revocation also
/// changed the source row the caller checked; a current credential is
/// refused with an error for the same change.
#[tokio::test]
async fn source_is_checked_after_the_credential() {
    let pool = test_database().await;
    space(&pool, "news", "private").await;
    let author = user(&pool, "author", false).await;
    grant(&pool, author, "news", "author").await;
    media(&pool, "news/photo.png", Some(author), true).await;
    let checked = crate::media::find(&pool, "news/photo.png")
        .await
        .unwrap()
        .unwrap();
    sqlx::query(crate::sq(
        "UPDATE media SET uploaded_by = NULL WHERE filename = $1",
    ))
    .bind("news/photo.png")
    .execute(&pool)
    .await
    .unwrap();
    let presented = session(&pool, author).await;
    for (credential, revoked) in [("not-a-presented-credential", true), (&*presented, false)] {
        let outcome = admit(
            &pool,
            Admission {
                expected_source: Some(&checked),
                ..avif(
                    JobAuthority::Uploader(author),
                    Some(credential),
                    "news/photo.png",
                )
            },
        )
        .await;
        if revoked {
            assert_eq!(outcome.unwrap(), Admit::Revoked(Revocation::Credential));
        } else {
            assert!(outcome.is_err(), "admitted a changed source: {outcome:?}");
        }
    }
    assert_eq!(jobs(&pool).await, 0);
}
