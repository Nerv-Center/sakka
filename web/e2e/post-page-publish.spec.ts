import { test, expect } from '@playwright/test'
import { createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { PUBLICATION_SHOWN, routePostPageApi, type RecordedPublication, type RecordedRequest } from './support/post-page'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[], publications: RecordedPublication[]
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); ({ requests, publications } = await routePostPageApi(page, store)) })

test('publishing changes stores the note and clears the changes segment', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?published`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  const header = page.locator('.document-header')
  await expect(header.getByRole('button', { name: 'Published Changes not published' })).toBeVisible()
  await header.getByRole('button', { name: 'Publish changes', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Publish changes' })
  await dialog.getByLabel('Version note (optional)').fill('Fixed the night shift times')
  await dialog.getByRole('button', { name: 'Publish', exact: true }).click()
  await expect(dialog).toHaveCount(0)
  await expect(header.locator('.status-pill')).toHaveText('Published', PUBLICATION_SHOWN)
  const sent = requests.filter(request => request.method === 'POST' && request.path.endsWith('/publish'))
  expect(sent).toHaveLength(1)
  expect(sent[0]!.body).toMatchObject({ expectedRevision: '1', note: 'Fixed the night shift times', expectedLiveVersion: 1 })
  expect(publications.map(publication => [publication.kind, publication.status])).toEqual([['publish', 'succeeded']])
  expect(store.latest()?.status).toMatchObject({ state: 'published', draftDiffers: false, live: { version: 2 } })
  await expect(header.getByRole('button', { name: 'Publish changes', exact: true })).toHaveAttribute('aria-disabled', 'true')
  await reloadStored(page, baseURL)
  await expect(header.locator('.status-pill')).toHaveText('Published')
  await expect(header.getByRole('button', { name: 'Publish changes', exact: true })).toHaveAttribute('aria-disabled', 'true')
})
