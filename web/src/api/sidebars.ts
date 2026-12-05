import { Type } from '@sinclair/typebox'
import { request } from './http-request'
import { SidebarEditorState, SidebarSummary, SidebarTargetChoice, PublicationOperation, StorePreviewResponse } from './generated'
import type { SidebarDraft, SidebarPreviewRoute } from './generated'
export type { SidebarDraft, SidebarEditorState, SidebarSummary, SidebarTargetChoice, SidebarPreviewRoute } from './generated'

const path = (slug: string) => `/admin/sidebars/${encodeURIComponent(slug)}`
export const listSidebars = () => request('/admin/sidebars', {}, Type.Array(SidebarSummary))
export const listSidebarTargets = () => request('/admin/sidebars/targets', {}, Type.Array(SidebarTargetChoice))
export const createSidebar = (title: string, theme: string) => request('/admin/sidebars', { method: 'POST', body: JSON.stringify({ title, theme }) }, SidebarEditorState)
export const getSidebar = (slug: string) => request(`${path(slug)}/editor`, {}, SidebarEditorState)
export const saveSidebar = (slug: string, draft: SidebarDraft, expected_revision: number) => request(`${path(slug)}/editor`, { method: 'PUT', body: JSON.stringify({ draft, expected_revision }) }, SidebarEditorState)
export const publishSidebar = (slug: string, expected_revision: number, request_id: string) => request(`${path(slug)}/publish`, { method: 'POST', body: JSON.stringify({ expected_revision, request_id }) }, PublicationOperation)
export const previewSidebar = (slug: string, draft: SidebarDraft, route: SidebarPreviewRoute, test_scripts = false) => request(`${path(slug)}/preview`, { method: 'POST', body: JSON.stringify({ draft, route, test_scripts }) }, StorePreviewResponse)
