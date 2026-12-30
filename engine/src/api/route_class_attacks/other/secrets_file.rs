//! A `.secrets.toml` the server cannot parse, as an interrupted write leaves
//! it. A settings save or a token command must never delete or shrink a
//! secrets file the server could not read: a failing test here means the
//! stored keys were lost. A project with no secrets file still loads.

use std::path::Path;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use sakka_content::config::{SecretsConfig, SiteConfig};
use sakka_db::users::Role;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::api::rbac_http_test::{create_test_user, make_state};

const TOKEN_HASH: &str = "fake-token-hash";
const GIT_TOKEN: &str = "fake-git-token";
const S3_ACCESS_KEY: &str = "fake-s3-access-key";
const S3_SECRET_KEY: &str = "fake-s3-secret-key";

/// The public half of a config with one S3 storage and one OIDC provider.
const PUBLIC_CONFIG: &str = r#"title = "Secrets file"
base_url = "http://localhost:8080"

[media.backends.main]
type = "s3"
endpoint = "https://s3.example.test"
bucket = "fake-bucket"
region = "us-east-1"

[[oidc]]
name = "fake-provider"
display_name = "Fake Provider"
issuer_url = "https://id.example.test"
client_id = "fake-client-id"
"#;

/// Longer than the rest of the secrets file together, and written last, so
/// half of the file ends inside this value and does not parse.
fn oidc_client_secret() -> String {
    "fake-oidc-client-secret-".repeat(30)
}

/// Save [`PUBLIC_CONFIG`] with every fake secret into `project`.
fn save_config_with_secrets(project: &Path) {
    std::fs::write(project.join("sakka.toml"), PUBLIC_CONFIG).expect("write sakka.toml");
    let mut config = SiteConfig::load(project).expect("load public config");
    config.api_token_hash = Some(TOKEN_HASH.into());
    config.git.token = Some(GIT_TOKEN.into());
    let backend = config
        .media
        .backends
        .get_mut("main")
        .expect("the S3 storage");
    backend.access_key = Some(S3_ACCESS_KEY.into());
    backend.secret_key = Some(S3_SECRET_KEY.into());
    config.oidc[0].client_secret = Some(oidc_client_secret());
    config.save(project).expect("save config with secrets");
}

/// Cut `.secrets.toml` to its first half and return the bytes left.
fn cut_secrets_file(project: &Path) -> Vec<u8> {
    let path = project.join(".secrets.toml");
    let whole = std::fs::read_to_string(&path).expect("read secrets file");
    toml::from_str::<SecretsConfig>(&whole).expect("the whole secrets file parses");
    let half = &whole[..whole.len() / 2];
    assert!(
        toml::from_str::<SecretsConfig>(half).is_err(),
        "the cut file must not parse"
    );
    std::fs::write(&path, half).expect("cut secrets file");
    half.as_bytes().to_vec()
}

/// The bytes of `.secrets.toml`, or `None` when the file is gone.
fn secrets_file(project: &Path) -> Option<Vec<u8>> {
    match std::fs::read(project.join(".secrets.toml")) {
        Ok(bytes) => Some(bytes),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => panic!("read secrets file: {error}"),
    }
}

#[tokio::test]
async fn a_settings_save_keeps_a_secrets_file_it_cannot_parse() {
    let project = TempDir::new().expect("project folder");
    let state = make_state(project.path()).await;
    let (operator_id, session) =
        create_test_user(&state.pool, "secrets-operator", Role::Admin).await;
    sakka_db::operators::grant(&state.pool, operator_id)
        .await
        .expect("operator grant");
    save_config_with_secrets(project.path());
    let cut = cut_secrets_file(project.path());

    // The title alone is stored in the database. `base_url` is stored in
    // `sakka.toml`, so this request saves the config files.
    let body = serde_json::json!({
        "site.title": "Renamed",
        "base_url": "http://localhost:9090",
    });
    let request = Request::builder()
        .method("PATCH")
        .uri("/settings/instance")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, format!("sakka_session={session}"))
        .body(Body::from(body.to_string()))
        .expect("request");
    let response = crate::api::local_router(state.clone())
        .oneshot(request)
        .await
        .expect("router");
    let status = response.status();

    assert!(
        !matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
        "the operator's request must reach the settings save, got {status}"
    );
    let kept = secrets_file(project.path());
    assert!(
        kept.is_some(),
        "the settings save ({status}) deleted .secrets.toml"
    );
    assert!(
        kept == Some(cut),
        "the settings save ({status}) changed .secrets.toml"
    );
}

#[test]
fn generating_a_token_keeps_the_other_secrets_when_the_secrets_file_cannot_be_parsed() {
    let project = TempDir::new().expect("project folder");
    save_config_with_secrets(project.path());
    let cut = cut_secrets_file(project.path());

    let result = crate::commands::token(project.path(), crate::cli::TokenAction::Generate);

    let kept = secrets_file(project.path()).expect("the token command deleted .secrets.toml");
    match result {
        Err(error) => assert!(
            kept == cut,
            "the token command failed ({error:#}) and changed .secrets.toml"
        ),
        Ok(()) => {
            let text = String::from_utf8_lossy(&kept);
            for secret in [
                S3_ACCESS_KEY.to_owned(),
                S3_SECRET_KEY.to_owned(),
                oidc_client_secret(),
            ] {
                assert!(
                    text.contains(&secret),
                    "the token command dropped a stored secret; the file now holds:\n{text}"
                );
            }
        }
    }
}

#[test]
fn loading_a_config_whose_secrets_file_cannot_be_parsed_fails() {
    let project = TempDir::new().expect("project folder");
    save_config_with_secrets(project.path());
    cut_secrets_file(project.path());

    assert!(
        SiteConfig::load(project.path()).is_err(),
        "the config loaded although .secrets.toml does not parse"
    );
}

#[test]
fn the_parse_error_for_a_secrets_file_names_the_line_but_not_its_content() {
    let project = TempDir::new().expect("project folder");
    std::fs::write(project.path().join("sakka.toml"), PUBLIC_CONFIG).expect("write sakka.toml");
    // The string on line 3 is never closed.
    let secrets =
        format!("api_token_hash = \"{TOKEN_HASH}\"\n[media]\naccess_key = \"{S3_ACCESS_KEY}\n");
    std::fs::write(project.path().join(".secrets.toml"), secrets).expect("write .secrets.toml");

    let error = SiteConfig::load(project.path())
        .expect_err("the config loaded although .secrets.toml does not parse");
    let message = format!("{error:#}");

    assert!(
        message.contains("line 3"),
        "the error does not name the line: {message}"
    );
    for secret in [TOKEN_HASH, S3_ACCESS_KEY] {
        assert!(
            !message.contains(secret),
            "the error quotes a value from .secrets.toml"
        );
    }
}

#[test]
fn loading_a_config_without_a_secrets_file_succeeds() {
    let project = TempDir::new().expect("project folder");
    std::fs::write(project.path().join("sakka.toml"), PUBLIC_CONFIG).expect("write sakka.toml");

    let config = SiteConfig::load(project.path()).expect("load without a secrets file");

    assert_eq!(config.api_token_hash, None);
    assert_eq!(config.setup_token_hash, None);
    assert_eq!(config.git.token, None);
    assert_eq!(config.media.backends["main"].access_key, None);
    assert_eq!(config.media.backends["main"].secret_key, None);
    assert_eq!(config.oidc[0].client_secret, None);
}
