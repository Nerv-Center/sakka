import { test, expect } from '@playwright/test'
import { validUuid } from '../src/editor/visual/recovery'
import { bodyText, createDocumentStore, reloadStored, savedBody, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { routePostPageApi, type PostPageApi, type RecordedRequest } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[], api: PostPageApi
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); api = await routePostPageApi(page, store); ({ requests } = api) })
const creates = () => requests.filter(request => request.method === 'POST' && request.path.endsWith('/post-documents'))

test('a new post saves itself once it has a title and survives a reload', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?new`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 }); await body.click(); await page.keyboard.insertText('Day one.')
  await page.waitForTimeout(4_000)
  expect(creates()).toEqual([])
  await page.getByRole('textbox', { name: 'Article title' }).fill('Trip notes')
  await expect.poll(() => creates().length, { timeout: 10_000 }).toBe(1)
  const sent = creates()[0]!.body as Record<string, unknown>
  expect(sent.kind).toBe('automatic')
  expect(sent.editSession).toMatch(/^[0-9a-f-]{36}$/)
  expect(sent).not.toHaveProperty('slug')
  await reloadStored(page, baseURL)
  await expect(page.getByRole('textbox', { name: 'Article title' })).toHaveValue('Trip notes')
  expect(await bodyText(page)).toContain('Day one.')
})

test('a save that got no response offers Retry, and Retry saves', async ({ page }) => {
  const updates = () => requests.filter(request => request.method === 'PUT' && request.path.includes('/post-documents/'))
  api.abortNext('PUT')
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 }); await body.click(); await page.keyboard.press('Control+End'); await page.keyboard.insertText(' Lost on the way.')
  const header = page.locator('.document-header')
  await expect(header.getByRole('alert')).toHaveText('Not saved: the server did not respond.', { timeout: 8_000 })
  expect(updates()).toHaveLength(1)
  expect(store.saves).toEqual([])
  await expect(header.getByRole('button', { name: 'Save draft', exact: true })).toHaveCount(0)
  // Pressed before the automatic retry, which would come 10 s after the failure.
  await header.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(header.getByRole('status')).toHaveText('Saved')
  // The lost automatic save goes out again under the same id, then the save that Retry asked for.
  type Sent = { kind: string; requestId: string }
  const sent = updates().map(update => update.body as Sent)
  expect(sent.map(body => body.kind)).toEqual(['automatic', 'automatic', 'explicit'])
  for (const body of sent) expect(validUuid(body.requestId)).toBe(true)
  expect(sent[1]!.requestId).toBe(sent[0]!.requestId)
  expect(sent[2]!.requestId).not.toBe(sent[0]!.requestId)
  expect(savedBody(store)).toContain('Lost on the way.')
  await reloadStored(page, baseURL)
  expect(await bodyText(page)).toContain('Lost on the way.')
})
