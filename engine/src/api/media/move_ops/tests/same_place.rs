//! Two storages can be the same place: every local storage uses the media
//! folder of the project. A move between them must not delete the only copy.

use super::unchanged::{BYTES, Setup, assert_source_kept};
use axum::http::StatusCode;
use sakka_db::media::{self, uploads};
use sakka_media::local::LocalBackend;
use std::sync::Arc;

/// `a.mov` and `b.mov` with thumbnails on `local`, and `other` over the same
/// folder.
async fn one_folder() -> Setup {
    let mut setup = Setup::new().await;
    // The backend adds the `media` folder itself.
    let folder = LocalBackend::new(setup.tmp.path());
    Arc::get_mut(&mut setup.state)
        .expect("state not shared yet")
        .media_backends
        .insert("other".into(), Arc::new(folder));
    for name in ["a.mov", "b.mov"] {
        setup.add(name).await;
        let thumbnail = sakka_media::variants::thumbnail_path(name);
        let local = setup.state.backend("local").unwrap();
        local
            .upload(&thumbnail, b"picture", "image/jpeg")
            .await
            .unwrap();
    }
    setup
}

async fn assert_readable(setup: &Setup, name: &str, storage: &str) {
    let pool = &setup.state.pool;
    let row = media::find(pool, name).await.unwrap().unwrap();
    assert_eq!(row.backend, storage, "{name}");
    assert!(!uploads::read_blocked(pool, name).await.unwrap(), "{name}");
    let backend = setup.state.backend(storage).unwrap();
    assert_eq!(backend.get(name).await.unwrap(), BYTES, "{name}");
    let thumbnail = sakka_media::variants::thumbnail_path(name);
    let picture = backend.get(&thumbnail).await.unwrap();
    assert_eq!(picture, b"picture", "{name}");
}

#[tokio::test]
async fn a_move_between_two_storages_in_one_folder_keeps_the_files() {
    for names in [vec!["a.mov"], vec![]] {
        let setup = one_folder().await;
        let moved = if names.is_empty() {
            vec!["a.mov", "b.mov"]
        } else {
            names.clone()
        };
        // There and back again.
        for (source, destination) in [("local", "other"), ("other", "local")] {
            let answer = setup
                .migrate(serde_json::json!({
                    "source": source, "destination": destination, "filenames": names,
                    "delete_source": true,
                }))
                .await;
            assert_eq!(answer["migrated"], moved.len(), "{answer}");
            assert_source_kept(&answer, &moved);
            for name in &moved {
                assert_readable(&setup, name, destination).await;
                assert!(setup.has_record(name).await, "{name}");
            }
        }
        assert_readable(&setup, "b.mov", "local").await;
    }
}

#[tokio::test]
async fn a_file_moved_within_one_folder_can_be_renamed_and_deleted() {
    let setup = one_folder().await;
    let answer = setup
        .migrate(serde_json::json!({
            "source": "local", "destination": "other", "filenames": ["a.mov"],
            "delete_source": true,
        }))
        .await;
    assert_source_kept(&answer, &["a.mov"]);
    let body = serde_json::json!({"from": "a.mov", "to": "news/a.mov"});
    assert_eq!(setup.post("/admin/media/move", body).await, StatusCode::OK);
    let other = setup.state.backend("other").unwrap();
    assert_eq!(other.get("news/a.mov").await.unwrap(), BYTES);

    // Deleting the old name, which has a record, leaves the moved file.
    setup.delete("a.mov").await;
    assert_eq!(other.get("news/a.mov").await.unwrap(), BYTES);
    assert_readable(&setup, "b.mov", "local").await;
}
