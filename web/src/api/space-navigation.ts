import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { NavigationEditorState, NavigationCatalog, DestinationPage, SectionDestination, PublicationOperation, StorePreviewResponse } from './generated'
import type { NavigationDraft, Destination } from './generated'
export type { NavigationDraft, Destination, LinkDestination, DestinationPage, NavigationEditorState } from './generated'

const root = (space: string) => `/spaces/${encodeURIComponent(space)}`
const path = (space: string) => `${root(space)}/navigation`
export const getSpaceNavigation = (space: string) => request(`${path(space)}/editor`, {}, NavigationEditorState)
export const getNavigationCatalog = (space: string) => request(`${path(space)}/catalog`, {}, NavigationCatalog)
export const saveSpaceNavigation = (space: string, draft: NavigationDraft, expected_revision: number) => request(`${path(space)}/editor`, { method: 'PUT', body: JSON.stringify({ draft, expected_revision }) }, NavigationEditorState)
export const publishSpaceNavigation = (space: string, expected_revision: number, request_id: string) => request(`${path(space)}/publish`, { method: 'POST', body: JSON.stringify({ expected_revision, request_id }) }, PublicationOperation)
export const getNavigationPublication = (space: string, id: string) => request(`${path(space)}/publications/${encodeURIComponent(id)}`, {}, PublicationOperation)
export const previewSpaceNavigation = (space: string, draft: NavigationDraft) => request(`${path(space)}/preview`, { method: 'POST', body: JSON.stringify({ draft }) }, StorePreviewResponse)
export interface DestinationSearch { q?: string; kind?: 'space' | 'page' | 'category' | 'post'; owner?: string; key?: string; cursor?: string; limit?: number }
export const searchDestinations = (space: string, query: DestinationSearch, signal?: AbortSignal) => {
  const params = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) if (value !== undefined && value !== '') params.set(key, String(value))
  return request(`${root(space)}/destinations?${params}`, { signal }, DestinationPage)
}
export const getDestinationSections = (space: string, target: Destination, signal?: AbortSignal) => {
  if (target.kind !== 'page' && target.kind !== 'portal') return Promise.resolve([])
  const key = target.kind === 'page' ? target.key : target.scope.kind === 'space' ? target.scope.key : 'portal'
  return request(`${root(space)}/destinations/${encodeURIComponent(key)}/sections`, { signal }, Type.Array(SectionDestination))
}
