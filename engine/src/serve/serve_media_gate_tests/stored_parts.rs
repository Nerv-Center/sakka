//! `/media` sends the part of a local file that a `Range` header asks for, to
//! whoever may read the file, and never says that a browser's copy is current.

use super::remote_redirect::{Answer, Site};
use super::video_files::{encoded_video, made_from, store};
use super::*;
use axum::http::{HeaderName, header};

async fn ask(
    site: &Site,
    name: &str,
    user: Option<i64>,
    headers: &[(HeaderName, &'static str)],
) -> Answer {
    let mut request = site.request("GET", name, user).await;
    for (header, value) in headers {
        request
            .headers_mut()
            .insert(header, HeaderValue::from_static(value));
    }
    site.send(request).await
}

/// Ask for parts of `name`, whose bytes are `bytes`.
async fn assert_parts(site: &Site, name: &str, bytes: &[u8], user: Option<i64>) {
    let size = bytes.len();
    for (range, part) in [
        ("bytes=2-5", 2..6),
        ("bytes=-3", size - 3..size),
        ("bytes=4-", 4..size),
        ("bytes=1-9999", 1..size),
    ] {
        let (status, headers, body) = ask(site, name, user, &[(header::RANGE, range)]).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT, "{range} of {name}");
        assert_eq!(body, &bytes[part.clone()], "{range} of {name}");
        assert_eq!(
            headers[header::CONTENT_RANGE],
            format!("bytes {}-{}/{size}", part.start, part.end - 1)
        );
        assert_eq!(headers[header::CONTENT_LENGTH], part.len().to_string());
        assert_unkept(&headers, user);
    }
    let beyond = ask(site, name, user, &[(header::RANGE, "bytes=9999-")]).await;
    assert_eq!(beyond.0, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(beyond.1[header::CONTENT_RANGE], format!("bytes */{size}"));
    assert!(beyond.2.is_empty());
    assert_unkept(&beyond.1, user);
}

/// Nothing in the headers lets a browser ask whether its copy is current, and
/// a private file (one asked for by a `user`) is not stored at all.
fn assert_unkept(headers: &axum::http::HeaderMap, user: Option<i64>) {
    assert!(!headers.contains_key(header::LAST_MODIFIED));
    assert!(!headers.contains_key(header::ETAG));
    assert_eq!(
        headers
            .get(header::CACHE_CONTROL)
            .map(|value| value.to_str().unwrap()),
        user.map(|_| "private, no-store")
    );
}

#[tokio::test]
async fn a_range_gets_that_part_of_a_video_and_its_encodes() {
    let site = Site::new().await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    assert_parts(&site, "clip.mov", b"clip.mov", None).await;
    for file in made_from("clip.mov") {
        assert_parts(&site, &file, file.as_bytes(), None).await;
    }
    let answer = ask(
        &site,
        ".variants/clip.mov.mp4",
        None,
        &[(header::RANGE, "bytes=0-1")],
    )
    .await;
    assert_eq!(answer.1[header::CONTENT_TYPE], "video/mp4");
}

#[tokio::test]
async fn a_range_of_a_private_file_needs_the_right_to_read_it() {
    let site = Site::new().await;
    encoded_video(&site, "own.mp4", site.uploader, true).await;
    encoded_video(&site, "vault/film.mp4", site.uploader, false).await;
    let missing = site.get("missing.png", None).await;
    for (video, reader, refused) in [
        ("own.mp4", site.uploader, site.member),
        ("vault/film.mp4", site.member, site.uploader),
    ] {
        for file in made_from(video).into_iter().chain([video.to_owned()]) {
            assert_parts(&site, &file, file.as_bytes(), Some(reader)).await;
            for user in [None, Some(refused), Some(site.outsider)] {
                for headers in [
                    [(header::RANGE, "bytes=2-5")],
                    [(header::RANGE, "bytes=9999-")],
                    [(header::IF_NONE_MATCH, "*")],
                    [(header::IF_MATCH, "\"other\"")],
                ] {
                    let answer = ask(&site, &file, user, &headers).await;
                    assert_eq!(answer, missing, "{file} for {user:?}");
                }
            }
        }
    }
}

#[tokio::test]
async fn other_requests_get_the_whole_file() {
    let site = Site::new().await;
    encoded_video(&site, "own.mp4", site.uploader, true).await;
    let user = Some(site.uploader);
    let later = "Fri, 01 Jan 2100 00:00:00 GMT";
    let earlier = "Thu, 01 Jan 1970 00:00:01 GMT";
    for headers in [
        vec![],
        vec![(header::RANGE, "bytes=0-1,3-4")],
        vec![(header::RANGE, "lines=0-1")],
        vec![(header::RANGE, "bytes=0-1"), (header::IF_RANGE, "\"old\"")],
        vec![(header::IF_NONE_MATCH, "*")],
        vec![(header::IF_MODIFIED_SINCE, later)],
        vec![(header::IF_MATCH, "\"old\"")],
        vec![(header::IF_UNMODIFIED_SINCE, earlier)],
    ] {
        let (status, answered, body) = ask(&site, "own.mp4", user, &headers).await;
        assert_eq!(status, StatusCode::OK, "{headers:?}");
        assert_eq!(body, b"own.mp4", "{headers:?}");
        assert_eq!(answered[header::CONTENT_LENGTH], "7");
        assert_unkept(&answered, user);
    }
    let request = site.request("HEAD", "own.mp4", user).await;
    let (status, headers, body) = site.send(request).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(headers[header::CONTENT_LENGTH], "7");
    assert!(body.is_empty());
}

#[tokio::test]
async fn a_range_of_a_picture_is_of_the_format_the_browser_takes() {
    let site = Site::new().await;
    store(&site, "shot.png").await;
    let webp = sakka_media::variants::image_variant_paths("shot.png").webp;
    store(&site, &webp).await;
    for (accept, content_type, name) in [
        ("image/avif,image/webp", "image/webp", webp.as_str()),
        ("image/avif", "image/png", "shot.png"),
    ] {
        let headers = [(header::ACCEPT, accept), (header::RANGE, "bytes=0-6")];
        let (status, headers, body) = ask(&site, "shot.png", None, &headers).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT);
        assert_eq!(body, &name.as_bytes()[..7]);
        assert_eq!(headers[header::CONTENT_TYPE], content_type);
        assert_eq!(headers[header::VARY], "Accept");
    }
}

#[tokio::test]
async fn a_range_is_not_compressed_by_the_full_server() {
    let site = Site::new().await;
    encoded_video(&site, "clip.mov", site.uploader, false).await;
    let bytes = b"0123456789".repeat(100);
    let path = site.state.project_dir.join("media/clip.mov");
    tokio::fs::write(path, &bytes).await.unwrap();
    for (range, status, encoding) in [
        (None, StatusCode::OK, Some("gzip")),
        (Some("bytes=105-604"), StatusCode::PARTIAL_CONTENT, None),
    ] {
        let mut request = site.request("GET", "clip.mov", None).await;
        let peer: std::net::SocketAddr = "192.0.2.7:4311".parse().unwrap();
        request
            .extensions_mut()
            .insert(axum::extract::ConnectInfo(peer));
        let headers = request.headers_mut();
        headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static("gzip"));
        if let Some(range) = range {
            headers.insert(header::RANGE, HeaderValue::from_static(range));
        }
        let server = crate::serve::web_config::outer(
            crate::serve::test_public_site(site.state.clone()),
            site.state.clone(),
            axum::http::HeaderMap::new(),
            Vec::new(),
            &Default::default(),
        )
        .into_router();
        let response = tower::ServiceExt::oneshot(server, request).await.unwrap();
        assert_eq!(response.status(), status, "{range:?}");
        let answered = response.headers();
        let encoded = answered
            .get(header::CONTENT_ENCODING)
            .map(|value| value.to_str().unwrap());
        assert_eq!(encoded, encoding, "{range:?}");
        if range.is_some() {
            assert_eq!(answered[header::CONTENT_RANGE], "bytes 105-604/1000");
            assert_eq!(answered[header::CONTENT_LENGTH], "500");
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            assert_eq!(body, &bytes[105..605]);
        }
    }
}
