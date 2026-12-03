//! Jobs queued before authority was recorded get the authority their creator
//! columns and parameters imply, and submit-key jobs get the space their
//! filename names. Submit keys made before keys had owners get the first site
//! administrator as owner and reach what that account can read.

#[tokio::test]
async fn upgrade_records_authority_and_recomputes_key_job_spaces() {
    let pool = crate::test_support::pool_at_version(122).await;
    let user = crate::users::create(&pool, "creator", "$2b$hash", crate::users::Role::Admin)
        .await
        .unwrap();
    let key = crate::baitai_api_keys::create(&pool, "legacy-key", "submit", "old")
        .await
        .unwrap();
    let rows: [(
        &str,
        &str,
        Option<&str>,
        Option<i64>,
        Option<i64>,
        Option<&str>,
    ); 8] = [
        ("news/a.png", "avif", None, Some(user), None, Some("news")),
        (
            "news/b.mp4",
            "video",
            Some(r#"{"_encoding":{"version":1}}"#),
            Some(user),
            None,
            Some("news"),
        ),
        (
            "news/c.blend",
            "blender",
            None,
            Some(user),
            None,
            Some("news"),
        ),
        ("d.png", "avif", None, None, None, None),
        ("vault/e.png", "avif", None, None, Some(key), Some("open")),
        ("f.png", "avif", None, None, Some(key), Some("vault")),
        ("_meta/g.png", "avif", None, None, Some(key), Some("_meta")),
        ("a/b/h.png", "avif", None, None, Some(key), Some("a")),
    ];
    for (filename, kind, params, created_by, created_by_key, space) in rows {
        sqlx::query(crate::sq(
            "INSERT INTO baitai_jobs
                (media_filename, space, backend, kind, quality, params_json, status,
                 progress, attempts, created_at, created_by, created_by_key)
             VALUES ($1, $2, 'local', $3, 80, $4, 'pending', 0, 0, 1, $5, $6)",
        ))
        .bind(filename)
        .bind(space)
        .bind(kind)
        .bind(params)
        .bind(created_by)
        .bind(created_by_key)
        .execute(&pool)
        .await
        .unwrap();
    }
    crate::test_support::finish_migrations(&pool).await;

    let stored: Vec<(String, String, Option<String>)> = sqlx::query_as(crate::sq(
        "SELECT media_filename, authority, space FROM baitai_jobs ORDER BY id",
    ))
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected = [
        ("news/a.png", "uploader", Some("news")),
        ("news/b.mp4", "admin", Some("news")),
        ("news/c.blend", "admin", Some("news")),
        ("d.png", "system", None),
        ("vault/e.png", "submit_key", Some("vault")),
        ("f.png", "submit_key", None),
        ("_meta/g.png", "submit_key", None),
        ("a/b/h.png", "submit_key", None),
    ];
    for ((filename, authority, space), (want_file, want_authority, want_space)) in
        stored.iter().zip(expected)
    {
        assert_eq!(filename, want_file);
        assert_eq!(
            (authority.as_str(), space.as_deref()),
            (want_authority, want_space),
            "{filename}"
        );
        assert_eq!(
            space.as_deref(),
            sakka_content::media_scope::scoped_prefix(filename),
            "{filename}: recomputed space differs from the media scope rule"
        );
    }
}

/// Every key's owner, space scope and instance-media columns, by id.
async fn key_scopes(pool: &crate::Pool) -> Vec<(i64, Option<i64>, String, bool)> {
    sqlx::query_as(crate::sq(
        "SELECT id, owner_user_id, space_scope, instance_media FROM baitai_api_keys ORDER BY id",
    ))
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn upgrade_gives_ownerless_submit_keys_the_first_site_admin() {
    let pool = crate::test_support::pool_at_version(122).await;
    let role = |admin| {
        if admin {
            crate::users::Role::Admin
        } else {
            crate::users::Role::User
        }
    };
    let mut users = Vec::new();
    for (name, admin) in [
        ("member", false),
        ("first-admin", true),
        ("second-admin", true),
    ] {
        users.push(
            crate::users::create(&pool, name, "$2b$hash", role(admin))
                .await
                .unwrap(),
        );
    }
    let submit = crate::baitai_api_keys::create(&pool, "old-submit", "submit", "ci")
        .await
        .unwrap();
    let worker = crate::baitai_api_keys::create(&pool, "old-worker", "worker", "gpu")
        .await
        .unwrap();
    crate::test_support::finish_migrations(&pool).await;

    assert_eq!(
        key_scopes(&pool).await,
        [
            (submit, Some(users[1]), "owner_readable".to_string(), true),
            (worker, None, "listed".to_string(), false)
        ]
    );
}

#[tokio::test]
async fn upgrade_without_a_site_admin_leaves_submit_keys_without_an_owner() {
    let pool = crate::test_support::pool_at_version(122).await;
    crate::users::create(&pool, "member", "$2b$hash", crate::users::Role::User)
        .await
        .unwrap();
    let submit = crate::baitai_api_keys::create(&pool, "old-submit", "submit", "ci")
        .await
        .unwrap();
    crate::test_support::finish_migrations(&pool).await;

    assert_eq!(
        key_scopes(&pool).await,
        [(submit, None, "owner_readable".to_string(), true)]
    );
}
