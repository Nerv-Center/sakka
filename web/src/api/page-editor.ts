import { request } from './http-request'
import { PageEditorState as StateSchema, PageEditorCatalog as CatalogSchema, PublicationOperation as OperationSchema, StorePreviewResponse } from './generated'
export type { PageDocument, PageDraft, PageEditorState, PageEditorCatalog, PublicationOperation } from './generated'
import type { PageDraft, PageDocument } from './generated'

export type PageSection = PageDocument['sections'][number]
const path = (slug: string) => `/admin/pages/${encodeURIComponent(slug)}`
export const getPageEditor = (slug: string) => request(`${path(slug)}/editor`, {}, StateSchema)
export const getPageEditorCatalog = () => request('/admin/pages/editor/catalog', {}, CatalogSchema)
export const savePageDraft = (slug: string, draft: PageDraft, expected_revision: number) => request(`${path(slug)}/editor`, {
  method: 'PUT', body: JSON.stringify({ draft, expected_revision }),
}, StateSchema)
export const publishPageDraft = (slug: string, expected_revision: number, request_id: string) => request(`${path(slug)}/publish`, {
  method: 'POST', body: JSON.stringify({ expected_revision, request_id }),
}, OperationSchema)
export const getPublication = (id: string) => request(`/admin/publications/${encodeURIComponent(id)}`, {}, OperationSchema)
export const previewPageDraft = (slug: string, draft: PageDraft, test_scripts = false) => request(`${path(slug)}/preview`, {
  method: 'POST', body: JSON.stringify({ draft, test_scripts }),
}, StorePreviewResponse)
