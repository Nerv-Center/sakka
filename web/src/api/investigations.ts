import { request, requestResponse } from './http-request'
import { noContent } from './validate'
import { PreparedInvestigation, InvestigationList, InvestigationRecord, InvestigationPostContent } from './generated'
export type { PreparedInvestigation, InvestigationList, InvestigationRecord, InvestigationPostContent } from './generated'

export interface InvestigationPage { limit?: number; offset?: number }
export interface InvestigationRequest { url: string; reason: string; expires_at: number }
export interface InvestigationFile { blob: Blob; contentType: string }

const base = '/admin/investigations'
const path = (id: string) => `${base}/${encodeURIComponent(id)}`
function pageQuery(page: InvestigationPage = {}): string {
  const query = new URLSearchParams()
  if (page.limit !== undefined) query.set('limit', String(page.limit))
  if (page.offset !== undefined) query.set('offset', String(page.offset))
  return query.size ? `?${query}` : ''
}

export const prepareInvestigation = (url: string, signal?: AbortSignal) => request(`${base}/prepare`, {
  method: 'POST', body: JSON.stringify({ url }), signal,
}, PreparedInvestigation)

export const createInvestigation = (body: InvestigationRequest, signal?: AbortSignal) => request(base, {
  method: 'POST', body: JSON.stringify(body), signal,
}, InvestigationRecord)

export const listInvestigations = (page?: InvestigationPage, signal?: AbortSignal) =>
  request(`${base}${pageQuery(page)}`, { signal }, InvestigationList)
export const getInvestigation = (id: string, signal?: AbortSignal) =>
  request(path(id), { signal }, InvestigationRecord)
export const endInvestigation = (id: string, signal?: AbortSignal) =>
  request(`${path(id)}/end`, { method: 'POST', signal }, noContent)
export const getInvestigationPost = (id: string, signal?: AbortSignal) =>
  request(`${path(id)}/content`, { signal, cache: 'no-store' }, InvestigationPostContent)

export async function getInvestigationFile(id: string, signal?: AbortSignal): Promise<InvestigationFile> {
  const response = await requestResponse(`${path(id)}/content`, { signal, cache: 'no-store' })
  return { blob: await response.blob(), contentType: response.headers.get('content-type') ?? 'application/octet-stream' }
}

export const listSpaceInvestigations = (space: string, page?: InvestigationPage, signal?: AbortSignal) =>
  request(`/spaces/${encodeURIComponent(space)}/investigations${pageQuery(page)}`, { signal }, InvestigationList)
