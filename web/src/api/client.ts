import { HttpError } from './http-error'
import type {
  CreateSpace, UpdateSpace, SpaceSettingsUpdate, SpaceSectionTypeDef,
  CategoryInfo, CreateCategory, UpdateCategory, MovePost,
  PostEntry, PostInfo, CreatePost, UpdatePost, BacklinkRef,
  ContributorsResponse,
  TrashedPost,
  MediaEntry, SpaceMediaEntry, AdminMediaEntry, MediaUsage, TagInfo,
  SettingsResponse, UpdateSettings,
  ThemeInfo, CreateTheme, ThemeFile, ThemeFileContent, FontFamily,
  PreviewRequest, PreviewResult, ThemeExclusion,
  GitStatus, VersionEntry, VersionContent,
  GitConfigResponse, UpdateGitConfig,
  GitRemoteInfo, GitRemoteStatus, CreateGitRemote, UpdateGitRemote, GitRemoteSyncResponse,
  MediaConfigResponse, UpsertBackendConfig, DeleteBackendRequest,
  LibModule, LibModuleContent,
  BundleInfo,
  PackageListResponse, PackageQuery,
  ComponentInfo,
  ApiError,
  InvitationListResponse, CreateInvitationPayload, UpdateInvitationPayload, CreateInvitationResponse, PublicInvitation, InvitationTheme, InvitationEntry,
  OidcProvider,
  LoginResult, TotpStatusResponse, TotpSetupResponse, AuthResponse,
  FirewallStatus,
  AllowEntry,
  BlocklistEntry,
  AllowlistResponse,
  BlocklistResponse,
  ConnectionLogResponse,
  HoneypotListResponse,
  RobotsPreviewResponse,
  CrawlerObservationStatus,
  CanaryVerifyRequest,
  CanaryVerifyResponse,
  StatsResponse,
  PermissionEntry,
  MySpacePermission,
  AuditEntry,
  PageSummary,
  PageFull,
  PageTemplate,
  CreatePageRequest,
  UpdatePageRequest,
  Remix,
  CreateRemixRequest,
  UpdateRemixRequest,
  RemixUsage,
  BaitaiJobsResponse,
  EncodingCatalog, EncodingPreset, EncodingBatchResponse, EncodingRecipe,
  SpaceSection,
} from './types'
import type {
  SpaceInfo, PostLight, PostFull, UserProfileResponse, UserEntry,
} from './types'
import { ref } from 'vue'
import { removeToken } from '@/utils/auth'
import { Type, type TSchema, type Static } from '@sinclair/typebox'
import { validateResponse, noContent, isUnvalidated, unvalidated, type NoContent, type Unvalidated } from './validate'
import {
  PostLight as PostLightSchema,
  InvitationListResponse as InvitationListResponseSchema,
  InvitationEntry as InvitationEntrySchema,
  CreateInvitationResponse as CreateInvitationResponseSchema,
  ThemeResponse as InvitationThemeSchema,
  PublicInvitationResponse as PublicInvitationSchema,
  SpaceInfo as SpaceInfoSchema,
  AdminSpaceSummary as AdminSpaceSummarySchema,
  PostFull as PostFullSchema,
  UserProfileResponse as UserProfileResponseSchema,
  UpdateProfileResponse as UpdateProfileResponseSchema,
  UserListResponse as UserListResponseSchema,
  UserEntry as UserEntrySchema,
  SectionTypeDef as SectionTypeDefSchema,
  HomeSectionsResponse as HomeSectionsResponseSchema,
  PortalConfig as PortalConfigSchema,
  RenderTokenResponse as RenderTokenResponseSchema,
  OkResponse as OkResponseSchema,
  RemovedResponse as RemovedResponseSchema,
  DeletedName as DeletedNameSchema,
  DeletedFlag as DeletedFlagSchema,
  DeletedId as DeletedIdSchema,
  PostEntry as PostEntrySchema,
  PostInfo as PostInfoSchema,
  BacklinkRef as BacklinkRefSchema,
  ContributorsResponse as ContributorsResponseSchema,
  CategoryInfo as CategoryInfoSchema,
  CategoryDeleteResponse as CategoryDeleteResponseSchema,
  TrashedPost as TrashedPostSchema,
  TagInfo as TagInfoSchema,
  MediaEntry as MediaEntrySchema,
  SpaceMediaEntry as SpaceMediaEntrySchema,
  AdminMediaEntry as AdminMediaEntrySchema,
  MediaUsage as MediaUsageSchema,
  BulkDeleteResponse as BulkDeleteResponseSchema,
  MoveMediaResponse as MoveMediaResponseSchema,
  BulkMoveResponse as BulkMoveResponseSchema,
  SetVisibilityResponse as SetVisibilityResponseSchema,
  MigrateResponse as MigrateResponseSchema,
  MediaConfigResponse as MediaConfigResponseSchema,
  StatsResponse as StatsResponseSchema,
  ThemeInfo as ThemeInfoSchema,
  ThemeFile as ThemeFileSchema,
  ThemeFileContent as ThemeFileContentSchema,
  ThemeManifest as ThemeManifestSchema,
  ThemeTokens as ThemeTokensSchema,
  ThemeStructure as ThemeStructureSchema,
  ThemeOverrides as ThemeOverridesSchema,
  FontFamily as FontFamilySchema,
  SavedCountScope as SavedCountScopeSchema,
  SavedFlagScope as SavedFlagScopeSchema,
  ScopedValueResponse as ScopedValueResponseSchema,
  SavedPath as SavedPathSchema,
  CardStyleInfo as CardStyleInfoSchema,
  CardPayload as CardPayloadSchema,
  SectionPayload as SectionPayloadSchema,
  OkKeyResponse as OkKeyResponseSchema,
  HtmlFragment as HtmlFragmentSchema,
  ComponentInfo as ComponentInfoSchema,
  ComponentConfigState as ComponentConfigStateSchema,
  LayoutState as LayoutStateSchema,
  AddonSlot as AddonSlotSchema,
  AddonType as AddonTypeSchema,
  AddonPlacement as AddonPlacementSchema,
  CssResponse as CssResponseSchema,
  SnippetDef as SnippetDefSchema,
  SettingsResponse as SettingsResponseSchema,
  ScopeSettings as ScopeSettingsSchema,
  PatchResponse as PatchSettingsResponseSchema,
  SettingsExport as SettingsExportSchema,
  ImportResult as ImportResultSchema,
  FirewallStatus as FirewallStatusSchema,
  AllowEntry as AllowEntrySchema,
  BlocklistEntry as BlocklistEntrySchema,
  AllowlistResponse as AllowlistResponseSchema,
  BlocklistResponse as BlocklistResponseSchema,
  ConnectionLogResponse as ConnectionLogResponseSchema,
  HoneypotListResponse as HoneypotListResponseSchema,
  RobotsPreviewResponse as RobotsPreviewResponseSchema,
  CrawlerObservationStatus as CrawlerObservationStatusSchema,
  CanaryVerifyResponse as CanaryVerifyResponseSchema,
  AuditEntry as AuditEntrySchema,
  MySpacePermission as MySpacePermissionSchema,
  SpaceCustomizationPolicy as SpaceCustomizationPolicySchema,
  InvitePolicyResponse as InvitePolicyResponseSchema,
  PermissionEntry as PermissionEntrySchema,
  SpaceMemberEntry as SpaceMemberSchema,
  SharedUser as SharedUserSchema,
  GitStatusResponse as GitStatusSchema,
  GitConfigResponse as GitConfigResponseSchema,
  VersionEntry as VersionEntrySchema,
  VersionContent as VersionContentSchema,
  RestoreResponse as RestoreResponseSchema,
  SyncResponse as SyncResponseSchema,
  GitRemoteInfo as GitRemoteInfoSchema,
  GitRemoteStatus as GitRemoteStatusSchema,
  GitRemoteSyncResponse as GitRemoteSyncResponseSchema,
  RemoteDeleteResponse as RemoteDeleteResponseSchema,
  LoginResult as LoginResultSchema,
  AuthResponse as AuthResponseSchema,
  StateOptions as StateOptionsSchema,
  PasskeyInfo as PasskeyInfoSchema,
  LspStatus as LspStatusSchema,
  BootstrapStatus as BootstrapStatusSchema,
  TotpStatusResponse as TotpStatusResponseSchema,
  TotpSetupResponse as TotpSetupResponseSchema,
  AuthTheme as AuthThemeSchema,
  OidcProviderInfo as OidcProviderSchema,
  UserInfo as UserInfoSchema,
  PageSummary as PageSummarySchema,
  Page as PageFullSchema,
  PageTemplate as PageTemplateSchema,
  CreatePageResponse as CreatePageResponseSchema,
  Remix as RemixSchema,
  RemixUsage as RemixUsageSchema,
  LibModule as LibModuleSchema,
  LibModuleContent as LibModuleContentSchema,
  BundleInfo as BundleInfoSchema,
  FrozenResponse as FrozenResponseSchema,
  PackageListResponse as PackageListResponseSchema,
  TriggerBuildResponse as TriggerBuildResponseSchema,
  PreviewResult as PreviewResultSchema,
  BaitaiJobsResponse as BaitaiJobsResponseSchema,
  RetryResponse as RetryResponseSchema,
  CancelResponse as CancelResponseSchema,
  EncodingCatalog as EncodingCatalogSchema,
  EncodingPreset as EncodingPresetSchema,
  EncodingBatchResponse as EncodingBatchResponseSchema,
} from './generated'
import { SETTINGS_MANIFEST } from './generated/settings-manifest'

const API_BASE = '/api'

const e = encodeURIComponent

// Overloads: with a schema the return type flows from the schema itself
// (Static<S>), so a contract change in Rust propagates to call sites as a
// compile error after regeneration — the schema cannot drift from the type.
// `noContent` marks endpoints whose body the client never reads (the body is
// not parsed at all). `unvalidated(reason)` is the explicit, reason-carrying
// escape hatch — it returns `unknown`, so trusting the payload requires a
// visible cast at the call site.
async function request<S extends TSchema>(
  path: string,
  options: RequestInit | undefined,
  schema: S,
): Promise<Static<S>>
async function request(
  path: string,
  options: RequestInit | undefined,
  schema: NoContent,
): Promise<void>
async function request(
  path: string,
  options: RequestInit | undefined,
  schema: Unvalidated,
): Promise<unknown>
async function request(
  path: string,
  options: RequestInit = {},
  schema: TSchema | NoContent | Unvalidated,
): Promise<unknown> {
  const res = await fetch(`${API_BASE}${path}`, {
    ...options,
    credentials: 'include',
    headers: {
      'Content-Type': 'application/json',
      ...options.headers,
    },
  })

  if (!res.ok) {
    if (res.status === 401) {
      removeToken() // clean up stale localStorage entries
      import('../router').then(m => m.router.push('/login')).catch(() => {})
      throw new Error('Authentication required')
    }

    const body: ApiError = await res.json().catch(() => ({
      error: `HTTP ${res.status}`,
    }))
    throw new HttpError(body.error, res.status)
  }

  // Declared no-body contract: never parse (robust to empty 200 bodies,
  // which res.json() rejects).
  if (schema === noContent) return undefined
  if (res.status === 204) return undefined

  const json = await res.json()
  if (isUnvalidated(schema)) return json
  return validateResponse(schema, json, path)
}

// --- Spaces ---

export function listAdminSpaces() {
  return request('/admin/spaces', {}, Type.Array(AdminSpaceSummarySchema))
}

export function listSpaces(): Promise<SpaceInfo[]> {
  return request('/spaces', {}, Type.Array(SpaceInfoSchema))
}

export function getSpace(slug: string): Promise<SpaceInfo> {
  return request(`/spaces/${e(slug)}`, {}, SpaceInfoSchema)
}

export function createSpace(data: CreateSpace): Promise<SpaceInfo> {
  return request('/spaces', {
    method: 'POST',
    body: JSON.stringify(data),
  }, SpaceInfoSchema)
}

export function updateSpace(slug: string, data: UpdateSpace): Promise<SpaceInfo> {
  return request(`/spaces/${e(slug)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, SpaceInfoSchema)
}

/** Legacy adapter over PATCH /settings/space/{slug} — preserves the original
 *  PUT /spaces/{slug}/settings signature and SpaceInfo return shape. `''`
 *  clears a space override back to instance inheritance (the legacy
 *  convention) for every field except `name`, which can never be null;
 *  `sections` is JSON.stringify'd since the manifest's Json type expects a
 *  JSON-encoded string on the wire, not a raw array. Does NOT touch
 *  git_remote, backend_name, or space_type; use updateSpace (system admin
 *  only) for those. */
export async function updateSpaceSettings(slug: string, data: SpaceSettingsUpdate): Promise<SpaceInfo> {
  const record = data as unknown as Record<string, unknown>
  const patch: Record<string, unknown> = {}

  for (const field of Object.keys(record)) {
    let value = record[field]
    if (value === undefined) continue

    if (field === 'sections' && Array.isArray(value)) {
      value = JSON.stringify(value)
    } else if (value === '' && field !== 'name') {
      value = null
    }

    patch[field] = value
  }

  await patchSpaceSettings(slug, patch)
  return getSpace(slug)
}

/** GET /api/spaces/section-types — the static landing-page section vocabulary
 *  for the space Portal editor (one entry per engine SECTION_TYPE). */
export function getSpaceSectionTypes(): Promise<SpaceSectionTypeDef[]> {
  return request('/spaces/section-types', {}, Type.Array(SectionTypeDefSchema))
}

// --- Categories ---

export function listCategories(space: string): Promise<CategoryInfo[]> {
  return request(`/spaces/${e(space)}/categories`, {}, Type.Array(CategoryInfoSchema))
}

export function createCategory(
  space: string,
  data: CreateCategory,
): Promise<CategoryInfo> {
  return request(`/spaces/${e(space)}/categories`, {
    method: 'POST',
    body: JSON.stringify(data),
  }, CategoryInfoSchema)
}

export function updateCategory(
  space: string,
  slug: string,
  data: UpdateCategory,
): Promise<CategoryInfo> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, CategoryInfoSchema)
}

export function deleteCategory(
  space: string,
  slug: string,
  payload?: {
    selected_posts?: string[]
    target_space?: string
    target_category?: string
  },
): Promise<{ deleted: string; moved_to_target: number; moved_to_general: number }> {
  return request(`/spaces/${e(space)}/categories/${e(slug)}`, {
    method: 'DELETE',
    body: JSON.stringify(payload ?? {}),
  }, CategoryDeleteResponseSchema)
}

// --- Posts ---

/** `GET /posts` — the anonymous public feed, page-sized to 100 by default
 *  (the endpoint's own DEFAULT_PAGE_SIZE). The admin pickers that consume
 *  this (the home Sections editor's posts-section "Hand-picked" picker,
 *  hero picks) need the full practical candidate pool, not a front-page
 *  slice, so this requests the endpoint's own documented ceiling (500)
 *  instead of relying on the anonymous-feed default. A site with more than
 *  500 published posts would still need a proper search endpoint to reach
 *  the rest — a bigger change than raising this cap. */
export function listAllPosts(): Promise<PostEntry[]> {
  return request('/posts?limit=500', {}, Type.Array(PostEntrySchema))
}

/** Authenticated per-space management list: every post in `space` the caller
 *  may read — own drafts and (for members of a private space) private/unlisted
 *  content included. Unlike `listAllPosts` (the anonymous public feed), this is
 *  the source for the space management panels, which must show drafts and
 *  private content. RBAC-scoped server-side. */
export function listSpacePosts(space: string): Promise<PostEntry[]> {
  return request(`/spaces/${e(space)}/posts`, {}, Type.Array(PostEntrySchema))
}

/** Authenticated cross-space list: every post the caller may read across all
 *  spaces they can read — own drafts + readable spaces' content included.
 *  The house-level counterpart to listSpacePosts. RBAC-scoped server-side. */
export function listReadablePosts(): Promise<PostEntry[]> {
  return request('/posts/readable', {}, Type.Array(PostEntrySchema))
}

export function listPosts(
  space: string,
  category: string,
): Promise<PostInfo[]> {
  return request(`/spaces/${e(space)}/${e(category)}/posts`, {}, Type.Array(PostInfoSchema))
}

export function getPost(
  space: string,
  category: string,
  slug: string,
): Promise<PostFull> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}`, {}, PostFullSchema)
}

/** Notes/posts that link TO `slug` via `[[slug]]` wikilinks. Notes-mode rail. */
export function getBacklinks(
  space: string,
  slug: string,
): Promise<BacklinkRef[]> {
  return request(`/spaces/${e(space)}/posts/${e(slug)}/backlinks`, {}, Type.Array(BacklinkRefSchema))
}

/** Lightweight list of all posts in a space, sorted by updated_at DESC.
 *  Used by the [[ autocomplete cache and the navigator panel. */
export function listPostsLight(
  space: string,
  opts: { limit?: number } = {},
): Promise<PostLight[]> {
  const q = opts.limit ? `?limit=${encodeURIComponent(opts.limit)}` : ''
  return request(`/spaces/${e(space)}/posts/light${q}`, {}, Type.Array(PostLightSchema))
}

export function createPost(
  space: string,
  category: string,
  data: CreatePost,
): Promise<PostInfo> {
  return request(`/spaces/${e(space)}/${e(category)}/posts`, {
    method: 'POST',
    body: JSON.stringify(data),
  }, PostInfoSchema)
}

/** Visible contributors for a single post, sorted by edit_count DESC. */
export async function fetchContributors(
  space:    string,
  category: string,
  slug:     string,
): Promise<ContributorsResponse> {
  const res = await fetch(
    `${API_BASE}/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/contributors`,
    { credentials: 'include' },
  )
  if (!res.ok) throw new Error(`fetchContributors failed: ${res.status}`)
  const json = await res.json()
  return validateResponse<ContributorsResponse>(ContributorsResponseSchema, json,
    `/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/contributors`)
}

// fetchUserProfile — raw fetch keeps its 404 sentinel; validation moves to
// the shared policy helper (dev-throw / prod-log-and-continue).
export async function fetchUserProfile(identity: string): Promise<UserProfileResponse> {
  const res = await fetch(
    `${API_BASE}/users/${e(identity)}`,
    { credentials: 'include' },
  )
  if (res.status === 404) throw new Error('not-found')
  if (!res.ok) throw new Error(`fetchUserProfile failed: ${res.status}`)
  const json = await res.json()
  return validateResponse<UserProfileResponse>(UserProfileResponseSchema, json, `/users/${e(identity)}`)
}

/** Toggle the caller's public_contributions flag on their own profile. */
export async function patchProfilePublicContributions(value: boolean): Promise<void> {
  const res = await fetch(`${API_BASE}/profile`, {
    method:      'PATCH',
    credentials: 'include',
    headers:     { 'Content-Type': 'application/json' },
    body:        JSON.stringify({ public_contributions: value }),
  })
  if (!res.ok) throw new Error(`patchProfilePublicContributions failed: ${res.status}`)
}

/** Update the caller's display name. `value` should already be trimmed —
 *  an empty string clears it back to `null` (the UI then falls back to
 *  showing the username). Returns the server's normalized value so the
 *  caller doesn't have to guess how trimming/clearing resolved. */
export async function patchProfileDisplayName(value: string): Promise<{ display_name: string | null }> {
  const res = await fetch(`${API_BASE}/profile`, {
    method:      'PATCH',
    credentials: 'include',
    headers:     { 'Content-Type': 'application/json' },
    body:        JSON.stringify({ display_name: value }),
  })
  if (!res.ok) {
    // Surface the server's actual validation message (e.g. "Display name
    // must be 64 characters or fewer") instead of a bare status code —
    // same body shape + fallback request() already relies on.
    const body: ApiError = await res.json().catch(() => ({
      error: `patchProfileDisplayName failed: ${res.status}`,
    }))
    throw new Error(body.error)
  }
  const json = await res.json()
  // display_name is Option<String> on the wire, so the generated schema
  // marks it optional-and-nullable — but the handler serializes it
  // unconditionally (no skip_serializing_if), so it is always present in a
  // successful response. The declared return type keeps that stricter,
  // accurate shape instead of widening to the schema's conservative one.
  return validateResponse<{ display_name: string | null }>(UpdateProfileResponseSchema, json, '/profile')
}

export function updatePost(
  space: string,
  category: string,
  slug: string,
  data: UpdatePost,
): Promise<PostInfo> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, PostInfoSchema)
}

export function deletePost(
  space: string,
  category: string,
  slug: string,
): Promise<{ deleted: string }> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

export function movePost(
  space: string,
  category: string,
  slug: string,
  data: MovePost,
): Promise<PostEntry> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/move`, {
    method: 'POST',
    body: JSON.stringify(data),
  }, PostEntrySchema)
}

// --- Trash ---

export function listTrash(): Promise<TrashedPost[]> {
  return request('/trash', {}, Type.Array(TrashedPostSchema))
}

export function restorePost(
  space: string,
  category: string,
  slug: string,
): Promise<TrashedPost> {
  return request(`/trash/${e(space)}/${e(category)}/${e(slug)}`, {
    method: 'POST',
  }, TrashedPostSchema)
}

export function permanentlyDelete(
  space: string,
  category: string,
  slug: string,
): Promise<{ deleted: string }> {
  return request(`/trash/${e(space)}/${e(category)}/${e(slug)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

// --- Tags ---

export function listTags(): Promise<TagInfo[]> {
  return request('/tags', {}, Type.Array(TagInfoSchema))
}

// --- Media ---

export function listMedia(): Promise<MediaEntry[]> {
  return request('/media', {}, Type.Array(MediaEntrySchema))
}

/** Per-space media, readable-scoped (contributor-facing counterpart to admin media). */
export function listSpaceMedia(space: string): Promise<SpaceMediaEntry[]> {
  return request(`/spaces/${e(space)}/media`, {}, Type.Array(SpaceMediaEntrySchema))
}

export function listMediaBackends(): Promise<string[]> {
  return request('/media/backends', {}, Type.Array(Type.String()))
}

export async function uploadMedia(
  files: FileList,
  space?: string,
  backend?: string,
): Promise<MediaEntry[]> {
  const formData = new FormData()
  if (space) {
    formData.append('space', space)
  }
  if (backend) {
    formData.append('backend', backend)
  }
  for (const file of files) {
    formData.append('files', file)
  }

  const res = await fetch(`${API_BASE}/media`, {
    method: 'POST',
    credentials: 'include',
    body: formData,
  })

  if (!res.ok) {
    if (res.status === 401) {
      removeToken()
      throw new Error('Authentication required')
    }

    const body: ApiError = await res.json().catch(() => ({
      error: `HTTP ${res.status}`,
    }))
    throw new Error(body.error)
  }

  const json = await res.json()
  return validateResponse<MediaEntry[]>(Type.Array(MediaEntrySchema), json, '/media')
}

export function deleteMedia(
  filename: string,
): Promise<{ deleted: string }> {
  return request(`/media/${e(filename)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

export function getStats(): Promise<StatsResponse> {
  return request('/admin/stats', {}, StatsResponseSchema)
}

export function listAdminMedia(space?: string, backend?: string): Promise<AdminMediaEntry[]> {
  const params = new URLSearchParams({ limit: '500' })
  if (space) params.set('space', space)
  if (backend) params.set('backend', backend)
  return request(`/admin/media?${params}`, {}, Type.Array(AdminMediaEntrySchema))
}

export function getMediaUsage(filename: string): Promise<MediaUsage[]> {
  return request(`/admin/media/usage/${e(filename)}`, {}, Type.Array(MediaUsageSchema))
}

export function bulkDeleteMedia(filenames: string[]): Promise<{ deleted: string[]; failed: { filename: string; error: string }[] }> {
  return request('/admin/media/bulk-delete', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ filenames }),
  }, BulkDeleteResponseSchema)
}

export async function downloadMediaZip(filenames: string[]): Promise<void> {
  const res = await fetch(`${API_BASE}/admin/media/download-zip`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ filenames }),
  })
  if (!res.ok) {
    const err = await res.json().catch(() => ({ error: 'Download failed' }))
    throw new Error(err.error || 'Download failed')
  }
  const blob = await res.blob()
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = 'media.zip'
  document.body.appendChild(a)
  a.click()
  a.remove()
  URL.revokeObjectURL(url)
}

export function moveMedia(from: string, to: string): Promise<{ entry: MediaEntry }> {
  return request('/admin/media/move', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ from, to }),
  }, MoveMediaResponseSchema)
}

// db_sync_error is `Option<String>`, which schemars models as optional AND
// nullable (the field's absence and an explicit `null` are indistinguishable
// in the generated contract) - widened here to match.
export function bulkMoveMedia(filenames: string[], targetSpace: string): Promise<{ moved: { from: string; to: string }[]; failed: { filename: string; error: string }[]; db_sync_error?: string | null }> {
  return request('/admin/media/bulk-move', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ filenames, target_space: targetSpace }),
  }, BulkMoveResponseSchema)
}

export function setMediaVisibility(
  path: string,
  isPrivate: boolean,
): Promise<{ is_private: boolean }> {
  // Encode each segment individually so slash separators are preserved.
  const encodedPath = path.split('/').map(encodeURIComponent).join('/')
  return request(`/media/visibility/${encodedPath}`, {
    method: 'PUT',
    body: JSON.stringify({ is_private: isPrivate }),
  }, SetVisibilityResponseSchema)
}

// total_bytes is `Option<i64>` - same optional+nullable widening as db_sync_error above.
export function migrateMedia(source: string, destination: string, options?: { filenames?: string[]; deleteSource?: boolean; dryRun?: boolean }): Promise<{ migrated: number; skipped: number; failed: { filename: string; error: string }[]; total_bytes?: number | null }> {
  return request('/admin/media/migrate', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      source,
      destination,
      filenames: options?.filenames ?? [],
      delete_source: options?.deleteSource ?? false,
      dry_run: options?.dryRun ?? false,
    }),
  }, MigrateResponseSchema)
}

// --- Themes ---

export function listThemes(): Promise<ThemeInfo[]> {
  return request('/themes', {}, Type.Array(ThemeInfoSchema))
}

export function createTheme(data: CreateTheme): Promise<ThemeInfo> {
  return request('/themes', {
    method: 'POST',
    body: JSON.stringify(data),
  }, ThemeInfoSchema)
}

export function deleteTheme(name: string): Promise<{ deleted: string }> {
  return request(`/themes/${e(name)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

/**
 * Import a theme from a `.zip`. The server derives the new theme slug from the
 * uploaded file's name (`<slug>.zip`), so the field must carry a filename.
 */
export async function importTheme(file: File): Promise<ThemeInfo> {
  const form = new FormData()
  form.append('file', file)

  const res = await fetch(`${API_BASE}/themes/import`, {
    method: 'POST',
    credentials: 'include',
    body: form,
  })

  if (!res.ok) {
    const body: ApiError = await res.json().catch(() => ({ error: `HTTP ${res.status}` }))
    throw new Error(body.error)
  }

  const json = await res.json()
  return validateResponse<ThemeInfo>(ThemeInfoSchema, json, '/themes/import')
}

/**
 * Download a theme as a `.zip`. Auth is carried by `fetch` (cookie credentials),
 * so the blob is fetched and saved via a temporary anchor rather than a plain
 * `<a href>` link (which would not send credentials the same way).
 */
export async function exportTheme(name: string): Promise<void> {
  const res = await fetch(`${API_BASE}/themes/${e(name)}/export`, {
    credentials: 'include',
  })

  if (!res.ok) {
    const body: ApiError = await res.json().catch(() => ({ error: `HTTP ${res.status}` }))
    throw new Error(body.error)
  }

  const blob = await res.blob()
  const url = URL.createObjectURL(blob)
  try {
    const a = document.createElement('a')
    a.href = url
    a.download = `${name}.zip`
    document.body.appendChild(a)
    a.click()
    a.remove()
  } finally {
    URL.revokeObjectURL(url)
  }
}

export function listThemeFiles(theme: string): Promise<ThemeFile[]> {
  return request(`/themes/${e(theme)}/files`, {}, Type.Array(ThemeFileSchema))
}

export function getThemeFile(theme: string, path: string): Promise<ThemeFileContent> {
  return request(`/themes/${e(theme)}/files/${path}`, {}, ThemeFileContentSchema)
}

export function updateThemeFile(
  theme: string,
  path: string,
  content: string,
): Promise<{ saved: string }> {
  return request(`/themes/${e(theme)}/files/${path}`, {
    method: 'PUT',
    body: JSON.stringify({ content }),
  }, SavedPathSchema)
}

// --- Theme tokens (manifest-driven editor) ---

/** The control a theme's manifest declares for an editable token. */
export type ThemeControlKind = 'color' | 'select' | 'range' | 'text' | 'toggle'

export interface EditableToken {
  control: ThemeControlKind
  label?: string | null
  /** For `select`: the allowed values. */
  options?: string[]
  /** For `range`: CSS dimension bounds. */
  min?: string | null
  max?: string | null
  step?: string | null
}

/** A structural switch the editor toggles — mirrors the engine `StructureVariant`. */
export interface StructureVariant {
  control: ThemeControlKind
  label?: string | null
  /** For `select`: the allowed variant values. */
  options?: string[]
  /** The value when unset (absent resolves to "on"). */
  default?: string | null
}

export interface ThemePreset {
  name: string
  /** token-path -> value overrides this preset applies. */
  tokens: Record<string, string>
}

/** A card slot's CSS layout role. */
export type CardRegion = 'chrome' | 'eyebrow' | 'title' | 'desc' | 'footer' | 'meta' | 'body'

/** The public space field a card slot may surface (the allowlist). */
export type CardSource =
  | 'name'
  | 'description'
  | 'slug'
  | 'base_path'
  | 'space_type'
  | 'post_count'
  | 'latest_title'
  | 'latest_date'
  | 'visual'
  | 'card_label'

export type CardEffectName = 'goo'

export interface ThemeCardSlot {
  region: CardRegion
  source: CardSource
}

// `effect` is `Option<CardEffect>` in Rust (with `skip_serializing_if`), so the
// generated contract is optional AND nullable, not just optional.
export interface CardSlot { region: CardRegion; source: CardSource; effect?: CardEffectName | null }
// `slots` carries `#[serde(default)]` in Rust without `Option`, so schemars
// (which models the full deserialize-side laxity) marks it schema-optional —
// the wire response always sends it, but the generated contract allows absence.
export interface CardSpec { style: string; corners?: boolean; divider?: boolean; slots?: CardSlot[] }
export interface CardPayload { spec: CardSpec; css: string }

/** Allowlists mirrored from manifest.rs for the editor's selectors. */
export const CARD_REGIONS: CardRegion[] = ['chrome', 'eyebrow', 'title', 'desc', 'footer', 'meta', 'body']
export const CARD_SOURCES: CardSource[] = ['name', 'description', 'slug', 'base_path', 'space_type', 'post_count', 'latest_title', 'latest_date', 'visual', 'card_label']
export const CARD_EFFECTS: CardEffectName[] = ['goo']

/** The public post field a section's per-item slot may surface (the allowlist).
 *  Mirrored from manifest.rs PostSource — kept in sync by the engine's
 *  card_allowlists_are_mirrored_in_typescript drift tripwire. */
export type PostSource = 'title' | 'summary' | 'cover' | 'tags' | 'date' | 'read_time' | 'space_name'

/** One per-post item slot of a section style: a region (reused from cards) + the
 *  post field it shows (+ optional effect). The section analogue of CardSlot. */
export interface SectionSlot { region: CardRegion; source: PostSource; effect?: CardEffectName | null }
export interface SectionSpec { style: string; slots?: SectionSlot[] }
export interface SectionPayload { spec: SectionSpec; css: string }

export const POST_SOURCES: PostSource[] = ['title', 'summary', 'cover', 'tags', 'date', 'read_time', 'space_name']

/** A theme's hub-card representation — pure data, rendered by the engine's one
 *  generic card partial. Mirrors the engine `CardSpec`. */
export interface ThemeCardSpec {
  /** CSS hook -> `.space-card--<style>`. */
  style: string
  /** Emit four corner-decoration spans (codex crests). */
  corners?: boolean
  /** Emit an ornament-divider span (codex floweret). */
  divider?: boolean
  /** Ordered content slots, each naming a region + the field that fills it. */
  slots?: ThemeCardSlot[]
}

export interface ThemeMeta {
  author?: string | null
  license?: string | null
  description?: string | null
  preview?: string | null
  version?: string | null
}

/** A theme's `theme.toml` — mirrors the engine `ThemeManifest`. Every field is
 *  `#[serde(default)]` on the Rust side (TOML sections may be omitted
 *  entirely), which the generated contract models as optional even though
 *  serialization always emits the key — `editable`/`presets`/`structure` are
 *  declared optional here (not just the genuinely-nullable fields) to stay
 *  truthful to that contract; read sites already guard with `?? {}`. */
export interface ThemeManifest {
  name?: string | null
  inherits?: string | null
  tokens?: string | null
  /** token-path -> the control + constraints the editor renders. */
  editable?: Record<string, EditableToken>
  presets?: ThemePreset[]
  /** variant-key -> the structural switch the editor toggles. */
  structure?: Record<string, StructureVariant>
  card?: ThemeCardSpec | null
  meta?: ThemeMeta | null
}

export interface ThemeTokens {
  /** Resolved current values (theme + inheritance + default + this scope). */
  values: Record<string, string>
  /** This scope's own override set (for the "customized here" indicator). */
  overrides: Record<string, string>
  /** token-path -> CSS custom-property name, for live preview injection. */
  cssVars: Record<string, string>
  /** CSS var names (with `--`) whose value is a CSS string literal (consumed by
   *  `content:`, e.g. an ornament glyph) — quoted on preview injection. */
  cssStrings: string[]
  /** Resolved DARK values per token path, for tokens carrying a dark variant —
   *  the dark-mode editable surface (mode-independent tokens are omitted). */
  darkValues: Record<string, string>
  /** This scope's DARK-mode override delta. */
  darkOverrides: Record<string, string>
}

/** A token customization scope: site-wide, the homepage, or `space.<slug>`. */
export type ThemeScope = 'default' | 'homepage' | `space.${string}`

export function getThemeManifest(theme: string): Promise<ThemeManifest> {
  return request(`/themes/${e(theme)}/manifest`, {}, ThemeManifestSchema)
}

export function getThemeTokens(theme: string, scope: ThemeScope = 'default'): Promise<ThemeTokens> {
  return request(`/themes/${e(theme)}/tokens?scope=${e(scope)}`, {}, ThemeTokensSchema)
}

export function putThemeTokens(
  theme: string,
  overrides: { light: Record<string, string>; dark: Record<string, string> },
  scope: ThemeScope = 'default',
): Promise<{ saved: number; scope: string }> {
  return request(`/themes/${e(theme)}/tokens?scope=${e(scope)}`, {
    method: 'PUT',
    body: JSON.stringify(overrides),
  }, SavedCountScopeSchema)
}

/** Resolved structure values + this scope's overrides (same shape as ThemeTokens). */
export interface ThemeStructure {
  /** Resolved current values (manifest defaults + default-scope + this scope). */
  values: Record<string, string>
  /** This scope's own override set. */
  overrides: Record<string, string>
}

export function getThemeStructure(theme: string, scope: ThemeScope = 'default'): Promise<ThemeStructure> {
  return request(`/themes/${e(theme)}/structure?scope=${e(scope)}`, {}, ThemeStructureSchema)
}

export function putThemeStructure(
  theme: string,
  overrides: Record<string, string>,
  scope: ThemeScope = 'default',
): Promise<{ saved: number; scope: string }> {
  return request(`/themes/${e(theme)}/structure?scope=${e(scope)}`, {
    method: 'PUT',
    body: JSON.stringify(overrides),
  }, SavedCountScopeSchema)
}

/** One scope's stored token deltas, for the customization map. */
export interface ThemeScopeOverrides {
  /** `default` (site-wide), `homepage`, or `space.<slug>` — always one of
   *  those shapes in practice (the engine only ever emits scope ids
   *  `select_theme_scopes` produced), but declared as plain `string` because
   *  the dynamic `space.<slug>` suffix isn't a closed set the generated
   *  contract can express as `ThemeScope`. Cast at the point of use if you
   *  need to pass one back into a `scope: ThemeScope` parameter. */
  scope: string
  /** Which kind of scope, for grouping/iconography. */
  kind: 'site' | 'homepage' | 'space'
  /** Display label (space name, or "Site-wide" / "Homepage"). */
  name: string
  /** Light-mode token-path -> value overrides stored at this scope. */
  overrides: Record<string, string>
  /** Dark-mode overrides stored at this scope. */
  overridesDark: Record<string, string>
}

/** Every scope's overrides for a theme + the resolved base values, for diffing. */
export interface ThemeOverrides {
  base: Record<string, string>
  baseDark: Record<string, string>
  scopes: ThemeScopeOverrides[]
}

/** Admin: all per-scope token customization for a theme, in one read. */
export function getThemeOverrides(theme: string): Promise<ThemeOverrides> {
  return request(`/themes/${e(theme)}/overrides`, {}, ThemeOverridesSchema)
}

export function getThemeBackground(theme: string, scope: ThemeScope = 'default'): Promise<{ value: unknown; override: unknown }> {
  return request(`/themes/${e(theme)}/background?scope=${e(scope)}`, {}, ScopedValueResponseSchema)
}

export function putThemeBackground(theme: string, value: unknown, scope: ThemeScope = 'default'): Promise<{ saved: boolean; scope: string }> {
  return request(`/themes/${e(theme)}/background?scope=${e(scope)}`, { method: 'PUT', body: JSON.stringify(value) }, SavedFlagScopeSchema)
}

export function getThemeDecoration(theme: string, scope: ThemeScope = 'default'): Promise<{ value: unknown; override: unknown }> {
  return request(`/themes/${e(theme)}/decoration?scope=${e(scope)}`, {}, ScopedValueResponseSchema)
}

export function putThemeDecoration(theme: string, value: unknown, scope: ThemeScope = 'default'): Promise<{ saved: boolean; scope: string }> {
  return request(`/themes/${e(theme)}/decoration?scope=${e(scope)}`, { method: 'PUT', body: JSON.stringify(value) }, SavedFlagScopeSchema)
}

// --- Theme Fonts ---

export function listThemeFonts(theme: string): Promise<FontFamily[]> {
  return request(`/themes/${e(theme)}/fonts`, {}, Type.Array(FontFamilySchema))
}

export async function uploadThemeFont(theme: string, file: File): Promise<FontFamily[]> {
  const form = new FormData()
  form.append('file', file)

  const res = await fetch(`${API_BASE}/themes/${e(theme)}/fonts`, {
    method: 'POST',
    credentials: 'include',
    body: form,
  })

  if (!res.ok) {
    const body: ApiError = await res.json().catch(() => ({ error: `HTTP ${res.status}` }))
    throw new Error(body.error)
  }

  const json = await res.json()
  return validateResponse<FontFamily[]>(Type.Array(FontFamilySchema), json, `/themes/${e(theme)}/fonts`)
}

export function deleteThemeFont(theme: string, filename: string): Promise<{ deleted: string }> {
  return request(`/themes/${e(theme)}/fonts/${e(filename)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

// --- Settings ---
//
// GET /settings (just below) is the one legacy settings endpoint that
// survives permanently. Every other settings read/write goes through the
// scoped instance/space/user endpoints:
//   - Scoped primitives (getInstanceSettings, patchInstanceSettings, ...):
//     thin wrappers over GET/PATCH /settings/{instance,user,space/*} and
//     PUT/DELETE /settings/instance/secrets/{key}. New call sites should use
//     these directly.
//   - Legacy adapters (updateSettings here; updateUserPreferences/
//     getUserPreferences and updateSpaceSettings live near their sibling
//     reads elsewhere in this file): preserve every pre-existing exported
//     name/signature/return shape so existing components need zero changes,
//     translating their legacy field-name/value conventions onto the scoped
//     primitives above.

export function getSettings(): Promise<SettingsResponse> {
  return request('/settings', {}, SettingsResponseSchema)
}

/** One scope's settings — mirrors the engine's `ScopeSettings`. `secrets_set`
 *  is present only for instance scope (one entry per Secret-flagged key).
 *  `values` is `serde_json::Map<String, serde_json::Value>` in Rust — always
 *  a JSON object on the wire, but per-key JSON-typed per the settings
 *  manifest rather than any fixed shape, so the generated contract is
 *  `unknown` (same treatment as AddonPlacement.params below). */
export interface ScopeSettings {
  values: unknown
  secrets_set?: Record<string, boolean> | null
}

/** A scoped PATCH response: the freshly re-read scope plus which of the
 *  just-applied keys require a restart. Mirrors the engine's `PatchResponse`
 *  (`#[serde(flatten)]` on `settings` puts `values`/`secrets_set` alongside
 *  `restart_required` at the top level of the wire response). */
export interface PatchSettingsResponse extends ScopeSettings {
  restart_required: string[]
}

export function getInstanceSettings(): Promise<ScopeSettings> {
  return request('/settings/instance', {}, ScopeSettingsSchema)
}

export function patchInstanceSettings(patch: Record<string, unknown>): Promise<PatchSettingsResponse> {
  return request('/settings/instance', {
    method: 'PATCH',
    body: JSON.stringify(patch),
  }, PatchSettingsResponseSchema)
}

export function getScopedUserSettings(): Promise<ScopeSettings> {
  return request('/settings/user', {}, ScopeSettingsSchema)
}

export function patchUserSettings(patch: Record<string, unknown>): Promise<PatchSettingsResponse> {
  return request('/settings/user', {
    method: 'PATCH',
    body: JSON.stringify(patch),
  }, PatchSettingsResponseSchema)
}

export function getSpaceScopedSettings(space: string): Promise<ScopeSettings> {
  return request(`/settings/space/${e(space)}`, {}, ScopeSettingsSchema)
}

export function patchSpaceSettings(space: string, patch: Record<string, unknown>): Promise<PatchSettingsResponse> {
  return request(`/settings/space/${e(space)}`, {
    method: 'PATCH',
    body: JSON.stringify(patch),
  }, PatchSettingsResponseSchema)
}

export function putInstanceSecret(key: string, value: string): Promise<ScopeSettings> {
  return request(`/settings/instance/secrets/${e(key)}`, {
    method: 'PUT',
    body: JSON.stringify({ value }),
  }, ScopeSettingsSchema)
}

export function deleteInstanceSecret(key: string): Promise<ScopeSettings> {
  return request(`/settings/instance/secrets/${e(key)}`, {
    method: 'DELETE',
  }, ScopeSettingsSchema)
}

// Instance-scope legacy_field -> dotted manifest key (e.g. "title" ->
// "site.title"), derived from the generated manifest so this can never drift
// from the engine's own SettingDef table.
const legacyFieldToKey = new Map(
  SETTINGS_MANIFEST
    .filter(entry => entry.scope === 'instance' && entry.legacy_field !== undefined)
    .map(entry => [entry.legacy_field as string, entry.key]),
)

// The subset of the above that are Secret-flagged: these must never appear
// in a PATCH body (the backend 400s them) and instead route through the
// write-only secrets endpoints.
const secretLegacyFields = new Set(
  SETTINGS_MANIFEST
    .filter(entry => entry.scope === 'instance' && entry.legacy_field !== undefined && entry.flags.includes('secret'))
    .map(entry => entry.legacy_field as string),
)

/** The restart-required keys (if any) from the most recent `updateSettings`
 *  PATCH — e.g. `['base_url']`. Reset to `[]` at the start of every call, so
 *  a secrets-only save (no PATCH issued) leaves it empty. Module-level
 *  shared state rather than a return value so SettingsPage can surface a
 *  notice regardless of which settings tab triggered the save. */
export const lastRestartRequired = ref<string[]>([])

/** Legacy adapter over PATCH /settings/instance — preserves the original PUT
 *  /settings signature and SettingsResponse return shape. Translates
 *  UpdateSettings' flat legacy field names onto manifest keys, routes
 *  Secret-flagged fields through the write-only secrets endpoints (empty
 *  string clears via DELETE, otherwise PUT), PATCHes the rest, then re-reads
 *  via getSettings() so callers keep seeing a SettingsResponse. */
export async function updateSettings(data: UpdateSettings): Promise<SettingsResponse> {
  const record = data as unknown as Record<string, unknown>
  const patch: Record<string, unknown> = {}
  lastRestartRequired.value = []

  for (const field of Object.keys(record)) {
    const value = record[field]
    if (value === undefined) continue

    const key = legacyFieldToKey.get(field)
    if (!key) {
      throw new Error(`updateSettings: '${field}' has no settings-manifest mapping`)
    }

    if (secretLegacyFields.has(field)) {
      const secretValue = String(value)
      if (secretValue === '') {
        await deleteInstanceSecret(key)
      } else {
        await putInstanceSecret(key, secretValue)
      }
      continue
    }

    patch[key] = value
  }

  if (Object.keys(patch).length > 0) {
    const patchResp = await patchInstanceSettings(patch)
    lastRestartRequired.value = patchResp.restart_required
  }

  return getSettings()
}

// --- Settings Export / Import ---

export interface SettingsExport {
  version: number
  exported_at: string
  settings: Record<string, string>
  /** Store::Toml instance keys (base_url, editor.tinymist_lsp). Absent from
   *  a v1 export, or a v2 export produced before this field existed. */
  infra?: Record<string, string>
  /** Non-manifest KV keys carried through untouched. Absent from a v1
   *  export, or an older v2 export produced before this field existed. */
  extra?: Record<string, string>
}

export interface ImportResult {
  imported: number
  /** Secret/Internal-flagged (or legacy-secret-prefixed) keys stripped
   *  rather than written. */
  skipped_secrets: number
}

export function exportSettings(): Promise<SettingsExport> {
  return request('/admin/settings/export', {}, SettingsExportSchema)
}

/** Sends the full parsed export through, including `infra`/`extra` when
 *  present. A v1 file simply lacks those keys on the parsed object, which
 *  JSON.stringify omits from the request body rather than sending them as
 *  empty maps — matching what the backend's v1/v2 import path tolerates. */
export function importSettings(data: SettingsExport): Promise<ImportResult> {
  return request('/admin/settings/import', {
    method: 'POST',
    body: JSON.stringify(data),
  }, ImportResultSchema)
}

// --- Firewall ---

export function getFirewallStatus(): Promise<FirewallStatus> {
  return request('/admin/firewall', {}, FirewallStatusSchema)
}

export function listAllowlist(limit = 100, offset = 0): Promise<AllowlistResponse> {
  return request(`/admin/firewall/allowlist?limit=${limit}&offset=${offset}`, {}, AllowlistResponseSchema)
}

export function addAllowlist(ip: string, note: string): Promise<AllowEntry> {
  return request('/admin/firewall/allowlist', {
    method: 'POST',
    body: JSON.stringify({ ip, note }),
  }, AllowEntrySchema)
}

export function removeAllowlist(ip: string): Promise<{ removed: boolean }> {
  return request(`/admin/firewall/allowlist/${e(ip)}`, { method: 'DELETE' }, RemovedResponseSchema)
}

export function listBlocklist(limit = 100, offset = 0): Promise<BlocklistResponse> {
  return request(`/admin/firewall/blocklist?limit=${limit}&offset=${offset}`, {}, BlocklistResponseSchema)
}

export function addBlocklist(ip: string, note: string): Promise<BlocklistEntry> {
  return request('/admin/firewall/blocklist', {
    method: 'POST',
    body: JSON.stringify({ ip, note }),
  }, BlocklistEntrySchema)
}

export function removeBlocklist(ip: string): Promise<{ removed: boolean }> {
  return request(`/admin/firewall/blocklist/${e(ip)}`, { method: 'DELETE' }, RemovedResponseSchema)
}

export function getConnectionLog(page = 1, limit = 50): Promise<ConnectionLogResponse> {
  return request(`/admin/firewall/log?page=${page}&limit=${limit}`, {}, ConnectionLogResponseSchema)
}

export function moveBlockToAllow(ip: string): Promise<AllowEntry> {
  return request('/admin/firewall/move-to-allow', {
    method: 'POST',
    body: JSON.stringify({ ip }),
  }, AllowEntrySchema)
}

// --- Honeypot ---

export function listHoneypot(limit = 100): Promise<HoneypotListResponse> {
  return request(`/admin/honeypot?limit=${limit}`, {}, HoneypotListResponseSchema)
}

export function unblockHoneypot(ip: string): Promise<{ removed: boolean }> {
  return request(`/admin/honeypot/${e(ip)}`, { method: 'DELETE' }, RemovedResponseSchema)
}

// --- Users ---

export async function listUsers(): Promise<UserEntry[]> {
  const res = await request('/admin/users', {}, UserListResponseSchema)
  return res.users
}

export function updateUserRole(id: number, role: string): Promise<UserEntry> {
  return request(`/admin/users/${id}/role`, {
    method: 'PATCH',
    body: JSON.stringify({ role }),
  }, UserEntrySchema)
}

/** The engine returns `{ deleted: <user id> }`, not a flag — the deleted
 *  user's own id echoed back, same shape as `DeletedId` elsewhere. */
export function deleteUser(id: number): Promise<{ deleted: number }> {
  return request(`/admin/users/${id}`, { method: 'DELETE' }, DeletedIdSchema)
}

export function changePassword(current: string, newPassword: string): Promise<void> {
  return request('/auth/password', {
    method: 'PUT',
    body: JSON.stringify({ current, new: newPassword }),
  }, noContent)
}

export function resetUserPassword(userId: number, newPassword: string): Promise<void> {
  return request(`/admin/users/${userId}/reset_password`, {
    method: 'PUT',
    body: JSON.stringify({ new: newPassword }),
  }, noContent)
}

// --- Audit ---

export function listAudit(limit = 50, offset = 0): Promise<AuditEntry[]> {
  return request(`/admin/audit?limit=${limit}&offset=${offset}`, {}, Type.Array(AuditEntrySchema))
}

// --- Permissions ---

// Re-export so composables/components can import the type from client directly
export type { MySpacePermission }

/** Returns the calling user's per-space role + read/write capability flags.
 *  Requires authentication (401 for anonymous). Returns 404 when the space does
 *  not exist or is private and the caller has no explicit role. */
export function getMySpacePermission(space: string): Promise<MySpacePermission> {
  return request(`/spaces/${e(space)}/permissions/me`, {}, MySpacePermissionSchema)
}

export function listSpacePermissions(space: string): Promise<PermissionEntry[]> {
  return request(`/admin/spaces/${e(space)}/permissions`, {}, Type.Array(PermissionEntrySchema))
}

export function setSpacePermission(space: string, userId: number, role: string): Promise<PermissionEntry> {
  return request(`/admin/spaces/${e(space)}/permissions/${userId}`, {
    method: 'PUT',
    body: JSON.stringify({ role }),
  }, PermissionEntrySchema)
}

export function deleteSpacePermission(space: string, userId: number): Promise<{ deleted: boolean }> {
  return request(`/admin/spaces/${e(space)}/permissions/${userId}`, { method: 'DELETE' }, DeletedFlagSchema)
}

// ── Draft sharing ────────────────────────────────────────────────────────
export interface SharedUser { user_id: number; username: string }
export interface SpaceMember { user_id: number; username: string; role: string }

/** List the users a draft is shared with (author-only; 404 for non-authors). */
export function listShares(space: string, category: string, slug: string): Promise<SharedUser[]> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/shares`, {}, Type.Array(SharedUserSchema))
}

/** Share a draft with a user by username; returns the updated list. */
export function addShare(space: string, category: string, slug: string, username: string): Promise<SharedUser[]> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/shares`, {
    method: 'POST',
    body: JSON.stringify({ username }),
  }, Type.Array(SharedUserSchema))
}

/** Revoke a user's share; returns the updated list. */
export function removeShare(space: string, category: string, slug: string, username: string): Promise<SharedUser[]> {
  return request(`/spaces/${e(space)}/${e(category)}/posts/${e(slug)}/shares/${e(username)}`, { method: 'DELETE' }, Type.Array(SharedUserSchema))
}

/** Members of a space (username + role). Gated to space writers (author+);
 *  the caller is excluded server-side. Used for both draft-share suggestions
 *  and the space-admin management view. */
export function listSpaceMembers(space: string): Promise<SpaceMember[]> {
  return request(`/spaces/${e(space)}/members`, {}, Type.Array(SpaceMemberSchema))
}

/** Invite a user to a space by username at a role (space-admin only). Resolves
 *  the username server-side. Returns the updated member list. */
export function inviteSpaceMember(space: string, username: string, role: string): Promise<SpaceMember[]> {
  return request(`/spaces/${e(space)}/members`, {
    method: 'POST',
    body: JSON.stringify({ username, role }),
  }, Type.Array(SpaceMemberSchema))
}

export function getRobotsPreview(): Promise<RobotsPreviewResponse> {
  return request('/admin/crawlers/robots-preview', {}, RobotsPreviewResponseSchema)
}

export function getCrawlerObservationStatus(): Promise<CrawlerObservationStatus> {
  return request('/admin/crawlers/observation', {}, CrawlerObservationStatusSchema)
}

export function verifyCanary(data: CanaryVerifyRequest): Promise<CanaryVerifyResponse> {
  return request('/admin/crawlers/canary/verify', {
    method: 'POST',
    body: JSON.stringify(data),
  }, CanaryVerifyResponseSchema)
}

// --- Media Config ---

export function getMediaConfig(): Promise<MediaConfigResponse> {
  return request('/media/config', {}, MediaConfigResponseSchema)
}

export function upsertBackendConfig(data: UpsertBackendConfig): Promise<MediaConfigResponse> {
  return request('/media/config', {
    method: 'PUT',
    body: JSON.stringify(data),
  }, MediaConfigResponseSchema)
}

export function deleteBackendConfig(data: DeleteBackendRequest): Promise<MediaConfigResponse> {
  return request('/media/config', {
    method: 'DELETE',
    body: JSON.stringify(data),
  }, MediaConfigResponseSchema)
}

// --- Git / Versions ---

export function getGitStatus(): Promise<GitStatus> {
  return request('/git/status', {}, GitStatusSchema)
}

export function getGitConfig(): Promise<GitConfigResponse> {
  return request('/git/config', {}, GitConfigResponseSchema)
}

export function updateGitConfig(data: UpdateGitConfig): Promise<GitConfigResponse> {
  return request('/git/config', {
    method: 'PUT',
    body: JSON.stringify(data),
  }, GitConfigResponseSchema)
}

export function getPostHistory(
  space: string,
  category: string,
  slug: string,
  limit = 50,
): Promise<VersionEntry[]> {
  return request(`/git/history/${e(space)}/${e(category)}/${e(slug)}?limit=${limit}`, {}, Type.Array(VersionEntrySchema))
}

export function getPostVersion(
  commitId: string,
  space: string,
  category: string,
  slug: string,
): Promise<VersionContent> {
  return request(`/git/version/${e(commitId)}/${e(space)}/${e(category)}/${e(slug)}`, {}, VersionContentSchema)
}

export function restoreVersion(data: {
  space: string
  category: string
  slug: string
  version_id: string
}): Promise<{ restored: boolean; version_id: string }> {
  return request('/git/restore', {
    method: 'POST',
    body: JSON.stringify(data),
  }, RestoreResponseSchema)
}

export function syncToRemote(): Promise<{ success: boolean; message: string }> {
  return request('/git/sync', { method: 'POST' }, SyncResponseSchema)
}

// --- Git Remotes (codenames) ---

export function listGitRemotes(): Promise<GitRemoteInfo[]> {
  return request('/admin/git-remotes', {}, Type.Array(GitRemoteInfoSchema))
}

export function createGitRemote(data: CreateGitRemote): Promise<GitRemoteInfo> {
  return request('/admin/git-remotes', {
    method: 'POST',
    body: JSON.stringify(data),
  }, GitRemoteInfoSchema)
}

export function updateGitRemote(codename: string, data: UpdateGitRemote): Promise<GitRemoteInfo> {
  return request(`/admin/git-remotes/${e(codename)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, GitRemoteInfoSchema)
}

export function deleteGitRemote(codename: string): Promise<{ deleted: string; spaces_unassigned: number }> {
  return request(`/admin/git-remotes/${e(codename)}`, {
    method: 'DELETE',
  }, RemoteDeleteResponseSchema)
}

export function syncGitRemote(codename: string): Promise<GitRemoteSyncResponse> {
  return request(`/admin/git-remotes/${e(codename)}/sync`, {
    method: 'POST',
  }, GitRemoteSyncResponseSchema)
}

export function getGitRemoteStatuses(): Promise<GitRemoteStatus[]> {
  return request('/admin/git-remotes/status', {}, Type.Array(GitRemoteStatusSchema))
}

// --- Library ---

export function listLibModules(): Promise<LibModule[]> {
  return request('/lib', {}, Type.Array(LibModuleSchema))
}

export function getLibModule(name: string): Promise<LibModuleContent> {
  return request(`/lib/${e(name)}`, {}, LibModuleContentSchema)
}

export function updateLibModule(
  name: string,
  content: string,
): Promise<LibModuleContent> {
  return request(`/lib/${e(name)}`, {
    method: 'PUT',
    body: JSON.stringify({ content }),
  }, LibModuleContentSchema)
}

export function deleteLibModule(
  name: string,
): Promise<{ deleted: string }> {
  return request(`/lib/${e(name)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

// --- Bundles ---

export function listBundles(): Promise<BundleInfo[]> {
  return request('/bundles', {}, Type.Array(BundleInfoSchema))
}

export function freezeBundle(
  slug: string,
  frozen: boolean,
): Promise<{ frozen: boolean }> {
  return request(`/bundles/${e(slug)}/freeze`, {
    method: 'PUT',
    body: JSON.stringify({ frozen }),
  }, FrozenResponseSchema)
}

// --- Packages ---

export function searchPackages(params?: PackageQuery): Promise<PackageListResponse> {
  const qs = new URLSearchParams()
  if (params?.q) qs.set('q', params.q)
  if (params?.category) qs.set('category', params.category)
  if (params?.page) qs.set('page', String(params.page))
  if (params?.per_page) qs.set('per_page', String(params.per_page))
  const query = qs.toString()
  return request(`/packages${query ? '?' + query : ''}`, {}, PackageListResponseSchema)
}

// --- Build / Preview ---

export function triggerBuild(): Promise<{ status: string; theme_exclusions: ThemeExclusion[] }> {
  return request('/build', { method: 'POST' }, TriggerBuildResponseSchema)
}

export function preview(data: PreviewRequest): Promise<PreviewResult> {
  return request('/preview', {
    method: 'POST',
    body: JSON.stringify(data),
  }, PreviewResultSchema)
}

// --- Auth ---

// `login`'s wire response is a union: a full session (`AuthResponse`) or an
// MFA challenge (`MfaRequiredResponse`) when TOTP is enrolled and required —
// there is no discriminant field, only the two disjoint field sets. Rust
// models this as an untagged enum (`sakka_auth::LoginResult`); schemars
// renders it as a faithful `anyOf` of the two object shapes, and
// schema2typebox lowers that to `Type.Union([...])`, so validation
// discriminates correctly between the two branches.
export async function login(username: string, password: string): Promise<LoginResult> {
  return request('/auth/login', {
    method: 'POST',
    body: JSON.stringify({ username, password }),
  }, LoginResultSchema)
}

export async function logout(): Promise<void> {
  await fetch(`${API_BASE}/auth/logout`, {
    method: 'POST',
    credentials: 'include',
  }).catch(() => {})
}

export function getMe(): Promise<import('./types').UserInfo> {
  return request('/auth/me', {}, UserInfoSchema)
}

// --- Passkeys ---

export function startPasskeyRegistration(): Promise<{ state_id: string; options: unknown }> {
  return request('/auth/passkey/register/start', { method: 'POST' }, StateOptionsSchema)
}

export function finishPasskeyRegistration(
  state_id: string,
  name: string,
  credential: unknown,
): Promise<import('./types').PasskeyInfo> {
  return request('/auth/passkey/register/finish', {
    method: 'POST',
    body: JSON.stringify({ state_id, name, credential }),
  }, PasskeyInfoSchema)
}

export function startPasskeyAuthentication(): Promise<{ state_id: string; options: unknown }> {
  return request('/auth/passkey/authenticate/start', { method: 'POST' }, StateOptionsSchema)
}

// Same union as `login` (see comment there): the passkey-finish handler can
// ALSO issue an MFA challenge instead of a session when TOTP is enrolled and
// required, so its wire shape is `LoginResult`, not a bare `AuthResponse`.
export function finishPasskeyAuthentication(
  state_id: string,
  credential: unknown,
): Promise<LoginResult> {
  return request('/auth/passkey/authenticate/finish', {
    method: 'POST',
    body: JSON.stringify({ state_id, credential }),
  }, LoginResultSchema)
}

export function listPasskeys(): Promise<import('./types').PasskeyInfo[]> {
  return request('/auth/passkeys', {}, Type.Array(PasskeyInfoSchema))
}

export function deletePasskey(id: number): Promise<{ deleted: number }> {
  return request(`/auth/passkeys/${id}`, { method: 'DELETE' }, DeletedIdSchema)
}

export function getLspStatus(): Promise<import('./types').LspStatus> {
  return request('/lsp/status', {}, LspStatusSchema)
}

export function checkBootstrapStatus(setupToken?: string): Promise<{ needs_setup: boolean }> {
  return request('/auth/bootstrap', setupToken
    ? {
        headers: { 'X-Sakka-Setup-Token': setupToken },
      }
    : undefined, BootstrapStatusSchema)
}

export function registerAdmin(
  username: string,
  password: string,
  setupToken?: string,
): Promise<import('./types').AuthResponse> {
  return request('/auth/register', {
    method: 'POST',
    body: JSON.stringify({ username, password, setup_token: setupToken }),
  }, AuthResponseSchema)
}

export function register(
  username: string,
  password: string,
  invitationToken: string,
): Promise<import('./types').AuthResponse> {
  return request('/auth/register', {
    method: 'POST',
    body: JSON.stringify({ username, password, invitation_token: invitationToken }),
  }, AuthResponseSchema)
}

// --- Invitations ---

export function listInvitations(): Promise<InvitationListResponse> {
  return request('/admin/invitations', {}, InvitationListResponseSchema)
}

export function createInvitation(
  payload: CreateInvitationPayload,
): Promise<CreateInvitationResponse> {
  return request('/admin/invitations', {
    method: 'POST',
    body: JSON.stringify(payload),
  }, CreateInvitationResponseSchema)
}

export function updateInvitation(tokenHash: string, payload: UpdateInvitationPayload): Promise<InvitationEntry> {
  return request('/admin/invitations/update', {
    method: 'POST',
    body: JSON.stringify({ token_hash: tokenHash, ...payload }),
  }, InvitationEntrySchema)
}

export function revokeInvitation(tokenHash: string): Promise<void> {
  return request(`/admin/invitations/${encodeURIComponent(tokenHash)}`, { method: 'DELETE' }, noContent)
}

export function purgeExpiredInvitations(): Promise<void> {
  return request('/admin/invitations/expired', { method: 'DELETE' }, noContent)
}

export function listInvitationThemes(): Promise<InvitationTheme[]> {
  return request('/admin/invitation-themes', {}, Type.Array(InvitationThemeSchema))
}

// --- Space-scoped invitations (delegated to space-admins) ---

export function listSpaceInvitations(space: string): Promise<InvitationListResponse> {
  return request(`/spaces/${e(space)}/invitations`, {}, InvitationListResponseSchema)
}

export function createSpaceInvitation(
  space: string,
  payload: CreateInvitationPayload,
): Promise<CreateInvitationResponse> {
  return request(`/spaces/${e(space)}/invitations`, {
    method: 'POST',
    body: JSON.stringify(payload),
  }, CreateInvitationResponseSchema)
}

export function revokeSpaceInvitation(space: string, tokenHash: string): Promise<void> {
  return request(`/spaces/${e(space)}/invitations/${e(tokenHash)}`, { method: 'DELETE' }, noContent)
}

/** Animated background effect config (effect name + per-effect options). */
export interface AuthBgEffect {
  effect: string
  [key: string]: unknown
}

/**
 * Themed-card payload for an auth page (login / register / invitation).
 *
 * The assigned theme drives all three: the animated background `effect`, the
 * card surface `cardStyle` (`glass-default`, `solid-mondrian`, …), and the CSS
 * design `tokens` (`:root{…}` + `[data-theme=dark]{…}`) the card colours
 * resolve against. Consumed by `AuthShell`.
 */
// `effect` is `Option<serde_json::Value>` in Rust (free-form background-effect
// config — each effect kind has different fields), so the validated contract
// types it `unknown` and marks it optional (schemars models Option<T> as
// schema-optional regardless of skip_serializing_if). `AuthTheme` keeps the
// narrower `AuthBgEffect` facade every consumer (`AuthShell`) already trusted
// under the pre-validation legacy overload; `getLoginTheme`/`getInviteTheme`
// cast back to it after the real `unknown`-typed runtime check has run.
export interface AuthTheme {
  theme: string
  effect?: AuthBgEffect | null
  cardStyle: string
  tokens: string
}

/** Public — no auth required. Returns the login/register themed-card payload. */
export function getLoginTheme(): Promise<AuthTheme> {
  return request('/auth/login-theme', {}, AuthThemeSchema) as Promise<AuthTheme>
}

/** Public — no auth required. Returns the invitation themed-card payload. */
export function getInviteTheme(): Promise<AuthTheme> {
  return request('/auth/invite-theme', {}, AuthThemeSchema) as Promise<AuthTheme>
}

/** Public — no auth required */
export function getPublicInvitation(token: string): Promise<PublicInvitation> {
  return request(`/invite/${encodeURIComponent(token)}`, {}, PublicInvitationSchema)
}

// --- OIDC ---

export function getOidcProviders(): Promise<OidcProvider[]> {
  return request('/auth/oidc/providers', {}, Type.Array(OidcProviderSchema))
}

export function exchangeOidcCode(code: string): Promise<AuthResponse> {
  return request('/auth/oidc/exchange', {
    method: 'POST',
    body: JSON.stringify({ code }),
  }, AuthResponseSchema)
}

// --- TOTP ---

export function verifyTotp(mfaToken: string, code: string): Promise<AuthResponse> {
  return request('/auth/totp/verify', {
    method: 'POST',
    body: JSON.stringify({ mfa_token: mfaToken, code }),
  }, AuthResponseSchema)
}

export function getTotpStatus(): Promise<TotpStatusResponse> {
  return request('/auth/totp/status', {}, TotpStatusResponseSchema)
}

export function startTotpSetup(): Promise<TotpSetupResponse> {
  return request('/auth/totp/setup/start', { method: 'POST' }, TotpSetupResponseSchema)
}

export function confirmTotpSetup(code: string): Promise<void> {
  return request('/auth/totp/setup/confirm', {
    method: 'POST',
    body: JSON.stringify({ code }),
  }, noContent)
}

export function deleteTotp(): Promise<void> {
  return request('/auth/totp', { method: 'DELETE' }, noContent)
}

// --- Snippets ---

// `cursor` is `Option<usize>` in Rust, so the generated contract is optional
// AND nullable, not just optional.
export interface SnippetDef {
  label: string
  icon: string
  template: string
  cursor?: number | null
  builtin: boolean
}

export function getSnippets(): Promise<SnippetDef[]> {
  return request('/snippets', {}, Type.Array(SnippetDefSchema))
}

// --- Components ---

export function listComponents(): Promise<ComponentInfo[]> {
  return request('/components', {}, Type.Array(ComponentInfoSchema))
}

/** Where a component-chrome value comes from in the cascade — `resolve_source`
 *  in components.rs returns this as a closed enum (`ComponentSource`). */
export type ComponentSource = 'instance' | 'theme' | 'builtin'
export interface ComponentConfigState {
  values: Record<string, string>
  sources: Record<string, ComponentSource>
  /** What each key becomes on reset (theme manifest else builtin). */
  inherited: Record<string, string>
}
/** Partial write: `set` entries become per-theme overrides; `reset` names
 *  revert keys to inheritance. */
export interface ComponentConfigPatch {
  set?: Record<string, string>
  reset?: string[]
}

export function getComponentConfig(name: string, theme?: string): Promise<ComponentConfigState> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/components/${e(name)}/config${q}`, {}, ComponentConfigStateSchema)
}

/** One named card style a theme's `[cards.*]` catalog offers. */
export interface CardStyleInfo {
  /** Catalog key — what a section's `card_style` stores and the `space-card--<key>`
   *  CSS hook. */
  key: string
  /** Whether the style renders a visual body (a `visual` slot) or is text-only. */
  has_body: boolean
}
/** The theme's card-style catalog — the single source of truth for the container
 *  card-style picker. A theme that ships a new `[cards.*]` style appears here
 *  automatically. */
export function getCardStyles(theme: string): Promise<CardStyleInfo[]> {
  return request(`/themes/${e(theme)}/card-styles`, {}, Type.Array(CardStyleInfoSchema))
}

/** The theme's section-style catalog (every `[sections.*]` key). The single
 *  source of truth for the section-style library + the in-page section picker:
 *  a theme that ships a new `[sections.*]` style appears here automatically.
 *  The section analogue of `getCardStyles` (sections have no `has_body`, so the
 *  catalog is a flat key list). */
export function getSectionStyles(theme: string): Promise<string[]> {
  return request(`/themes/${e(theme)}/section-styles`, {}, Type.Array(Type.String()))
}

/** The theme's hero-style catalog: `[key, mode][]` pairs (mode is used by the
 *  engine for rendering variant selection; the gallery only needs the keys). */
export function getHeroStyles(theme: string): Promise<[string, string][]> {
  return request(
    `/themes/${e(theme)}/hero-styles`, {},
    Type.Array(Type.Tuple([Type.String(), Type.String()])),
  )
}

/** The theme's hero-decorator catalog: `[key, accepts_image][]` pairs. */
export function getHeroDecorators(theme: string): Promise<[string, boolean][]> {
  return request(
    `/themes/${e(theme)}/hero-decorators`, {},
    Type.Array(Type.Tuple([Type.String(), Type.Boolean()])),
  )
}

/** Fetch a server-rendered hero-partial fragment for the given props.
 *  Returns the fragment HTML string, or '' on any error (the caller
 *  falls back to a placeholder until the fetch resolves). Network/parse
 *  failures propagate like any other fetch; only an HTTP error status or a
 *  response-shape mismatch degrades to ''. */
export async function heroPreview(theme: string, props: Record<string, unknown>): Promise<string> {
  const path = `/themes/${e(theme)}/hero-preview`
  const res = await fetch(`${API_BASE}${path}`, {
    method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(props),
  })
  if (!res.ok) return ''
  const data = await res.json()
  try {
    // validateResponse only THROWS in dev (contractMode.throwOnMismatch);
    // a prod build logs and returns the payload as-is, so a drifted shape
    // (missing/mistyped html) must still be guarded here, not just caught.
    const r = validateResponse<Static<typeof HtmlFragmentSchema>>(HtmlFragmentSchema, data, path)
    return typeof r.html === 'string' ? r.html : ''
  } catch {
    return ''
  }
}

// --- Card authoring (GET/PUT/DELETE /api/themes/{name}/cards/{key}) ---

/** A style-catalog write's result: confirmation plus the key written —
 *  shared by the card and section style PUTs below. */
export interface OkKeyResponse {
  ok: boolean
  key: string
}

export const getCard = (theme: string, key: string): Promise<CardPayload> =>
  request(`/themes/${e(theme)}/cards/${e(key)}`, {}, CardPayloadSchema)

export const putCard = (theme: string, key: string, body: CardPayload): Promise<OkKeyResponse> =>
  request(
    `/themes/${e(theme)}/cards/${e(key)}`,
    { method: 'PUT', body: JSON.stringify(body) },
    OkKeyResponseSchema,
  )

export const deleteCard = (theme: string, key: string): Promise<{ ok: boolean }> =>
  request(
    `/themes/${e(theme)}/cards/${e(key)}`,
    { method: 'DELETE' },
    OkResponseSchema,
  )

/** Render the editor's live preview from an in-progress card. Unlike the GET
 *  catalog tile, this renders whatever the editor currently holds ({ spec, css })
 *  so the preview reflects unsaved edits — including a brand-new card. Returns the
 *  response **text** (a self-contained HTML page) for an iframe `srcdoc`.
 *
 *  `request()` is JSON-oriented (it `res.json()`s the body), so this does a direct
 *  fetch and returns `res.text()`, mirroring `request()`'s base path + credentials
 *  + 401 handling. */
export async function cardPreview(
  theme: string,
  key: string,
  body: { spec: CardSpec; css: string },
): Promise<string> {
  const res = await fetch(`${API_BASE}/themes/${e(theme)}/card-preview`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ key, ...body }),
  })
  if (!res.ok) {
    if (res.status === 401) {
      removeToken()
      import('../router').then(m => m.router.push('/login')).catch(() => {})
      throw new Error('Authentication required')
    }
    const err: ApiError = await res.json().catch(() => ({ error: `HTTP ${res.status}` }))
    throw new Error(err.error)
  }
  return res.text()
}

// --- Section authoring (GET/PUT/DELETE /api/themes/{name}/sections/{key}) ---

export const getSection = (theme: string, key: string): Promise<SectionPayload> =>
  request(`/themes/${e(theme)}/sections/${e(key)}`, {}, SectionPayloadSchema)

export const putSection = (theme: string, key: string, body: SectionPayload): Promise<OkKeyResponse> =>
  request(
    `/themes/${e(theme)}/sections/${e(key)}`,
    { method: 'PUT', body: JSON.stringify(body) },
    OkKeyResponseSchema,
  )

export const deleteSection = (theme: string, key: string): Promise<{ ok: boolean }> =>
  request(
    `/themes/${e(theme)}/sections/${e(key)}`,
    { method: 'DELETE' },
    OkResponseSchema,
  )

/** Live preview from an in-progress section ({ spec, css }) — the section
 *  analogue of cardPreview. Returns the response **text** (a self-contained HTML
 *  page) for an iframe `srcdoc`. */
export async function sectionPreview(
  theme: string,
  key: string,
  body: { spec: SectionSpec; css: string },
): Promise<string> {
  const res = await fetch(`${API_BASE}/themes/${e(theme)}/section-preview`, {
    method: 'POST',
    credentials: 'include',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ key, ...body }),
  })
  if (!res.ok) {
    if (res.status === 401) {
      removeToken()
      import('../router').then(m => m.router.push('/login')).catch(() => {})
      throw new Error('Authentication required')
    }
    const err: ApiError = await res.json().catch(() => ({ error: `HTTP ${res.status}` }))
    throw new Error(err.error)
  }
  return res.text()
}

export function updateComponentConfig(
  name: string,
  data: ComponentConfigPatch,
  theme?: string,
): Promise<ComponentConfigState> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/components/${e(name)}/config${q}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, ComponentConfigStateSchema)
}

// --- Layout ---

export interface LayoutValues {
  max_width: number
  sticky_nav: boolean
  grid_min_width: number
  grid_max_columns: number
  post_follows_page: boolean
  post_width: number
  toc: string
  show_tags: boolean
  show_date: boolean
  show_author: boolean
}
/** Where a layout value comes from in the cascade. */
export type LayoutSource = 'instance' | 'theme' | 'builtin'
export interface LayoutState {
  values: LayoutValues
  sources: Record<keyof LayoutValues, LayoutSource>
  /** What each field becomes on reset (theme default else builtin). */
  inherited: LayoutValues
}
/** Partial write: only present fields become instance overrides; `reset`
 *  names revert fields to inheritance. */
export interface LayoutPatch extends Partial<LayoutValues> {
  reset?: string[]
}

export function getLayout(): Promise<LayoutState> {
  return request('/layout', {}, LayoutStateSchema)
}

export function updateLayout(patch: LayoutPatch): Promise<LayoutState> {
  return request('/layout', {
    method: 'PUT',
    body: JSON.stringify(patch),
  }, LayoutStateSchema)
}

// `options` is always present on the wire (possibly `[]`) but genuinely
// optional in the validated contract: the engine only omits the key when
// empty (`#[serde(skip_serializing_if = "Vec::is_empty")]`), and schemars
// mirrors that via `#[schemars(default)]`.
type FieldDef = { name: string; label: string; field_type: string; default?: unknown; options?: string[] }

export interface HomeSectionsResponse {
  // Each section's own shape varies by `type` — genuinely free-form, same as
  // `SpaceSection` elsewhere; callers narrow with `as SpaceSection[]`.
  sections: unknown[]
  types: { name: string; label: string; fields: FieldDef[] }[]
  layout_fields: FieldDef[]
}

// Portal data (sections, nav links, header branding, footer) is
// instance-scoped — the site has one homepage; themes only render it.
export function getHomeSections(): Promise<HomeSectionsResponse> {
  return request('/home-sections', {}, HomeSectionsResponseSchema)
}

export function updateHomeSections(sections: Record<string, unknown>[]): Promise<{ ok: boolean }> {
  return request('/home-sections', {
    method: 'PUT',
    body: JSON.stringify({ sections }),
  }, OkResponseSchema)
}

export function previewHomeSections(sections: Record<string, unknown>[], theme?: string): Promise<void> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/home-sections/preview${q}`, {
    method: 'POST',
    body: JSON.stringify({ sections }),
  }, noContent)
}

export function renderHomePreview(body: {
  sections: SpaceSection[]
  nav_links: { label: string; url: string; icon?: string }[]
  header: Record<string, unknown>
  footer: { text: string }
  theme: string
  mode: 'light' | 'dark'
}): Promise<{ token: string }> {
  return request('/home-sections/render', {
    method: 'POST',
    body: JSON.stringify(body),
  }, RenderTokenResponseSchema)
}

// ── Portal config ─────────────────────────────────────────────────────

export interface PortalConfig {
  // Free-form, same as HomeSectionsResponse.sections above.
  sections: unknown[]
  // Stored verbatim from whatever was last PUT (the engine only checks
  // `Array.isArray`, not each entry's shape) — genuinely unvalidated past
  // "is an array"; callers narrow with `as` at the point of use.
  nav_links: unknown[]
  header: { logo_url: string; logo_position: string; logo_size: string; show_title: string }
  footer: { text: string }
}

export function getPortalConfig(): Promise<PortalConfig> {
  return request('/portal/config', {}, PortalConfigSchema)
}

export function updatePortalConfig(data: Partial<PortalConfig>): Promise<{ ok: boolean }> {
  return request('/portal/config', {
    method: 'PUT',
    body: JSON.stringify(data),
  }, OkResponseSchema)
}

// ── Theme assignments ─────────────────────────────────────────────────

export function getThemeAssignments(): Promise<[string, string][]> {
  return request('/theme-assignments', {}, Type.Array(Type.Tuple([Type.String(), Type.String()])))
}

export function setThemeAssignment(scope: string, themeslug: string): Promise<{ ok: boolean }> {
  return request('/theme-assignments', {
    method: 'PUT',
    body: JSON.stringify({ scope, theme_slug: themeslug }),
  }, OkResponseSchema)
}

export function deleteThemeAssignment(scope: string): Promise<{ ok: boolean }> {
  return request(`/theme-assignments/${e(scope)}`, { method: 'DELETE' }, OkResponseSchema)
}

// ── Theme configs (generic scope/key) ─────────────────────────────────

export function getThemeConfig(scope: string, key: string, theme?: string): Promise<unknown> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/theme-configs/${e(scope)}/${e(key)}${q}`, {},
    unvalidated('free-form per-key theme config — shape is defined by each consumer'))
}

export function setThemeConfig(scope: string, key: string, data: unknown, theme?: string): Promise<{ ok: boolean }> {
  const q = theme ? `?theme=${e(theme)}` : ''
  return request(`/theme-configs/${e(scope)}/${e(key)}${q}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, OkResponseSchema)
}

// ── User preferences ───────────────────────────────────────────────────
// Legacy adapters over the scoped user endpoint — preserve the original
// `{ preferences: Record<string, string> }` envelope (GET /settings/user has
// no such wrapper, and its values are JSON-typed rather than pre-stringified).

export async function getUserPreferences(): Promise<{ preferences: Record<string, string> }> {
  const { values } = await getScopedUserSettings()
  // values is `unknown` per the generated contract (a free-form per-key JSON
  // map, not a fixed shape) but is always a JSON object on the wire.
  const objValues = values as Record<string, unknown>
  const preferences: Record<string, string> = {}
  for (const key of Object.keys(objValues)) {
    preferences[key] = String(objValues[key])
  }
  return { preferences }
}

export async function updateUserPreferences(preferences: Record<string, string>): Promise<{ preferences: Record<string, string> }> {
  await patchUserSettings(preferences)
  return getUserPreferences()
}

// ── Standalone Pages ──────────────────────────────────────────────────

export function listPages(): Promise<PageSummary[]> {
  return request('/admin/pages', {}, Type.Array(PageSummarySchema))
}

export function getPage(slug: string): Promise<PageFull> {
  return request(`/admin/pages/${e(slug)}`, {}, PageFullSchema)
}

export function createPage(data: CreatePageRequest): Promise<{ id: number; slug: string }> {
  return request('/admin/pages', {
    method: 'POST',
    body: JSON.stringify(data),
  }, CreatePageResponseSchema)
}

export function updatePage(slug: string, data: UpdatePageRequest): Promise<PageFull> {
  return request(`/admin/pages/${e(slug)}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, PageFullSchema)
}

export function deletePage(slug: string): Promise<{ deleted: string }> {
  return request(`/admin/pages/${e(slug)}`, {
    method: 'DELETE',
  }, DeletedNameSchema)
}

export function listPageTemplates(): Promise<PageTemplate[]> {
  return request('/admin/pages/templates', {}, Type.Array(PageTemplateSchema))
}

// ── Image Remixes ─────────────────────────────────────────────────────

export function listRemixesForFile(filename: string): Promise<Remix[]> {
  return request(`/admin/remixes/by-file/${e(filename)}`, {}, Type.Array(RemixSchema))
}

export function getRemix(id: number): Promise<Remix> {
  return request(`/admin/remixes/${id}`, {}, RemixSchema)
}

export function createRemix(data: CreateRemixRequest): Promise<Remix> {
  return request('/admin/remixes', {
    method: 'POST',
    body: JSON.stringify(data),
  }, RemixSchema)
}

export function updateRemix(id: number, data: UpdateRemixRequest): Promise<Remix> {
  return request(`/admin/remixes/${id}`, {
    method: 'PUT',
    body: JSON.stringify(data),
  }, RemixSchema)
}

export function deleteRemix(id: number): Promise<{ deleted: number }> {
  return request(`/admin/remixes/${id}`, {
    method: 'DELETE',
  }, DeletedIdSchema)
}

export function getRemixUsage(id: number): Promise<RemixUsage> {
  return request(`/admin/remixes/${id}/usage`, {}, RemixUsageSchema)
}

// ── CSS-extension addons ─────────────────────────────────────────────

export interface AddonSlot {
  id: string
  label: string
  container: string
  description: string
}

// `label` is `Option<String>` in Rust (with `#[serde(default)]`), so the
// generated contract is optional AND nullable, not just optional.
export interface AddonParam {
  label?: string | null
  default: string
  /** Editor control to render; defaults to a plain text field. */
  control?: ThemeControlKind
  /** For `select`: the allowed values. */
  options?: string[]
  /** For `range`: CSS value bounds sharing `default`'s unit. */
  min?: string | null
  max?: string | null
  step?: string | null
}

// `name`/`slots`/`params`/`meta` all carry `#[serde(default)]` in Rust
// (name/meta additionally `Option<T>`), so the generated contract marks
// every field schema-optional (name/meta also nullable) even though a real
// addon.toml load always populates them.
export interface AddonManifest {
  name?: string | null
  slots?: string[]
  params?: Record<string, AddonParam>
  meta?: { author?: string | null; version?: string | null; description?: string | null } | null
}

export interface AddonType {
  id: string
  manifest: AddonManifest
  /** The effect's CSS scoped to a per-addon unique class, for an isolated
   *  picker-gallery preview tile. Null when the addon declares no slot. */
  preview_css?: string | null
  /** The unique class the preview CSS is scoped to (e.g. `sakka-fx-crt-screen`). */
  preview_class: string
  /** The slot the preview tile should represent (the addon's primary slot). */
  preview_slot?: string | null
}

// `severity` is `FindingSeverity` in Rust (a local enum mirroring
// sakka_css::Severity — see addons.rs), so the generated contract is this
// closed union.
export interface AddonFinding {
  severity: 'reject' | 'warn'
  rule: string
  message: string
}

// `params` is `serde_json::Value` in Rust — genuinely free-form JSON, not
// necessarily an object — so the generated contract is `unknown`.
export interface AddonPlacement {
  slot_id: string
  addon_id: string
  params: unknown
  scan: { rejected: boolean; findings: AddonFinding[] }
}

/** The standard slot catalog. */
export function getAddonSlots(): Promise<AddonSlot[]> {
  return request('/addon-slots', {}, Type.Array(AddonSlotSchema))
}

/** Installed addon packages (id + manifest). */
export function getAddonTypes(): Promise<AddonType[]> {
  return request('/addons', {}, Type.Array(AddonTypeSchema))
}

/** Placements for a scope, each with its live scan result. */
export function getAddonPlacements(scope: string): Promise<AddonPlacement[]> {
  return request(`/addon-placements?scope=${e(scope)}`, {}, Type.Array(AddonPlacementSchema))
}

/** Place or update an addon on a slot. */
export function putAddonPlacement(p: {
  scope: string
  slot_id: string
  addon_id: string
  params: Record<string, unknown>
}): Promise<{ ok: boolean }> {
  return request('/addon-placements', { method: 'PUT', body: JSON.stringify(p) }, OkResponseSchema)
}

/** Remove a placement. */
export function deleteAddonPlacement(
  scope: string,
  slotId: string,
  addonId: string,
): Promise<{ removed: boolean }> {
  return request(
    `/addon-placements?scope=${e(scope)}&slot_id=${e(slotId)}&addon_id=${e(addonId)}`,
    { method: 'DELETE' },
    RemovedResponseSchema,
  )
}

/** Resolve the combined scoped CSS for a set of draft placements (including
 *  unsaved param edits), so the editor can preview live without saving. */
export function previewAddons(
  scope: string,
  placements: { slot_id: string; addon_id: string; params: Record<string, unknown> }[],
): Promise<{ css: string }> {
  return request('/addon-preview', {
    method: 'POST',
    body: JSON.stringify({ scope, placements }),
  }, CssResponseSchema)
}

// --- Baitai (media encoder queue) ---

/** `GET /api/admin/baitai/jobs[?limit=N]`
 *  Returns the most-recent jobs and the encoder-online flag. Instance admin only. */
export function listBaitaiJobs(limit = 100): Promise<BaitaiJobsResponse> {
  return request(`/admin/baitai/jobs?limit=${limit}`, {}, BaitaiJobsResponseSchema)
}

/** `POST /api/admin/baitai/jobs/{id}/retry`
 *  Resets a failed job to pending. Returns `{ retried: true }` on success;
 *  throws on 404 (job not found or not failed). Instance admin only. */
export function retryBaitaiJob(id: number): Promise<{ retried: boolean }> {
  return request(`/admin/baitai/jobs/${id}/retry`, { method: 'POST' }, RetryResponseSchema)
}

/** `POST /api/admin/baitai/jobs/{id}/cancel`
 *  Soft-cancels a pending or processing job. Returns `{ canceled: true }` on
 *  success; throws on 404 (job not found, or already done/failed/canceled).
 *  Instance admin only. */
export function cancelBaitaiJob(id: number): Promise<{ canceled: boolean }> {
  return request(`/admin/baitai/jobs/${id}/cancel`, { method: 'POST' }, CancelResponseSchema)
}

// --- Encoding recipes and presets ---

export function getEncodingCatalog(): Promise<EncodingCatalog> {
  return request('/admin/encoding/catalog', {}, EncodingCatalogSchema)
}

export function createEncodingPreset(payload: { name: string; recipe: EncodingRecipe }): Promise<EncodingPreset> {
  return request('/admin/encoding/presets', {
    method: 'POST', body: JSON.stringify(payload),
  }, EncodingPresetSchema)
}

export function updateEncodingPreset(
  id: number,
  payload: { name: string; recipe: EncodingRecipe; revision: number },
): Promise<EncodingPreset> {
  return request(`/admin/encoding/presets/${id}`, {
    method: 'PUT', body: JSON.stringify(payload),
  }, EncodingPresetSchema)
}

export function deleteEncodingPreset(id: number): Promise<{ ok: boolean }> {
  return request(`/admin/encoding/presets/${id}`, { method: 'DELETE' }, OkResponseSchema)
}

export function updateEncodingDefault(payload: {
  kind: 'avif' | 'jxl' | 'video'
  preset_id: number | null
}): Promise<EncodingCatalog> {
  return request('/admin/encoding/defaults', {
    method: 'PUT', body: JSON.stringify(payload),
  }, EncodingCatalogSchema)
}

export function submitEncodingJobs(payload: {
  filenames: string[]
  recipe: EncodingRecipe
  preset: { id: number; revision: number } | null
}): Promise<EncodingBatchResponse> {
  return request('/admin/encoding/submit', {
    method: 'POST', body: JSON.stringify(payload),
  }, EncodingBatchResponseSchema)
}


// Instance-owned delegation controls. Response types come from Rust schemas.
export function getSpaceCustomizationPolicy(space: string) {
  return request(`/admin/spaces/${e(space)}/customization-policy`, {}, SpaceCustomizationPolicySchema)
}
export function setSpaceCustomizationPolicy(space: string, policy: Static<typeof SpaceCustomizationPolicySchema>) {
  return request(`/admin/spaces/${e(space)}/customization-policy`, {
    method: 'PUT', body: JSON.stringify(policy),
  }, SpaceCustomizationPolicySchema)
}
export function getSpaceInvitePolicy(space: string) {
  return request(`/admin/spaces/${e(space)}/invite-policy`, {}, InvitePolicyResponseSchema)
}
export function setSpaceInvitePolicy(space: string, policy: Static<typeof InvitePolicyResponseSchema>) {
  return request(`/admin/spaces/${e(space)}/invite-policy`, {
    method: 'PUT', body: JSON.stringify(policy),
  }, InvitePolicyResponseSchema)
}
