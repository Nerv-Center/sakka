//! Emit JSON Schema for the API response types that the frontend validates,
//! plus a second, structurally different artifact: the settings manifest's
//! metadata (key/scope/type/flags - see `crate::api::settings_manifest`),
//! consumed as a plain data file rather than a JSON-Schema document.
//!
//! The single source of truth is the Rust struct/manifest;
//! `engine/schema/*.json`, `engine/schema/settings_manifest.meta.json`,
//! `web/src/api/generated/*.tb.ts`, and
//! `web/src/api/generated/settings-manifest.ts` are committed, generated
//! artifacts. Regenerate with `just gen-api-schema`; CI fails if they are
//! stale.
//!
//! Both emitters are `#[ignore]`d tests (invoked explicitly by name) because
//! the engine is a binary crate: a `src/bin/` target cannot import
//! `crate::api`, and a lib refactor is not worth it for a schema dump.
//! Adding a JSON-Schema root: add the struct's derive, then one line to
//! `roots()`. The two emitter test names share an `export_` prefix
//! on purpose - `scripts/_gen_api_schema.py` runs both with one filter.

#[cfg(test)]
mod export {
    use crate::api::invitations_handler::InvitationListResponse;
    use crate::api::posts::{PostFull, PostLight};
    use crate::api::settings_manifest;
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

    /// Emits the settings manifest's metadata (not a JSON-Schema document -
    /// see the module doc comment) to `engine/schema/settings_manifest.meta.json`.
    /// The `.meta.json` suffix (vs. plain `.json`) lets `gen-contracts.mjs`
    /// route this file to its own codegen step instead of `schema2typebox`.
    ///
    /// Run explicitly: `cargo test -p sakka export_settings_manifest -- --ignored`
    #[test]
    #[ignore = "schema emitter, not a test - run via just gen-api-schema"]
    fn export_settings_manifest() {
        let schema_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("schema");
        std::fs::create_dir_all(&schema_dir).expect("mkdir engine/schema");
        let json = serde_json::to_string_pretty(&settings_manifest::manifest_meta_json())
            .expect("serialize settings manifest metadata");
        std::fs::write(schema_dir.join("settings_manifest.meta.json"), json + "\n")
            .unwrap_or_else(|e| panic!("write schema/settings_manifest.meta.json: {e}"));
    }
}
