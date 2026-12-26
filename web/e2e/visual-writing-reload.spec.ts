import { test, expect } from '@playwright/test'
import { documentFixture, postFixture } from '../src/composables/visual-post/test-fixtures'
import { createDocumentStore, reloadStored, routeEditorApi, savedBody, startFixtureServer, type DocumentStore } from './support/visual-writing'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(postFixture(documentFixture('Hello world'))); await routeEditorApi(page, store) })
test('a typed sentence survives save and reload', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=Hello%20world`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable({ timeout: 15_000 }); await body.click(); await page.keyboard.press('Control+End'); await page.keyboard.insertText(' Typed.')
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toMatch(/^Hello world Typed\./)
  await reloadStored(page, baseURL)
  await expect(body).toContainText('Hello world Typed.')
})
