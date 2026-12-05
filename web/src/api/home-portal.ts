import { request } from './http-request'
import { HomePortalEditorState, PortalCatalog, PublicationOperation, StorePreviewResponse } from './generated'
import type { HomePortalDraft } from './generated'
export type { HomePortalDraft, HomePortalEditorState, PortalCatalog } from './generated'

const path = '/admin/home/portal'
export const getHomePortalEditor = () => request(`${path}/editor`, {}, HomePortalEditorState)
export const getHomePortalCatalog = () => request(`${path}/catalog`, {}, PortalCatalog)
export const saveHomePortalDraft = (draft: HomePortalDraft, expected_revision: number) => request(`${path}/editor`, {
  method: 'PUT', body: JSON.stringify({ draft, expected_revision }),
}, HomePortalEditorState)
export const publishHomePortal = (expected_revision: number, request_id: string) => request(`${path}/publish`, {
  method: 'POST', body: JSON.stringify({ expected_revision, request_id }),
}, PublicationOperation)
export const getHomePortalPublication = (id: string) => request(`${path}/publications/${encodeURIComponent(id)}`, {}, PublicationOperation)
export const previewHomePortal = (draft: HomePortalDraft, test_scripts = false) => request(`${path}/preview`, {
  method: 'POST', body: JSON.stringify({ draft, test_scripts }),
}, StorePreviewResponse)
