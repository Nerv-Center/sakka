import { test, expect, type Page } from '@playwright/test'
import { createDocumentStore, routeEditorApi, startFixtureServer, type DocumentStore } from './support/visual-writing'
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
const selectedText = (page: Page) => page.evaluate(() => (document.getSelection()?.toString() ?? '').replace(/\s+/g, ' '))
async function open(page: Page, body: string) {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=${encodeURIComponent(body)}`)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await expect(editor).toBeEditable({ timeout: 15_000 })
  return editor
}

test('a selection extended right after focus is kept when the page reports it late', async ({ page }) => {
  const editor = await open(page, 'ab _cd_ ef')
  await editor.locator('p').click(); await page.keyboard.press('Home')
  await expect.poll(() => page.evaluate(() => document.getSelection()?.focusOffset)).toBe(0)
  // Focus the editor again and extend the selection by two characters the way Shift+ArrowRight does,
  // while the page has not yet delivered the selectionchange events, as happens on a busy page.
  await page.evaluate(async () => {
    const dom = document.querySelector<HTMLElement>('[aria-label="Document body"]')!
    dom.blur()
    let hold = true
    const holdBack = (event: Event) => { if (hold) event.stopImmediatePropagation() }
    window.addEventListener('selectionchange', holdBack, true)
    dom.focus()
    document.getSelection()!.modify('extend', 'forward', 'character')
    document.getSelection()!.modify('extend', 'forward', 'character')
    await new Promise(resolve => setTimeout(resolve, 100))
    hold = false
    window.removeEventListener('selectionchange', holdBack, true)
    document.dispatchEvent(new Event('selectionchange'))
  })
  expect(await selectedText(page)).toBe('ab')
  await page.keyboard.press('Control+B')
  await expect.poll(() => current(page)).toBe('*ab* _cd_ ef')
})

test('Shift+ArrowRight right after a click selects every character on a slow page', async ({ page }) => {
  const editor = await open(page, 'ab _cd_ ef')
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 4 })
  const results: string[] = []
  for (let attempt = 0; attempt < 8; attempt++) {
    await page.evaluate(() => document.querySelector<HTMLElement>('[aria-label="Document body"]')!.blur())
    await editor.locator('p').click(); await page.keyboard.press('Home')
    for (let index = 0; index < 5; index++) await page.keyboard.press('Shift+ArrowRight')
    await page.waitForTimeout(150)
    results.push(await selectedText(page))
  }
  await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 })
  expect(results).toEqual(Array(8).fill('ab cd'))
})
