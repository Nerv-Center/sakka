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

test('Backspace joins two paragraphs', async ({ page }) => {
  const editor = await open(page, 'First\n\nSecond')
  await editor.locator('p').last().click(); await page.keyboard.press('Home'); await page.keyboard.press('Backspace')
  await expect.poll(() => current(page)).toBe('FirstSecond')
  await save(page, 'FirstSecond')
  await expect(editor.locator('p')).toHaveCount(1)
  await expect(editor.locator('p')).toHaveText('FirstSecond')
})
test('typing over a selection across three paragraphs', async ({ page }) => {
  const editor = await open(page, 'One\n\nTwo\n\nThree')
  await editor.locator('p').first().click(); await page.keyboard.press('Home'); await page.keyboard.press('ArrowRight')
  // "ne", the break, "Two", the break, "Th".
  await shiftRight(page, 9); await page.keyboard.type('X')
  await expect.poll(() => current(page)).toBe('OXree')
  await save(page, 'OXree')
  await expect(editor.locator('p')).toHaveCount(1)
  await expect(editor.locator('p')).toHaveText('OXree')
})
test('Delete over a heading and a list item', async ({ page }) => {
  const editor = await open(page, '= Head\n\n- item\n\nend')
  await editor.locator('h1').click(); await page.keyboard.press('Home')
  await page.keyboard.press('ArrowRight'); await page.keyboard.press('ArrowRight')
  // "ad", the break, "it".
  await shiftRight(page, 5); await page.keyboard.press('Delete')
  await expect.poll(() => current(page)).toBe('= Heem\n\nend')
  await save(page, '= Heem\n\nend')
  await expect(editor.locator('h1')).toHaveText('Heem')
  await expect(editor.locator('li')).toHaveCount(0)
  await expect(editor.locator('p')).toHaveText('end')
})
test('Backspace selects a Typst block before removing it', async ({ page }) => {
  const editor = await open(page, 'a\n\n#custom[x]\n\nb')
  await editor.locator('p').last().click(); await page.keyboard.press('Home'); await page.keyboard.press('Backspace')
  await expect(editor.locator('[data-source-opaque].ProseMirror-selectednode')).toHaveCount(1)
  expect(await current(page)).toBe('a\n\n#custom[x]\n\nb')
  await page.keyboard.press('Backspace')
  await expect.poll(() => current(page)).toBe('a\n\nb')
  await save(page, 'a\n\nb')
  await expect(editor.locator('[data-source-opaque]')).toHaveCount(0)
  await expect(editor.locator('p')).toHaveText(['a', 'b'])
})
test('a hidden comment blocks the join', async ({ page }) => {
  const editor = await open(page, 'First // note\n\nSecond')
  await editor.locator('p').last().click(); await page.keyboard.press('Home'); await page.keyboard.press('Backspace')
  await expect(page.getByText('This change needs Typst source. Open Typst to edit it.')).toBeVisible()
  expect(await current(page)).toBe('First // note\n\nSecond')
  // A typed mark gives the save something to send, so the saved body shows the join did not happen.
  await page.keyboard.press('End'); await page.keyboard.insertText('!')
  await expect.poll(() => current(page)).toBe('First // note\n\nSecond!')
  await save(page, 'First // note\n\nSecond!')
  await expect(editor.locator('p')).toHaveCount(2)
  await expect(editor.locator('p').last()).toHaveText('Second!')
})
test('typing slowly at the end of a paragraph keeps plain spaces in the source', async ({ page }) => {
  const editor = await open(page, 'The boats leave early.\n\nNext.')
  await editor.locator('p').first().click(); await page.keyboard.press('End')
  // A person's pace: the parse of each key arrives before the next one.
  await page.keyboard.type(' Tides vary.', { delay: 400 })
  await expect.poll(() => current(page)).toBe('The boats leave early. Tides vary.\n\nNext.')
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Typst source', exact: true })).toContainText('The boats leave early. Tides vary.')
  await save(page, 'The boats leave early. Tides vary.\n\nNext.')
})
test('the paragraph style control follows the block holding the caret', async ({ page }) => {
  const editor = await open(page, 'First\n\nSecond')
  const style = page.getByRole('combobox', { name: 'Paragraph style' })
  await editor.locator('p').first().click()
  await expect(style).toHaveValue('paragraph')
  await style.selectOption('h2')
  await expect.poll(() => current(page)).toBe('== First\n\nSecond')
  await expect(style).toHaveValue('h2')
  await editor.locator('p').last().click()
  await expect(style).toHaveValue('paragraph')
  await page.keyboard.press('ArrowUp')
  await expect(style).toHaveValue('h2')
  await page.keyboard.press('End'); await page.keyboard.press('Enter'); await page.keyboard.type('Third')
  await expect.poll(() => current(page)).toBe('== First\n\nThird\n\nSecond')
  await expect(style).toHaveValue('paragraph')
})
