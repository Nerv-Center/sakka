import { test, expect, type Page } from '@playwright/test'
import { bodyText, createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { routePostPageApi, type PostPageApi, type RecordedRequest } from './support/post-page'
import { documentFixture } from '../src/composables/visual-post/test-fixtures'
import type { DraftSlotEntry, PublishedVersion } from '../src/api/generated'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore, requests: RecordedRequest[], api: PostPageApi
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); api = await routePostPageApi(page, store); ({ requests } = api) })

type FixtureWindow = Window & { managedFixture: ManagedFixture }
const lea = { id: 7, name: 'Lea Sørensen' }, now = 1_794_500_000
const published = (version: number): PublishedVersion => ({ version, revision: String(100 + version), publishedAt: now - (100 - version) * 3600, publishedBy: lea, note: null, origin: 'editor', live: false, draft: false })
const draft = (slot: number, revision: string): DraftSlotEntry => ({ slot, revision, savedAt: now - slot * 60, savedBy: lea, current: slot === 1, kept: false })
const restores = () => requests.filter(request => request.method === 'POST' && request.path.endsWith('/restore'))

async function openVersions(page: Page) {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('button', { name: 'Versions', exact: true }).click()
  const dialog = page.getByRole('dialog', { name: 'Versions' })
  return { dialog, rows: dialog.getByRole('navigation', { name: 'Saved versions' }).locator('.version-row') }
}

test('restoring a draft slot makes it the current draft', async ({ page }) => {
  api.versions.published = [published(1)]
  api.versions.drafts = [draft(1, '1'), draft(2, '7')]
  api.versions.draftSources[1] = { source: 'Hello world', previousSource: 'The east wing holds fifty-eight.' }
  api.versions.draftSources[2] = { source: 'The east wing holds fifty-eight.', previousSource: 'The east wing holds sixty-two.' }
  api.versions.documents['7'] = documentFixture('The east wing holds fifty-eight.')
  const { dialog, rows } = await openVersions(page)
  await expect(rows).toHaveCount(3)
  await rows.nth(2).click()
  const changes = dialog.locator('.diff-unified')
  await expect(changes.locator('.diff-line.removed')).toHaveCount(1)
  await expect(changes.locator('.diff-line.removed')).toContainText('The east wing holds sixty-two.')
  await expect(changes.locator('.diff-line.removed .diff-marker')).toHaveText('-')
  await expect(changes.locator('.diff-line.added .diff-marker')).toHaveText('+')
  await expect(changes.locator('.diff-line.added')).toContainText('The east wing holds fifty-eight.')
  page.once('dialog', confirm => confirm.accept())
  await dialog.getByRole('button', { name: 'Restore as draft', exact: true }).click()
  await expect.poll(() => restores().length).toBe(1)
  expect(restores()[0]!.body).toEqual({ expectedRevision: '1', draftSlot: 2 })
  await expect(dialog).toBeHidden()
  await reloadStored(page, baseURL)
  expect(await bodyText(page)).toContain('The east wing holds fifty-eight.')
})

test('scrolling to the last published version loads older ones without restoring anything', async ({ page }) => {
  api.versions.published = Array.from({ length: 60 }, (_, index) => published(60 - index))
  api.versions.drafts = [draft(1, '1')]
  api.versions.documents['101'] = documentFixture('Historical 1')
  const previewBodies: string[] = []
  await page.route('**/api/post-documents/*/preview', async route => {
    const payload = route.request().postDataJSON(); previewBodies.push(payload.document.body)
    await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: `<!doctype html><p>${payload.document.body}</p>`, pageUrl: null, diagnostics: [] } })
  })
  const { dialog, rows } = await openVersions(page)
  const current = await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document)
  await expect(rows).toHaveCount(51)
  await rows.nth(49).scrollIntoViewIfNeeded()
  await expect(rows).toHaveCount(61)
  const pages = requests.filter(request => request.method === 'GET' && request.path.endsWith('/versions'))
  expect(pages).toHaveLength(2)
  await expect(dialog.locator('.version-group')).toHaveText(['Published', 'Drafts'])
  await rows.nth(59).click()
  await expect(dialog.locator('.diff-unified')).toContainText('Version 1')
  await dialog.getByRole('tab', { name: 'Preview' }).click()
  await expect(dialog.frameLocator('iframe[title="Saved article preview"]').getByText('Historical 1')).toBeVisible()
  expect(previewBodies.at(-1)).toBe('Historical 1')
  expect(requests.some(request => request.method === 'GET' && request.path.endsWith('/history/101/document'))).toBe(true)
  expect(restores()).toEqual([])
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document)).toEqual(current)
})

test('a comparison of a 20,000-line rewrite shows within a second', async ({ page }) => {
  const lines = (word: string) => Array.from({ length: 20_000 }, (_, index) => `${word} line ${index + 1} of the long rewrite`).join('\n')
  api.versions.published = [published(1)]
  api.versions.drafts = [draft(1, '1'), draft(2, '7')]
  api.versions.draftSources[1] = { source: 'Hello world', previousSource: '' }
  api.versions.draftSources[2] = { source: lines('New'), previousSource: lines('Old') }
  const { dialog, rows } = await openVersions(page)
  await expect(dialog.locator('.diff-line.added')).toHaveCount(1)
  const first = dialog.locator('.diff-line.removed').first()
  const started = Date.now()
  await rows.nth(2).click()
  await expect(first).toBeVisible({ timeout: 20_000 })
  const elapsed = Date.now() - started
  await expect(first).toContainText('Old line 1 of the long rewrite')
  console.log(`20,000-line rewrite shown after ${elapsed} ms`)
  expect(elapsed).toBeLessThan(1000)
})
