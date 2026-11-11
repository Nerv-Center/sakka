//! Own admitted filesystem mutations through their database commit or rollback.
//! Caller cancellation detaches the waiter; runtime teardown is not durable.

use crate::api::ApiError;
use std::future::Future;

pub(crate) async fn run<T: Send + 'static>(
    work: impl Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    let operation = tokio::spawn(async move {
        let result = work.await;
        if let Err(error) = &result
            && error.status().is_server_error()
        {
            tracing::error!(
                status = error.status().as_u16(),
                "Filesystem mutation failed"
            );
        }
        result
    });
    match operation.await {
        Ok(result) => result,
        Err(error) if error.is_panic() => std::panic::resume_unwind(error.into_panic()),
        Err(error) => Err(ApiError::internal_fault(error)),
    }
}

#[cfg(test)]
mod endpoint_tests;
#[cfg(test)]
mod tests;
