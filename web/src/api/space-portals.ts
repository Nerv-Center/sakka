import { request } from './http-request'
import { SpacePortalEditorState, PortalCatalog, PublicationOperation, StorePreviewResponse } from './generated'
import type { SpacePortalDraft } from './generated'
export type { SpacePortalDraft, SpacePortalEditorState, PortalCatalog } from './generated'

const path = (space: string) => `/spaces/${encodeURIComponent(space)}/portal`
export const getPortalEditor = (space: string) => request(`${path(space)}/editor`, {}, SpacePortalEditorState)
export const getPortalCatalog = (space: string) => request(`${path(space)}/catalog`, {}, PortalCatalog)
export const savePortalDraft = (space: string, draft: SpacePortalDraft, expected_revision: number) => request(`${path(space)}/editor`, {
  method: 'PUT', body: JSON.stringify({ draft, expected_revision }),
}, SpacePortalEditorState)
export const publishPortal = (space: string, expected_revision: number, request_id: string) => request(`${path(space)}/publish`, {
  method: 'POST', body: JSON.stringify({ expected_revision, request_id }),
}, PublicationOperation)
export const getPortalPublication = (space: string, id: string) => request(`${path(space)}/publications/${encodeURIComponent(id)}`, {}, PublicationOperation)
export const previewPortal = (space: string, draft: SpacePortalDraft, test_scripts = false) => request(`${path(space)}/preview`, {
  method: 'POST', body: JSON.stringify({ draft, test_scripts }),
}, StorePreviewResponse)
