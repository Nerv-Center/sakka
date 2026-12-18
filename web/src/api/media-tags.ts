// The tags and Rating of one media file, and the tag search the Add tag menu uses.
import { request } from './http-request'
import {
  MediaTagOptionsResponse as MediaTagOptionsResponseSchema,
  MediaTagsResponse as MediaTagsResponseSchema,
} from './generated'
import type { MediaTagOptionsResponse, MediaTagsResponse } from './generated'

export type MediaTags = MediaTagsResponse
/** A tag on a file; `hue` is its kind's colour. */
export type MediaTag = MediaTagsResponse['tags'][number]
export type RatingOption = MediaTagsResponse['rating_options'][number]
/** A list the caller may add tags to for this file; `space` is null for an instance list. */
export type EditableList = MediaTagsResponse['editable_lists'][number]
export type MediaTagOption = MediaTagOptionsResponse['options'][number]

/** Tag ids to add and to remove in one save. */
export interface MediaTagsPatch { add: number[]; remove: number[] }

/** Each segment is encoded on its own so the slashes of the media path stay separators. */
function tagsPath(filename: string): string {
  return `/media-tags/${filename.split('/').map(encodeURIComponent).join('/')}`
}

export function getMediaTags(filename: string): Promise<MediaTags> {
  return request(tagsPath(filename), undefined, MediaTagsResponseSchema)
}

export function updateMediaTags(filename: string, patch: MediaTagsPatch): Promise<MediaTags> {
  return request(tagsPath(filename), { method: 'PUT', body: JSON.stringify(patch) }, MediaTagsResponseSchema)
}

export function searchMediaTagOptions(filename: string, q: string): Promise<MediaTagOption[]> {
  return request('/media-tag-options', {
    method: 'POST',
    body: JSON.stringify({ filenames: [filename], q }),
  }, MediaTagOptionsResponseSchema).then(r => r.options)
}
