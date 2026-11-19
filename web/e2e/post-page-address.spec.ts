import { test, expect } from '@playwright/test'
import { createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { routePostPageApi, type RecordedRequest } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[]
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); ({ requests } = await routePostPageApi(page, store)) })
const creates = () => requests.filter(request => request.method === 'POST' && request.path.endsWith('/post-documents'))
const updates = () => requests.filter(request => request.method === 'PUT' && /\/post-documents\/[^/]+$/.test(request.path))
const moves = () => requests.filter(request => request.method === 'PUT' && request.path.endsWith('/location'))

test('the address follows the title until it is edited', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?new`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  const title = page.getByRole('textbox', { name: 'Article title' })
  await title.fill('My trip')
  await expect.poll(() => creates().length, { timeout: 10_000 }).toBe(1)
  expect(creates()[0]!.body).not.toHaveProperty('slug')
  await expect.poll(() => store.latest()?.location.slug).toBe('my-trip')
  await title.fill('My big trip')
  await expect.poll(() => updates().length, { timeout: 10_000 }).toBe(1)
  await expect.poll(() => store.latest()?.location.slug).toBe('my-big-trip')
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  const settings = page.getByRole('dialog', { name: 'Article settings' })
  await expect(settings.getByRole('textbox', { name: 'Address' })).toHaveValue('my-big-trip')
  await expect(settings.getByText('/journal/', { exact: true })).toBeVisible()
  await settings.getByRole('button', { name: 'Done' }).click()
  await expect(settings).toHaveCount(0)
  expect(moves()).toEqual([])
  await reloadStored(page, baseURL)
  expect(store.latest()?.location.slug).toBe('my-big-trip')
  await page.getByRole('button', { name: 'Article settings' }).first().click()
  await expect(page.getByRole('dialog', { name: 'Article settings' }).getByRole('textbox', { name: 'Address' })).toHaveValue('my-big-trip')
  expect(moves()).toEqual([])
})
