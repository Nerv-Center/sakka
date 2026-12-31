//! How many files the server may have open, its connections included.
//! systemd starts a service with room for 1024 and lets the program raise that up
//! to the hard limit. Only root can raise the hard limit, so a lower one is logged.

use super::web_config::CONNECTION_LIMIT;
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};

/// Two for each connection, because a response can read a stored file while it
/// holds its connection. An HTTP/2 connection can carry several such responses,
/// but few connections do. The rest is for the database, site builds and workers.
const NEEDED: u64 = 2 * CONNECTION_LIMIT as u64 + 1024;

/// Make room for [`NEEDED`] open files, or for as many as the hard limit allows.
/// A limit that is already higher stays.
pub(super) fn raise_limit() {
    let limit = getrlimit(Resource::Nofile);
    let allowed = limit.maximum.map_or(NEEDED, |hard| hard.min(NEEDED));
    if limit.current.is_some_and(|soft| soft < allowed) {
        let raised = Rlimit {
            current: Some(allowed),
            ..limit
        };
        if let Err(error) = setrlimit(Resource::Nofile, raised) {
            tracing::warn!("Cannot raise the limit on open files to {allowed}: {error}");
        }
    }
    if allowed < NEEDED {
        tracing::warn!(
            "Sakka may have only {allowed} files open, so requests can fail when many \
             visitors are connected. Set LimitNOFILE={NEEDED} in its systemd unit, or \
             start its container with --ulimit nofile={NEEDED}:{NEEDED}."
        );
    }
}
