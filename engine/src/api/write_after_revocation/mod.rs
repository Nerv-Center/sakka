//! Write-after-revocation checks through the real HTTP stack and database.
//!
//! For each route fixture, a control run sends the request and records how
//! many authority check points it passes. Attack runs then hold the request
//! at each of those points (or hold its JSON body after the first byte),
//! revoke the actor's credential or authority through the real endpoint, and
//! release it. A run is REFUSED when the request answers 401 or 403 and no
//! table row or project file changed after the revocation; LANDED when
//! anything changed. A fixture fails on any LANDED or OTHER run, or when its
//! control run is not a 2xx that writes.
//!
//! A fixture whose request acts in two spaces declares the second one; its
//! actor is then also attacked by removing the role in that space. A fixture
//! whose request changes something posts in another space reference declares
//! that space, and its control run may change none of that space's files.
//!
//! `name_walk.rs` sends the same fixtures names a filesystem reads as another
//! file and fails on any that reaches one.
//!
//! Check points are `#[cfg(test)]` hooks called after the start-of-request
//! gate and at the end of the engine helpers that read the database to decide
//! authority. None sits inside a held write transaction or write queue,
//! except `write_authority::held` on PostgreSQL builds, which records the
//! authorized write transaction's backend and pauses right after the
//! transaction is granted, so the harness can show that a revocation waits for
//! it.

/// Tests each sharded mode splits `fixtures::all` across. Each test runs
/// its fixtures one at a time, so libtest's thread count bounds how many
/// fixture worlds hold database connections at once, as it does for every
/// other harness test.
const SHARDS: usize = 8;

/// One `#[tokio::test]` per `name => shard` line, each running
/// `check(shard)`; there must be one line per shard.
macro_rules! shards {
    ($check:path; $($test:ident => $shard:literal,)*) => {
        const _: () = assert!(
            [$($shard),*].len() == $crate::api::write_after_revocation::SHARDS,
            "one test per shard"
        );
        $(
            #[tokio::test]
            async fn $test() {
                $check($shard).await;
            }
        )*
    };
}

mod access_loss;
mod archive_stream;
mod audit_failure;
mod cancellation;
pub(in crate::api) mod check_points;
mod cover_scope;
mod coverage;
mod event_stream;
mod fixtures;
mod fixtures_access;
mod fixtures_operations;
mod fixtures_pages;
mod fixtures_post_trash;
mod fixtures_previews;
mod fixtures_protected_a;
mod fixtures_self_service;
mod fixtures_site;
mod fixtures_site_layout;
mod fixtures_space_pages;
mod fixtures_tag_lists;
mod fixtures_theme_details;
mod git_scan;
mod harness;
mod held_upload;
#[cfg(feature = "postgres")]
mod lock_watch;
mod name_walk;
mod opener_check_points;
pub(in crate::api) mod origin_check;
mod restore;
mod revocation;
mod settle;
pub(super) mod snapshot;
mod space_fields;
mod upload_privacy;
mod world;

pub(crate) use check_points::check_point;
#[cfg(feature = "postgres")]
pub(crate) use check_points::check_point_in_transaction;
