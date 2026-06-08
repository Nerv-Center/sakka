// Mirrors the Rust API structs in engine/src/api/

// --- Spaces ---

export interface SpaceInfo {
  slug: string
  name: string
  description: string | null
  theme: string | null
  space_type: string
  layout: string | null
  cover: string | null
  cover_display: string | null
  cover_remix_id: number | null
  visibility: string
  default_visibility: string | null
  default_license: string | null
  backend_name: string | null
  git_remote: string | null
}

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
  cover_display?: string
  cover_remix_id?: number
  visibility?: string
  default_visibility?: string
  default_license?: string
  backend_name?: string
  git_remote?: string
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
}

// --- Categories ---

export interface CategoryInfo {
  slug: string
  name: string
  description: string | null
  icon: string | null
  color: string | null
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
  summary: string | null
  draft: boolean
  publish_at: string | null
  visibility: string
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
  user_id:      number | null
  display_name: string
  edit_count:   number
  last_seen:    number   // unix seconds
  is_local:     boolean
}

export interface ContributorsResponse {
  contributors: Contributor[]
  last_editor:  Contributor | null
}

export interface PostContribRef {
  space:      string
  category:   string
  slug:       string
  title:      string
  last_seen:  number
  edit_count: number
}

export interface UserProfileResponse {
  identity:          string
  user_id:           number | null
  display_name:      string
  is_local:          boolean
  member_since:      number | null   // unix seconds, null for non-local
  posts_contributed: PostContribRef[]
}

export interface PostEntry extends PostInfo {
  space: string
  category: string
}

export interface PostFull extends PostInfo {
  body: string
}

/** One incoming wikilink edge to a post, with a snippet of where it appears. */
export interface BacklinkRef {
  slug: string
  title: string
  category_slug: string
  context_snippet: string | null
}

/** Lightweight post record for [[ autocomplete and navigator cache.
 *  `tags` lets the navigator derive per-space tag counts without a separate
 *  endpoint; the tag namespace itself is global (a #rust tag is the same tag
 *  across spaces), this is just the per-post projection. */
export interface PostLight {
  slug: string
  title: string
  category_slug: string
  updated_at: number
  tags: string[]
  /** Wiki hierarchy: parent's category within this space. null = top-level. */
  parent_category: string | null
  /** Wiki hierarchy: parent's slug. null = top-level. */
  parent_slug: string | null
}

export interface CreatePost {
  title: string
  slug?: string
  tags?: string[]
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
  slug: string
  title: string
  date: string
  tags: string[]
  summary: string | null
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

export interface AdminMediaEntry {
  filename: string
  content_type: string
  size: number
  sha256: string
  uploaded_at: number
  uploaded_by: number | null
  uploaded_by_name: string | null
  url: string
  backend: string
  backend_kind: 'local' | 's3'
  is_private: boolean
}

export interface MediaUsage {
  space: string
  category: string
  slug: string
  title: string
}

// --- Settings ---

export interface EditorConfig {
  tinymist_lsp: boolean
}

export interface LspStatus {
  /** True when `editor.tinymist_lsp` is enabled in sakka.toml. */
  enabled: boolean
  /** Absolute path to the resolved binary; null when not detected. */
  path: string | null
  /** "env" if discovered via SAKKA_TINYMIST_PATH, "path" via PATH lookup. */
  source: 'env' | 'path' | null
}

export interface SiteConfig {
  title: string
  base_url: string
  description: string | null
  default_theme: string | null
  posts_per_page: number | null
  locale: string | null
  date_format: string | null
  default_license: string | null
  default_visibility: string | null
  editor?: EditorConfig
  allow_custom_js: boolean
  show_license_footer: boolean
  show_license_badge: boolean
}

export interface SettingsResponse {
  config: SiteConfig
  themes: string[]
  /** Present only when the request is authenticated. */
  project_root_uri?: string
  runtime_settings: Record<string, string>
}

export interface UpdateSettings {
  title?: string
  base_url?: string
  description?: string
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
  homepage_theme?: string
  // Media conversion
  media_convert_webp?: boolean
  media_convert_avif?: boolean
  media_convert_jxl?: boolean
  media_convert_quality?: number
  media_convert_video_thumbnails?: boolean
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

export interface BlockEvent {
  ip: string
  reason: 'reputation' | 'tor' | 'vpn' | 'geo'
  score: number | null
  provider: string
  timestamp: number
  hits: number
  country: string | null
}

export interface ConnectionLogEntry {
  id: number
  ip: string
  reason: string
  score: number | null
  provider: string
  country: string | null
  hits: number
  first_seen: string
  last_seen: string
}

export interface ConnectionLogResponse {
  entries: ConnectionLogEntry[]
  total: number
  page: number
  limit: number
}

export interface BlockCounters {
  reputation: number
  tor: number
  geo: number
  vpn: number
  allowed: number
  cache_hits: number
  cache_misses: number
}

export interface FirewallStatus {
  enabled: boolean
  reputation_enabled: boolean
  tor_enabled: boolean
  vpn_enabled: boolean
  geoip_enabled: boolean
  threshold: number
  counters: BlockCounters
  cache_hit_rate: number
  recent_blocks: BlockEvent[]
}

export interface AllowEntry {
  id: number
  ip: string
  note: string
  created_at: string
}

export interface BlocklistEntry {
  id: number
  ip: string
  reason: string
  created_at: string
}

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
  policy: string
  robots_txt: string
}

export interface CanaryVerifyRequest {
  text: string
  page_path?: string
}

export interface CanaryVerifyResponse {
  found: boolean
  verified: boolean | null
  fingerprint: string | null
}

// --- Themes ---

export interface ThemeInfo {
  slug: string
  templates: string[]
}

export interface CreateTheme {
  name: string
  from?: string
  theme_type?: 'homepage' | 'content' | 'full'
}

export interface ThemeFile {
  path: string
  kind: 'template' | 'static'
}

export interface ThemeFileContent {
  path: string
  content: string
}

// --- Theme Fonts ---

export interface FontFile {
  filename: string
  format: string
  weight: string
  style: string
  size: number
}

export interface FontFamily {
  family: string
  files: FontFile[]
}

// --- Build / Preview ---

export interface PreviewRequest {
  body: string
}

export interface PreviewResult {
  html: string
}

// --- Git / Versions ---

export interface GitStatus {
  enabled: boolean
  initialized: boolean
  remote_configured: boolean
  remote_url: string | null
  unpushed_count: number
  total_versions: number
}

export interface VersionEntry {
  id: string
  full_id: string
  message: string
  note?: string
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
  remote_url: string | null
  auth_method: string | null
  username: string | null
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
  endpoint: string | null
  bucket: string | null
  region: string | null
  public_url: string | null
  path_style: boolean
  has_access_key: boolean
  has_secret_key: boolean
}

export interface MediaConfigResponse {
  default_backend: string
  backends: BackendConfigResponse[]
  s3_available: boolean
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
  installed_version?: string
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
  repository?: string
  updated_at?: number
  compiler?: string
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
  description: string
}

// --- Error ---

export interface ApiError {
  error: string
}

// --- Auth ---

export interface UserInfo {
  id: number
  username: string
  role: string
  display_name: string | null
  /** Persona bundle the user lands in after login. Null when no admin access. */
  default_bundle: string | null
  /** When true, the user's name appears in public contributor stacks. */
  public_contributions: boolean
}

export interface AuthResponse {
  token: string
  user: UserInfo
}

export interface PasskeyInfo {
  id: number
  name: string
  created_at: number
  last_used_at: number | null
}

export interface InviteRedeemer {
  user_id: number
  username: string
  redeemed_at: number
}

export interface InvitationEntry {
  token_hash: string
  email: string | null
  role: string
  invited_by: number | null
  created_at: number
  expires_at: number
  used_at: number | null
  identity_type: string | null
  identity_value: string | null
  scope_type: string
  scope_value: string | null
  max_uses: number
  use_count: number
  theme: string | null
  message: string | null
  redeemers?: InviteRedeemer[]
}

export interface StatusCounts {
  active: number
  used: number
  expired: number
}

export interface InvitationListResponse {
  invitations: InvitationEntry[]
  counts: StatusCounts
}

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
  scope_value: string | null
  theme: string | null
  message: string | null
  expires_at: number
  site_title: string
  site_description: string
}

export interface OidcProvider {
  name: string
  display_name: string
}

// --- TOTP / MFA ---

export interface TotpStatusResponse {
  enabled: boolean
}

export interface TotpSetupResponse {
  secret:      string
  otpauth_uri: string
}

export interface MfaRequiredResponse {
  needs_totp: true
  mfa_token:  string
}

/** Discriminated union returned by login(). */
export type LoginResult = AuthResponse | MfaRequiredResponse

// --- Stats ---

export interface DiskUsage {
  media_bytes: number
  content_bytes: number
  output_bytes: number
  db_bytes: number
  total_bytes: number
  /** Free space on the disk volume (0 if unavailable). */
  disk_free: number
  /** Storage quota in bytes. 0 = unlimited (self-hosted). */
  quota: number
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

export interface UserEntry {
  id: number
  username: string
  role: string
  display_name: string | null
  email: string | null
  created_at: number
  updated_at: number
  providers: string[]
}

// --- Permissions ---

export interface PermissionEntry {
  user_id: number
  space_slug: string
  role: string
}

/** Caller's per-space role + read/write capabilities for a single space.
 *  Returned by GET /spaces/:space/permissions/me. */
export interface MySpacePermission {
  /** "public" | "unlisted" | "private" */
  space_visibility: 'public' | 'unlisted' | 'private'
  /** The caller's per-space role, or null when they have no explicit row. */
  role: 'reader' | 'author' | 'editor' | 'space-admin' | null
  /** True when the caller can read posts in this space. */
  can_read: boolean
  /** True when the caller has author+ per-space role (can create/edit posts). */
  can_write: boolean
}

// --- Audit ---

export interface AuditEntry {
  id: number
  user_id: number | null
  action: string
  resource_type: string | null
  resource_id: string | null
  detail: string | null
  ip_addr: string | null
  created_at: number
}

// --- Standalone Pages ---

export interface PageSummary {
  id: number
  slug: string
  title: string
  mode: 'block' | 'code'
  layout: 'default' | 'blank'
  in_nav: boolean
  nav_order: number
  template: string | null
  created_at: number
  updated_at: number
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
