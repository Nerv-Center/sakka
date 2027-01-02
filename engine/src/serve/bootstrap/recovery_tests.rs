//! Startup must restore sources before parsing mutable configuration.

#[tokio::test]
async fn startup_configuration_waits_for_recovery_before_parsing() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title='Restored'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    let pool = sakka_db::test_support::pool().await;
    let key = project
        .path()
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let (started, resume) =
        crate::api::auth::credential_race_tests::install("filesystem-recovery", &key);
    let writing = tokio::spawn(crate::mutation_store::operation::run(
        project.path().to_owned(),
        pool.clone(),
        {
            let pool = pool.clone();
            move |operation| async move {
                let mut tx = sakka_db::begin_write(&pool).await?;
                let receipt =
                    sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?;
                operation.enlist(receipt).await?;
                operation
                    .write(std::path::Path::new("sakka.toml"), b"[invalid")
                    .await?;
                drop(tx);
                Err::<(), crate::api::ApiError>(crate::api::ApiError::bad_request(
                    "injected rejection",
                ))
            }
        },
    ));
    tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, started)
        .await
        .unwrap()
        .unwrap();
    let mut loading = tokio::spawn({
        let (path, pool) = (project.path().to_owned(), pool.clone());
        async move { super::load_configuration(&path, &pool).await }
    });
    let early = tokio::time::timeout(std::time::Duration::from_millis(150), &mut loading).await;
    let completed_early = early.is_ok();
    resume.send(()).unwrap();
    assert!(writing.await.unwrap().is_err());
    let loaded = match early {
        Ok(result) => result.unwrap(),
        Err(_) => loading.await.unwrap(),
    };
    assert!(
        !completed_early,
        "startup parsed uncommitted configuration before restoration"
    );
    let (config, _gate) = loaded.unwrap();
    assert_eq!(config.title, "Restored");
}

/// Recovery compares the mode of a file with the one recorded before the
/// crash, so the start may only close the secrets file afterwards.
#[cfg(unix)]
#[tokio::test]
async fn startup_recovers_the_secrets_file_and_then_closes_it_to_other_accounts() {
    use std::os::unix::fs::PermissionsExt;
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("sakka.toml"),
        "title='Test'\nbase_url='https://example.test'\n",
    )
    .unwrap();
    let secrets = project.path().join(".secrets.toml");
    std::fs::write(&secrets, "[git]\ntoken = 'before'\n").unwrap();
    std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o644)).unwrap();
    crate::mutation_store::test_support::leave_pending_write(
        project.path(),
        ".secrets.toml",
        b"[git]\ntoken = 'after'\n",
    );
    let pool = sakka_db::test_support::pool().await;

    let (config, _gate) = super::load_configuration(project.path(), &pool)
        .await
        .unwrap();

    assert_eq!(config.git.token.as_deref(), Some("before"));
    let mode = std::fs::metadata(&secrets).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
}
