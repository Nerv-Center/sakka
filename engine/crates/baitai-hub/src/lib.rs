//! baitai-hub — the standalone baitai job hub.
//!
//! The hub owns the job queue + its own API keys + the control/worker/admin
//! HTTP planes, backed by its own sqlite database. It is independent of Sakka
//! (it never depends on `sakka-db`): Sakka becomes a client that mints
//! capability refs and submits jobs over HTTP; the worker claims from the hub
//! and moves bytes against Sakka via those caps.
//!
//! Structured as a library (router + DB) wrapped by a thin binary, so tests
//! drive the router in-process.

pub mod db;
