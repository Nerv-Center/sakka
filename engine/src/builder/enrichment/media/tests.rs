use super::*;
use sakka_db::media::MediaRow;
use serde_json::json;

const CDN: &str = "https://cdn.example/files";

#[tokio::test]
async fn backgrounds_and_decorations_use_the_storage_of_each_file() {
    let pool = sakka_db::test_support::pool().await;
    for (filename, backend, is_private) in [
        ("top (1).png", "cold", false),
        ("loop.mp4", "local", false),
        ("leaf.png", "cold", false),
        ("secret.png", "cold", true),
    ] {
        let row = MediaRow {
            filename: filename.into(),
            content_type: "image/png".into(),
            size: 1,
            sha256: format!("sha-{filename}"),
            uploaded_at: 1,
            uploaded_by: None,
            backend: backend.into(),
            is_private,
            probe_json: None,
        };
        sakka_db::media::upsert(&pool, &row).await.unwrap();
    }
    let config: sakka_content::config::MediaConfig = toml::from_str(&format!(
        "[backends.local]\ntype = 'local'\n\
         [backends.cold]\ntype = 's3'\npublic_url = '{CDN}'\n"
    ))
    .unwrap();
    let addresses = MediaAddresses::new("https://site.example", &config);
    let mut scopes = json!({
        "default": {
            "effect": "none",
            "backdrop": {"image": "top (1).png", "video": "loop.mp4", "mode": "fixed"},
        },
        "space.news": [
            {"url": "/media/leaf.png", "filename": "leaf.png"},
            {"url": "/media/secret.png"},
            {"url": "https://other.example/leaf.png"},
            {"url": "", "visible": false},
        ],
    });

    correct_addresses(scopes.as_object_mut().unwrap(), &pool, &addresses)
        .await
        .unwrap();

    assert_eq!(
        scopes,
        json!({
            "default": {
                "effect": "none",
                "backdrop": {
                    "image": format!("{CDN}/top (1).png"),
                    "video": "loop.mp4",
                    "mode": "fixed",
                },
            },
            "space.news": [
                {"url": format!("{CDN}/leaf.png"), "filename": "leaf.png"},
                {"url": "/media/secret.png"},
                {"url": "https://other.example/leaf.png"},
                {"url": "", "visible": false},
            ],
        })
    );
}

#[tokio::test]
async fn nothing_is_looked_up_without_a_remote_storage() {
    let pool = sakka_db::test_support::pool().await;
    sqlx::query("ALTER TABLE media_metadata RENAME TO media_metadata_unavailable")
        .execute(&pool)
        .await
        .unwrap();
    let addresses = MediaAddresses::new("https://site.example", &Default::default());
    let mut scopes = json!({"space.news": [{"url": "/media/leaf.png"}]});
    let before = scopes.clone();
    correct_addresses(scopes.as_object_mut().unwrap(), &pool, &addresses)
        .await
        .unwrap();
    assert_eq!(scopes, before);
}
