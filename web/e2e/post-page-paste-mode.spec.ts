import { test, expect } from '@playwright/test'
import { createDocumentStore, paste, reloadStored, routeEditorApi, savedBody, startFixtureServer, type DocumentStore } from './support/visual-writing'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); await routeEditorApi(page, store) })

test('Ctrl+V pastes plain text when the setting says so', async ({ page }) => {
  await page.addInitScript(() => { localStorage.setItem('sakka-editor-paste-mode', 'plain') })
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=A`)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await expect(editor).toBeEditable({ timeout: 15_000 })
  await editor.locator('p').click()
  // At the start: bold pasted straight after a letter stays plain in either mode, as `*` inside a word is not markup.
  await page.keyboard.press('Home')

  await paste(page, 'Bold text', '<b>Bold</b> text')
  await expect(editor.locator('p')).toHaveText('Bold textA')
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe('Bold textA')

  await reloadStored(page, baseURL)
  await expect(editor.locator('p')).toHaveText('Bold textA')
  await expect(editor.locator('strong')).toHaveCount(0)
})
