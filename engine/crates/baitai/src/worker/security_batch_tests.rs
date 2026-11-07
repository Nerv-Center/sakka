//! Worker URL proof: untrusted job data must be rejected before socket I/O.

use super::*;

#[test]
fn a_job_url_cannot_make_the_worker_contact_a_private_host() {
    let client = Client::new("https://hub.example".into(), None, "worker-key".into(), &[]).unwrap();
    let job = Job {
        id: 42,
        claim_token: None,
        media_filename: "space/photo.png".into(),
        kind: JobKind::Jxl,
        quality: 80,
        video: None,
        blender: None,
        download_url: "http://127.0.0.1:65535/private".into(),
        outputs: vec![],
    };
    let error = client.download(&job).unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("untrusted media origin"),
        "worker attempted a socket request before rejecting the URL: {message}"
    );
}

#[test]
fn a_configured_media_origin_accepts_only_its_capabilities() {
    let client = Client::new(
        "https://hub.example".into(),
        Some("https://media.example/api".into()),
        "worker-key".into(),
        &[],
    )
    .unwrap();
    assert_eq!(
        client
            .media_cap_url("https://media.example/api/media-cap/Abc123")
            .unwrap(),
        "https://media.example/api/media-cap/Abc123"
    );
    assert_eq!(
        client.media_cap_url("/media-cap/Abc123").unwrap(),
        "https://media.example/api/media-cap/Abc123"
    );
    for url in [
        "https://media.example.evil.test/api/media-cap/Abc123",
        "https://media.example/api/private",
        "https://media.example/api/media-cap/Abc123?next=http://localhost/",
        "https://media.example/api/media-cap/Abc123/extra",
        "//127.0.0.1/media-cap/Abc123",
    ] {
        assert!(client.media_cap_url(url).is_err(), "accepted {url}");
    }
}

#[test]
fn direct_worker_resolves_relative_caps_on_its_api_base() {
    let client = Client::new(
        "https://sakka.example/api".into(),
        None,
        "worker-key".into(),
        &[],
    )
    .unwrap();
    assert_eq!(
        client.media_cap_url("/media-cap/Abc123").unwrap(),
        "https://sakka.example/api/media-cap/Abc123"
    );
    assert!(
        client
            .media_cap_url("https://sakka.example/api/media-cap/Abc123")
            .is_err()
    );
}
