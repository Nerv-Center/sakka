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

test('discarding changes returns the draft to the live text', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  const header = page.locator('.document-header')
  const pill = header.getByRole('button', { name: 'Published Changes not published' })
  await expect(header.getByRole('button', { name: 'Publish changes', exact: true })).toBeEnabled()
  await pill.click()
  const popover = page.getByRole('dialog', { name: 'Publication status' })
  await expect(popover.locator('dt')).toHaveText(['Live:', 'Draft:'])
  await expect(popover.locator('dd')).toHaveText([/^published .+ by Lea Sørensen$/, 'saved 2 minutes ago'])
  await popover.getByRole('button', { name: 'View changes' }).click()
  const comparison = page.getByRole('dialog', { name: 'Draft compared with the live post' })
  await expect(comparison.locator('.diff-column h4')).toHaveText(['Published now', 'Your draft'])
  await expect(comparison.locator('.diff-column').first()).toContainText('The live text.')
  await expect(comparison.locator('.diff-column').last()).toContainText('The draft text, not yet published.')
  await comparison.getByRole('button', { name: 'Discard changes' }).click()
  await expect(comparison).toHaveCount(0)
  await expect(header.getByRole('button', { name: 'Published', exact: true })).toBeVisible()
  expect(requests.filter(request => request.method === 'POST' && request.path.endsWith('/discard'))).toHaveLength(1)
  await reloadStored(page, baseURL)
  expect((await bodyText(page)).trim()).toBe('The live text.')
  await expect(header.locator('.status-pill')).toHaveText('Published')
  await expect(header.locator('.status-pill .changes')).toHaveCount(0)
  await expect(header.getByRole('button', { name: 'Publish changes', exact: true })).toHaveAttribute('aria-disabled', 'true')
})

test('View changes shows text typed a second earlier in the draft column', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 }); await body.click(); await page.keyboard.press('Control+End'); await page.keyboard.insertText(' Typed just now.')
  await page.waitForTimeout(1_000)
  await page.locator('.document-header').getByRole('button', { name: 'Published Changes not published' }).click()
  await page.getByRole('dialog', { name: 'Publication status' }).getByRole('button', { name: 'View changes' }).click()
  const comparison = page.getByRole('dialog', { name: 'Draft compared with the live post' })
  await expect(comparison.locator('.diff-column').last()).toContainText('The draft text, not yet published. Typed just now.')
  const saves = requests.filter(request => request.method === 'PUT' && request.path.includes('/post-documents/'))
  expect(saves.map(request => (request.body as { kind?: string }).kind)).toEqual(['automatic'])
})
