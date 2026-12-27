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
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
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
    await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: `<!doctype html><p>${payload.document.body}</p>`, pageUrl: null, pageBusy: false, diagnostics: [] } })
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

// SourceDiff.vue stops comparing after COMPARISON_TIME_LIMIT_MS, which SourceDiff.test.ts pins. That wait is the same
// on any machine, and the rest of the work grows in step with the lines, so the time past it is measured against a
// rewrite a tenth as long, in the same page: the slower of two runs, so that one quick run does not set the limit.
const comparisonLimitMs = 250

test('a 20,000-line rewrite shows within the comparison time limit and three times what 2,000 lines take', async ({ page }) => {
  const rewrite = (count: number, length: string) => {
    const lines = (word: string) => Array.from({ length: count }, (_, index) => `${word} line ${index + 1} of the ${length} rewrite`).join('\n')
    return { source: lines('New'), previousSource: lines('Old') }
  }
  api.versions.published = [published(1)]
  api.versions.drafts = [1, 2, 3, 4].map(slot => draft(slot, String(slot)))
  api.versions.draftSources[1] = { source: 'Hello world', previousSource: '' }
  api.versions.draftSources[2] = api.versions.draftSources[4] = rewrite(2_000, 'short')
  api.versions.draftSources[3] = rewrite(20_000, 'long')
  const { dialog, rows } = await openVersions(page)
  await expect(dialog.locator('.diff-line.added')).toHaveCount(1)
  const shownAfter = async (slot: number, length: string) => {
    const first = dialog.locator('.diff-line.removed', { hasText: `Old line 1 of the ${length} rewrite` })
    const started = Date.now()
    await rows.nth(slot).click()
    await expect(first).toBeVisible({ timeout: 20_000 })
    return Date.now() - started
  }
  const short = await shownAfter(2, 'short')
  const long = await shownAfter(3, 'long')
  const shorter = Math.max(short, await shownAfter(4, 'short'))
  const shown = `20,000 lines shown after ${long} ms, 2,000 after ${shorter} ms`
  console.log(shown)
  expect(long - comparisonLimitMs, shown).toBeLessThan(3 * shorter)
})

test('the More menu opens above the modal Versions dialog, and its items work', async ({ page }) => {
  api.versions.published = [published(1)]
  api.versions.drafts = [draft(1, '1')]
  api.versions.documents['101'] = documentFixture('Historical 1')
  const exports: string[] = []
  await page.route('**/api/post-documents/*/export?**', async route => {
    exports.push(new URL(route.request().url()).searchParams.get('format')!)
    await route.fulfill({ body: '= Saved', contentType: 'text/plain' })
  })
  const { dialog, rows } = await openVersions(page)
  await rows.last().click()
  const more = dialog.getByRole('button', { name: 'More', exact: true })
  const menu = page.getByRole('dialog', { name: 'More', exact: true })

  // Escape closes the menu and leaves the dialog open.
  await more.click()
  await expect(menu).toBeVisible()
  await expect(menu.getByRole('button', { name: 'Download Typst' })).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(menu).toBeHidden()
  await expect(dialog).toBeVisible()
  await expect(more).toBeFocused()

  // A second press on the trigger closes it.
  await more.click()
  await expect(menu).toBeVisible()
  await more.click()
  await expect(menu).toBeHidden()

  // An item takes the press: the menu is inside the dialog, not in the inert page behind it.
  await more.click()
  const download = page.waitForEvent('download')
  await menu.getByRole('button', { name: 'Download Typst' }).click()
  expect((await download).suggestedFilename()).toMatch(/^article-\d+\.typ$/)
  expect(exports).toEqual(['source'])
  await expect(menu).toBeHidden()
  await expect(dialog).toBeVisible()
})
