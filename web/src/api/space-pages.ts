import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { noContent } from './validate'
import { SpacePageEditorState, SpacePageList, PageTemplate, PortalCatalog, PublicationOperation, StorePreviewResponse } from './generated'
import type { SpacePageDraft } from './generated'
export type { SpacePageDraft, SpacePageEditorState, SpacePageList } from './generated'

const root = (space: string) => `/spaces/${encodeURIComponent(space)}/pages`
const path = (space: string, key: string) => `${root(space)}/${encodeURIComponent(key)}`
export interface PageSearch { q?: string; status?: 'draft' | 'published' | 'changes'; offset?: number; limit?: number }
export const listSpacePages = (space: string, query: PageSearch, signal?: AbortSignal) => {
  const params = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) if (value !== undefined && value !== '') params.set(key, String(value))
  return request(`${root(space)}?${params}`, { signal }, SpacePageList)
}
export const getSpacePageTemplates = (space: string) => request(`${root(space)}/templates`, {}, Type.Array(PageTemplate))
export const createSpacePage = (space: string, body: { title: string; slug: string; template?: string; copy_from?: string }) => request(root(space), { method: 'POST', body: JSON.stringify(body) }, SpacePageEditorState)
export const deleteSpacePage = (space: string, key: string) => request(path(space, key), { method: 'DELETE' }, noContent)
export const getSpacePageEditor = (space: string, key: string) => request(`${path(space, key)}/editor`, {}, SpacePageEditorState)
export const getSpacePageCatalog = (space: string, key: string) => request(`${path(space, key)}/catalog`, {}, PortalCatalog)
export const saveSpacePage = (space: string, key: string, draft: SpacePageDraft, expected_revision: number) => request(`${path(space, key)}/editor`, { method: 'PUT', body: JSON.stringify({ draft, expected_revision }) }, SpacePageEditorState)
export const publishSpacePage = (space: string, key: string, expected_revision: number, request_id: string) => request(`${path(space, key)}/publish`, { method: 'POST', body: JSON.stringify({ expected_revision, request_id }) }, PublicationOperation)
export const getSpacePagePublication = (space: string, key: string, id: string) => request(`${path(space, key)}/publications/${encodeURIComponent(id)}`, {}, PublicationOperation)
export const previewSpacePage = (space: string, key: string, draft: SpacePageDraft, test_scripts = false) => request(`${path(space, key)}/preview`, { method: 'POST', body: JSON.stringify({ draft, test_scripts }) }, StorePreviewResponse)
