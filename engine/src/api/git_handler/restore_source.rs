//! Fence source restoration with its database revision and investigation end
//! event. Accepted work finishes even if the initiating request disconnects.
use crate::api::{ApiError, auth::AuthUser, git_handler::RestoreRequest};
use crate::serve::AppState;
use axum::http::HeaderMap;
use sakka_content::content::frontmatter::parse_frontmatter;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) async fn restore_snapshot(
    state: Arc<AppState>,
    auth_user: AuthUser,
    headers: HeaderMap,
    request: RestoreRequest,
    codename: Option<String>,
    relative: String,
) -> Result<(), ApiError> {
    tokio::spawn(async move {
        let mut tx = crate::api::begin_content_write(
            &state.pool,
            &headers,
            state.is_https,
            &auth_user,
            &request.space,
            Some((&request.category, &request.slug)),
        )
        .await?;
        crate::api::posts::managed::reject_managed_in(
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
        let sources = tokio::task::spawn_blocking(move || {
            targets
                .into_iter()
                .map(backup)
                .collect::<Result<Vec<_>, _>>()
        })
        .await??;
        let was_publicly_readable = sources[0]
            .1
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
        let saved = async {
            let mtime = tokio::task::spawn_blocking({
                let targets: Vec<PathBuf> = sources.iter().map(|(path, _)| path.clone()).collect();
                let (raw, path) = (raw.clone(), path.clone());
                move || {
                    for target in &targets {
                        if let Some(parent) = target.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        std::fs::write(target, &raw)?;
                    }
                    Ok::<_, ApiError>(sakka_db::posts::file_mtime_ms(&path))
                }
            })
            .await??;
            sakka_db::posts::update_file_mtime_in(
                &mut tx,
                &request.space,
                &request.category,
                &request.slug,
                mtime?,
            )
            .await?;
            tx.commit().await?;
            Ok::<_, ApiError>(())
        }
        .await;
        if let Err(error) = saved {
            let undone = tokio::task::spawn_blocking(move || rollback_sources(&sources)).await?;
            undone.map_err(|undo| {
                ApiError::internal(format!(
                    "Restore failed: {error:?}; source restoration failed: {undo}"
                ))
            })?;
            return Err(error);
        }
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
    .map_err(ApiError::internal)?
}

fn backup(path: PathBuf) -> Result<(PathBuf, Option<Vec<u8>>), ApiError> {
    match std::fs::read(&path) {
        Ok(bytes) => Ok((path, Some(bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((path, None)),
        Err(error) => Err(error.into()),
    }
}

fn rollback_sources(sources: &[(PathBuf, Option<Vec<u8>>)]) -> std::io::Result<()> {
    for (path, previous) in sources {
        match previous {
            Some(bytes) => std::fs::write(path, bytes)?,
            None => match std::fs::remove_file(path) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            },
        }
    }
    Ok(())
}
