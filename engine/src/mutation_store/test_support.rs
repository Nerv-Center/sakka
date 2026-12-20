//! Simulate interrupted writes and deferred-constraint rejection for filesystem receipt tests.

pub(crate) fn leave_pending_settings(project: &std::path::Path, settings: &[u8]) {
    let id = uuid::Uuid::new_v4().to_string();
    let mut journal = super::journal::Journal::create(project, &id).unwrap();
    journal
        .write(std::path::Path::new("sakka.toml"), settings)
        .unwrap();
}

pub(crate) async fn fail_file_commits(pool: &sakka_db::Pool) {
    sqlx::query("CREATE TABLE fs_http_parent (id BIGINT PRIMARY KEY)")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("CREATE TABLE fs_http_child (id BIGINT REFERENCES fs_http_parent(id) DEFERRABLE INITIALLY DEFERRED)")
        .execute(pool).await.unwrap();
    #[cfg(feature = "sqlite")]
    sqlx::query(
        "CREATE TRIGGER fs_http_commit_failure AFTER INSERT ON filesystem_mutation_outcomes
        WHEN NEW.outcome = 'committed' BEGIN INSERT INTO fs_http_child VALUES (999); END",
    )
    .execute(pool)
    .await
    .unwrap();
    #[cfg(feature = "postgres")]
    {
        sqlx::query("CREATE FUNCTION fs_http_fail() RETURNS trigger LANGUAGE plpgsql AS $$
            BEGIN IF NEW.outcome = 'committed' THEN INSERT INTO fs_http_child VALUES (999); END IF; RETURN NEW; END $$")
            .execute(pool).await.unwrap();
        sqlx::query(
            "CREATE TRIGGER fs_http_commit_failure AFTER INSERT ON filesystem_mutation_outcomes
            FOR EACH ROW EXECUTE FUNCTION fs_http_fail()",
        )
        .execute(pool)
        .await
        .unwrap();
    }
}
