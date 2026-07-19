//! Shared trivial response shapes used verbatim by many handlers. Only
//! EXACT field matches unify here; near-matches stay in their handler
//! module. One struct = one schema root = one generated TS validator.
//!
//! `Debug` rides alongside `Serialize`/`JsonSchema` on every shape here
//! (matching `SpaceInfo`'s existing derive set) because handler tests
//! routinely call `.unwrap_err()` on a `Result<Json<T>, ApiError>` — that
//! requires the `Ok` payload to implement `Debug`, and every one of these
//! shared shapes is expected to land as a handler's `Ok` type sooner or
//! later.
use serde::Serialize;

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DeletedName {
    pub deleted: String,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DeletedFlag {
    pub deleted: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DeletedId {
    pub deleted: i64,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct OkResponse {
    pub ok: bool,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RemovedResponse {
    pub removed: bool,
}
