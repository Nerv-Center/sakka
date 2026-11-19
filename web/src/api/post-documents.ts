/** Authenticated managed-document transport. Every save receives a frozen source flight. */
import { Type } from '@sinclair/typebox'
import { request, requestResponse } from './http-request'
import { PostDocumentState, PostDocumentSummary, RevisionSummary, RevisionRecord, DocumentDraft,
  DocumentPreview, DocumentPreviewContext, PostSchedule, PublicationOperation, ResolvedPost,
  VersionList, VersionSource, LiveComparison } from './generated'
import { validateSaveFlight, type SourceTarget } from '../editor/visual/recovery'
import type { SaveFlight, SaveMode } from '../editor/visual/save-flight'

export type { PostDocumentState, PostDocumentSummary, RevisionSummary, RevisionRecord, DocumentPreview, PublicationOperation, ResolvedPost, VersionList, VersionSource, LiveComparison }
const segment = encodeURIComponent
const postPath = (id: string) => `/post-documents/${segment(id)}`
const spacePath = (space: string) => `/spaces/${segment(space)}/post-documents`
const json = (method: string, body: unknown, signal?: AbortSignal): RequestInit => ({ method, body: JSON.stringify(body), signal })
export const getPostDocument = (id: string) => request(postPath(id), undefined, PostDocumentState)
export const listPostDocuments = (space: string) => request(spacePath(space), undefined, Type.Array(PostDocumentSummary))
export const resolvePostDocument = (space: string, category: string, slug: string) =>
  request(`${spacePath(space)}/resolve/${segment(category)}/${segment(slug)}`, undefined, ResolvedPost)
export async function saveDocumentFlight(space: string, flight: SaveFlight): Promise<PostDocumentState> {
  validateSaveFlight(flight)
  if (flight.target.kind === 'draft') {
    if (!flight.creation) throw new Error('The pending save has no captured article location.')
    if (flight.creation.file) {
      return request(`${spacePath(space)}/resolve/${segment(flight.creation.category)}/${segment(flight.creation.slug!)}`,
        json('POST', { requestId: flight.requestId, draftSessionId: flight.target.draftSessionId, expectedSourceHash: flight.creation.file.sourceHash, ...flight.mode, document: flight.requested.document }), PostDocumentState)
    }
    return request(spacePath(space), json('POST', { requestId: flight.requestId, draftSessionId: flight.target.draftSessionId,
      ...flight.creation, ...flight.mode, document: flight.requested.document }), PostDocumentState)
  }
  if (flight.expectedRevision === null) throw new Error('The saved article revision is missing.')
  return savePostDocument(flight.target.postId, flight.expectedRevision, flight.requested.document, flight.requestId, flight.mode)
}
export const savePostDocument = (id: string, expectedRevision: string, document: DocumentDraft, requestId: string, mode?: SaveMode) => request(postPath(id), json('PUT', { expectedRevision, document, requestId, ...mode }), PostDocumentState)
export const getDocumentHistory = (id: string, before?: string) => request(`${postPath(id)}/history?limit=50${before ? `&before=${segment(before)}` : ''}`, undefined, Type.Array(RevisionSummary))
export const getDocumentRevision = (id: string, revision: string) => request(`${postPath(id)}/history/${segment(revision)}`, undefined, RevisionRecord)
export const getRevisionDocument = (id: string, revision: string) => request(`${postPath(id)}/history/${segment(revision)}/document`, undefined, DocumentDraft)
export const restorePostDocument = (id: string, expectedRevision: string, revision: string) => request(`${postPath(id)}/restore`, json('POST', { expectedRevision, revision }), PostDocumentState)
export const getPostVersions = (id: string, before?: number): Promise<VersionList> => request(`${postPath(id)}/versions?limit=50${before !== undefined ? `&before=${before}` : ''}`, undefined, VersionList)
export const getPublishedVersionSource = (id: string, version: number): Promise<VersionSource> => request(`${postPath(id)}/versions/published/${version}`, undefined, VersionSource)
export const getDraftSlotSource = (id: string, slot: number): Promise<VersionSource> => request(`${postPath(id)}/versions/drafts/${slot}`, undefined, VersionSource)
export const getLiveComparison = (id: string): Promise<LiveComparison> => request(`${postPath(id)}/live`, undefined, LiveComparison)
export const restorePostVersion = (id: string, expectedRevision: string, source: { publishedVersion: number } | { draftSlot: number }): Promise<PostDocumentState> => request(`${postPath(id)}/restore`, json('POST', { expectedRevision, ...source }), PostDocumentState)
export const publishPostDocument = (id: string, expectedRevision: string, requestId: string, options: { expectedLiveVersion?: number; note?: string } = {}) =>
  request(`${postPath(id)}/publish`, json('POST', { expectedRevision, requestId,
    ...(options.expectedLiveVersion !== undefined ? { expectedLiveVersion: options.expectedLiveVersion } : {}),
    ...(options.note !== undefined ? { note: options.note } : {}),
  }), PublicationOperation)
export const unpublishPostDocument = (id: string, requestId: string, expectedLiveVersion: number): Promise<PublicationOperation> => request(`${postPath(id)}/unpublish`, json('POST', { requestId, expectedLiveVersion }), PublicationOperation)
export const discardPostDraft = (id: string, expectedRevision: string): Promise<PostDocumentState> => request(`${postPath(id)}/discard`, json('POST', { expectedRevision }), PostDocumentState)
export const schedulePostDocument = (id: string, expectedRevision: string, expectedScheduleVersion: string | null, dueAt: string, requestId: string) =>
  request(`${postPath(id)}/schedule`, json('PUT', { expectedRevision, expectedScheduleVersion, dueAt, requestId }), PostSchedule)
export const cancelPostSchedule = (id: string, expectedScheduleVersion: string) => request(`${postPath(id)}/schedule`, json('DELETE', { expectedScheduleVersion }), PostSchedule)
export const movePostDocument = (id: string, expectedRevision: string, category: string, slug: string) => request(`${postPath(id)}/location`, json('PUT', { expectedRevision, category, slug }), PostDocumentState)
export const deletePostDocument = (id: string, expectedRevision: string, requestId: string) => request(postPath(id), json('DELETE', { expectedRevision, requestId }), PublicationOperation)
export const getDocumentPreviewContext = (space: string, signal?: AbortSignal) => request(`${spacePath(space)}/preview-context`, { signal }, DocumentPreviewContext)
/** Only the new-draft route takes `category`; the saved-post route refuses unknown fields. */
export function previewPostDocument(space: string, target: SourceTarget, body: { document: DocumentDraft; localRevision: number; dependencyKey: string; page?: boolean; category?: string }, signal?: AbortSignal): Promise<DocumentPreview> {
  const { category, ...common } = body
  return target.kind === 'draft'
    ? request(`${spacePath(space)}/preview`, json('POST', { ...common, ...(category !== undefined ? { category } : {}), draftSessionId: target.draftSessionId }, signal), DocumentPreview)
    : request(`${postPath(target.postId)}/preview`, json('POST', common, signal), DocumentPreview)
}
export async function downloadDocumentRevision(id: string, revision: string, format: 'source' | 'bundle'): Promise<Blob> {
  const response = await requestResponse(`${postPath(id)}/export?revision=${segment(revision)}&format=${format}`)
  return response.blob()
}
export const getPostPublication = (id: string, operationId: string) => request(`${postPath(id)}/publications/${segment(operationId)}`, undefined, PublicationOperation)

export async function downloadLegacyPostSource(space: string, category: string, slug: string): Promise<Blob> {
  const response = await requestResponse(`${spacePath(space)}/resolve/${segment(category)}/${segment(slug)}/source`)
  return response.blob()
}
