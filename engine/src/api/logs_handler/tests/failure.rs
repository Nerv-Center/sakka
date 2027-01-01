use super::*;
use crate::api::logs_handler::token;
use sakka_content::dates::{now, now_seconds};
use sakka_db::logs::LogCategory;
use serde_json::json;

async fn disable_firewall(f: &Fixture) {
    sqlx::query("ALTER TABLE connection_log RENAME TO connection_log_away")
        .execute(&f.state.firewall_pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_failed_source_is_omitted_even_after_recovery_until_a_new_list() {
    let f = setup().await;
    let t = now_seconds() - 10;
    f.all_sources(t).await;
    f.audit(t - 1).await;
    disable_firewall(&f).await;
    let q = "q=mk-77&totals=1&limit=1";
    let first = f.ok(q).await;
    assert_eq!(
        first["failed"],
        json!([{"category":"firewall","error":"Something went wrong on the server. Try again; if it repeats, check the server log."}])
    );
    assert_eq!(first["total"], 4);
    assert!(first["totals"].get("firewall").is_none());
    let list = token::decode_list(first["list"].as_str().unwrap(), now().as_millisecond()).unwrap();
    assert_eq!(list.skip, [LogCategory::Firewall]);
    sqlx::query("ALTER TABLE connection_log_away RENAME TO connection_log")
        .execute(&f.state.firewall_pool)
        .await
        .unwrap();
    let later = f.ok(&next("q=mk-77", &first)).await;
    assert_eq!(later["failed"], json!([]));
    assert_eq!(
        categories(later["entries"].as_array().unwrap()),
        ["honeypot", "audit", "audit"]
    );
    assert_eq!(f.ok(q).await["total"], 5);
}

#[tokio::test]
async fn replaying_a_page_after_recovery_preserves_later_failures() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    let first = f.ok("q=mk-77&limit=1").await;
    disable_firewall(&f).await;
    let second = f.ok(&next("q=mk-77&limit=1", &first)).await;
    assert_eq!(second["failed"][0]["category"], "firewall");
    sqlx::query("ALTER TABLE connection_log_away RENAME TO connection_log")
        .execute(&f.state.firewall_pool)
        .await
        .unwrap();
    let replay = format!(
        "q=mk-77&list={}&cursor={}",
        second["list"].as_str().unwrap(),
        first["next_cursor"].as_str().unwrap(),
    );
    let page = f.ok(&replay).await;
    assert_eq!(
        categories(page["entries"].as_array().unwrap()),
        ["honeypot", "audit"]
    );
    assert_eq!(page["failed"], json!([]));
    let reset = format!(
        "q=mk-77&list={}&cursor={}",
        first["list"].as_str().unwrap(),
        second["next_cursor"].as_str().unwrap(),
    );
    assert_eq!(
        get(&f.app, &f.admin.1, &reset).await.0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn a_main_database_failure_leaves_other_sources_readable() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    sqlx::query("ALTER TABLE honeypot_hits RENAME TO honeypot_hits_away")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let body = f.ok("q=mk-77&totals=1").await;
    assert_eq!(body["failed"][0]["category"], "honeypot");
    assert_eq!(body["total"], 3);
    assert_eq!(
        categories(body["entries"].as_array().unwrap()),
        ["encode", "firewall", "audit"]
    );
    assert!(body["totals"].get("honeypot").is_none());
    assert!(!body.to_string().contains("honeypot_hits"));
}

#[tokio::test]
async fn only_requested_sources_are_read_and_all_failing_returns_500() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    disable_firewall(&f).await;
    let body = f.ok("q=mk-77&category=honeypot").await;
    assert_eq!(body["failed"], json!([]));
    assert_eq!(
        categories(body["entries"].as_array().unwrap()),
        ["honeypot"]
    );
    let (status, error) = get(&f.app, &f.admin.1, "category=firewall").await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(!error.to_string().contains("connection_log"));
}

#[tokio::test]
async fn a_list_that_opens_without_its_audit_bound_leaves_audit_out() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    sqlx::query("ALTER TABLE audit_log RENAME TO audit_log_away")
        .execute(&f.state.pool)
        .await
        .unwrap();
    let body = f.ok("q=mk-77&category=firewall").await;
    assert_eq!(
        categories(body["entries"].as_array().unwrap()),
        ["firewall"]
    );
    assert_eq!(body["failed"].as_array().unwrap().len(), 1, "{body}");
    assert_eq!(body["failed"][0]["category"], "audit");
    let list = token::decode_list(body["list"].as_str().unwrap(), now().as_millisecond()).unwrap();
    assert_eq!(list.skip, [LogCategory::Audit]);
}
