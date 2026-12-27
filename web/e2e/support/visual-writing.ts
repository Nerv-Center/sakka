/** Shared browser harness for the visual writing editor specs: a static server for the built fixture and recorded API mocks. */
import { expect, type Page } from '@playwright/test'
import { createServer } from 'node:http'
import { readFile } from 'node:fs/promises'
import { extname, relative, resolve } from 'node:path'
import type { AddressInfo } from 'node:net'
import type { SpaceMediaEntry } from '../../src/api/generated'
import type { DocumentDraft } from '../../src/editor/visual/document-types'
import type { PostDocumentState } from '../../src/editor/visual/save-flight'

export type DocumentStore = {
  saves: DocumentDraft[]
  latest(): PostDocumentState | undefined
  record(state: PostDocumentState): void
  media: SpaceMediaEntry[]
  uploads: { name: string; bytes: number }[]
  failNextUpload?: { status: number; error: string }
}

export function createDocumentStore(initial?: PostDocumentState): DocumentStore {
  const responses: PostDocumentState[] = initial ? [initial] : []
  return { saves: [], latest: () => responses.at(-1), record: state => { responses.push(state) }, media: [], uploads: [] }
}

export const savedBody = (store: DocumentStore): string | undefined => store.saves.at(-1)?.body

export async function startFixtureServer(output: string): Promise<{ baseURL: string; close(): Promise<void> }> {
  const server = createServer(async (request, response) => {
    try {
      const path = resolve(output, '.' + new URL(request.url ?? '/', 'http://localhost').pathname)
      if (relative(output, path).startsWith('..')) { response.writeHead(403).end(); return }
      const bytes = await readFile(path)
      response.writeHead(200, { 'Content-Type': ({ '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' } as Record<string, string>)[extname(path)] ?? 'application/octet-stream', 'Cache-Control': 'no-store' }); response.end(bytes)
    } catch { response.writeHead(404).end() }
  })
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve))
  return { baseURL: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    close: () => new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve())) }
}

export async function routeEditorApi(page: Page, store: DocumentStore): Promise<void> {
  await page.route('**/api/**', async route => {
    const url = new URL(route.request().url()), method = route.request().method()
    const payload = method === 'GET' || url.pathname.endsWith('/api/media') ? undefined : route.request().postDataJSON()
    if (url.pathname.endsWith('/preview-context')) { await route.fulfill({ json: { dependencyFingerprint: 'actual-fixture-context' } }); return }
    if (url.pathname.endsWith('/preview')) { await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: '<!doctype html><p>Compiled article</p>', pageUrl: null, pageBusy: false, diagnostics: [] } }); return }
    if (url.pathname.endsWith('/post-documents') && method === 'POST') {
      store.saves.push(payload.document)
      const state: PostDocumentState = { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: payload.category, slug: payload.slug }, draftRevision: '1', publishedRevision: null, document: payload.document, schedule: null, status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false }
      store.record(state); await route.fulfill({ json: state }); return
    }
    if (/\/post-documents\/[^/]+$/.test(url.pathname) && method === 'PUT') {
      store.saves.push(payload.document)
      const state: PostDocumentState = { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: 'journal', slug: 'a-story' }, draftRevision: '2', publishedRevision: null, document: payload.document, schedule: null, status: { state: 'draft', scheduledFor: null, invalidPublishAt: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false }
      store.record(state); await route.fulfill({ json: state }); return
    }
    if (/\/post-documents\/[^/]+$/.test(url.pathname) && method === 'GET' && store.latest()) { await route.fulfill({ json: store.latest() }); return }
    if (url.pathname.endsWith('/spaces/blog/media') && method === 'GET') { await route.fulfill({ json: store.media }); return }
    if (url.pathname.endsWith('/api/media') && method === 'POST') {
      const upload = route.request().postDataBuffer(), name = /filename="([^"]*)"/.exec(upload?.toString('latin1') ?? '')?.[1] ?? ''
      store.uploads.push({ name, bytes: upload?.length ?? 0 })
      // Long enough for the placeholder and its progress to show.
      await new Promise(resolve => setTimeout(resolve, 500))
      if (store.failNextUpload) { const { status, error } = store.failNextUpload; store.failNextUpload = undefined; await route.fulfill({ status, json: { error } }); return }
      const stored = { filename: `blog/${name}`, url: `/media/blog/${name}`, size: upload?.length ?? 0, content_type: 'image/png', is_private: false }
      store.media.push(stored)
      await route.fulfill({ json: [{ name: stored.filename, size: stored.size, url: stored.url }] }); return
    }
    if (url.pathname.includes('/preferences')) { await route.fulfill({ json: { preferences: {} } }); return }
    // The page reads the author's editor preferences from their user settings; this author has none.
    if (url.pathname.endsWith('/api/settings/user') && method === 'GET') { await route.fulfill({ json: { values: {} } }); return }
    await route.fulfill({ json: [] })
  })
}

export async function reloadStored(page: Page, baseURL: string): Promise<void> {
  await page.goto(`${baseURL}/visual-writing-editor.html?stored`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
}

export const bodyText = (page: Page): Promise<string> => page.getByRole('textbox', { name: 'Document body' }).innerText()

/** A paste event as the browser fires it, carrying text and, when given, HTML. */
export async function paste(page: Page, text: string, html = '') {
  await page.getByRole('textbox', { name: 'Document body' }).evaluate((target, [text, html]) => {
    const data = new DataTransfer()
    data.setData('text/plain', text!)
    if (html) data.setData('text/html', html)
    target.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
  }, [text, html])
}
