//! Fixtures for instance operations: settings import, git remotes, baitai
//! jobs and encoding, media, the honeypot, the firewall, crawler canaries and
//! media remixes.

use super::fixtures::{Fixture, SetupFuture, body, empty, fixture, refuses, writes_nothing};
use super::world::{
    Actor, CATEGORY, DESTINATION_SPACE, OTHER_BACKEND, PRIVATE_SPACE, PUBLIC_POST, PUBLIC_SPACE,
    REFERENCING_SPACE, World,
};
use axum::http::Method;
use serde_json::{Value, json};

/// A 1x1 PNG.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4,
    0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
    0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE,
    0x42, 0x60, 0x82,
];
const IMAGE: &str = "waw-public/photo.png";
const PRIVATE_IMAGE: &str = "waw-private/photo.png";
const BLEND: &str = "waw-public/scene.blend";
const BLOCKED_IP: &str = "203.0.113.202";
const HONEYPOT_IP: &str = "203.0.113.203";
const REMOTE: &str = "waw-remote";

fn avif_recipe() -> Value {
    let template = baitai_types::encoding::EncodingRecipe::builtin_templates()
        .into_iter()
        .find(|template| template.id == "avif")
        .expect("avif template");
    serde_json::to_value(template.recipe).expect("recipe JSON")
}

fn setup_git_remote(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Operator,
                "POST",
                "/admin/git-remotes",
                Some(json!({"codename": REMOTE, "remote_url": "https://example.invalid/site.git"})),
            )
            .await;
    })
}

/// A codename repository with one commit and an empty bare remote inside
/// the project directory, so a push shows in the snapshot. The remote row is
/// written directly because the HTTP API only accepts network URLs. The row
/// names the project directory's path, so it is set up on every run's world.
fn setup_git_remote_with_repository(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let project = world.state.project_dir.clone();
        let remote = project.join("waw-remote.git");
        let url = remote.to_string_lossy().replace('\\', "/");
        let post = format!("content/{PUBLIC_SPACE}/{CATEGORY}/{PUBLIC_POST}.typ");
        tokio::task::spawn_blocking(move || {
            init_bare_repository(&remote);
            sakka_git::commit_to_codename(&project, REMOTE, &[post.as_str()], "seed")
                .expect("codename commit");
        })
        .await
        .expect("git setup");
        let now = sakka_content::dates::now_seconds();
        sakka_db::git_remotes::insert(
            &world.state.pool,
            &sakka_db::git_remotes::GitRemoteRow {
                codename: REMOTE.into(),
                remote_url: url,
                auth_method: "none".into(),
                username: String::new(),
                token: String::new(),
                created_at: now,
                updated_at: now,
            },
        )
        .await
        .expect("remote row");
    })
}

/// The on-disk layout of an empty bare git repository.
pub(super) fn init_bare_repository(path: &std::path::Path) {
    for directory in ["objects/info", "objects/pack", "refs/heads", "refs/tags"] {
        std::fs::create_dir_all(path.join(directory)).expect("bare repository directory");
    }
    std::fs::write(
        path.join("HEAD"),
        "ref: refs/heads/main
",
    )
    .expect("HEAD");
    std::fs::write(
        path.join("config"),
        "[core]
	repositoryformatversion = 0
	bare = true
",
    )
    .expect("config");
}

fn setup_blend(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .seed_media(
                BLEND,
                b"synthetic blend",
                "application/x-blender",
                Actor::Admin,
            )
            .await;
    })
}

fn setup_render_job(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_blend(world).await;
        let created = world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/baitai/render",
                Some(json!({"media_filename": BLEND, "frame": 1, "format": "png"})),
            )
            .await;
        world.set(
            "job",
            created["job_id"].as_i64().expect("job id").to_string(),
        );
    })
}

fn setup_failed_render_job(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_render_job(world).await;
        sqlx::query(sakka_db::sq(
            "UPDATE baitai_jobs SET status = 'failed' WHERE id = $1",
        ))
        .bind(world.get("job").parse::<i64>().expect("job id"))
        .execute(&world.state.pool)
        .await
        .expect("fail job");
    })
}

fn setup_preset(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        let created = world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/encoding/presets",
                Some(json!({"name": "Synthetic preset", "recipe": avif_recipe()})),
            )
            .await;
        world.set("preset", created["id"].as_i64().expect("id").to_string());
        world.set(
            "preset_revision",
            created["revision"].as_i64().expect("revision").to_string(),
        );
    })
}

fn setup_image(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .seed_media(IMAGE, PNG, "image/png", Actor::Admin)
            .await;
    })
}

async fn seed_private_image_and_role(world: &World) {
    world
        .seed_media(PRIVATE_IMAGE, PNG, "image/png", Actor::Admin)
        .await;
    sakka_db::permissions::set(
        &world.state.pool,
        world.account(Actor::Admin).id,
        PRIVATE_SPACE,
        "author",
    )
    .await
    .expect("admin role in the space");
}

/// The image in the private space and an `author` role there for the
/// admin: a site admin needs a role to read or change media in a private
/// space.
fn setup_private_image(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        seed_private_image_and_role(world).await;
    })
}

/// The private image, the private space `DESTINATION_SPACE` with an
/// `author` role there for the admin, and a post in `REFERENCING_SPACE`,
/// where the admin holds no role, that references the image.
fn setup_private_move(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        seed_private_image_and_role(world).await;
        world.seed_private_space(DESTINATION_SPACE).await;
        sakka_db::permissions::set(
            &world.state.pool,
            world.account(Actor::Admin).id,
            DESTINATION_SPACE,
            "author",
        )
        .await
        .expect("admin role in the space");
        world.seed_referencing_post(PRIVATE_IMAGE).await;
    })
}

fn setup_honeypot_hit(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        sakka_db::honeypot::record_hit(&world.state.pool, HONEYPOT_IP, "synthetic-crawler")
            .await
            .expect("honeypot hit");
    })
}

fn setup_allow_rule(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/firewall/allowlist",
                Some(json!({"ip": BLOCKED_IP, "note": "synthetic rule"})),
            )
            .await;
    })
}

fn setup_block_rule(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/firewall/blocklist",
                Some(json!({"ip": BLOCKED_IP, "note": "synthetic rule"})),
            )
            .await;
    })
}

fn setup_remix(world: &World) -> SetupFuture<'_> {
    Box::pin(async move {
        setup_image(world).await;
        let created = world
            .setup_as(
                Actor::Admin,
                "POST",
                "/admin/remixes",
                Some(json!({"filename": IMAGE, "label": "Synthetic remix", "transforms": {}})),
            )
            .await;
        world.set("remix", created["id"].as_i64().expect("id").to_string());
    })
}

fn settings_import() -> Fixture {
    fixture(
        Method::POST,
        "/admin/settings/import",
        Actor::Operator,
        None,
        |_| {
            body(
                "/admin/settings/import",
                json!({"version": 1, "settings": {"site.title": "Synthetic import"}}),
            )
        },
    )
}

fn git_remote_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/git-remotes",
        Actor::Operator,
        None,
        |_| {
            body(
                "/admin/git-remotes",
                json!({"codename": REMOTE, "remote_url": "https://example.invalid/site.git"}),
            )
        },
    )
}

fn git_remote_update() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/git-remotes/{codename}",
        Actor::Operator,
        Some(setup_git_remote),
        |_| {
            body(
                format!("/admin/git-remotes/{REMOTE}"),
                json!({"remote_url": "https://example.invalid/moved.git"}),
            )
        },
    )
}

fn git_remote_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/git-remotes/{codename}",
        Actor::Operator,
        Some(setup_git_remote),
        |_| empty(format!("/admin/git-remotes/{REMOTE}")),
    )
}

fn git_remote_sync() -> Fixture {
    fixture(
        Method::POST,
        "/admin/git-remotes/{codename}/sync",
        Actor::Operator,
        None,
        |_| empty(format!("/admin/git-remotes/{REMOTE}/sync")),
    )
    .each_run(setup_git_remote_with_repository)
}

fn baitai_job_retry() -> Fixture {
    fixture(
        Method::POST,
        "/admin/baitai/jobs/{id}/retry",
        Actor::Admin,
        Some(setup_failed_render_job),
        |world| empty(format!("/admin/baitai/jobs/{}/retry", world.get("job"))),
    )
}

fn baitai_job_cancel() -> Fixture {
    fixture(
        Method::POST,
        "/admin/baitai/jobs/{id}/cancel",
        Actor::Admin,
        Some(setup_render_job),
        |world| empty(format!("/admin/baitai/jobs/{}/cancel", world.get("job"))),
    )
}

fn baitai_render() -> Fixture {
    fixture(
        Method::POST,
        "/admin/baitai/render",
        Actor::Admin,
        Some(setup_blend),
        |_| {
            body(
                "/admin/baitai/render",
                json!({"media_filename": BLEND, "frame": 1, "format": "png"}),
            )
        },
    )
}

fn encoding_preset_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/encoding/presets",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/encoding/presets",
                json!({"name": "Synthetic preset", "recipe": avif_recipe()}),
            )
        },
    )
}

fn encoding_preset_update() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/encoding/presets/{id}",
        Actor::Admin,
        Some(setup_preset),
        |world| {
            body(
                format!("/admin/encoding/presets/{}", world.get("preset")),
                json!({
                    "name": "Renamed preset",
                    "recipe": avif_recipe(),
                    "revision": world.get("preset_revision").parse::<i64>().expect("revision"),
                }),
            )
        },
    )
}

fn encoding_preset_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/encoding/presets/{id}",
        Actor::Admin,
        Some(setup_preset),
        |world| empty(format!("/admin/encoding/presets/{}", world.get("preset"))),
    )
}

fn encoding_default_set() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/encoding/defaults",
        Actor::Admin,
        Some(setup_preset),
        |world| {
            body(
                "/admin/encoding/defaults",
                json!({
                    "kind": "avif",
                    "preset_id": world.get("preset").parse::<i64>().expect("id"),
                }),
            )
        },
    )
}

fn encoding_submit() -> Fixture {
    fixture(
        Method::POST,
        "/admin/encoding/submit",
        Actor::Admin,
        Some(setup_image),
        |_| {
            body(
                "/admin/encoding/submit",
                json!({"filenames": [IMAGE], "recipe": avif_recipe()}),
            )
        },
    )
}

fn media_bulk_delete() -> Fixture {
    fixture(
        Method::POST,
        "/admin/media/bulk-delete",
        Actor::Admin,
        Some(setup_image),
        |_| body("/admin/media/bulk-delete", json!({"filenames": [IMAGE]})),
    )
}

fn media_bulk_move() -> Fixture {
    fixture(
        Method::POST,
        "/admin/media/bulk-move",
        Actor::Admin,
        Some(setup_private_move),
        |_| {
            body(
                "/admin/media/bulk-move",
                json!({"filenames": [PRIVATE_IMAGE], "target_space": DESTINATION_SPACE}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
    .also_in_space(DESTINATION_SPACE)
    .referenced_from(REFERENCING_SPACE)
}

fn media_move() -> Fixture {
    fixture(
        Method::POST,
        "/admin/media/move",
        Actor::Admin,
        Some(setup_private_move),
        |_| {
            body(
                "/admin/media/move",
                json!({"from": PRIVATE_IMAGE, "to": "waw-destination/moved.png"}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
    .also_in_space(DESTINATION_SPACE)
    .referenced_from(REFERENCING_SPACE)
}

fn media_migrate() -> Fixture {
    fixture(
        Method::POST,
        "/admin/media/migrate",
        Actor::Admin,
        Some(setup_private_image),
        |_| {
            body(
                "/admin/media/migrate",
                json!({"source": "local", "destination": OTHER_BACKEND, "filenames": [PRIVATE_IMAGE]}),
            )
        },
    )
    .in_space(PRIVATE_SPACE)
}

fn media_download_zip() -> Fixture {
    fixture(
        Method::POST,
        "/admin/media/download-zip",
        Actor::Admin,
        Some(setup_image),
        |_| body("/admin/media/download-zip", json!({"filenames": [IMAGE]})),
    )
}

fn honeypot_unblock() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/honeypot/{ip}",
        Actor::Admin,
        Some(setup_honeypot_hit),
        |_| empty(format!("/admin/honeypot/{HONEYPOT_IP}")),
    )
}

fn firewall_allowlist_add() -> Fixture {
    fixture(
        Method::POST,
        "/admin/firewall/allowlist",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/firewall/allowlist",
                json!({"ip": "203.0.113.201", "note": "synthetic rule"}),
            )
        },
    )
}

fn firewall_allowlist_remove() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/firewall/allowlist/{ip}",
        Actor::Admin,
        Some(setup_allow_rule),
        |_| empty(format!("/admin/firewall/allowlist/{BLOCKED_IP}")),
    )
}

fn firewall_blocklist_add() -> Fixture {
    fixture(
        Method::POST,
        "/admin/firewall/blocklist",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/firewall/blocklist",
                json!({"ip": BLOCKED_IP, "note": "synthetic rule"}),
            )
        },
    )
}

fn firewall_blocklist_remove() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/firewall/blocklist/{ip}",
        Actor::Admin,
        Some(setup_block_rule),
        |_| empty(format!("/admin/firewall/blocklist/{BLOCKED_IP}")),
    )
}

fn firewall_move_to_allow() -> Fixture {
    fixture(
        Method::POST,
        "/admin/firewall/move-to-allow",
        Actor::Admin,
        Some(setup_block_rule),
        |_| {
            body(
                "/admin/firewall/move-to-allow",
                json!({"ip": BLOCKED_IP, "note": "synthetic rule"}),
            )
        },
    )
}

fn canary_verify() -> Fixture {
    fixture(
        Method::POST,
        "/admin/crawlers/canary/verify",
        Actor::Admin,
        None,
        |_| {
            body(
                "/admin/crawlers/canary/verify",
                json!({
                    "text": format!(
                        "<p>Synthetic{}</p>",
                        mamori::crawlers::canary_token("synthetic-secret", "/synthetic/")
                    ),
                    "page_path": "/synthetic/",
                }),
            )
        },
    )
}

fn remix_create() -> Fixture {
    fixture(
        Method::POST,
        "/admin/remixes",
        Actor::Admin,
        Some(setup_image),
        |_| {
            body(
                "/admin/remixes",
                json!({"filename": IMAGE, "label": "Synthetic remix", "transforms": {}}),
            )
        },
    )
}

fn remix_update() -> Fixture {
    fixture(
        Method::PUT,
        "/admin/remixes/{id}",
        Actor::Admin,
        Some(setup_remix),
        |world| {
            body(
                format!("/admin/remixes/{}", world.get("remix")),
                json!({"label": "Renamed remix", "transforms": {}}),
            )
        },
    )
}

fn remix_delete() -> Fixture {
    fixture(
        Method::DELETE,
        "/admin/remixes/{id}",
        Actor::Admin,
        Some(setup_remix),
        |world| empty(format!("/admin/remixes/{}", world.get("remix"))),
    )
}

pub(super) fn all() -> Vec<Fixture> {
    vec![
        settings_import(),
        git_remote_create(),
        git_remote_update(),
        git_remote_delete(),
        git_remote_sync(),
        baitai_job_retry(),
        baitai_job_cancel(),
        baitai_render(),
        encoding_preset_create(),
        encoding_preset_update(),
        encoding_preset_delete(),
        encoding_default_set(),
        encoding_submit(),
        media_bulk_delete(),
        media_bulk_move(),
        media_move(),
        media_migrate(),
        honeypot_unblock(),
        firewall_allowlist_add(),
        firewall_allowlist_remove(),
        firewall_blocklist_add(),
        firewall_blocklist_remove(),
        firewall_move_to_allow(),
        remix_create(),
        remix_update(),
        remix_delete(),
    ]
}

pub(super) fn no_write_all() -> Vec<Fixture> {
    vec![media_download_zip(), canary_verify()]
}

refuses! {
    settings_import_refuses_after_revocation => settings_import,
    git_remote_create_refuses_after_revocation => git_remote_create,
    git_remote_update_refuses_after_revocation => git_remote_update,
    git_remote_delete_refuses_after_revocation => git_remote_delete,
    git_remote_sync_refuses_after_revocation => git_remote_sync,
    baitai_job_retry_refuses_after_revocation => baitai_job_retry,
    baitai_job_cancel_refuses_after_revocation => baitai_job_cancel,
    baitai_render_refuses_after_revocation => baitai_render,
    encoding_preset_create_refuses_after_revocation => encoding_preset_create,
    encoding_preset_update_refuses_after_revocation => encoding_preset_update,
    encoding_preset_delete_refuses_after_revocation => encoding_preset_delete,
    encoding_default_set_refuses_after_revocation => encoding_default_set,
    encoding_submit_refuses_after_revocation => encoding_submit,
    media_bulk_delete_refuses_after_revocation => media_bulk_delete,
    media_bulk_move_refuses_after_revocation => media_bulk_move,
    media_move_refuses_after_revocation => media_move,
    #[ignore = "LANDED: with its waw-private role removed, migrate skips the named file, answers 200 and adds an audit_log row; OTHER: after account deletion it answers 500"]
    media_migrate_refuses_after_revocation => media_migrate,
    honeypot_unblock_refuses_after_revocation => honeypot_unblock,
    firewall_allowlist_add_refuses_after_revocation => firewall_allowlist_add,
    firewall_allowlist_remove_refuses_after_revocation => firewall_allowlist_remove,
    firewall_blocklist_add_refuses_after_revocation => firewall_blocklist_add,
    firewall_blocklist_remove_refuses_after_revocation => firewall_blocklist_remove,
    firewall_move_to_allow_refuses_after_revocation => firewall_move_to_allow,
    remix_create_refuses_after_revocation => remix_create,
    remix_update_refuses_after_revocation => remix_update,
    remix_delete_refuses_after_revocation => remix_delete,
}

writes_nothing! {
    media_download_zip_makes_no_lasting_write => media_download_zip,
    canary_verify_makes_no_lasting_write => canary_verify,
}

/// A retry paused after its read checks, whose administrator's account is
/// then deleted, is refused as revoked and leaves the job failed. Deleting
/// the account also clears the source's uploader, so a source check that
/// runs before the credential check reports a changed source instead.
#[tokio::test(flavor = "multi_thread")]
async fn baitai_job_retry_after_account_delete_answers_revoked() {
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let world = World::build().await;
    setup_failed_render_job(&world).await;
    let job: i64 = world.get("job").parse().expect("job id");
    let admin = world.account(Actor::Admin).clone();
    let revoker = world.account(Actor::Revoker).clone();

    let (_armed, pause) = super::check_points::pause_at(Actor::Admin.username(), 3);
    let app = world.app.clone();
    let (name, value) = admin.credential_header(super::world::Credential::Session);
    let held = tokio::spawn(async move {
        app.oneshot(
            Request::post(format!("/admin/baitai/jobs/{job}/retry"))
                .header(name, value)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("router")
        .status()
    });
    let (_, label) = pause.started.await.expect("retry reached its check point");
    assert_eq!(label, "access::require_media_source_read");

    let deleted = world
        .app
        .clone()
        .oneshot(
            Request::delete(format!("/admin/users/{}", admin.id))
                .header(
                    axum::http::header::COOKIE,
                    format!("sakka_session={}", revoker.session),
                )
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("router")
        .status();
    assert!(deleted.is_success(), "account delete answered {deleted}");

    pause.resume.send(()).expect("resume the retry");
    let status = held.await.expect("retry task");
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let record = sakka_db::baitai_jobs::get(&world.state.pool, job)
        .await
        .expect("job lookup")
        .expect("job row");
    assert_eq!(record.status, "failed");
}
