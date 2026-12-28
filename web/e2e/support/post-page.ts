/** Browser harness for the post page specs: the writing editor's API mocks plus a request log and a create that follows the title. */
import type { Page } from '@playwright/test'
import type { PostDocumentState } from '../../src/editor/visual/save-flight'
import type { DocumentDraft } from '../../src/editor/visual/document-types'
import type { DraftSlotEntry, PublishedVersion, VersionSource } from '../../src/api/generated'
import { routeEditorApi, type DocumentStore } from './visual-writing'
import { documentFixture, postFixture } from '../../src/composables/visual-post/test-fixtures'

export type RecordedRequest = { method: string; path: string; body: unknown }
/** A publish or unpublish the mocked server accepted; it succeeds when the page first asks for its status. */
export type RecordedPublication = { id: string; kind: 'publish' | 'unpublish'; status: 'queued' | 'succeeded'; body: unknown }
/** How long the page may take to show a publication: three requests and the 2 s before it asks for the status. */
export const PUBLICATION_SHOWN = { timeout: 15_000 }

/** The address the server gives a post whose address follows its title. */
export const followedSlug = (title: string): string => title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')

export type PostPageApi = {
  requests: RecordedRequest[]
  publications: RecordedPublication[]
  /** Drops the next post-documents request with this method without an answer, as a lost connection does. */
  abortNext(method: string): void
  /** Drops every post-documents request with this method without an answer. */
  abortAll(method: string): void
  /** Refuses moves to `/{category}/{slug}` with 409 `address_in_use`. */
  takeAddress(category: string, slug: string): void
  /** What Versions lists and shows; `documents` holds each listed revision's document, which a restore makes the draft. */
  versions: PostVersions
}
/** Published versions newest first, 50 to a page; draft slots newest first. A source not given is `Version {n}` with no previous source. */
export type PostVersions = { published: PublishedVersion[]; drafts: DraftSlotEntry[]; publishedSources: Record<number, VersionSource>; draftSources: Record<number, VersionSource>; documents: Record<string, DocumentDraft> }

/** The live post behind the fixture's `?published` page, and the draft that page opens with. */
const liveDocument = documentFixture('The live text.'), publishedDraft = documentFixture('The draft text, not yet published.')
const source = (document: PostDocumentState['document']) => `${document.frontmatter.raw}${document.frontmatter.bodySeparator}${document.body}`
const postId = '22222222-2222-4222-8222-222222222222', publishedBy = { id: 7, name: 'Lea Sørensen' }

/**
 * What the post holds once a publication succeeds: the draft live at the next version, or no live copy. `opened` is the
 * live version the page opened with, used until the store holds a state of its own.
 */
function afterPublication(store: DocumentStore, publication: RecordedPublication, opened = 1): PostDocumentState {
  const latest = store.latest(), draftRevision = latest?.draftRevision ?? '1', version = (latest?.liveVersion ?? opened) + 1, now = Math.floor(Date.now() / 1000)
  const base = { postId, location: latest?.location ?? { space: 'blog', category: 'journal', slug: 'a-story' }, draftRevision, document: latest?.document ?? publishedDraft, schedule: null, addressFollowsTitle: false }
  return publication.kind === 'publish'
    ? { ...base, publishedRevision: draftRevision, liveVersion: version,
      status: { state: 'published', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: { version, publishedAt: now, publishedBy }, draftSavedAt: latest?.status.draftSavedAt ?? now } }
    : { ...base, publishedRevision: null, liveVersion: null,
      status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: latest?.status.draftSavedAt ?? now } }
}

export async function routePostPageApi(page: Page, store: DocumentStore): Promise<PostPageApi> {
  const requests: RecordedRequest[] = [], publications: RecordedPublication[] = [], aborts = new Set<string>(), alwaysAborted = new Set<string>(), taken = new Set<string>()
  const versions: PostVersions = { published: [], drafts: [], publishedSources: {}, draftSources: {}, documents: {} }
  // The live post: the `?published&liveChanged` page opens on version 2, changed outside the editor, every other page on
  // version 1. A successful publish makes the draft the next version and clears the change.
  let live = { version: 1, changed: false }, openedPublished = false
  page.on('framenavigated', frame => {
    if (frame !== page.mainFrame()) return
    const params = new URL(frame.url()).searchParams
    openedPublished = params.has('published')
    if (openedPublished) live = params.has('liveChanged') ? { version: 2, changed: true } : { version: 1, changed: false }
  })
  // Opening the `?published` page lists its post's live version 1 and its saved draft at revision 1, unless the spec set its own lists.
  page.on('framenavigated', frame => {
    if (frame !== page.mainFrame() || !new URL(frame.url()).searchParams.has('published') || versions.published.length || versions.drafts.length) return
    versions.published.push({ version: 1, revision: '1', publishedAt: 1_794_405_720, publishedBy, note: null, origin: 'editor', live: true, draft: false })
    versions.drafts.push({ slot: 1, revision: '1', savedAt: 1_794_492_000, savedBy: publishedBy, current: true, kept: false })
  })
  await routeEditorApi(page, store)
  await page.route('**/api/**', async route => {
    const request = route.request(), url = new URL(request.url()), method = request.method()
    let body: unknown
    if (method !== 'GET') { try { body = request.postDataJSON() } catch { body = request.postData() ?? undefined } }
    requests.push({ method, path: url.pathname, body })
    if (url.pathname.includes('/post-documents') && (alwaysAborted.has(method) || aborts.delete(method))) { await route.abort('failed'); return }
    const payload = body as { slug?: string; category: string; document: PostDocumentState['document'] } | undefined
    if (url.pathname.endsWith('/post-documents') && method === 'POST' && payload && !payload.slug) {
      store.saves.push(payload.document)
      const state: PostDocumentState = { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: payload.category, slug: followedSlug(payload.document.metadata.title) },
        draftRevision: '1', publishedRevision: null, document: payload.document, schedule: null,
        status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: true }
      store.record(state); await route.fulfill({ json: state }); return
    }
    // A post whose address follows its title moves with each save that changes the title.
    const latest = store.latest()
    if (/\/post-documents\/[^/]+$/.test(url.pathname) && method === 'PUT' && latest?.addressFollowsTitle && payload) {
      store.saves.push(payload.document)
      const state: PostDocumentState = { ...latest, location: { ...latest.location, slug: followedSlug(payload.document.metadata.title) },
        draftRevision: String(Number(latest.draftRevision) + 1), document: payload.document }
      store.record(state); await route.fulfill({ json: state }); return
    }
    if (url.pathname.endsWith('/location') && method === 'PUT') {
      const move = body as { expectedRevision: string; category: string; slug: string }
      if (taken.has(`${move.category}/${move.slug}`)) { await route.fulfill({ status: 409, json: { error: 'Address in use', code: 'address_in_use' } }); return }
      const current = latest ?? { ...afterPublication(store, { id: 'fixture', kind: 'publish', status: 'succeeded', body: null }), draftRevision: move.expectedRevision }
      const state: PostDocumentState = { ...current, location: { space: 'blog', category: move.category, slug: move.slug }, draftRevision: String(Number(move.expectedRevision) + 1), addressFollowsTitle: false }
      store.record(state); await route.fulfill({ json: state }); return
    }
    if (url.pathname.endsWith('/live') && method === 'GET') {
      const draft = store.latest()?.document ?? publishedDraft
      await route.fulfill({ json: { liveSource: source(liveDocument), draftSource: source(draft), liveVersion: live.version, liveChanged: live.changed, baseSource: null, baseVersion: null } }); return
    }
    if (url.pathname.endsWith('/discard') && method === 'POST') {
      const state: PostDocumentState = { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: 'journal', slug: 'a-story' },
        draftRevision: String(Number((body as { expectedRevision: string }).expectedRevision) + 1), publishedRevision: '1', document: liveDocument, schedule: null,
        status: { state: 'published', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: { version: 1, publishedAt: 1_794_492_120, publishedBy: { id: 7, name: 'Lea Sørensen' } }, draftSavedAt: 1_794_492_120 },
        liveVersion: 1, addressFollowsTitle: false }
      store.record(state); await route.fulfill({ json: state }); return
    }
    // Before it publishes an unchanged draft, the page reads the post again.
    if (url.pathname === `/api/post-documents/${postId}` && method === 'GET' && !latest && openedPublished) {
      const state: PostDocumentState = { ...postFixture(publishedDraft), publishedRevision: '1', liveVersion: live.version,
        status: { state: 'published', scheduledFor: null, invalidPublishAt: null, draftDiffers: true, liveChanged: live.changed, draftSavedAt: 1_794_492_000,
          live: { version: live.version, publishedAt: 1_794_405_720, publishedBy: live.changed ? null : publishedBy } } }
      await route.fulfill({ json: state }); return
    }
    const action = /\/post-documents\/[^/]+\/(publish|unpublish)$/.exec(url.pathname)
    if (action && method === 'POST') {
      const publication: RecordedPublication = { id: `operation-${publications.length + 1}`, kind: action[1] as RecordedPublication['kind'], status: 'queued', body }
      publications.push(publication)
      await route.fulfill({ json: { id: publication.id, status: 'queued', revision: 1, details: null } }); return
    }
    const status = /\/post-documents\/[^/]+\/publications\/([^/]+)$/.exec(url.pathname)
    const publication = status && method === 'GET' ? publications.find(item => item.id === decodeURIComponent(status[1]!)) : undefined
    if (publication) {
      if (publication.status === 'queued') {
        publication.status = 'succeeded'
        const state = afterPublication(store, publication, live.version)
        if (state.liveVersion !== null) live = { version: state.liveVersion, changed: false }
        store.record(state)
      }
      await route.fulfill({ json: { id: publication.id, status: 'succeeded', revision: 1, details: null } }); return
    }
    if (/\/post-documents\/[^/]+\/versions$/.test(url.pathname) && method === 'GET') {
      const before = url.searchParams.get('before')
      await route.fulfill({ json: { published: versions.published.filter(item => before === null || item.version < Number(before)).slice(0, 50), drafts: versions.drafts, publishedTotal: versions.published.length } }); return
    }
    const versionSource = /\/post-documents\/[^/]+\/versions\/(published|drafts)\/(\d+)$/.exec(url.pathname)
    if (versionSource && method === 'GET') {
      const number = Number(versionSource[2])
      const found = versionSource[1] === 'published' ? versions.publishedSources[number] : versions.draftSources[number]
      await route.fulfill({ json: found ?? { source: `Version ${number}`, previousSource: null } }); return
    }
    const revisionDocument = /\/post-documents\/[^/]+\/history\/([^/]+)\/document$/.exec(url.pathname)
    if (revisionDocument && method === 'GET') { await route.fulfill({ json: versions.documents[decodeURIComponent(revisionDocument[1]!)] ?? publishedDraft }); return }
    if (url.pathname.endsWith('/restore') && method === 'POST') {
      const restore = body as { expectedRevision: string; draftSlot?: number; publishedVersion?: number }
      const revision = restore.draftSlot !== undefined ? versions.drafts.find(item => item.slot === restore.draftSlot)?.revision : versions.published.find(item => item.version === restore.publishedVersion)?.revision
      const current = latest ?? { ...afterPublication(store, { id: 'fixture', kind: 'unpublish', status: 'succeeded', body: null }), draftRevision: restore.expectedRevision }
      const state: PostDocumentState = { ...current, draftRevision: String(Number(restore.expectedRevision) + 1), document: versions.documents[revision ?? ''] ?? current.document }
      store.record(state); await route.fulfill({ json: state }); return
    }
    await route.fallback()
  })
  return { requests, publications, versions, abortNext: method => { aborts.add(method) }, abortAll: method => { alwaysAborted.add(method) }, takeAddress: (category, slug) => { taken.add(`${category}/${slug}`) } }
}
