// One media file upload with progress. XMLHttpRequest is used because it reports upload progress.
import { Type } from '@sinclair/typebox'
import { Value } from '@sinclair/typebox/value'
import { API_BASE, expectedUserHeaders, signedOutBy } from './http-request'
import { HttpError } from './http-error'
import { validateResponse } from './validate'
import { toErrorMessage } from '@/utils/error'
import { MediaEntry as MediaEntrySchema } from './generated'
import type { ApiError, MediaEntry } from './types'

/** The largest file the server stores: `MAX_FILE_SIZE` in engine/src/api/media/validation.rs. */
export const MAX_MEDIA_FILE_BYTES = 50 * 1024 * 1024

export type MediaFileUpload = { file: File; name: string; space: string; onProgress?(loaded: number, total: number): void }

/** The network failed or timed out before an answer came. A TypeError, as the browser's own network failures are. */
export class NetworkError extends TypeError {
  constructor() {
    super('Network request failed')
    this.name = 'NetworkError'
  }
}

/** An upload in several requests of which a later one failed, as `cause`. `entries` are the files stored before it. */
export class PartialUploadError extends Error {
  constructor(readonly entries: MediaEntry[], total: number, cause: unknown) {
    super(`At least ${entries.length} of ${total} files uploaded. ${toErrorMessage(cause, 'Could not upload the files. Try again.')}`, { cause })
    this.name = 'PartialUploadError'
  }
}

function abortReason(signal?: AbortSignal): unknown {
  return signal?.reason ?? new DOMException('Upload aborted', 'AbortError')
}

function jsonBody(text: string): unknown {
  try { return JSON.parse(text) } catch { return null }
}

/** The JSON error body as `requestResponse` reads it. */
function httpError(status: number, text: string): HttpError {
  let body: ApiError & { code?: unknown }
  try { body = JSON.parse(text) } catch { body = { error: `HTTP ${status}` } }
  if (typeof body?.error !== 'string') body = { error: `HTTP ${status}` }
  return new HttpError(body.error, status, typeof body.code === 'string' && /^[a-z_]{1,64}$/.test(body.code) ? body.code : undefined)
}

/** The stored entry from a 2xx answer. */
function storedEntry(status: number, text: string): MediaEntry {
  let entries: unknown
  try { entries = validateResponse(Type.Array(MediaEntrySchema), JSON.parse(text), '/media') } catch { entries = undefined }
  // validateResponse only reports a mismatch in production builds, so the entry is checked here too.
  const first: unknown = Array.isArray(entries) ? entries[0] : undefined
  if (!Value.Check(MediaEntrySchema, first)) throw new HttpError('The server returned no media entry', status)
  return first
}

/** Uploads one file to a space's library under `name` and returns the entry the server stored, whose name can differ. */
export function uploadMediaFile(request: MediaFileUpload, signal?: AbortSignal): Promise<MediaEntry> {
  return new Promise<MediaEntry>((resolve, reject) => {
    if (signal?.aborted) { reject(abortReason(signal)); return }
    const xhr = new XMLHttpRequest()
    const abort = () => xhr.abort()
    const settle = (finish: () => void) => { signal?.removeEventListener('abort', abort); finish() }
    let total = request.file.size
    xhr.open('POST', `${API_BASE}/media`)
    for (const [name, value] of Object.entries(expectedUserHeaders())) xhr.setRequestHeader(name, value)
    xhr.withCredentials = true
    xhr.upload.onprogress = event => {
      if (!event.lengthComputable) return
      total = event.total
      request.onProgress?.(event.loaded, event.total)
    }
    xhr.upload.onload = event => {
      if (event.lengthComputable) total = event.total
      request.onProgress?.(total, total)
    }
    xhr.onload = () => settle(() => {
      if (xhr.status === 401) reject(signedOutBy(jsonBody(xhr.responseText), 'POST', '/media'))
      else if (xhr.status < 200 || xhr.status > 299) reject(httpError(xhr.status, xhr.responseText))
      else {
        try { resolve(storedEntry(xhr.status, xhr.responseText)) } catch (error) { reject(error) }
      }
    })
    xhr.onerror = xhr.ontimeout = () => settle(() => reject(new NetworkError()))
    xhr.onabort = () => settle(() => reject(abortReason(signal)))
    signal?.addEventListener('abort', abort, { once: true })
    const form = new FormData()
    form.append('space', request.space)
    form.append('files', new File([request.file], request.name, { type: request.file.type }))
    xhr.send(form)
  })
}
