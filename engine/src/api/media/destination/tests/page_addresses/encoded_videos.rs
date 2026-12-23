//! A published page plays a video from the addresses it links once the
//! video's encode is done.

use super::*;

const WORKER: &str = "synthetic-worker-token";

/// An MP4 by its first bytes, which is all an upload checks.
fn video(text: &str) -> Vec<u8> {
    [b"\0\0\0\x18ftypmp42".as_slice(), text.as_bytes()].concat()
}

impl Site {
    /// Upload a video to the local storage for the space `news` and wait until the work the upload
    /// started is done, which holds the file name.
    async fn upload_video(&self, filename: &str, data: &[u8]) {
        let mut body = [text_part("space", "news"), text_part("backend", "local")]
            .concat()
            .into_bytes();
        body.extend_from_slice(
            format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; \
                 filename=\"{filename}\"\r\n\r\n"
            )
            .as_bytes(),
        );
        body.extend_from_slice(data);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        let response = self
            .router
            .clone()
            .oneshot(request(&self.session, Body::from(body)))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        tokio::time::timeout(sakka_db::test_support::HANG_LIMIT, async {
            while sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM media_uploads")
                .fetch_one(&self.state.pool)
                .await
                .unwrap()
                != 0
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the upload releases its file name");
    }

    /// Send a request as the encoding worker.
    async fn worker(&self, method: &str, path: &str, claim: &str, body: Vec<u8>) -> String {
        let request = Request::builder()
            .method(method)
            .uri(format!("/v1/baitai/jobs/{path}"))
            .header("authorization", format!("Bearer {WORKER}"))
            .header("x-baitai-claim", claim)
            .body(Body::from(body))
            .unwrap();
        let (status, text) = answer(self.router.clone().oneshot(request).await.unwrap()).await;
        assert!(status.is_success(), "{method} {path}: {status} {text}");
        text
    }

    /// The status and bytes of a public address for a visitor.
    async fn visit(&self, address: &str) -> (StatusCode, Vec<u8>) {
        let response = crate::serve::test_public_site(self.state.clone())
            .oneshot(get_request(address, None))
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024).await.unwrap();
        (status, bytes.to_vec())
    }

    /// Run the queued encode as a worker does, storing `outputs`.
    async fn encode(&self, outputs: &[(&str, &[u8])]) {
        let next = self.worker("GET", "next?kinds=video", "", Vec::new()).await;
        let next: baitai_types::NextJobResponse = serde_json::from_str(&next).unwrap();
        let job = next.job.expect("the upload queued an encode");
        let formats: Vec<_> = job
            .outputs
            .iter()
            .map(|output| output.format.as_str())
            .collect();
        let expected: Vec<_> = outputs.iter().map(|(format, _)| *format).collect();
        assert_eq!(formats, expected);
        let claim = job.claim_token.expect("a claimed job");
        for (format, data) in outputs {
            let path = format!("{}/variant/{format}", job.id);
            self.worker("PUT", &path, &claim, data.to_vec()).await;
        }
        let path = format!("{}/complete", job.id);
        self.worker("POST", &path, &claim, Vec::new()).await;
    }
}

#[tokio::test]
async fn a_published_video_plays_after_its_encode() {
    let site = Site::new().await;
    let pool = &site.state.pool;
    sqlx::query("UPDATE spaces SET backend_name = 'local' WHERE slug = 'news'")
        .execute(pool)
        .await
        .unwrap();
    for (setting, value) in [
        (sakka_db::settings::MEDIA_CONVERT_VIDEO_AV1, "true"),
        (sakka_db::settings::MEDIA_CONVERT_VIDEO_THUMBNAILS, "false"),
    ] {
        sakka_db::settings::set(pool, setting, value).await.unwrap();
    }
    let (owner, _) = create_test_user(pool, "worker-owner", sakka_db::users::Role::Admin).await;
    let hash = crate::api::auth::sha256_hex(WORKER);
    sakka_db::api_tokens::create(pool, owner, "worker", &hash, "baitai", None)
        .await
        .unwrap();

    let original = video("original");
    site.upload_video("clip.mp4", &original).await;
    let row = sakka_db::media::find(pool, "news/clip.mp4")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(row.backend, "local");
    let (mp4, av1) = (video("mp4 encode"), video("av1 encode"));
    site.encode(&[("mp4", mp4.as_slice()), ("av1", av1.as_slice())])
        .await;

    let (_, page) = site.publish("#media(\"news/clip.mp4\")").await;
    let sources: Vec<&str> = page
        .split("<source src=\"")
        .skip(1)
        .map(|rest| rest.split('"').next().unwrap())
        .collect();
    assert_eq!(sources.len(), 3, "{page}");
    for (address, expected) in sources.iter().zip([&av1, &mp4, &original]) {
        let (status, bytes) = site.visit(address).await;
        assert_eq!(status, StatusCode::OK, "{address}");
        assert_eq!(&bytes, expected, "{address}");
    }

    // The same page once the encodes are no longer those of the video.
    sqlx::query("DELETE FROM automatic_video_variants")
        .execute(pool)
        .await
        .unwrap();
    for address in &sources[..2] {
        assert_eq!(site.visit(address).await.0, StatusCode::NOT_FOUND);
    }
    assert_eq!(site.visit(sources[2]).await, (StatusCode::OK, original));
}
