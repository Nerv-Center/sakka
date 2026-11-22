//! Jobs queued before authority was recorded get the authority their creator
//! columns and parameters imply, and submit-key jobs get the space their
//! filename names.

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
