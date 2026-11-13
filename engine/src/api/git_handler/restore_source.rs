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
        let was_publicly_readable = previous
            .as_deref()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
            .and_then(|source| parse_frontmatter(source).ok())
            .is_none_or(|(previous, _)| {
                !previous.draft
                    && previous.visibility.is_readable_without_grant()
                    && !sakka_content::content::graph::is_future_publish_at(&previous)
            });
        let loses_public_readability = was_publicly_readable
            && (fm.draft
                || !fm.visibility.is_readable_without_grant()
                || sakka_content::content::graph::is_future_publish_at(&fm));
        // Mutation admission and durable invalidation precede source writes.
        if managed.is_some() {
            let location = sakka_db::post_documents::PostLocation {
                space: request.space.clone(),
                category: request.category.clone(),
                slug: request.slug.clone(),
            };
            match sakka_db::post_documents::record_file_edit_in(
                &mut tx,
                &location,
                &raw,
                Some(auth_user.id).filter(|id| *id != 0),
                chrono::Utc::now().timestamp(),
                sakka_db::post_documents::FileEditSource::Request,
            )
            .await
            .map_err(crate::api::posts::managed::record_write_error)?
            {
                sakka_db::post_documents::FileEditOutcome::Recorded { .. }
                | sakka_db::post_documents::FileEditOutcome::Unchanged => {}
                sakka_db::post_documents::FileEditOutcome::Ignored(reason) => {
                    return Err(ApiError::conflict(reason));
                }
                sakka_db::post_documents::FileEditOutcome::NoRecord
                | sakka_db::post_documents::FileEditOutcome::Removed { .. } => {
                    return Err(ApiError::conflict(
                        "Managed post requires the document editor",
                    ));
                }
            }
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
