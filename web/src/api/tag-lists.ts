// Tag lists: the instance's lists, a space's lists, and the list editor both open.
import { request } from './http-request'
import {
  EditorListResponse as EditorListResponseSchema,
  InstanceTagListsResponse as InstanceTagListsResponseSchema,
  ListSpacesResponse as ListSpacesResponseSchema,
  OkResponse as OkResponseSchema,
  SpaceTagListsResponse as SpaceTagListsResponseSchema,
  TagImpactResponse as TagImpactResponseSchema,
  TagListAttachmentResponse as TagListAttachmentResponseSchema,
  TagListCreatedId as TagListCreatedIdSchema,
  TagListDeleteImpactResponse as TagListDeleteImpactResponseSchema,
  TagPageResponse as TagPageResponseSchema,
} from './generated'
import type {
  EditorListResponse, InstanceTagListsResponse, ListSpacesResponse, SpaceTagListsResponse,
  TagImpactResponse, TagListDeleteImpactResponse, TagPageResponse,
} from './generated'

export type InstanceTagLists = InstanceTagListsResponse
export type InstanceListRow = InstanceTagListsResponse['lists'][number]
export type SpaceTagLists = SpaceTagListsResponse
export type SpaceListRow = SpaceTagListsResponse['lists'][number]
export type EditorList = EditorListResponse
export type ListKind = EditorListResponse['kinds'][number]
export type ListSpaces = ListSpacesResponse
export type ListSpaceRow = ListSpacesResponse['spaces'][number]
export type TagPage = TagPageResponse
export type ListTag = TagPageResponse['tags'][number]
export type TagImpact = TagImpactResponse
export type ListDeleteImpact = TagListDeleteImpactResponse

/** `space` is the slug of the space that owns the list, or null for an instance list. */
export type ListOwnerSpace = string | null

const e = encodeURIComponent
const json = (method: string, body: unknown): RequestInit => ({ method, body: JSON.stringify(body) })

/** The path of the lists the editor routes serve: `/admin/tag-lists` or the space's own. */
function root(space: ListOwnerSpace): string {
  return space === null ? '/admin/tag-lists' : `/settings/space/${e(space)}/tag-lists`
}

function listPath(space: ListOwnerSpace, list: number): string {
  return `${root(space)}/${list}`
}

// Instance lists

export function listInstanceTagLists(): Promise<InstanceTagLists> {
  return request('/admin/tag-lists', undefined, InstanceTagListsResponseSchema)
}

export function createInstanceTagList(name: string): Promise<{ id: number }> {
  return request('/admin/tag-lists', json('POST', { name }), TagListCreatedIdSchema)
}

export function setOfferedToAll(list: number, on: boolean): Promise<void> {
  return request(`${listPath(null, list)}/offered-to-all`, json('PUT', { on }), OkResponseSchema).then(() => undefined)
}

// A space's lists

export function listSpaceTagLists(space: string): Promise<SpaceTagLists> {
  return request(root(space), undefined, SpaceTagListsResponseSchema)
}

export function createSpaceTagList(space: string, name: string): Promise<{ id: number }> {
  return request(root(space), json('POST', { name }), TagListCreatedIdSchema)
}

/** How many of the space's files carry the list's tags. */
export function getAttachmentImpact(space: string, list: number): Promise<{ media_items: number }> {
  return request(`${listPath(space, list)}/attachment`, undefined, TagListAttachmentResponseSchema)
}

export function addListToSpace(space: string, list: number): Promise<void> {
  return request(`${listPath(space, list)}/attachment`, { method: 'POST' }, OkResponseSchema).then(() => undefined)
}

export function removeListFromSpace(space: string, list: number): Promise<void> {
  return request(`${listPath(space, list)}/attachment`, { method: 'DELETE' }, OkResponseSchema).then(() => undefined)
}

// The editor

export function getEditorList(space: ListOwnerSpace, list: number): Promise<EditorList> {
  return request(listPath(space, list), undefined, EditorListResponseSchema)
}

export function updateList(space: ListOwnerSpace, list: number, patch: { name?: string; icon?: string }): Promise<void> {
  return request(listPath(space, list), json('PATCH', patch), OkResponseSchema).then(() => undefined)
}

export function deleteList(space: ListOwnerSpace, list: number): Promise<void> {
  return request(listPath(space, list), { method: 'DELETE' }, OkResponseSchema).then(() => undefined)
}

export function getListDeleteImpact(space: ListOwnerSpace, list: number): Promise<ListDeleteImpact> {
  return request(`${listPath(space, list)}/delete-impact`, undefined, TagListDeleteImpactResponseSchema)
}

export type Cardinality = 'one' | 'many'

export function createKind(space: ListOwnerSpace, list: number, body: { name: string; cardinality: Cardinality }): Promise<{ id: number }> {
  return request(`${listPath(space, list)}/kinds`, json('POST', body), TagListCreatedIdSchema)
}

export function updateKind(
  space: ListOwnerSpace, list: number, kind: number,
  patch: { name?: string; cardinality?: Cardinality; hue?: string },
): Promise<void> {
  return request(`${listPath(space, list)}/kinds/${kind}`, json('PATCH', patch), OkResponseSchema).then(() => undefined)
}

export interface TagSearch { q?: string; kind?: number | null; limit?: number; offset?: number }

export function searchTags(space: ListOwnerSpace, list: number, search: TagSearch = {}): Promise<TagPage> {
  const query = new URLSearchParams()
  if (search.q) query.set('q', search.q)
  if (search.kind != null) query.set('kind', String(search.kind))
  if (search.limit !== undefined) query.set('limit', String(search.limit))
  if (search.offset !== undefined) query.set('offset', String(search.offset))
  const suffix = query.size ? `?${query}` : ''
  return request(`${listPath(space, list)}/tags${suffix}`, undefined, TagPageResponseSchema)
}

export function createTag(space: ListOwnerSpace, list: number, body: { name: string; kind: number }): Promise<{ id: number }> {
  return request(`${listPath(space, list)}/tags`, json('POST', body), TagListCreatedIdSchema)
}

/** The changes of one edit; the server applies all of them or none: removals, then the name, then additions. */
export interface TagPatch {
  name?: string
  add_aliases?: string[]
  remove_aliases?: string[]
  add_implications?: number[]
  remove_implications?: number[]
}

export function updateTag(space: ListOwnerSpace, list: number, tag: number, patch: TagPatch): Promise<void> {
  return request(`${listPath(space, list)}/tags/${tag}`, json('PATCH', patch), OkResponseSchema).then(() => undefined)
}

export function deleteTag(space: ListOwnerSpace, list: number, tag: number): Promise<void> {
  return request(`${listPath(space, list)}/tags/${tag}`, { method: 'DELETE' }, OkResponseSchema).then(() => undefined)
}

export function getTagImpact(space: ListOwnerSpace, list: number, tag: number): Promise<TagImpact> {
  return request(`${listPath(space, list)}/tags/${tag}/impact`, undefined, TagImpactResponseSchema)
}

export function mergeTag(space: ListOwnerSpace, list: number, tag: number, into: number): Promise<void> {
  return request(`${listPath(space, list)}/tags/${tag}/merge`, json('POST', { into }), OkResponseSchema).then(() => undefined)
}

// Offers

export function getListSpaces(space: ListOwnerSpace, list: number): Promise<ListSpaces> {
  return request(`${listPath(space, list)}/spaces`, undefined, ListSpacesResponseSchema)
}

export function offerList(space: ListOwnerSpace, list: number, target: string): Promise<void> {
  return request(`${listPath(space, list)}/offers/${e(target)}`, { method: 'POST' }, OkResponseSchema).then(() => undefined)
}

export function withdrawList(space: ListOwnerSpace, list: number, target: string): Promise<void> {
  return request(`${listPath(space, list)}/offers/${e(target)}`, { method: 'DELETE' }, OkResponseSchema).then(() => undefined)
}
