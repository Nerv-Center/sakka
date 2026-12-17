// Alt text, caption and focal point of one media file.
import { request } from './http-request'
import { MediaMetadataResponse as MediaMetadataResponseSchema } from './generated'

/** A point on the image, 0 to 10000 along each axis from the top left. */
export interface FocalPoint { x: number; y: number }

// Each `Option<T>` field is optional and nullable in the generated contract
// (the field's absence and an explicit `null` are indistinguishable), so the
// interface is widened the same way; read them with `?? null`.
export interface MediaMetadata {
  alt_text?: string | null
  caption?: string | null
  focal?: FocalPoint | null
  /** Whether the signed-in user may change these values. */
  can_edit: boolean
}

/** A field left out stays as it is; `null` or an empty string clears it. */
export interface MediaMetadataPatch {
  alt_text?: string | null
  caption?: string | null
  focal?: FocalPoint | null
}

/** Each segment is encoded on its own so the slashes of the media path stay separators. */
function metadataPath(filename: string): string {
  return `/media-metadata/${filename.split('/').map(encodeURIComponent).join('/')}`
}

export function getMediaMetadata(filename: string): Promise<MediaMetadata> {
  return request(metadataPath(filename), undefined, MediaMetadataResponseSchema)
}

export function updateMediaMetadata(filename: string, patch: MediaMetadataPatch): Promise<MediaMetadata> {
  return request(metadataPath(filename), {
    method: 'PUT',
    body: JSON.stringify(patch),
  }, MediaMetadataResponseSchema)
}
