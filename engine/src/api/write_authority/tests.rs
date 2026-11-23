use super::*;
use crate::api::policy::ROUTE_POLICIES;
use axum::http::Method;

const MUTATING: [Method; 4] = [Method::POST, Method::PUT, Method::PATCH, Method::DELETE];

#[test]
fn every_mutating_route_with_a_write_level_maps_to_a_scope() {
    let mut unmapped = Vec::new();
    for policy in ROUTE_POLICIES.iter() {
        if !MUTATING.contains(&policy.method)
            || !matches!(
                policy.auth,
                AuthLevel::Auth
                    | AuthLevel::Admin
                    | AuthLevel::Operator
                    | AuthLevel::SpaceAdmin
                    | AuthLevel::SpaceWrite
            )
        {
            continue;
        }
        let space = policy
            .path
            .split('/')
            .any(|segment| segment == "{space}")
            .then_some("named-space");
        if scope_for(policy.auth, space).is_err() {
            unmapped.push(format!(
                "{} {} ({:?})",
                policy.method, policy.path, policy.auth
            ));
        }
    }
    assert!(
        unmapped.is_empty(),
        "routes without a write scope: {unmapped:#?}"
    );
}

#[test]
fn the_route_level_picks_the_scope() {
    assert_eq!(
        scope_for(AuthLevel::Auth, None).ok(),
        Some(Scope::Credential)
    );
    assert_eq!(scope_for(AuthLevel::Admin, None).ok(), Some(Scope::Admin));
    assert_eq!(
        scope_for(AuthLevel::Admin, Some("docs")).ok(),
        Some(Scope::AdminOfSpace("docs"))
    );
    assert_eq!(
        scope_for(AuthLevel::Operator, Some("docs")).ok(),
        Some(Scope::Operator)
    );
    assert_eq!(
        scope_for(AuthLevel::SpaceAdmin, Some("docs")).ok(),
        Some(Scope::SpaceAdmin("docs"))
    );
    assert_eq!(
        scope_for(AuthLevel::SpaceWrite, Some("docs")).ok(),
        Some(Scope::SpaceWriter("docs"))
    );
    for level in [
        AuthLevel::Public,
        AuthLevel::SpaceRead,
        AuthLevel::HandlerGated("bespoke"),
    ] {
        let refused = scope_for(level, Some("docs")).expect_err("no write scope");
        assert_eq!(refused.0, StatusCode::INTERNAL_SERVER_ERROR);
    }
    let refused = scope_for(AuthLevel::SpaceWrite, None).expect_err("space route without a space");
    assert_eq!(refused.0, StatusCode::INTERNAL_SERVER_ERROR);
}

/// The authorized openers, split so this file does not name them whole.
const OPENERS: [&str; 2] = [
    concat!("sakka_db::authorized::", "begin("),
    concat!("sakka_db::authorized::", "begin_content("),
];

/// Every engine write opened with an authorized opener goes through
/// `WriteAuthority`, which takes the scope from the route.
#[test]
fn only_this_module_calls_the_authorized_opener() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let own = root.join("api").join("write_authority.rs");
    let mut callers = Vec::new();
    let mut pending = vec![root];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory).expect("source directory") {
            let path = entry.expect("source entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs")
                && path != own
                && OPENERS.iter().any(|opener| {
                    std::fs::read_to_string(&path)
                        .expect("source file")
                        .contains(opener)
                })
            {
                callers.push(path.display().to_string());
            }
        }
    }
    assert!(
        callers.is_empty(),
        "the authorized opener is called outside write_authority.rs: {callers:#?}"
    );
}
