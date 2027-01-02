//! Admit complete filesystem requests and own their commit-outcome recovery.
//! Queued callers cancel; admitted work retains the project gate through resolution.

use crate::api::ApiError;
pub(crate) use crate::mutation_store::operation::Operation;
use crate::serve::AppState;
use std::future::Future;
use std::sync::Arc;

/// Borrow the request's source admission without retaining it in an upgrade.
#[derive(Clone)]
pub(crate) struct SourceReadContext(std::sync::Weak<crate::mutation_store::ReadGate>);

impl SourceReadContext {
    pub(crate) fn lease(&self) -> Result<Arc<crate::mutation_store::ReadGate>, ApiError> {
        self.0
            .upgrade()
            .ok_or_else(|| ApiError::service_unavailable("Source admission expired"))
    }
}

pub(crate) async fn read_for_request(
    state: &Arc<AppState>,
    user: crate::api::auth::AuthUser,
    headers: &axum::http::HeaderMap,
) -> Result<
    (
        crate::api::auth::AuthUser,
        Arc<crate::mutation_store::ReadGate>,
    ),
    ApiError,
> {
    let sources =
        Arc::new(crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await?);
    let user = crate::api::web_host::SakkaWebHost::new(state.clone())
        .source_principal(user, headers)
        .await?;
    // The caller holds the shared project gate from here on.
    #[cfg(test)]
    crate::api::write_after_revocation::check_point("mutation::read_for_request", &user.username)
        .await;
    Ok((user, sources))
}

pub(crate) async fn run<T, W, F>(state: Arc<AppState>, work: W) -> Result<T, ApiError>
where
    T: Send + 'static,
    W: FnOnce(Operation) -> F + Send + 'static,
    F: Future<Output = Result<T, ApiError>> + Send + 'static,
{
    crate::mutation_store::operation::run(state.project_dir.clone(), state.pool.clone(), work).await
}

/// Run `work` in its own task and wait for it. A request dropped while it
/// waits (a route timeout or a client disconnect) leaves the task running to
/// the end, so work that must follow a commit, such as resolving media
/// filename claims or requesting the site build, is not lost. What the task
/// holds, a project gate included, is held until the work ends, so a
/// revocation waits for a stalled write even after its client has gone. If
/// the request was dropped, the task's output is dropped when the task ends.
/// A panic in `work` resumes in the caller.
pub(crate) async fn run_owned<T, E, F>(work: F) -> Result<T, E>
where
    T: Send + 'static,
    E: From<ApiError> + Send + 'static,
    F: Future<Output = Result<T, E>> + Send + 'static,
{
    match tokio::spawn(work).await {
        Ok(result) => result,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => Err(ApiError::internal_fault(error).into()),
    }
}

pub(super) async fn read_sources(
    axum::extract::State(state): axum::extract::State<Arc<AppState>>,
    mut request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;
    let _sources = if matches!(
        *request.method(),
        axum::http::Method::GET | axum::http::Method::HEAD
    ) {
        #[cfg(test)]
        crate::api::auth::credential_race_tests::pause(
            "http-source-admission",
            &state.project_dir.to_string_lossy(),
        )
        .await;
        match crate::mutation_store::recovery::read(&state.project_dir, &state.pool).await {
            Ok(gate) => Some(Arc::new(gate)),
            Err(error) => return error.into_response(),
        }
    } else {
        None
    };
    if _sources.is_some()
        && let Err(response) = crate::api::web_host::SakkaWebHost::new(state)
            .revalidate_source_request(&mut request)
            .await
    {
        return response;
    }
    if let Some(sources) = &_sources {
        request
            .extensions_mut()
            .insert(SourceReadContext(Arc::downgrade(sources)));
    }
    // Upgrades and event streams return their response here. They do not retain
    // this lease for the connection lifetime; source-reading messages lease anew.
    next.run(request).await
}

#[cfg(test)]
pub(crate) mod endpoint_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod tests;
