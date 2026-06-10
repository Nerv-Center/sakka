//! Emit JSON Schema for the API response types that the frontend validates.
//!
//! The single source of truth is the Rust struct; `engine/schema/*.json` and
//! `web/src/api/generated/*.tb.ts` are committed, generated artifacts.
//! Regenerate with `just gen-api-schema`; CI fails if they are stale.
//!
//! The emitter is an `#[ignore]`d test (invoked explicitly by name) because
//! the engine is a binary crate: a `src/bin/` target cannot import
//! `crate::api`, and a lib refactor is not worth it for a schema dump.
//! Adding a root: add the struct's derive, then one line to `roots()`.

#[cfg(test)]
mod export {
    use crate::api::invitations_handler::InvitationListResponse;
    use crate::api::posts::{PostFull, PostLight};
    use crate::api::spaces::SpaceInfo;
    use crate::api::user_profile_handler::UserProfileResponse;
    use crate::api::users_handler::{UserEntry, UserListResponse};
    use sakka_auth::UserInfo;

    /// Every schema root the frontend consumes. Nested types (Contributor,
    /// PostInfo, PostContribRef, InvitationEntry, RedeemerRow, StatusCounts)
    /// ride along inside these roots via `$defs` and are inlined by the TS
    /// generator - they do not need their own entry.
    fn roots() -> Vec<(&'static str, schemars::Schema)> {
        vec![
            ("user_info", schemars::schema_for!(UserInfo)),
            ("post_light", schemars::schema_for!(PostLight)),
            ("space_info", schemars::schema_for!(SpaceInfo)),
            ("post_full", schemars::schema_for!(PostFull)),
            ("user_entry", schemars::schema_for!(UserEntry)),
            ("user_list_response", schemars::schema_for!(UserListResponse)),
            ("user_profile_response", schemars::schema_for!(UserProfileResponse)),
            ("invitation_list_response", schemars::schema_for!(InvitationListResponse)),
        ]
    }

    /// Run explicitly: `cargo test -p sakka export_api_schemas -- --ignored`
    #[test]
    #[ignore = "schema emitter, not a test - run via just gen-api-schema"]
    fn export_api_schemas() {
        let schema_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema");
        std::fs::create_dir_all(&schema_dir).expect("mkdir engine/schema");
        for (name, schema) in roots() {
            let json = serde_json::to_string_pretty(&schema).expect("serialize schema");
            std::fs::write(schema_dir.join(format!("{name}.json")), json + "\n")
                .unwrap_or_else(|e| panic!("write schema/{name}.json: {e}"));
        }
    }
}
