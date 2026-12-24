//! A storage move whose browser went away goes on to its last file.

use super::unchanged::{BYTES, Setup};
use crate::api::auth::credential_race_tests::install;
use crate::api::media::destination::lease::DestinationLease;
use crate::api::rbac_http_test::post_request;
use sakka_db::media::{self, uploads};
use sakka_db::test_support::HANG_LIMIT;
use tower::ServiceExt;

#[tokio::test]
async fn a_storage_move_ends_and_frees_everything_after_its_browser_left() {
    const NAMES: [&str; 3] = ["a.mov", "b.mov", "c.mov"];
    let setup = Setup::new().await;
    for name in NAMES {
        setup.add(name).await;
    }
    let (started, resume) = install("media-migrate-file-committed", "mutation-operator");
    let body = serde_json::json!({
        "source": "local", "destination": "other", "filenames": NAMES, "delete_source": true,
    });
    let request = post_request("/admin/media/migrate", Some(&setup.session), body);
    let app = crate::api::router(setup.state.clone());
    let request = tokio::spawn(app.oneshot(request));
    tokio::time::timeout(HANG_LIMIT, started)
        .await
        .expect("the first file is moved")
        .unwrap();
    request.abort();
    assert!(request.await.unwrap_err().is_cancelled());
    resume.send(()).unwrap();

    let pool = &setup.state.pool;
    let project = setup.tmp.path();
    tokio::time::timeout(HANG_LIMIT, async {
        while media::find(pool, "c.mov").await.unwrap().unwrap().backend != "other" {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        // The move holds both storages until it has ended.
        for storage in ["local", "other"] {
            while DestinationLease::exclusive(project, storage).await.is_err() {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
        drop(
            crate::mutation_store::recovery::acquire(project, pool)
                .await
                .unwrap(),
        );
    })
    .await
    .expect("the move ends");
    let local = setup.state.backend("local").unwrap();
    let other = setup.state.backend("other").unwrap();
    for name in NAMES {
        assert!(local.get(name).await.is_err(), "{name}");
        assert_eq!(other.get(name).await.unwrap(), BYTES, "{name}");
        assert!(!uploads::read_blocked(pool, name).await.unwrap(), "{name}");
    }
}
