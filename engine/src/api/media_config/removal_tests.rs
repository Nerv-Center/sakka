//! Removing a storage definition must leave every live file and space reachable.

use super::test_server::{BASE, Server, send, send_to, server};
use crate::api::media::destination::lease::DestinationLease;
use axum::http::StatusCode;
use serde_json::json;

const BOTH: &str = "[media.backends.local]\ntype='local'\n[media.backends.archive]\ntype='local'\n";

// The child started before archive was configured. It must still notice a transfer
// on a second process before waiting for that process to release its read gate.
pub(crate) async fn check_other_process(project: &std::path::Path) {
    let mut s = server(BASE).await;
    std::sync::Arc::get_mut(&mut s.state).unwrap().project_dir = project.to_owned();
    let (status, response) = send(&s, "DELETE", Some(json!({"name":"archive"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    let (status, response) = send(&s, "PUT", Some(json!({"name":"archive","type":"local"}))).await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
}

async fn refuse(server: &Server, name: &str, status: StatusCode) {
    let path = server.tmp.path().join("sakka.toml");
    let before = std::fs::read(&path).unwrap();
    let (actual, response) = send(server, "DELETE", Some(json!({"name":name}))).await;
    assert_eq!(actual, status, "{response}");
    assert_eq!(std::fs::read(path).unwrap(), before);
}

#[tokio::test]
async fn the_only_backend_and_unknown_names_keep_their_errors() {
    let only = server(BASE).await;
    let _writer = DestinationLease::shared(only.tmp.path(), "local")
        .await
        .unwrap();
    refuse(&only, "local", StatusCode::BAD_REQUEST).await;
    let s = server(&format!("{BASE}{BOTH}")).await;
    refuse(&s, "unknown", StatusCode::BAD_REQUEST).await;
}

#[tokio::test]
async fn the_selected_backend_and_the_last_working_destination_stay_configured() {
    let s = server(&format!("{BASE}{BOTH}")).await;
    refuse(&s, "local", StatusCode::CONFLICT).await;
    for selected in ["archive", "missing"] {
        let s = server(&format!(
            "{BASE}[media]\ndefault_upload_backend='{selected}'\n{BOTH}"
        ))
        .await;
        refuse(&s, "archive", StatusCode::CONFLICT).await;
    }
}

#[tokio::test]
async fn tracked_media_prevents_local_and_object_storage_removal() {
    for kind in ["local", "s3"] {
        let config = format!(
            "{BASE}[media.backends.local]\ntype='local'\n[media.backends.archive]\ntype='{kind}'\npublic_url='https://media.example'\n"
        );
        let s = server(&config).await;
        sqlx::query(
            "INSERT INTO media (filename,content_type,size,sha256,uploaded_at,backend)
                     VALUES ('kept.png','image/png',4,'test',1,'archive')",
        )
        .execute(&s.state.pool)
        .await
        .unwrap();
        refuse(&s, "archive", StatusCode::CONFLICT).await;
        let row = sakka_db::media::find(&s.state.pool, "kept.png")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(row.backend, "archive");
    }
}

#[tokio::test]
async fn a_space_must_release_its_explicit_media_url_backend_before_removal() {
    let s = server(&format!("{BASE}{BOTH}")).await;
    sqlx::query("INSERT INTO spaces (slug, name) VALUES ('news','News')")
        .execute(&s.state.pool)
        .await
        .unwrap();
    let update = |name| {
        send_to(
            &s,
            "PUT",
            "/spaces/news",
            Some(json!({"backend_name":name})),
        )
    };
    let (status, response) = update("archive").await;
    assert_eq!(status, StatusCode::OK, "{response}");
    refuse(&s, "archive", StatusCode::CONFLICT).await;
    let (status, response) = update("").await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let (status, response) = send(&s, "DELETE", Some(json!({"name":"archive"}))).await;
    assert_eq!(status, StatusCode::OK, "{response}");
    let (status, response) = update("archive").await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    assert!(
        sakka_db::spaces::get(&s.state.pool, "news")
            .await
            .unwrap()
            .unwrap()
            .backend_name
            .is_none()
    );
}

#[tokio::test]
async fn a_rolled_back_removal_does_not_hide_the_restored_backend() {
    let s = server(&format!("{BASE}{BOTH}")).await;
    let project = s.tmp.path();
    let path = project.join("sakka.toml");
    let gate = crate::mutation_store::recovery::acquire(project, &s.state.pool)
        .await
        .unwrap();
    // The file is already replaced while a journaled transaction is undecided.
    std::fs::write(&path, BASE).unwrap();
    let remove = send(&s, "DELETE", Some(json!({"name":"archive"})));
    tokio::pin!(remove);
    tokio::select! {
        result = &mut remove => panic!("read tentative settings: {result:?}"),
        result = tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            while crate::mutation_store::gate_observe::counts(project).exclusive_waiting == 0 {
                tokio::task::yield_now().await;
            }
        }) => result.expect("removal should wait for the settings transaction"),
    }
    std::fs::write(&path, format!("{BASE}{BOTH}")).unwrap();
    drop(gate);
    let (status, response) = remove.await;
    assert_eq!(status, StatusCode::OK, "{response}");
}

#[tokio::test]
async fn space_assignment_and_deletion_serialize_in_both_orders() {
    use crate::mutation_store::{gate_observe, recovery};
    use tokio::time::timeout;

    for remove_first in [true, false] {
        let s = server(&format!("{BASE}{BOTH}")).await;
        sqlx::query("INSERT INTO spaces (slug, name) VALUES ('news','News')")
            .execute(&s.state.pool)
            .await
            .unwrap();
        let path = s.tmp.path();
        let held = recovery::read(path, &s.state.pool).await.unwrap();
        let request = async |delete: bool| {
            if delete {
                send(&s, "DELETE", Some(json!({"name":"archive"}))).await
            } else {
                send_to(
                    &s,
                    "PUT",
                    "/spaces/news",
                    Some(json!({"backend_name":"archive"})),
                )
                .await
            }
        };
        let wait_for = |n| async move {
            while gate_observe::counts(path).exclusive_waiting < n {
                tokio::task::yield_now().await;
            }
        };
        let race = async {
            tokio::join!(
                request(remove_first),
                async {
                    wait_for(1).await;
                    request(!remove_first).await
                },
                async {
                    wait_for(2).await;
                    drop(held);
                },
            )
        };
        let (first, second, ()) = timeout(sakka_db::test_support::HANG_LIMIT, race)
            .await
            .expect("both settings requests should queue behind the same gate");
        assert_eq!(first.0, StatusCode::OK, "{}", first.1);
        assert_eq!(second.0, StatusCode::CONFLICT, "{}", second.1);
        let assigned = sakka_db::spaces::get(&s.state.pool, "news")
            .await
            .unwrap()
            .unwrap()
            .backend_name;
        let site = sakka_content::config::SiteConfig::load(path).unwrap();
        assert_eq!(assigned.as_deref(), (!remove_first).then_some("archive"));
        assert_eq!(site.media.backends.contains_key("archive"), !remove_first);
    }
}

#[tokio::test]
async fn unpublished_reservation_keeps_its_backend() {
    let s = server(&format!("{BASE}{BOTH}")).await;
    sqlx::query(
        "INSERT INTO media (filename,content_type,size,sha256,uploaded_at,backend)
                 VALUES ('pending.png','image/png',0,'',1,'archive')",
    )
    .execute(&s.state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO media_uploads (filename,token,pending) VALUES ('pending.png','pending',TRUE)",
    )
    .execute(&s.state.pool)
    .await
    .unwrap();
    refuse(&s, "archive", StatusCode::CONFLICT).await;
}

#[tokio::test]
async fn a_writer_starting_after_the_first_check_blocks_queued_storage_changes() {
    use crate::api::media::destination::lease_named;
    use crate::mutation_store::{gate_observe, recovery};

    let s = server(&format!("{BASE}{BOTH}")).await;
    let project = s.tmp.path();
    let settings = project.join("sakka.toml");
    let before = std::fs::read(&settings).unwrap();
    let gate = recovery::read(project, &s.state.pool).await.unwrap();
    let edit = send(
        &s,
        "PUT",
        Some(json!({"name":"archive","type":"local","public_url":"https://changed.example"})),
    );
    let remove = send(&s, "DELETE", Some(json!({"name":"archive"})));
    let start_write = async {
        while gate_observe::counts(project).exclusive_waiting < 2 {
            tokio::task::yield_now().await;
        }
        let writer = lease_named(&s.state, &gate, "archive").await.unwrap();
        drop(gate);
        writer
    };
    let (edited, removed, _writer) =
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            tokio::join!(edit, remove, start_write)
        })
        .await
        .expect("both settings changes should queue before the writer starts");
    for (status, body) in [edited, removed] {
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
    }
    assert_eq!(std::fs::read(settings).unwrap(), before);
}

#[tokio::test]
async fn an_active_writer_blocks_removal_and_edits_even_before_publication() {
    let s = server(&format!("{BASE}{BOTH}")).await;
    let held = DestinationLease::shared(s.tmp.path(), "archive")
        .await
        .unwrap();
    let owner = held.clone();
    drop(held);
    refuse(&s, "archive", StatusCode::CONFLICT).await;
    let (status, _) = send(&s, "PUT", Some(json!({"name":"archive","type":"unknown"}))).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let (status, response) = send(
        &s,
        "PUT",
        Some(json!({
            "name":"archive","type":"local","public_url":"https://changed.example"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    drop(owner);
    let (status, response) = send(&s, "DELETE", Some(json!({"name":"archive"}))).await;
    assert_eq!(status, StatusCode::OK, "{response}");
}
