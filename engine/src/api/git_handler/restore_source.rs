//! Fence source restoration with its database revision and investigation end
//! event. Accepted work finishes even if the initiating request disconnects.
use crate::api::{ApiError, auth::AuthUser, git_handler::RestoreRequest};
use crate::serve::AppState;
use axum::http::HeaderMap;
use sakka_content::content::frontmatter::parse_frontmatter;
use std::sync::Arc;

pub(super) async fn restore_snapshot(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    request: RestoreRequest,
    codename: Option<String>,
    relative: String,
) -> Result<(), ApiError> {
    crate::api::mutation::run(state.clone(), move |operation| async move {
        let mut tx = crate::api::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &request.space,
            Some((&request.category, &request.slug)),
        )
        .await?;
        let managed = crate::api::posts::managed::managed_post_in(
            &mut tx,
            &request.space,
            &request.category,
            &request.slug,
        )
        .await?;
        let inner = relative.strip_prefix("content/").unwrap_or(&relative);
        // The earlier version is read from Git off the runtime.
        let (project_dir, version) = (state.project_dir.clone(), request.version_id.clone());
        let (name, inner_path, rel) = (codename.clone(), inner.to_owned(), relative.clone());
        let raw = crate::blocking::run(move || match name {
            Some(name) => {
                sakka_git::codename_file_at_version(&project_dir, &name, &version, &inner_path)
            }
            None => sakka_git::file_at_version(&project_dir, &version, &rel),
        })
        .await?
        .ok_or_else(|| ApiError::not_found("File not found at this version"))?;
        let (fm, _) = parse_frontmatter(&raw)
            .map_err(|error| ApiError::bad_request(format!("Failed to parse version: {error}")))?;
        let path = state.project_dir.join(&relative);
        let mut targets = vec![path.clone()];
        if let Some(name) = &codename {
            targets.push(state.project_dir.join(".repos").join(name).join(inner));
        }
        let previous = match tokio::fs::read(&path).await {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let location = sakka_db::post_documents::PostLocation {
            space: request.space.clone(),
            category: request.category.clone(),
            slug: request.slug.clone(),
        };
        let previous = previous
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(|source| parse_frontmatter(source).ok());
        // A source that is missing or cannot be read counts as public.
        let was_publicly_readable = match &previous {
            Some((previous, _)) => {
                sakka_db::publications::posts::released_in(&mut tx, &location, previous)
                    .await
                    .map_err(crate::api::posts::managed::record_write_error)?
            }
            None => true,
        };
        let loses_public_readability =
            was_publicly_readable && !sakka_db::publications::posts::publicly_readable(&fm);
        // Mutation admission and durable invalidation precede source writes.
        if managed.is_some() {
            crate::api::posts::managed::record_request_edit_in(
                &mut tx, &location, &raw, &auth_user,
            )
            .await?;
        } else {
            sakka_db::posts::upsert_in(
                &mut tx,
                &sakka_db::posts::row_from_fm(
                    &request.space,
                    &request.category,
                    &request.slug,
                    &fm,
                    &path,
                    None,
                ),
            )
            .await?;
            if loses_public_readability {
                sakka_db::build_revision::mark_privacy_change_in(&mut tx).await?;
            }
        }
        let previous_time = previous
            .as_ref()
            .and_then(|(previous, _)| previous.publish_at.as_deref());
        if crate::api::posts::sets_time(previous_time, fm.publish_at.as_deref()) {
            let user = auth_user.account_id();
            sakka_db::post_schedules::set_scheduled_by_in(&mut tx, &location, user).await?;
        }
        operation
            .enlist(sakka_db::filesystem_mutations::record(&mut tx, operation.id()).await?)
            .await?;
        for target in targets {
            operation.write(&target, raw.as_bytes()).await?;
        }
        sakka_db::posts::update_file_mtime_in(
            &mut tx,
            &request.space,
            &request.category,
            &request.slug,
            sakka_db::posts::file_mtime_ms(&path)?,
        )
        .await?;
        operation.finish(tx.commit().await).await?;
        crate::api::commit_for_space(
            &state,
            &request.space,
            vec![relative],
            format!("Restore {} to earlier version", request.slug),
        )
        .await;
        state.build_queue.build_background();
        Ok(())
    })
    .await
}
