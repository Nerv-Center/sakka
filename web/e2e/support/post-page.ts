/** Browser harness for the post page specs: the writing editor's API mocks plus a request log and a create that follows the title. */
import type { Page } from '@playwright/test'
import type { PostDocumentState } from '../../src/editor/visual/save-flight'
import { routeEditorApi, type DocumentStore } from './visual-writing'

export type RecordedRequest = { method: string; path: string; body: unknown }

/** The address the server gives a post whose address follows its title. */
export const followedSlug = (title: string): string => title.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-+|-+$/g, '')

export type PostPageApi = {
  requests: RecordedRequest[]
  /** Drops the next post-documents request with this method without an answer, as a lost connection does. */
  abortNext(method: string): void
  /** Drops every post-documents request with this method without an answer. */
  abortAll(method: string): void
}

export async function routePostPageApi(page: Page, store: DocumentStore): Promise<PostPageApi> {
  const requests: RecordedRequest[] = [], aborts = new Set<string>(), alwaysAborted = new Set<string>()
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
        status: { state: 'draft', scheduledFor: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: true }
      store.record(state); await route.fulfill({ json: state }); return
    }
    await route.fallback()
  })
  return { requests, abortNext: method => { aborts.add(method) }, abortAll: method => { alwaysAborted.add(method) } }
}
