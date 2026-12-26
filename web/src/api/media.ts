// Media library, upload and storage backend API calls.
import { Type } from '@sinclair/typebox'
import { Value } from '@sinclair/typebox/value'
import { API_BASE, request } from './http-request'
import { HttpError } from './http-error'
import { MAX_MEDIA_FILE_BYTES, PartialUploadError } from './media-upload'
import { removeToken } from '@/utils/auth'
import { downloadBlob } from '@/utils/download'
import { validateResponse } from './validate'
import {
  DeletedName as DeletedNameSchema,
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
  MediaBackendsResponse as MediaBackendsResponseSchema,
  UploadUsageResponse as UploadUsageResponseSchema,
} from './generated'
import type {
  MediaEntry, SpaceMediaEntry, AdminMediaEntry, MediaUsage, UploadUsage,
  MediaConfigResponse, UpsertBackendConfig, DeleteBackendRequest, ApiError,
} from './types'
import type { MediaBackendsResponse } from './generated'

const e = encodeURIComponent

// --- Media ---

export function listMedia(): Promise<MediaEntry[]> {
  return request('/media', {}, Type.Array(MediaEntrySchema))
}

/** Per-space media, readable-scoped (contributor-facing counterpart to admin media). */
export function listSpaceMedia(space: string): Promise<SpaceMediaEntry[]> {
  return request(`/spaces/${e(space)}/media`, {}, Type.Array(SpaceMediaEntrySchema))
}

/** The named files of a space that the caller may read, up to 100 distinct names. */
export function listSpaceMediaByName(space: string, names: string[]): Promise<SpaceMediaEntry[]> {
  const params = new URLSearchParams({ names: names.join('\n') })
  return request(`/spaces/${e(space)}/media?${params}`, {}, Type.Array(SpaceMediaEntrySchema))
}

export function listMediaBackends(): Promise<MediaBackendsResponse> {
  return request('/media/backends', {}, MediaBackendsResponseSchema)
}

/** The files in groups that stay below the size of one request, in their order. */
function uploadGroups(files: FileList): File[][] {
  let group: File[] = [], bytes = 0
  const groups = [group]
  for (const file of files) {
    if (group.length > 0 && bytes + file.size > MAX_MEDIA_FILE_BYTES) {
      groups.push(group = [])
      bytes = 0
    }
    group.push(file)
    bytes += file.size
  }
  return groups
}

/**
 * Uploads the files, in several requests when they are too large for one, and returns the entries the server stored.
 * If a request fails after another one stored files, the error is a `PartialUploadError` with their entries. Files of
 * the failed request that came before the refused one can be stored too.
 */
export async function uploadMedia(
  files: FileList,
  space?: string,
  backend?: string,
  expectedDefault?: string,
): Promise<MediaEntry[]> {
  // The server stops reading a body that is too large, and the browser then reports only a network error.
  for (const file of files) {
    if (file.size > MAX_MEDIA_FILE_BYTES) {
      const limit = MAX_MEDIA_FILE_BYTES / 1024 / 1024
      throw new HttpError(`File '${file.name}' exceeds maximum size of ${limit} MB`, 413)
    }
  }
  const entries: MediaEntry[] = []
  for (const group of uploadGroups(files)) {
    try {
      entries.push(...await uploadGroup(group, space, backend, expectedDefault))
    } catch (cause: unknown) {
      throw entries.length > 0 ? new PartialUploadError(entries, files.length, cause) : cause
    }
  }
  return entries
}

async function uploadGroup(
  files: File[],
  space?: string,
  backend?: string,
  expectedDefault?: string,
): Promise<MediaEntry[]> {
  const formData = new FormData()
  if (space) {
    formData.append('space', space)
  }
  if (backend) {
    formData.append('backend', backend)
  } else if (expectedDefault) {
    formData.append('expected_default', expectedDefault)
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
      throw new Error('Your session has ended. Sign in again.')
    }

    // The server ends an upload at its total time limit without a message.
    const body: ApiError = await res.json().catch(() => ({
      error: res.status === 504 ? 'The upload took too long. Try again.' : `HTTP ${res.status}`,
    }))
    throw new HttpError(body.error, res.status)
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

export function listAdminMedia(space?: string, backend?: string, filters?: { post?: string }): Promise<AdminMediaEntry[]> {
  const params = new URLSearchParams({ limit: '500' })
  if (space) params.set('space', space)
  if (backend) params.set('backend', backend)
  if (filters?.post) params.set('post', filters.post)
  return request(`/admin/media?${params}`, {}, Type.Array(AdminMediaEntrySchema))
}

/** The caller's upload total and allowance; the site total, cap and floor
 *  are filled in for instance admins only. */
export function getUploadUsage(): Promise<UploadUsage> {
  return request('/media/upload-usage', {}, UploadUsageResponseSchema)
}

export function getMediaUsage(filename: string): Promise<MediaUsage[]> {
  return request(`/admin/media/usage/${e(filename)}`, {}, Type.Array(MediaUsageSchema))
}

export function bulkDeleteMedia(filenames: string[]): Promise<{ deleted: string[]; failed: { filename: string; error: string; status: number }[] }> {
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
    const err = await res.json().catch(() => ({ error: 'Could not download the file. Try again.' }))
    throw new Error(err.error || 'Could not download the file. Try again.')
  }
  downloadBlob(await res.blob(), 'media.zip')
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
export function bulkMoveMedia(filenames: string[], targetSpace: string): Promise<{ moved: { from: string; to: string }[]; failed: { filename: string; error: string; status: number }[]; db_sync_error?: string | null }> {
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
  return request(`/media-visibility/${encodedPath}`, {
    method: 'PUT',
    body: JSON.stringify({ is_private: isPrivate }),
  }, SetVisibilityResponseSchema)
}

/** When no file could be moved, the server answers with an error status and the same list, which is returned here. */
// total_bytes is `Option<i64>` - same optional+nullable widening as db_sync_error above.
export async function migrateMedia(source: string, destination: string, options?: { filenames?: string[]; deleteSource?: boolean; dryRun?: boolean }): Promise<{ migrated: number; skipped: number; failed: { filename: string; error: string; status: number }[]; total_bytes?: number | null }> {
  const path = '/admin/media/migrate'
  return request(path, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      source,
      destination,
      filenames: options?.filenames ?? [],
      delete_source: options?.deleteSource ?? false,
      dry_run: options?.dryRun ?? false,
    }),
  }, MigrateResponseSchema).catch((cause: unknown) => {
    if (cause instanceof HttpError && Value.Check(MigrateResponseSchema, cause.body)) {
      return validateResponse(MigrateResponseSchema, cause.body, path)
    }
    throw cause
  })
}

// --- Media Config ---

export function getMediaConfig(): Promise<MediaConfigResponse> {
  return request('/media/config', {}, MediaConfigResponseSchema)
}

export function setDefaultUploadBackend(name: string): Promise<MediaConfigResponse> {
  return request('/media/config', {
    method: 'PATCH',
    body: JSON.stringify({ name }),
  }, MediaConfigResponseSchema)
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
