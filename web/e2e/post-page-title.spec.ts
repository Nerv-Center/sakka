import { test, expect } from '@playwright/test'
import { createDocumentStore, reloadStored, startFixtureServer, type DocumentStore } from './support/visual-writing'
import { documentFixture, postFixture } from '../src/composables/visual-post/test-fixtures'
import { routePostPageApi } from './support/post-page'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
type FixtureWindow = Window & { managedFixture: ManagedFixture }
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); await routePostPageApi(page, store) })

test('Enter in the title moves to the start of the body and a pasted title stays on one line', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  const body = page.getByRole('textbox', { name: 'Document body' }), title = page.getByRole('textbox', { name: 'Article title', exact: true })
  await expect(body).toBeEditable({ timeout: 15_000 })
  await title.fill('Harbour notes'); await title.press('End'); await title.press('Enter')
  await expect(body).toBeFocused()
  await page.keyboard.type('Start ')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document)).toMatchObject({
    body: expect.stringMatching(/^Start Hello world\r\n/), metadata: { title: 'Harbour notes' } })
  await expect(title).toHaveValue('Harbour notes')
  await title.click(); await title.press('Control+a'); await page.keyboard.insertText('Harbour\nnotes\nand tides')
  await expect(title).toHaveValue('Harbour notes and tides')
  const saves = store.saves.length
  await page.keyboard.press('Control+s')
  await expect.poll(() => store.saves.length).toBe(saves + 1)
  expect(store.saves.at(-1)!.metadata.title).toBe('Harbour notes and tides')
})

test('Enter in the title of a post that opens with a picture puts the caret at its first text', async ({ page }) => {
  const imported = '#import "sakka.typ": media\n\n#media("blog/cat.png")\n\n'
  store.record(postFixture(documentFixture(`${imported}Text`)))
  await page.route('**/media/blog/cat.png', route => route.fulfill({ status: 404 }))
  await reloadStored(page, baseURL)
  const body = page.getByRole('textbox', { name: 'Document body' }), title = page.getByRole('textbox', { name: 'Article title', exact: true })
  await title.fill('Harbour notes'); await title.press('End'); await title.press('Enter')
  await expect(body).toBeFocused()
  await page.keyboard.type('Today ')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toBe(`${imported}Today Text`)
  await expect(page.getByText('This change needs Typst source. Open Typst to edit it.')).toHaveCount(0)
})
