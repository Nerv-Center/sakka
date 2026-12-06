// Mirrors the Rust API structs in engine/src/api/

// --- Generated contracts ------------------------------------------------
// These types are re-exported from ./generated (Static<> of the TypeBox
// schemas produced by `just gen-api-schema`). The Rust struct is the source
// of truth - do not re-declare these shapes by hand. Nested shapes that have
// no standalone schema root are derived structurally from their parent.
export type {
  UserInfo, PostLight, SpaceInfo, PostFull, UserEntry,
  UserListResponse, UserProfileResponse, InvitationListResponse,
  CrawlerObservation, CrawlerObservationStatus,
  EncodingCatalog, EncodingPreset, EncodingBatchResponse,
  UploadAllowance,
} from './generated'
export type UploadUsage = import('./generated').UploadUsageResponse
export type EncodingRecipe = import('./generated').EncodingCatalog['templates'][number]['recipe']
export type PostVisibility = import('./generated').PostInfo['visibility']
import type {
  UserInfo,
  PostStatus,
  InvitationListResponse as GenInvitationList,
  UserProfileResponse as GenUserProfile,
} from './generated'
export type InvitationEntry = GenInvitationList['invitations'][number]
export type InviteRedeemer = NonNullable<InvitationEntry['redeemers']>[number]
export type StatusCounts = GenInvitationList['counts']
export type PostContribRef = GenUserProfile['posts_contributed'][number]

export interface CreateSpace {
  name: string
  description?: string
  theme?: string
  space_type?: string
  layout?: string
  visibility?: string
  default_visibility?: string
  default_license?: string
}

export interface UpdateSpace {
  name?: string
  description?: string
  theme?: string
  space_type?: string
  layout?: string
  cover?: string
  cover_remix_id?: number
  cover_video?: string
  visibility?: string
  default_visibility?: string
  default_license?: string
  backend_name?: string
  git_remote?: string
}

/** A landing-page section block (space Portal editor). Free-form props ride
 *  alongside `type`; the engine validates the type and the allocation props
 *  (`limit`, `sidebar_count`). */
export type SpaceSection = { type: string } & Record<string, unknown>

/** The generated SpaceInfo omits `sections` — the Rust struct skips it from
 *  the schema (toml-valued props have no JsonSchema impl), but the wire
 *  response carries it. Intersect when reading a space's landing sections. */
export type SpaceWithSections = import('./generated').SpaceInfo & { sections?: SpaceSection[] }

/** One entry of GET /api/spaces/section-types — the space landing-page
 *  section vocabulary (same shape as the Portal catalog's section types). */
export interface SpaceSectionTypeDef {
  name: string
  label: string
  fields: { name: string; label: string; field_type: string; default?: unknown; options?: string[] }[]
}

/** Narrow payload for the per-space space-admin settings endpoint.
 *  Intentionally omits infrastructure fields (git_remote, backend_name)
 *  and space_type — only a system admin may change those via PUT /spaces/{slug}. */
export interface SpaceSettingsUpdate {
  name?: string
  description?: string
  visibility?: string
  theme?: string
  default_visibility?: string
  default_license?: string
  // Presentation — how this space's card/landing render (space-admin territory).
  layout?: string
  sections?: SpaceSection[]
  cover?: string
  cover_remix_id?: number
  cover_video?: string
  card_label?: string
  accent_color?: string
  card_source?: string
  card_animation?: string
}

// --- Categories ---

export interface CategoryInfo {
  slug: string
  name: string
  description?: string | null
  icon?: string | null
  color?: string | null
  post_count: number
}

export interface CreateCategory {
  name: string
  description?: string
  icon?: string
  color?: string
}

export interface UpdateCategory {
  name?: string
  description?: string
  icon?: string
  color?: string
}

export interface MovePost {
  target_space: string
  target_category: string
}

// --- Posts ---

export interface PostInfo {
  slug: string
  title: string
  date: string
  tags: string[]
  byline?: string | null
  summary?: string | null
  draft: boolean
  content_type: string
  publish_at?: string | null
  visibility: PostVisibility
  sticky: boolean
  parent_category?: string | null
  parent_slug?: string | null
  license?: string | null
  cover?: string | null
  modified?: number | null
  /** Most recent visible contributor; null when no contributors or all opted out. */
  last_editor?: Contributor | null
}

// --- Contributors / User profiles ---

export interface Contributor {
  identity:     string
  user_id?:     number | null
  display_name: string
  edit_count:   number
  last_seen:    number   // unix seconds
  is_local:     boolean
}

export interface ContributorsResponse {
  contributors: Contributor[]
  last_editor:  Contributor | null
}

export interface PostEntry extends PostInfo {
  space: string
  category: string
  status?: PostStatus
}

// NOTE: PostFull is re-exported from ./generated (the flat generated type).
// It is structurally equivalent to PostInfo + body; `interface PostFull extends PostInfo`
// is removed in favour of the generated Static<> type.

/** One incoming wikilink edge to a post, with a snippet of where it appears. */
export interface BacklinkRef {
  slug: string
  title: string
  category_slug: string
  context_snippet?: string | null
}

// NOTE: PostLight is re-exported from ./generated. PostInfo stays hand-written
// (rather than re-exported) because PostEntry extends it with space/category;
// both are now validated against the generated post_info/post_entry schemas.

export interface CreatePost {
  title: string
  date?: string
  slug?: string
  tags?: string[]
  byline?: string
  summary?: string
  draft?: boolean
  body: string
  publish_at?: string
  visibility?: string
  sticky?: boolean
  parent_category?: string | null
  parent_slug?: string | null
  license?: string
  cover?: string
}

export interface UpdatePost {
  title?: string
  slug?: string
  tags?: string[]
  byline?: string
  summary?: string
  draft?: boolean
  body?: string
  note?: string
  date?: string
  publish_at?: string
  visibility?: string
  sticky?: boolean
  parent_category?: string | null
  parent_slug?: string | null
  license?: string
  cover?: string
}

// --- Trash ---

export interface TrashedPost {
  managedPostId?: string | null
  revision?: string | null
  slug: string
  title: string
  date: string
  tags: string[]
  summary?: string | null
  draft: boolean
  space: string
  category: string
  deleted_at: string
}

// --- Tags ---

export interface TagInfo {
  name: string
  count: number
}

// --- Media ---

export interface MediaEntry {
  name: string
  size: number
  url: string
}

/** Per-space media entry from GET /spaces/{space}/media (readable-scoped). */
export interface SpaceMediaEntry {
  filename: string
  url: string
  size: number
  content_type: string
  is_private: boolean
}

export interface MediaUseSummary {
  count: number
  posts: MediaUsage[]
}

export interface AdminMediaEntry {
  filename: string
  content_type: string
  size: number
  sha256: string
  uploaded_at: number
  uploaded_by?: number | null
  uploaded_by_name?: string | null
  url: string
  backend: string
  backend_kind: 'local' | 's3'
  is_private: boolean
  used_in?: MediaUseSummary
}

export interface MediaUsage {
  space: string
  category: string
  slug: string
  title: string
  in_draft: boolean
}

// --- Settings ---

export interface EditorConfig {
  // #[serde(default = "default_true")] gives schemars a deserialize
  // fallback, so the generated contract marks the key optional too.
  tinymist_lsp?: boolean
}

// `path`/`source` are `Option<T>` in Rust (with no `skip_serializing_if`), so
// schemars marks them schema-optional as well as nullable — the wire response
// always sends both keys, but the generated contract allows absence too.
export interface LspStatus {
  /** True when `editor.tinymist_lsp` is enabled in sakka.toml. */
  enabled: boolean
  /** Absolute path to the resolved binary; null when not detected. */
  path?: string | null
  /** "env" if discovered via SAKKA_TINYMIST_PATH, "path" via PATH lookup. */
  source?: 'env' | 'path' | null
}

export interface SiteConfig {
  title: string
  base_url: string
  // These mirror SiteConfigPublic's Option<T> fields — schemars models an
  // Option<T> as schema-optional as well as nullable, so the generated
  // contract allows the key to be absent, not just null.
  description?: string | null
  default_theme?: string | null
  /** The theme the homepage renders with: the homepage theme setting, else the
   *  site's default theme. */
  homepage_theme: string
  posts_per_page?: number | null
  locale?: string | null
  date_format?: string | null
  default_license?: string | null
  default_visibility?: string | null
  editor?: EditorConfig
  allow_custom_js: boolean
  show_license_footer: boolean
  show_license_badge: boolean
}

export interface SettingsResponse {
  config: SiteConfig
  themes: string[]
  /** Present only when the request is authenticated. Option<String> in Rust
   *  - schemars models it as optional and nullable. */
  project_root_uri?: string | null
  runtime_settings: Record<string, string>
}

export interface UpdateSettings {
  title?: string
  base_url?: string
  description?: string
  // Registration policy (admin-only runtime settings)
  registration_open?: boolean
  invite_ttl_hours?: number
  default_theme?: string
  posts_per_page?: number
  locale?: string
  date_format?: string
  default_license?: string
  default_visibility?: string
  editor_tinymist_lsp?: boolean
  show_license_footer?: boolean
  show_license_badge?: boolean
  nav_links?: string
  footer_text?: string
  logo_url?: string
  logo_position?: string
  logo_size?: string
  show_title?: boolean
  admin_bar_style?: string
  homepage_theme?: string
  // Media conversion
  media_convert_webp?: boolean
  media_convert_avif?: boolean
  media_convert_jxl?: boolean
  media_convert_quality?: number
  media_convert_video_thumbnails?: boolean
  // Video transcoding
  media_convert_video_normalize?: boolean
  media_convert_video_optimize?: boolean
  media_convert_video_crf?: number
  media_convert_video_av1?: boolean
  media_convert_video_max_height?: number
  custom_snippets?: string
  crawler_policy?: string
  crawler_seo_index?: boolean
  crawler_ai_robots?: boolean
  crawler_ai_403?: boolean
  crawler_ai_xrobots?: boolean
  crawler_honeypot?: boolean
  crawler_tarpit?: boolean
  ip_reputation_enabled?: boolean
  ip_reputation_threshold?: number
  abuseipdb_key?: string
  crowdsec_url?: string
  crowdsec_key?: string
  block_tor?: boolean
  block_vpn?: boolean
  geoip_path?: string
  geoip_blocked_countries?: string
  geoip_allowed_countries?: string
  /** getipintel.net contact email (required by their API terms when enabled). */
  getipintel_email?: string
  mac_config?: string
}

export interface CustomSnippet {
  id: string
  name: string
  type: 'css' | 'js'
  code: string
  enabled: boolean
  sort_order: number
}

// --- Firewall ---
// Derived from ./generated, same as the block at the top of this file.
// These were hand-written copies sitting next to the TypeBox schemas that
// `request()` already validates the same responses against, so the
// compiler and the runtime were reading two independent descriptions of
// one Rust struct — and only the runtime would ever have noticed them
// drifting apart.

export type {
  FirewallStatus, ConnectionLogResponse,
  AllowEntry, BlocklistEntry, AllowlistResponse, BlocklistResponse,
} from './generated'
import type {
  FirewallStatus as GenFirewallStatus,
  ConnectionLogResponse as GenConnectionLog,
} from './generated'

// Nested shapes with no standalone schema root, derived structurally from
// their parent.
export type BlockEvent = GenFirewallStatus['recent_blocks'][number]
export type ProviderStatus = GenFirewallStatus['providers'][number]
export type ProviderState = ProviderStatus['state']
export type BlockCounters = GenFirewallStatus['counters']
export type HourlyBucket = GenFirewallStatus['hourly_blocks'][number]
export type ConnectionLogEntry = GenConnectionLog['entries'][number]

// --- Honeypot ---

export interface HoneypotEntry {
  ip: string
  user_agent: string
  hits: number
  first_seen: number
  last_seen: number
}

export interface HoneypotListResponse {
  entries: HoneypotEntry[]
  total: number
}

// --- Crawler Defense ---

export interface RobotsPreviewResponse {
  policy: 'open' | 'standard' | 'restrictive' | 'lockdown' | 'custom'
  robots_txt: string
  effective: {
    seo_index: boolean
    ai_robots: boolean
    ai_403: boolean
    ai_x_robots: boolean
    honeypot: boolean
    tarpit: boolean
  }
}

export interface CanaryVerifyRequest {
  text: string
  page_path?: string
}

export interface CanaryVerifyResponse {
  found: boolean
  verified?: boolean | null
  fingerprint?: string | null
}

export type { ThemeInfo, CreateTheme, ThemeFile, ThemeFileContent, FontFile, FontFamily } from './theme-types'

// --- Build / Preview ---

/** A theme (or per-scope theme assignment) that fell back to the site default
 *  during a build — surfaced so an admin doesn't need to tail server logs. */
export interface ThemeExclusion {
  theme: string
  reason: string
}

export interface PreviewRequest {
  body: string
}

export interface PreviewResult {
  html: string
}

/** `POST /api/preview/html` response — a short-lived token for the theme
 *  editor's iframe preview (`GET /api/preview/html/{token}`). */
export interface StorePreviewResponse {
  token: string
}

// --- Git / Versions ---

export interface GitStatus {
  enabled: boolean
  initialized: boolean
  remote_configured: boolean
  remote_url?: string | null
  unpushed_count: number
  total_versions: number
}

export interface VersionEntry {
  id: string
  full_id: string
  message: string
  note?: string | null
  timestamp: string
}

export interface VersionContent {
  id: string
  timestamp: string
  title: string
  body: string
}

export interface GitConfigResponse {
  enabled: boolean
  remote_url?: string | null
  auth_method?: string | null
  username?: string | null
  has_token: boolean
}

export interface UpdateGitConfig {
  enabled?: boolean
  remote_url?: string
  auth_method?: string
  username?: string
  token?: string
}

// --- Git Remotes (codenames) ---

export interface GitRemoteInfo {
  codename: string
  remote_url: string
  auth_method: string
  username: string
  has_token: boolean
  assigned_spaces: number
  created_at: number
  updated_at: number
}

export interface GitRemoteStatus {
  codename: string
  initialized: boolean
  has_remote: boolean
  unpushed_count: number
  total_versions: number
}

export interface CreateGitRemote {
  codename: string
  remote_url: string
  auth_method?: string
  username?: string
  token?: string
}

export interface UpdateGitRemote {
  remote_url?: string
  auth_method?: string
  username?: string
  token?: string
}

export interface GitRemoteSyncResponse {
  success: boolean
  message: string
}

// --- Media Config ---

export interface BackendConfigResponse {
  name: string
  type: string
  endpoint?: string | null
  bucket?: string | null
  region?: string | null
  public_url?: string | null
  path_style: boolean
  has_access_key: boolean
  has_secret_key: boolean
  /** Whether the running server loaded this backend at startup. False for a
   *  backend added since; a restart loads it. */
  loaded: boolean
}

export interface MediaConfigResponse {
  default_backend: string
  backends: BackendConfigResponse[]
  s3_available: boolean
  /** Backends saved since the server started: added or changed ones, then
   *  removed ones the server still uses. Empty after a restart. */
  restart_required: string[]
}

export interface UpsertBackendConfig {
  name: string
  type: string
  endpoint?: string
  bucket?: string
  region?: string
  access_key?: string
  secret_key?: string
  public_url?: string
  path_style?: boolean
}

export interface DeleteBackendRequest {
  name: string
}

// --- Library ---

export interface LibModule {
  name: string
  filename: string
  exports: string[]
}

export interface LibModuleContent extends LibModule {
  content: string
}

// --- Bundles ---

export interface BundleInfo {
  slug: string
  name: string
  description: string
  package: string
  version: string
  template: string
  installed: boolean
  // Rust: Option<String> — Option<T> is optional+nullable in the contract,
  // regardless of the skip_serializing_if that omits the key on serialize.
  installed_version?: string | null
  update_available: boolean
  frozen: boolean
}

// --- Packages ---

export interface PackageInfo {
  name: string
  version: string
  entrypoint: string
  description: string
  authors: string[]
  license: string
  categories?: string[]
  keywords?: string[]
  // Rust: Option<String>/Option<i64> — optional+nullable regardless of the
  // skip_serializing_if that omits the key on serialize.
  repository?: string | null
  updated_at?: number | null
  compiler?: string | null
  installed: boolean
}

export interface PackageListResponse {
  packages: PackageInfo[]
  total: number
  page: number
  per_page: number
  categories: string[]
}

export interface PackageQuery {
  q?: string
  category?: string
  page?: number
  per_page?: number
}

// --- Components ---

export interface ComponentInfo {
  name: string
  label: string
  icon: string
}

// --- Error ---

export interface ApiError {
  error: string
}

// --- Auth ---

// NOTE: UserInfo is re-exported from ./generated.

export interface AuthResponse {
  token: string
  user: UserInfo
}

// `last_used_at` is `Option<i64>` in Rust, so schemars marks it schema-optional
// as well as nullable — widened from the always-present wire reality.
export interface PasskeyInfo {
  id: number
  user_id: number
  name: string
  created_at: number
  last_used_at?: number | null
}

// NOTE: InviteRedeemer, InvitationEntry, StatusCounts, InvitationListResponse
// are re-exported/derived from ./generated (see top of file).

export interface CreateInvitationPayload {
  email?: string
  role?: string
  identity_type?: string
  identity_value?: string
  scope_type?: string
  scope_value?: string
  max_uses?: number
  theme?: string
  message?: string
}

/** A selectable invitation / login-page theme with localized display names.
 *  Distinct from the site `ThemeInfo` (which is `{ slug, templates }`). */
export interface InvitationTheme {
  id: string
  name: string
  i18n: Record<string, string>
}

export interface UpdateInvitationPayload {
  role?: string
  scope_type?: string
  scope_value?: string
  max_uses?: number
  theme?: string
  message?: string
}

export interface CreateInvitationResponse {
  token: string
  token_hash: string
  expires_at: number
}

export interface PublicInvitation {
  role: string
  scope_type: string
  scope_value?: string | null
  theme?: string | null
  message?: string | null
  expires_at: number
  site_title: string
  site_description: string
}

export interface OidcProvider {
  name: string
  display_name: string
}

// --- TOTP / MFA ---

// `enrolled_at` is `Option<i64>` in Rust, so schemars marks it schema-optional
// as well as nullable — widened from the always-present wire reality.
export interface TotpStatusResponse {
  enabled: boolean
  /** Unix-seconds timestamp TOTP was enrolled at. `null` iff `enabled` is `false`. */
  enrolled_at?: number | null
}

export interface TotpSetupResponse {
  secret:      string
  otpauth_uri: string
}

// `needs_totp` is `bool` in Rust (always sent as `true` in practice, but the
// generated contract has no literal-boolean construct — see LoginResult in
// api/client.ts), not a TS literal-true type. Callers narrow the `LoginResult`
// union with `'needs_totp' in result`, not by comparing against `true`.
export interface MfaRequiredResponse {
  needs_totp: boolean
  mfa_token:  string
}

/** Discriminated union returned by login(). */
export type LoginResult = AuthResponse | MfaRequiredResponse

// --- Stats ---

export interface DiskUsage {
  /** Folder sizes; null when a folder could not be read. media_bytes is the uploaded files only. */
  media_bytes?: number | null
  /** Image variants and the media index in the media folder. */
  media_derived_bytes?: number | null
  content_bytes?: number | null
  output_bytes?: number | null
  /** Size of the database files; null when it could not be read. */
  db_bytes?: number | null
  /** Total of the measured sizes; leaves out sizes that were not measured. */
  total_bytes: number
  /** Free space on the disk volume; null when it could not be read. */
  disk_free?: number | null
  /** Upload cap in bytes; null when no cap is set. */
  upload_cap_bytes?: number | null
  /** Bytes of original uploads on the site. */
  upload_bytes: number
}

export interface MediaTypeBreakdown {
  images: number
  video: number
  audio: number
  other: number
}

export interface BackendStats {
  name: string
  file_count: number
  total_bytes: number
}

export interface StatsResponse {
  disk: DiskUsage
  media_types: MediaTypeBreakdown
  media_file_count: number
  backends: BackendStats[]
}

// --- Users ---

// NOTE: UserEntry and UserListResponse are re-exported from ./generated.

// --- Permissions ---

export interface PermissionEntry {
  user_id: number
  space_slug: string
  role: string
}

/** Caller's per-space role + read/write capabilities for a single space.
 *  Returned by GET /spaces/:space/permissions/me. */
export type { MySpacePermission } from './generated/my_space_permission.tb'

// --- Audit ---

export type { AuditEntry } from './generated/audit_entry.tb'

// --- Standalone Pages ---

export interface PageSummary {
  id: number
  slug: string
  title: string
  // Rust models this as a plain String (validated by the create/update
  // handlers, not a Rust enum), and the read path is a raw passthrough of
  // the DB row with no normalization step — same shape as SpaceInfo.visibility,
  // which stays a plain string in the generated contract for the same reason.
  mode: string
  layout: string
  in_nav: boolean
  nav_order: number
  // Rust: Option<String> — optional+nullable in the contract.
  template?: string | null
  created_at: number
  updated_at: number
  space?: string | null
}

export interface PageFull extends PageSummary {
  body: string
}

export interface PageTemplate {
  id: string
  name: string
  mode: string
  layout: string
}

export interface CreatePageRequest {
  slug: string
  title: string
  template: string
}

export interface UpdatePageRequest {
  title: string
  mode: 'block' | 'code'
  body: unknown
  layout: 'default' | 'blank'
  in_nav: boolean
  nav_order: number
}

// --- Image Remixes ---

export interface Remix {
  id: number
  filename: string
  label: string
  transforms: string
  created_at: number
  updated_at: number
}

export interface CreateRemixRequest {
  filename: string
  label: string
  transforms: Record<string, unknown>
}

export interface UpdateRemixRequest {
  label: string
  transforms: Record<string, unknown>
}

export interface RemixUsage {
  spaces: string[]
}

// --- Baitai (media encoder queue) ---

/** Per-attempt failure entry stored in `error_log`. */
export interface BaitaiErrorLogEntry {
  attempt: number
  at: number // unix timestamp
  stage: string
  // Rust: Option<i64> — Option<T> is optional+nullable in the generated contract.
  exit_code?: number | null
  summary: string
  log: string
}

/** Encode params for video jobs (`params` field on BaitaiJobView). */
export interface BaitaiVideoParams {
  normalize: boolean
  optimize: boolean
  crf: number
  av1: boolean
  /** 0 = unlimited (never null on the wire — Rust `u32`). */
  max_height: number
}

/** One job row from `GET /api/admin/baitai/jobs`. */
export interface BaitaiJobView {
  id: number
  media_filename: string
  // Rust: Option<String> — optional+nullable in the contract.
  space?: string | null
  backend: string
  // Open string, not a closed union: unlike `status`, a corrupted or
  // unrecognised kind is an anticipated case in the backend (the claim path
  // defends against it explicitly), not something every write site closes out.
  kind: string
  status: 'pending' | 'processing' | 'done' | 'failed' | 'canceled'
  progress: number
  attempts: number
  // Rust: Option<String>/Option<i64> — optional+nullable in the contract.
  last_error?: string | null
  created_at: number
  completed_at?: number | null
  claimed_at?: number | null
  /** Generic per-kind params parsed from params_json.  Shape is kind-specific:
   *  video → {normalize, optimize, crf, av1, max_height};
   *  blender → {frame, format, engine}.
   *  Null for image kinds (avif/jxl) which carry no params. Rust models this
   *  as free-form JSON (the shape depends on a sibling field), so the
   *  contract can only guarantee `unknown`. */
  params?: unknown
  // Rust: Option<String> — optional+nullable in the contract.
  output_path?: string | null
  // Rust: Option<Vec<AttemptFailure>> — optional+nullable in the contract.
  error_log?: BaitaiErrorLogEntry[] | null
  /** Parsed ffprobe metadata for video jobs; null for non-video or when probe
   *  not stored. Rust: Option<VideoSourceSpecs> — optional+nullable. */
  source_specs?: { codec: string; width: number; height: number; fps: number; duration_secs: number } | null
  /** Admin-only output links returned by the server. Never derive a public
   * media URL from `path`; variants are protected by the media privacy gate. */
  outputs?: { format: string; path: string; url: string }[]
}

export interface BaitaiJobsResponse {
  jobs: BaitaiJobView[]
  encoder_online: boolean
}
