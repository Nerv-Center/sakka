/** Real-server post documents for browser specs: create, publish and save through the same API the writing editor uses. */
import type { APIResponse, Page } from '@playwright/test'
import type { DocumentDraft } from '../../src/editor/visual/document-types'
import type { PostDocumentState } from '../../src/editor/visual/save-flight'
import type { PublicationOperation } from '../../src/api/generated'

const headers = { 'Content-Type': 'application/json' }
const postPath = (id: string) => `/api/post-documents/${encodeURIComponent(id)}`

async function answer<T>(response: APIResponse, what: string): Promise<T> {
  if (!response.ok()) throw new Error(`${what} failed: ${response.status()} ${await response.text()}`)
  return response.json() as Promise<T>
}

function articleDocument(title: string, body: string): DocumentDraft {
  return { frontmatter: { raw: '', bodySeparator: '' }, body, tableSources: [],
    metadata: { title, summary: '', byline: '', tags: [], draft: true, date: new Date().toISOString().slice(0, 10), publishAt: null,
      visibility: 'public', sticky: false, parentCategory: null, parentSlug: null, license: null, cover: null } }
}

/** Creates a post as the editor's first automatic save does and returns the server's state. */
export async function createRecordPost(page: Page, input: { space: string; category: string; title: string; body: string }): Promise<PostDocumentState> {
  const response = await page.request.post(`/api/spaces/${encodeURIComponent(input.space)}/post-documents`, { headers, data: {
    requestId: crypto.randomUUID(), draftSessionId: crypto.randomUUID(), category: input.category,
    kind: 'automatic', editSession: crypto.randomUUID(), document: articleDocument(input.title, input.body),
  } })
  return answer(response, 'Creating the post')
}

/** Polls a publication every 200 ms until it ends, for at most 15 s; throws unless it succeeded. */
async function waitForOperation(page: Page, postId: string, operation: PublicationOperation): Promise<void> {
  const deadline = Date.now() + 15_000
  while (operation.status === 'queued' || operation.status === 'building') {
    if (Date.now() > deadline) throw new Error(`Publication ${operation.id} did not end within 15 s`)
    await new Promise(resolve => setTimeout(resolve, 200))
    operation = await answer(await page.request.get(`${postPath(postId)}/publications/${encodeURIComponent(operation.id)}`, { headers }), 'Reading the publication')
  }
  if (operation.status !== 'succeeded') throw new Error(`Publication ${operation.id} ended ${operation.status}: ${operation.details ?? ''}`)
}

/** Publishes the state's current revision, waits until the publication ends and returns the post as it is then. */
export async function publishAndWait(page: Page, state: PostDocumentState): Promise<PostDocumentState> {
  await waitForOperation(page, state.postId, await answer<PublicationOperation>(await page.request.post(`${postPath(state.postId)}/publish`, { headers,
    data: { expectedRevision: state.draftRevision, requestId: crypto.randomUUID() } }), 'Publishing the post'))
  return answer(await page.request.get(postPath(state.postId), { headers }), 'Reading the post')
}

/** Deletes the post at the state's revision and waits until the removal ends. */
export async function deleteRecordPost(page: Page, state: PostDocumentState): Promise<void> {
  await waitForOperation(page, state.postId, await answer<PublicationOperation>(await page.request.delete(postPath(state.postId), { headers,
    data: { expectedRevision: state.draftRevision, requestId: crypto.randomUUID() } }), 'Deleting the post'))
}

/** Saves `body` over the state's document at its revision as an explicit save, not an automatic draft slot. */
export async function saveDraft(page: Page, state: PostDocumentState, body: string): Promise<PostDocumentState> {
  const response = await page.request.put(postPath(state.postId), { headers, data: {
    expectedRevision: state.draftRevision, requestId: crypto.randomUUID(), document: { ...state.document, body },
  } })
  return answer(response, 'Saving the draft')
}
