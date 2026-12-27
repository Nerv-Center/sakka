import { test, expect, type Page } from '@playwright/test'
import { createDocumentStore, reloadStored, routeEditorApi, savedBody, startFixtureServer, type DocumentStore } from './support/visual-writing'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
type FixtureWindow = Window & { managedFixture: ManagedFixture }
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string, store: DocumentStore
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })
test.beforeEach(async ({ page }) => { store = createDocumentStore(); await routeEditorApi(page, store) })

const current = (page: Page) => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)
async function open(page: Page, body: string) {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=${encodeURIComponent(body)}`)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await expect(editor).toBeEditable({ timeout: 15_000 })
  return editor
}
async function save(page: Page, expected: string) {
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe(expected)
  await reloadStored(page, baseURL)
}
async function shiftRight(page: Page, count: number) { for (let index = 0; index < count; index++) await page.keyboard.press('Shift+ArrowRight') }
/** Wait until the page selection holds `text`, spaces and paragraph breaks compared as one space. */
async function selected(page: Page, text: string) {
  await expect.poll(() => page.evaluate(() => (document.getSelection()?.toString() ?? '').replace(/\s+/g, ' '))).toBe(text)
}

test('bold across a run boundary', async ({ page }) => {
  const editor = await open(page, 'ab _cd_ ef')
  await editor.locator('p').click(); await page.keyboard.press('Home')
  // "ab " and the italic "cd".
  await shiftRight(page, 5); await selected(page, 'ab cd'); await page.keyboard.press('Control+B')
  await expect.poll(() => current(page)).toBe('*ab *_*cd*_ ef')
  await save(page, '*ab *_*cd*_ ef')
  await expect(editor.locator('p')).toHaveText('ab cd ef')
  // One bold element holds the plain and the italic part.
  await expect(editor.locator('strong')).toHaveText('ab cd')
  await expect(editor.locator('em')).toHaveText('cd')
})
test('italic across two paragraphs', async ({ page }) => {
  const editor = await open(page, 'one\n\ntwo')
  await editor.locator('p').first().click(); await page.keyboard.press('Home')
  // "one", the break, "two".
  await shiftRight(page, 7); await selected(page, 'one two'); await page.keyboard.press('Control+I')
  await expect.poll(() => current(page)).toBe('_one_\n\n_two_')
  await save(page, '_one_\n\n_two_')
  await expect(editor.locator('p')).toHaveText(['one', 'two'])
  await expect(editor.locator('em')).toHaveText(['one', 'two'])
})
test('Bold twice removes it', async ({ page }) => {
  const editor = await open(page, 'one two')
  await editor.locator('p').click(); await page.keyboard.press('Home')
  await shiftRight(page, 3); await selected(page, 'one'); await page.keyboard.press('Control+B')
  await expect.poll(() => current(page)).toBe('*one* two')
  await save(page, '*one* two')
  await expect(editor.locator('strong')).toHaveText('one')
  await editor.locator('p').click(); await page.keyboard.press('Home'); await shiftRight(page, 3); await selected(page, 'one')
  await page.keyboard.press('Control+B')
  await expect.poll(() => current(page)).toBe('one two')
  await save(page, 'one two')
  await expect(editor.locator('p')).toHaveText('one two')
  await expect(editor.locator('strong')).toHaveCount(0)
})
test('Backspace before bold at a paragraph start keeps both paragraphs', async ({ page }) => {
  const editor = await open(page, 'Word\n\n*bold*')
  await editor.locator('strong').click(); await page.keyboard.press('Home')
  await page.keyboard.press('Backspace')
  // Joining would write `Word*bold*`, which Typst reads as text and an unclosed `*`.
  await expect(editor.locator('p')).toHaveText(['Word', 'bold'])
  expect(await current(page)).toBe('Word\n\n*bold*')
  await expect(page.getByRole('status').filter({ hasText: 'This change needs Typst source' })).toHaveText('This change needs Typst source. Open Typst to edit it.')
  await save(page, 'Word\n\n*bold*')
  await expect(editor.locator('p')).toHaveText(['Word', 'bold'])
  await expect(editor.locator('strong')).toHaveText('bold')
})
test('Backspace on the space after bold text keeps the space', async ({ page }) => {
  const editor = await open(page, '*b* c')
  await editor.locator('p').click(); await page.keyboard.press('End'); await page.keyboard.press('ArrowLeft')
  await page.keyboard.press('Backspace')
  // Deleting it would write `*b*c`, which Typst reads as text with stray markers.
  await expect(editor.locator('p')).toHaveText('b c')
  expect(await current(page)).toBe('*b* c')
  await expect(page.getByRole('status').filter({ hasText: 'This change needs Typst source' })).toHaveText('This change needs Typst source. Open Typst to edit it.')
  await save(page, '*b* c')
  await expect(editor.locator('strong')).toHaveText('b')
})
