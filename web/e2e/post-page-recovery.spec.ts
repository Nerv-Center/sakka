import { test, expect, type Page } from '@playwright/test'
import { documentFixture, postFixture } from '../src/composables/visual-post/test-fixtures'
import { bodyText, createDocumentStore, reloadStored, startFixtureServer } from './support/visual-writing'
import { routePostPageApi, type PostPageApi } from './support/post-page'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, api: PostPageApi
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { api = await routePostPageApi(page, createDocumentStore(postFixture(documentFixture('Hello world')))) })

/** The bodies of the copies this browser keeps in its recovery store. */
const storedBodies = (page: Page): Promise<string[]> => page.evaluate(() => new Promise<string[]>((resolve, reject) => {
  const request = indexedDB.open('sakka-document-recovery', 1)
  request.onupgradeneeded = () => { if (!request.result.objectStoreNames.contains('documents')) request.result.createObjectStore('documents') }
  request.onerror = () => reject(request.error)
  request.onsuccess = () => {
    const all = request.result.transaction('documents', 'readonly').objectStore('documents').getAll()
    all.onsuccess = () => { request.result.close(); resolve((all.result as { snapshot: { document: { body: string } } }[]).map(record => record.snapshot.document.body)) }
    all.onerror = () => reject(all.error)
  }
}))

test('restored changes can be discarded', async ({ page }) => {
  api.abortAll('PUT')
  await reloadStored(page, baseURL)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await body.click(); await page.keyboard.press('Control+End'); await page.keyboard.insertText(' Unsent.')
  // Reload once the copy is stored, before the automatic save would send it.
  await expect.poll(() => storedBodies(page), { timeout: 2_000 }).toEqual([expect.stringContaining('Unsent.')])
  const puts = () => api.requests.filter(request => request.method === 'PUT')
  const sentBefore = puts().length
  await reloadStored(page, baseURL)
  const notice = page.locator('.editor-notice')
  await expect(notice.locator('span').first()).toHaveText('Unsaved changes from this browser were restored.')
  expect(await bodyText(page)).toContain('Unsent.')
  await expect(page.locator('.editor-status')).not.toContainText('Recovered')
  // Longer than the automatic save waits after a change: the restored text is not sent on its own.
  await page.waitForTimeout(3_500)
  expect(puts()).toHaveLength(sentBefore)
  await notice.getByRole('button', { name: 'Discard them' }).click()
  await expect(body).toHaveText('Hello world')
  await expect(notice).toHaveCount(0)
  await reloadStored(page, baseURL)
  await expect(body).toHaveText('Hello world')
  await expect(page.locator('.editor-notice')).toHaveCount(0)
  expect(await storedBodies(page)).toEqual([])
})

test('opening and closing a post without edits leaves the browser store empty', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable({ timeout: 15_000 })
  // Longer than the delay before a change is copied to the store.
  await page.waitForTimeout(1_000)
  await page.evaluate(() => (window as unknown as { managedFixture: ManagedFixture }).managedFixture.close())
  expect(await storedBodies(page)).toEqual([])
})
