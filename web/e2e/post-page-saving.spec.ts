import { test, expect } from '@playwright/test'
import { bodyText, createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { routePostPageApi, type RecordedRequest } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[]
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); ({ requests } = await routePostPageApi(page, store)) })
const creates = () => requests.filter(request => request.method === 'POST' && request.path.endsWith('/post-documents'))

test('a new post saves itself once it has a title and survives a reload', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?new`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable(); await body.click(); await page.keyboard.insertText('Day one.')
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
