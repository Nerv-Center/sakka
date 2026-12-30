import { test, expect, type Page } from '@playwright/test'
import { createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { PUBLICATION_SHOWN, routePostPageApi, type RecordedRequest } from './support/post-page'
import { formatDate, formatTime } from '../src/utils/time-format'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[]
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); ({ requests } = await routePostPageApi(page, store)) })

/** When the fixture's `?liveChanged` page says its live post was changed outside the editor. */
const changedAt = 1_794_492_240
const sentence = `The published post was changed outside the editor on ${formatDate(changedAt, 'en')} at ${formatTime(changedAt, 'en')}.`
const outsideNotice = (page: Page) => page.locator('.editor-notice').filter({ hasText: 'changed outside the editor' })
async function openChanged(page: Page) {
  await page.goto(`${baseURL}/visual-writing-editor.html?published&liveChanged`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
}

test('Show changes compares the outside change, and Publish my draft publishes over it', async ({ page }) => {
  await openChanged(page)
  const notice = outsideNotice(page)
  await expect(notice.locator('span')).toHaveText(sentence)
  await notice.getByRole('button', { name: 'Show changes' }).click()
  const comparison = page.getByRole('dialog', { name: 'Changes to the published post' })
  await expect(comparison.locator('.diff-column h4')).toHaveText(['Published now', 'Your draft'])
  await comparison.getByRole('button', { name: 'Publish my draft' }).click()
  await expect(comparison).toHaveCount(0)
  await expect(page.locator('.document-header .status-pill')).toHaveText('Published', PUBLICATION_SHOWN)
  await expect(notice).toHaveCount(0)
  const sent = requests.filter(request => request.method === 'POST' && request.path.endsWith('/publish'))
  expect(sent).toHaveLength(1)
  expect(sent[0]!.body).toMatchObject({ expectedLiveVersion: 2 })
  expect(sent[0]!.body).not.toHaveProperty('note')
  expect(store.latest()?.status).toMatchObject({ liveChanged: false, live: { version: 3 } })
  await reloadStored(page, baseURL)
  await expect(page.locator('.document-header .status-pill')).toHaveText('Published')
  await expect(outsideNotice(page)).toHaveCount(0)
})

test('Dismiss hides the notice until the page reloads', async ({ page }) => {
  await openChanged(page)
  const notice = outsideNotice(page)
  await notice.getByRole('button', { name: 'Dismiss' }).click()
  await expect(notice).toHaveCount(0)
  await page.reload()
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  await expect(notice.locator('span')).toHaveText(sentence)
})
