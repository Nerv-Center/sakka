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
    use crate::api::addons::{AddonPlacement, AddonSlot, AddonType, CssResponse};
    use crate::api::audit_handler::AuditEntry;
    use crate::api::auth::{AuthTheme, BootstrapStatus};
    use crate::api::baitai_admin_handler::{CancelResponse, RetryResponse};
    use crate::api::build_handler::{PreviewResult, TriggerBuildResponse};
    use crate::api::bundles::{BundleInfo, FrozenResponse};
    use crate::api::categories::{
        CategoryDeleteResponse, CategoryDeletionCount, CategoryDeletionStarted, CategoryInfo,
    };
    use crate::api::components::{ComponentConfigState, ComponentInfo};
    use crate::api::crawlers_handler::{
        CanaryVerifyResponse, CrawlerObservationStatus, RobotsPreviewResponse,
    };
    use crate::api::encoding_handler::{EncodingBatchResponse, EncodingCatalog, EncodingPreset};
    use crate::api::firewall_handler::{
        AllowlistResponse, BlocklistResponse, ConnectionLogResponse, FirewallStatus,
    };
    use crate::api::git_handler::{
        GitConfigResponse, GitStatusResponse, RestoreResponse, SyncResponse, VersionContent,
    };
    use crate::api::git_remotes_handler::{
        GitRemoteInfo, GitRemoteStatus, GitRemoteSyncResponse, RemoteDeleteResponse,
    };
    use crate::api::honeypot_handler::HoneypotListResponse;
    use crate::api::investigations::{
        InvestigationList, InvestigationPostContent, InvestigationRecord, PreparedInvestigation,
    };
    use crate::api::invitations_handler::{
        CreateInvitationResponse, InvitationEntry, InvitationListResponse,
        PublicInvitationResponse, ThemeResponse,
    };
    use crate::api::layout::LayoutState;
    use crate::api::lib_handler::{LibModule, LibModuleContent};
    use crate::api::lsp::LspStatus;
    use crate::api::media::move_ops::{BulkMoveResponse, MigrateResponse, MoveMediaResponse};
    use crate::api::media::{
        AdminMediaEntry, BulkDeleteResponse, MediaBackendsResponse, MediaMetadataResponse,
        MediaTagOptionsResponse, MediaTagsResponse, MediaUsage, MediaUseSummary,
        SetVisibilityResponse, SpaceMediaEntry, UploadUsageResponse,
    };
    use crate::api::media_config::MediaConfigResponse;
    use crate::api::oidc::OidcProviderInfo;
    use crate::api::operator_access::OperatorCapabilities;
    use crate::api::packages::PackageListResponse;
    use crate::api::pages_handler::editor::catalog::PageEditorCatalog;
    use crate::api::pages_handler::{CreatePageResponse, PageTemplate};
    use crate::api::permissions_handler::{PermissionEntry, SpaceMemberEntry};
    use crate::api::post_contributors_handler::ContributorsResponse;
    use crate::api::post_shares_handler::SharedUser;
    use crate::api::posts::expected_state::SavedPost;
    use crate::api::posts::{BacklinkRef, PostCount, PostEntry, PostFull, PostInfo, PostLight};
    use crate::api::preview_handler::StorePreviewResponse;
    use crate::api::profile_handler::UpdateProfileResponse;
    use crate::api::remix_handler::RemixUsage;
    use crate::api::responses::{DeletedFlag, DeletedId, DeletedName, OkResponse, RemovedResponse};
    use crate::api::section_types::SectionTypeDef;
    use crate::api::settings::{ImportResult, SettingsExport, SettingsResponse};
    use crate::api::settings_manifest;
    use crate::api::settings_scoped::{PatchResponse, ScopeSettings};
    use crate::api::snippets::SnippetDef;
    use crate::api::space_customization_policy_handler::{
        AdminSpaceSummary, SpaceCustomizationPolicy,
    };
    use crate::api::space_invite_policy_handler::InvitePolicyResponse;
    use crate::api::space_role_handler::MySpacePermission;
    use crate::api::spaces::SpaceInfo;
    use crate::api::stats::StatsResponse;
    use crate::api::tags::TagInfo;
    use crate::api::themes::fonts::FontFamily;
    use crate::api::themes::structure::ThemeStructure;
    use crate::api::themes::tokens::{ThemeOverrides, ThemeTokens};
    use crate::api::themes::{
        CardPayload, CardStyleInfo, OkKeyResponse, SavedCountScope, SavedFlagScope, SavedPath,
        ScopedValueResponse, SectionPayload, ThemeFile, ThemeFileContent, ThemeInfo,
    };
    use crate::api::totp_handler::{TotpSetupResponse, TotpStatusResponse};
    use crate::api::trash::TrashedPost;
    use crate::api::upload_allowance_handler::UploadAllowance;
    use crate::api::user_profile_handler::UserProfileResponse;
    use crate::api::users_handler::{UserAccess, UserEntry, UserListResponse};
    use crate::api::webauthn_handler::{PasskeyInfo, StateOptions};
    use baitai_types::BaitaiJobsResponse;
    use sakka_auth::{AuthResponse, LoginResult, UserInfo};
    use sakka_content::page_document::{ManagedSnippet, PageDocument, PageDraft, PageEditorState};
    use sakka_content::render::manifest::ThemeManifest;
    use sakka_db::category_deletions::CategoryDeletion;
    use sakka_db::firewall::{AllowEntry, BlocklistEntry};
    use sakka_db::media_remixes::Remix;
    use sakka_db::pages::{Page, PageSummary};
    use sakka_git::VersionEntry;
    use sakka_media::MediaEntry;
    use schemars::transform::{ReplaceBoolSchemas, Transform};

    /// Companion to `ReplaceBoolSchemas`, for a shape it doesn't reach: an
    /// `Option<serde_json::Value>` field (e.g. `ThemeManifest.background`)
    /// with a doc comment and/or `#[serde(default)]` present. schemars'
    /// `Option<T>` handling folds the inner "matches anything" schema away as
    /// redundant against its own null-or-anything union *before*
    /// `ReplaceBoolSchemas` ever runs, leaving only the annotations
    /// (`description`, `default`) that were merged onto the field - an object
    /// schema with none of the keywords (`type`, `$ref`, `anyOf`, ...)
    /// schema2typebox's parser dispatch switches on, so generation fails with
    /// "Unsupported schema" instead of lowering to `Type.Unknown()` the way a
    /// bare `Value` field does. This finds any object schema with no
    /// type-establishing keyword and clears it to the empty schema, matching
    /// what `ReplaceBoolSchemas` produces for a bare `Value` field.
    #[derive(Debug, Clone, Default)]
    struct ClearUntypedAnnotationOnlySchemas;

    impl Transform for ClearUntypedAnnotationOnlySchemas {
        fn transform(&mut self, schema: &mut schemars::Schema) {
            const TYPE_KEYWORDS: &[&str] = &[
                "type",
                "$ref",
                "anyOf",
                "oneOf",
                "allOf",
                "not",
                "enum",
                "const",
                "items",
                "properties",
                "additionalProperties",
                "patternProperties",
            ];
            if let Some(obj) = schema.as_object()
                && !obj.is_empty()
                && !TYPE_KEYWORDS.iter().any(|k| obj.contains_key(*k))
            {
                *schema = schemars::json_schema!({});
            }
            schemars::transform::transform_subschemas(self, schema);
        }
    }

    /// `schema_for!(T)` (used below) expands to a brand-new
    /// `SchemaGenerator::default().into_root_schema_for::<T>()` per call, so
    /// every root gets its own generator - no shared-generator state to worry
    /// about, and no risk of one root's `$ref`s pointing at another root's
    /// `$defs`. This does the same, but through a generator with one added
    /// transform: `serde_json::Value`'s own `JsonSchema` impl emits the
    /// literal JSON-Schema boolean `true` ("matches anything"), which
    /// schema2typebox cannot lower to a valid TypeBox schema (`true` is not a
    /// `TSchema`) - any free-form field anywhere in a root's tree would break
    /// `pnpm build` at the generated-contract boundary. `ReplaceBoolSchemas`
    /// rewrites those boolean schemas to the semantically identical `{}` (an
    /// empty, unconstrained schema), which schema2typebox lowers to
    /// `Type.Unknown()`. `skip_additional_properties: true` leaves
    /// `"additionalProperties": true` untouched - the existing
    /// `HashMap<String, Value>` free-form idiom (`SpaceInfo.sections`) already
    /// produces a schema2typebox-friendly shape on its own and must not be
    /// rewritten differently.
    fn schema_for_root<T: schemars::JsonSchema + ?Sized>() -> schemars::Schema {
        schema_with_settings::<T>(schemars::generate::SchemaSettings::default())
    }

    // These versioned documents serialize every field, including nullable and
    // defaulted fields. The response contract must describe that actual output.
    fn serialized_schema<T: schemars::JsonSchema + ?Sized>() -> schemars::Schema {
        schema_with_settings::<T>(schemars::generate::SchemaSettings::default().for_serialize())
    }

    fn schema_with_settings<T: schemars::JsonSchema + ?Sized>(
        settings: schemars::generate::SchemaSettings,
    ) -> schemars::Schema {
        // `ReplaceBoolSchemas` is `#[non_exhaustive]` - built via `default()`
        // + a field write rather than struct-literal syntax, which is
        // blocked for non_exhaustive types outside their defining crate even
        // with a `..Default::default()` base.
        let mut replace_bool_schemas = ReplaceBoolSchemas::default();
        replace_bool_schemas.skip_additional_properties = true;
        settings
            .with_transform(replace_bool_schemas)
            .with_transform(ClearUntypedAnnotationOnlySchemas)
            .into_generator()
            .into_root_schema_for::<T>()
    }

    /// Every schema root the frontend consumes. Nested types (Contributor,
    /// PostContribRef, RedeemerRow, StatusCounts, FieldDef, ShowWhen) ride
    /// along inside these roots via `$defs` and are inlined by the TS
    /// generator - they do not need their own entry.
    fn roots() -> Vec<(&'static str, schemars::Schema)> {
        vec![
            ("user_info", schema_for_root::<UserInfo>()),
            ("login_result", schema_for_root::<LoginResult>()),
            ("auth_response", schema_for_root::<AuthResponse>()),
            ("state_options", schema_for_root::<StateOptions>()),
            ("passkey_info", schema_for_root::<PasskeyInfo>()),
            ("lsp_status", schema_for_root::<LspStatus>()),
            ("bootstrap_status", schema_for_root::<BootstrapStatus>()),
            (
                "totp_status_response",
                schema_for_root::<TotpStatusResponse>(),
            ),
            (
                "totp_setup_response",
                schema_for_root::<TotpSetupResponse>(),
            ),
            (
                "prepared_investigation",
                schema_for_root::<PreparedInvestigation>(),
            ),
            (
                "investigation_record",
                schema_for_root::<InvestigationRecord>(),
            ),
            ("investigation_list", schema_for_root::<InvestigationList>()),
            (
                "investigation_post_content",
                schema_for_root::<InvestigationPostContent>(),
            ),
            ("auth_theme", schema_for_root::<AuthTheme>()),
            ("oidc_provider", schema_for_root::<OidcProviderInfo>()),
            (
                "operator_capabilities",
                schema_for_root::<OperatorCapabilities>(),
            ),
            ("post_light", schema_for_root::<PostLight>()),
            ("space_info", schema_for_root::<SpaceInfo>()),
            ("post_full", schema_for_root::<PostFull>()),
            ("post_info", schema_for_root::<PostInfo>()),
            ("saved_post", schema_for_root::<SavedPost>()),
            ("post_entry", serialized_schema::<PostEntry>()),
            ("post_count", schema_for_root::<PostCount>()),
            ("backlink_ref", schema_for_root::<BacklinkRef>()),
            (
                "contributors_response",
                schema_for_root::<ContributorsResponse>(),
            ),
            ("category_info", schema_for_root::<CategoryInfo>()),
            (
                "category_delete_response",
                schema_for_root::<CategoryDeleteResponse>(),
            ),
            (
                "category_deletion_started",
                schema_for_root::<CategoryDeletionStarted>(),
            ),
            (
                "category_deletion_count",
                schema_for_root::<CategoryDeletionCount>(),
            ),
            ("category_deletion", schema_for_root::<CategoryDeletion>()),
            ("trashed_post", schema_for_root::<TrashedPost>()),
            ("tag_info", schema_for_root::<TagInfo>()),
            ("user_entry", schema_for_root::<UserEntry>()),
            ("user_access", schema_for_root::<UserAccess>()),
            ("user_list_response", schema_for_root::<UserListResponse>()),
            (
                "upload_usage_response",
                schema_for_root::<UploadUsageResponse>(),
            ),
            ("upload_allowance", schema_for_root::<UploadAllowance>()),
            (
                "user_profile_response",
                schema_for_root::<UserProfileResponse>(),
            ),
            (
                "update_profile_response",
                schema_for_root::<UpdateProfileResponse>(),
            ),
            (
                "my_space_permission",
                schema_for_root::<MySpacePermission>(),
            ),
            (
                "admin_space_summary",
                schema_for_root::<AdminSpaceSummary>(),
            ),
            (
                "space_customization_policy",
                schema_for_root::<SpaceCustomizationPolicy>(),
            ),
            (
                "invite_policy_response",
                schema_for_root::<InvitePolicyResponse>(),
            ),
            ("permission_entry", schema_for_root::<PermissionEntry>()),
            ("space_member", schema_for_root::<SpaceMemberEntry>()),
            ("shared_user", schema_for_root::<SharedUser>()),
            (
                "invitation_list_response",
                schema_for_root::<InvitationListResponse>(),
            ),
            ("invitation_entry", schema_for_root::<InvitationEntry>()),
            (
                "create_invitation_response",
                schema_for_root::<CreateInvitationResponse>(),
            ),
            ("invitation_theme", schema_for_root::<ThemeResponse>()),
            (
                "public_invitation",
                schema_for_root::<PublicInvitationResponse>(),
            ),
            ("deleted_name", schema_for_root::<DeletedName>()),
            ("deleted_flag", schema_for_root::<DeletedFlag>()),
            ("deleted_id", schema_for_root::<DeletedId>()),
            ("ok_response", schema_for_root::<OkResponse>()),
            ("removed_response", schema_for_root::<RemovedResponse>()),
            ("section_type_def", schema_for_root::<SectionTypeDef>()),
            ("media_entry", schema_for_root::<MediaEntry>()),
            ("space_media_entry", schema_for_root::<SpaceMediaEntry>()),
            ("admin_media_entry", schema_for_root::<AdminMediaEntry>()),
            ("media_usage", schema_for_root::<MediaUsage>()),
            ("media_use_summary", schema_for_root::<MediaUseSummary>()),
            (
                "bulk_delete_response",
                schema_for_root::<BulkDeleteResponse>(),
            ),
            (
                "move_media_response",
                schema_for_root::<MoveMediaResponse>(),
            ),
            ("bulk_move_response", schema_for_root::<BulkMoveResponse>()),
            (
                "set_visibility_response",
                schema_for_root::<SetVisibilityResponse>(),
            ),
            (
                "media_metadata_response",
                schema_for_root::<MediaMetadataResponse>(),
            ),
            (
                "media_tags_response",
                schema_for_root::<MediaTagsResponse>(),
            ),
            (
                "media_tag_options_response",
                schema_for_root::<MediaTagOptionsResponse>(),
            ),
            ("migrate_response", schema_for_root::<MigrateResponse>()),
            (
                "media_backends_response",
                schema_for_root::<MediaBackendsResponse>(),
            ),
            (
                "media_config_response",
                schema_for_root::<MediaConfigResponse>(),
            ),
            ("stats_response", schema_for_root::<StatsResponse>()),
            ("theme_info", schema_for_root::<ThemeInfo>()),
            ("theme_file", schema_for_root::<ThemeFile>()),
            ("theme_file_content", schema_for_root::<ThemeFileContent>()),
            ("theme_manifest", schema_for_root::<ThemeManifest>()),
            ("theme_tokens", schema_for_root::<ThemeTokens>()),
            ("theme_structure", schema_for_root::<ThemeStructure>()),
            ("theme_overrides", schema_for_root::<ThemeOverrides>()),
            ("font_family", schema_for_root::<FontFamily>()),
            ("saved_count_scope", schema_for_root::<SavedCountScope>()),
            ("saved_flag_scope", schema_for_root::<SavedFlagScope>()),
            (
                "scoped_value_response",
                schema_for_root::<ScopedValueResponse>(),
            ),
            ("saved_path", schema_for_root::<SavedPath>()),
            ("card_style_info", schema_for_root::<CardStyleInfo>()),
            ("card_payload", schema_for_root::<CardPayload>()),
            ("section_payload", schema_for_root::<SectionPayload>()),
            ("ok_key_response", schema_for_root::<OkKeyResponse>()),
            ("component_info", schema_for_root::<ComponentInfo>()),
            (
                "component_config_state",
                schema_for_root::<ComponentConfigState>(),
            ),
            ("layout_state", schema_for_root::<LayoutState>()),
            ("addon_slot", schema_for_root::<AddonSlot>()),
            ("addon_type", schema_for_root::<AddonType>()),
            ("addon_placement", schema_for_root::<AddonPlacement>()),
            ("css_response", schema_for_root::<CssResponse>()),
            ("snippet_def", schema_for_root::<SnippetDef>()),
            ("settings_response", schema_for_root::<SettingsResponse>()),
            ("scope_settings", schema_for_root::<ScopeSettings>()),
            (
                "patch_settings_response",
                schema_for_root::<PatchResponse>(),
            ),
            ("settings_export", schema_for_root::<SettingsExport>()),
            ("import_result", schema_for_root::<ImportResult>()),
            ("firewall_status", schema_for_root::<FirewallStatus>()),
            ("allow_entry", schema_for_root::<AllowEntry>()),
            ("blocklist_entry", schema_for_root::<BlocklistEntry>()),
            ("allowlist_response", schema_for_root::<AllowlistResponse>()),
            ("blocklist_response", schema_for_root::<BlocklistResponse>()),
            (
                "connection_log_response",
                schema_for_root::<ConnectionLogResponse>(),
            ),
            (
                "honeypot_list_response",
                schema_for_root::<HoneypotListResponse>(),
            ),
            (
                "logs_response",
                schema_for_root::<crate::api::logs_handler::LogsResponse>(),
            ),
            (
                "robots_preview_response",
                schema_for_root::<RobotsPreviewResponse>(),
            ),
            (
                "crawler_observation_status",
                schema_for_root::<CrawlerObservationStatus>(),
            ),
            (
                "crawler_observation",
                schema_for_root::<mamori::crawlers::observation::CrawlerObservation>(),
            ),
            (
                "canary_verify_response",
                schema_for_root::<CanaryVerifyResponse>(),
            ),
            ("audit_entry", schema_for_root::<AuditEntry>()),
            ("git_status", schema_for_root::<GitStatusResponse>()),
            (
                "git_config_response",
                schema_for_root::<GitConfigResponse>(),
            ),
            ("version_entry", schema_for_root::<VersionEntry>()),
            ("version_content", schema_for_root::<VersionContent>()),
            ("restore_response", schema_for_root::<RestoreResponse>()),
            ("sync_response", schema_for_root::<SyncResponse>()),
            ("git_remote_info", schema_for_root::<GitRemoteInfo>()),
            ("git_remote_status", schema_for_root::<GitRemoteStatus>()),
            (
                "git_remote_sync_response",
                schema_for_root::<GitRemoteSyncResponse>(),
            ),
            (
                "remote_delete_response",
                schema_for_root::<RemoteDeleteResponse>(),
            ),
            ("page_summary", schema_for_root::<PageSummary>()),
            ("page_full", schema_for_root::<Page>()),
            ("page_template", schema_for_root::<PageTemplate>()),
            (
                "create_page_response",
                schema_for_root::<CreatePageResponse>(),
            ),
            (
                "document_preview_context",
                serialized_schema::<
                    crate::api::post_documents::preview_context::DocumentPreviewContext,
                >(),
            ),
            (
                "post_document_state",
                serialized_schema::<sakka_db::post_documents::PostDocumentState>(),
            ),
            (
                "resolved_post",
                serialized_schema::<crate::api::post_documents::ResolvedPost>(),
            ),
            (
                "post_status",
                serialized_schema::<sakka_db::post_documents::PostStatus>(),
            ),
            (
                "post_state",
                serialized_schema::<sakka_db::post_documents::PostState>(),
            ),
            (
                "live_info",
                serialized_schema::<sakka_db::post_documents::LiveInfo>(),
            ),
            (
                "person",
                serialized_schema::<sakka_db::post_documents::Person>(),
            ),
            (
                "version_list",
                serialized_schema::<sakka_db::post_documents::VersionList>(),
            ),
            (
                "published_version",
                serialized_schema::<sakka_db::post_documents::PublishedVersion>(),
            ),
            (
                "draft_slot_entry",
                serialized_schema::<sakka_db::post_documents::DraftSlotEntry>(),
            ),
            (
                "version_origin",
                serialized_schema::<sakka_db::post_documents::VersionOrigin>(),
            ),
            (
                "version_source",
                serialized_schema::<sakka_db::post_documents::VersionSource>(),
            ),
            (
                "live_comparison",
                serialized_schema::<sakka_db::post_documents::LiveComparison>(),
            ),
            (
                "post_document_summary",
                serialized_schema::<sakka_db::post_documents::PostDocumentSummary>(),
            ),
            (
                "post_revision_summary",
                serialized_schema::<sakka_db::post_documents::RevisionSummary>(),
            ),
            (
                "post_revision_record",
                serialized_schema::<sakka_db::post_documents::RevisionRecord>(),
            ),
            (
                "document_draft",
                serialized_schema::<sakka_content::content::source_envelope::DocumentDraft>(),
            ),
            (
                "document_preview",
                serialized_schema::<crate::api::post_documents::DocumentPreview>(),
            ),
            (
                "table_connection_info",
                serialized_schema::<crate::api::table_sources::ConnectionInfo>(),
            ),
            (
                "snapshot_candidate",
                serialized_schema::<sakka_db::table_sources::candidates::SnapshotCandidate>(),
            ),
            (
                "table_mapping",
                serialized_schema::<sakka_content::content::table_sources::TableMappingV1>(),
            ),
            (
                "post_schedule",
                serialized_schema::<sakka_db::post_documents::PostSchedule>(),
            ),
            ("page_document", serialized_schema::<PageDocument>()),
            ("page_draft", serialized_schema::<PageDraft>()),
            ("page_editor_state", serialized_schema::<PageEditorState>()),
            (
                "publication_operation",
                serialized_schema::<sakka_content::publication_operation::PublicationOperation>(),
            ),
            (
                "sidebar_draft",
                serialized_schema::<sakka_content::sidebar_document::SidebarDraft>(),
            ),
            (
                "sidebar_editor_state",
                serialized_schema::<sakka_content::sidebar_document::SidebarEditorState>(),
            ),
            (
                "sidebar_summary",
                serialized_schema::<sakka_content::sidebar_document::SidebarSummary>(),
            ),
            (
                "sidebar_target_choice",
                serialized_schema::<crate::api::pages_handler::sidebars::SidebarTargetChoice>(),
            ),
            (
                "sidebar_preview_route",
                serialized_schema::<
                    crate::api::pages_handler::sidebars::preview::SidebarPreviewRoute,
                >(),
            ),
            (
                "page_editor_catalog",
                serialized_schema::<PageEditorCatalog>(),
            ),
            (
                "space_portal_draft",
                serialized_schema::<sakka_content::space_portal::SpacePortalDraft>(),
            ),
            (
                "space_portal_editor_state",
                serialized_schema::<sakka_content::space_portal::SpacePortalEditorState>(),
            ),
            (
                "portal_catalog",
                serialized_schema::<crate::api::space_portals::catalog::PortalCatalog>(),
            ),
            (
                "home_portal_draft",
                serialized_schema::<sakka_content::home_portal::HomePortalDraft>(),
            ),
            (
                "home_portal_editor_state",
                serialized_schema::<sakka_content::home_portal::HomePortalEditorState>(),
            ),
            (
                "space_page_draft",
                serialized_schema::<sakka_content::space_page::SpacePageDraft>(),
            ),
            (
                "space_page_editor_state",
                serialized_schema::<sakka_content::space_page::SpacePageEditorState>(),
            ),
            (
                "space_page_list",
                serialized_schema::<sakka_content::space_page::SpacePageList>(),
            ),
            (
                "navigation_draft",
                serialized_schema::<sakka_content::navigation::NavigationDraft>(),
            ),
            (
                "navigation_editor_state",
                serialized_schema::<sakka_content::navigation::NavigationEditorState>(),
            ),
            (
                "navigation_catalog",
                serialized_schema::<crate::api::space_navigation::NavigationCatalog>(),
            ),
            (
                "destination",
                serialized_schema::<sakka_content::navigation::Destination>(),
            ),
            (
                "link_destination",
                serialized_schema::<sakka_content::navigation::LinkDestination>(),
            ),
            (
                "destination_page",
                serialized_schema::<sakka_content::navigation::DestinationPage>(),
            ),
            (
                "section_destination",
                serialized_schema::<crate::api::space_navigation::destinations::SectionDestination>(
                ),
            ),
            ("managed_snippet", serialized_schema::<ManagedSnippet>()),
            ("remix", schema_for_root::<Remix>()),
            ("remix_usage", schema_for_root::<RemixUsage>()),
            ("lib_module", schema_for_root::<LibModule>()),
            ("lib_module_content", schema_for_root::<LibModuleContent>()),
            ("bundle_info", schema_for_root::<BundleInfo>()),
            ("frozen_response", schema_for_root::<FrozenResponse>()),
            (
                "package_list_response",
                schema_for_root::<PackageListResponse>(),
            ),
            (
                "trigger_build_response",
                schema_for_root::<TriggerBuildResponse>(),
            ),
            ("preview_result", schema_for_root::<PreviewResult>()),
            (
                "store_preview_response",
                schema_for_root::<StorePreviewResponse>(),
            ),
            ("encoding_catalog", schema_for_root::<EncodingCatalog>()),
            ("encoding_preset", schema_for_root::<EncodingPreset>()),
            (
                "encoding_batch_response",
                schema_for_root::<EncodingBatchResponse>(),
            ),
            (
                "baitai_jobs_response",
                schema_for_root::<BaitaiJobsResponse>(),
            ),
            ("retry_response", schema_for_root::<RetryResponse>()),
            ("cancel_response", schema_for_root::<CancelResponse>()),
            (
                "instance_tag_lists_response",
                schema_for_root::<crate::api::tag_lists::InstanceTagListsResponse>(),
            ),
            (
                "space_tag_lists_response",
                schema_for_root::<crate::api::tag_lists::SpaceTagListsResponse>(),
            ),
            (
                "tag_list_attachment_response",
                schema_for_root::<crate::api::tag_lists::TagListAttachmentResponse>(),
            ),
            (
                "tag_list_editor_response",
                schema_for_root::<crate::api::tag_lists::EditorListResponse>(),
            ),
            (
                "tag_list_delete_impact_response",
                schema_for_root::<crate::api::tag_lists::TagListDeleteImpactResponse>(),
            ),
            (
                "tag_list_tag_page_response",
                schema_for_root::<crate::api::tag_lists::TagPageResponse>(),
            ),
            (
                "tag_list_tag_impact_response",
                schema_for_root::<crate::api::tag_lists::TagImpactResponse>(),
            ),
            (
                "tag_list_spaces_response",
                schema_for_root::<crate::api::tag_lists::ListSpacesResponse>(),
            ),
            (
                "tag_list_created_id",
                schema_for_root::<crate::api::tag_lists::TagListCreatedId>(),
            ),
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
