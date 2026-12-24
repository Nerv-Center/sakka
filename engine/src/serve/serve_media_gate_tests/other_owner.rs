//! An upload gets another name when an earlier file of its name belonged to
//! somebody else, so that the uploader can open the new file.

use super::left_version::Site;
use super::*;
use axum::body::Body;
use axum::http::{Method, header};
use sakka_db::users::{self, Role};
use tower::ServiceExt;

const NAME: &str = "report.pdf";
const NEXT: &str = "report-2.pdf";
const BYTES: &[u8] = b"%PDF-1.4 the new report";

/// Upload `report.pdf` as an administrator after a file of that name belonged
/// to another account, which is still there or was deleted.
async fn upload_after_another_account(deleted: bool) {
    let site = Site::new(NAME).await;
    let pool = &site.state.pool;
    let mut others = Vec::new();
    for name in ["earlier", "colleague"] {
        let id = users::create(pool, name, "unused", Role::Admin);
        others.push(id.await.unwrap());
    }
    let earlier = others[0];
    sqlx::query("UPDATE media_uploads SET uploaded_by = $1")
        .bind(earlier)
        .execute(pool)
        .await
        .unwrap();
    if deleted {
        users::delete(pool, earlier).await.unwrap();
        others.remove(0);
    }

    let request = authed_request(&site.state, site.owner).await;
    let stored = site.send(request, NAME, "application/pdf", BYTES).await;
    assert_eq!(stored, NEXT);
    let row = sakka_db::media::find(pool, NEXT).await.unwrap().unwrap();
    assert_eq!(row.uploaded_by, Some(site.owner));
    assert!(!row.is_private);

    // The uploader decides who sees the file.
    let mut request = authed_request(&site.state, site.owner).await;
    *request.method_mut() = Method::PUT;
    *request.uri_mut() = format!("/media-visibility/{NEXT}").parse().unwrap();
    request.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    *request.body_mut() = Body::from(r#"{"is_private":true}"#);
    let answer = crate::api::local_router(site.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(answer.status(), StatusCode::OK);
    let request = authed_request(&site.state, site.owner).await;
    let (status, _, body) = site.read_with(request, NEXT).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, BYTES));
    for other in others {
        let request = authed_request(&site.state, other).await;
        let status = site.read_with(request, NEXT).await.0;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    assert_name_stays_reserved(&site, (!deleted).then_some(earlier)).await;
}

/// `report.pdf` still has the record of its earlier file and no new one.
async fn assert_name_stays_reserved(site: &Site, owner: Option<i64>) {
    let pool = &site.state.pool;
    let record: (String, Option<i64>, bool, bool) = sqlx::query_as(
        "SELECT token, uploaded_by, pending, verified FROM media_uploads WHERE filename = $1",
    )
    .bind(NAME)
    .fetch_one(pool)
    .await
    .unwrap();
    assert_eq!(record, ("earlier".to_owned(), owner, false, true));
    assert!(sakka_db::media::find(pool, NAME).await.unwrap().is_none());
}

#[tokio::test]
async fn an_administrator_can_open_a_file_named_like_one_of_another_account() {
    upload_after_another_account(false).await;
}

#[tokio::test]
async fn an_administrator_can_open_a_file_named_like_one_of_a_deleted_account() {
    upload_after_another_account(true).await;
}

#[tokio::test]
async fn a_file_of_the_instance_token_can_be_opened_when_its_name_was_used() {
    let mut site = Site::new(NAME).await;
    Arc::get_mut(&mut site.state)
        .expect("state not shared yet")
        .api_token_hash = Some(crate::api::auth::hash_password("test-global-token").unwrap());
    // What the token uploads has no owner.
    sqlx::query("UPDATE media_uploads SET uploaded_by = NULL")
        .execute(&site.state.pool)
        .await
        .unwrap();

    let mut request = anon_request();
    // The token is accepted only from a known address.
    request.extensions_mut().insert(crate::api::local_peer());
    request.headers_mut().insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer test-global-token"),
    );
    let stored = site.send(request, NAME, "application/pdf", BYTES).await;
    assert_eq!(stored, NEXT);
    let (status, _, body) = site.read_with(anon_request(), NEXT).await;
    assert_eq!((status, body.as_slice()), (StatusCode::OK, BYTES));
    assert_name_stays_reserved(&site, None).await;
}
