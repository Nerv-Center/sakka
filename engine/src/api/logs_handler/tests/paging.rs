use super::*;
use sakka_content::dates::now_seconds;
use serde_json::json;

async fn pages(f: &Fixture, query: &str) -> Vec<Value> {
    let mut current = query.to_string();
    let mut all = Vec::new();
    for page in 0..100 {
        let body = f.ok(&current).await;
        assert_eq!(body["failed"], json!([]));
        if page > 0 {
            assert!(body["total"].is_null() && body["totals"].is_null());
        }
        all.extend_from_slice(body["entries"].as_array().unwrap());
        if body["next_cursor"].is_null() {
            return all;
        }
        current = next(query, &body);
    }
    panic!("pagination did not terminate")
}

#[tokio::test]
async fn tied_rows_page_in_both_orders_without_duplicates_or_gaps() {
    let f = setup().await;
    let t = now_seconds() - 10;
    f.all_sources(t).await;
    f.audit(t - 1).await;
    let desc = pages(&f, "q=mk-77&limit=1").await;
    assert_eq!(
        categories(&desc),
        ["encode", "honeypot", "firewall", "audit", "audit"]
    );
    assert_eq!(desc[0]["at"], t * 1_000);
    assert_eq!(pages(&f, "q=mk-77&limit=2").await, desc);
    assert_eq!(
        pages(&f, "q=mk-77&limit=1&order=asc").await,
        desc.into_iter().rev().collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn a_list_freezes_time_and_the_maximum_audit_id() {
    let f = setup().await;
    let t = now_seconds();
    f.all_sources(t - 100).await;
    let first = f.ok("q=mk-77&days=1").await;
    assert_eq!(first["total"], 4);
    assert_eq!(first["encode_newest_only"], false);
    let list = first["list"].as_str().unwrap();
    f.audit(t).await;
    f.audit(t - 50).await;
    let later = now_seconds() + 2;
    logs::firewall_row(
        &f.state.firewall_pool,
        "192.0.2.3",
        "tor",
        "mk-77",
        None,
        later * 1_000_000,
    )
    .await;
    logs::honeypot_row(&f.state.pool, "192.0.2.4", "mk-77", later).await;
    visible_encode_job(&f, "blog/mk-77-later.png", "done", t - 50, Some(later)).await;
    for order in ["asc", "desc"] {
        let body = f
            .ok(&format!("q=mk-77&days=1&order={order}&list={list}"))
            .await;
        assert_eq!(body["total"], 4);
        assert_eq!(body["entries"].as_array().unwrap().len(), 4);
    }
}

#[tokio::test]
async fn retention_can_shorten_or_empty_the_last_page() {
    let f = setup().await;
    let t = now_seconds() - 1;
    let mut ids = Vec::new();
    for i in 0..6 {
        ids.push(f.audit(t - i * 86_400).await);
    }
    let query = "category=audit&q=mk-77&limit=2";
    let first = f.ok(query).await;
    let after = next(query, &first);
    sakka_db::audit::delete_older_than(&f.state.pool, 3)
        .await
        .unwrap();
    let short = f.ok(&after).await;
    assert_eq!(short["entries"].as_array().unwrap().len(), 1);
    assert_eq!(short["entries"][0]["audit"]["id"], ids[2]);
    assert!(short["next_cursor"].is_null());
    sakka_db::audit::delete_older_than(&f.state.pool, 2)
        .await
        .unwrap();
    let empty = f.ok(&after).await;
    assert_eq!(empty["entries"], json!([]));
    assert!(empty["next_cursor"].is_null());
}

#[tokio::test]
async fn severity_search_and_category_filter_before_pagination() {
    let f = setup().await;
    let t = now_seconds() - 5;
    f.all_sources(t).await;
    logs::firewall_row(
        &f.state.firewall_pool,
        "192.0.2.5",
        "geo",
        "mk-77",
        None,
        (t - 1) * 1_000_000,
    )
    .await;
    logs::firewall_row(
        &f.state.firewall_pool,
        "192.0.2.6",
        "vpn",
        "mk-77",
        None,
        (t - 2) * 1_000_000,
    )
    .await;
    for (severity, expected) in [
        ("error", vec!["encode", "firewall"]),
        ("warning", vec!["honeypot", "firewall"]),
        ("notice", vec!["firewall"]),
        ("info", vec!["audit"]),
    ] {
        let body = f.ok(&format!("q=mk-77&severity={severity}")).await;
        let entries = body["entries"].as_array().unwrap();
        assert_eq!(categories(entries), expected);
        assert!(entries.iter().all(|e| e["severity"] == severity));
        assert_eq!(body["total"], entries.len());
    }
    for (q, category) in [
        ("198.51.100.9", "audit"),
        ("NZ", "firewall"),
        ("mk-77-agent", "honeypot"),
        ("disk", "encode"),
        ("50%25", "firewall"),
    ] {
        let body = f.ok(&format!("q={q}")).await;
        assert_eq!(categories(body["entries"].as_array().unwrap()), [category]);
    }
}

#[tokio::test]
async fn total_counts_the_window_and_totals_all_visible_sources() {
    let f = setup().await;
    let t = now_seconds() - 10;
    f.all_sources(t).await;
    f.audit(t - 3 * 86400).await;
    let q = "category=audit&q=mk-77&days=1&limit=1&totals=1";
    let first = f.ok(q).await;
    assert_eq!(first["total"], 1);
    assert!(first["totals"]["audit"].as_i64().unwrap() >= 2);
    for category in ["encode", "honeypot", "firewall"] {
        assert_eq!(first["totals"][category], 1);
    }
    assert!(f.ok("category=audit").await["totals"].is_null());
    let last = f.ok(&next(q, &first)).await;
    assert!(last["total"].is_null() && last["totals"].is_null());
}

#[tokio::test]
async fn invalid_filters_and_mismatched_cursors_are_bad_requests() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    let first = f.ok("q=mk-77&limit=1").await;
    for q in [
        "days=2".into(),
        "severity=info,info".into(),
        "q=mk%0077".into(),
        format!("q={}", "a".repeat(201)),
        next("q=other", &first),
    ] {
        let (status, body) = get(&f.app, &f.admin.1, &q).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert!(body["error"].is_string(), "{body}");
    }
}

#[tokio::test]
async fn a_list_opened_for_one_category_reads_the_others() {
    let f = setup().await;
    f.all_sources(now_seconds() - 10).await;
    let first = f.ok("category=firewall&q=mk-77").await;
    assert_eq!(
        categories(first["entries"].as_array().unwrap()),
        ["firewall"]
    );
    let list = first["list"].as_str().unwrap();
    for category in ["audit", "honeypot", "encode"] {
        let body = f
            .ok(&format!("category={category}&q=mk-77&list={list}"))
            .await;
        assert_eq!(categories(body["entries"].as_array().unwrap()), [category]);
        assert_eq!(body["total"], 1);
    }
}
