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
  await expect(editor).toBeEditable()
  return editor
}
async function save(page: Page, expected: string) {
  await page.keyboard.press('Control+S')
  await expect.poll(() => savedBody(store)).toBe(expected)
  await reloadStored(page, baseURL)
}
/** Put the caret `back` characters before the end of the only paragraph. */
async function caret(page: Page, back: number) {
  await page.getByRole('textbox', { name: 'Document body' }).locator('p').click()
  await page.keyboard.press('End')
  for (let index = 0; index < back; index++) await page.keyboard.press('ArrowLeft')
}
/** A paste event as the browser fires it, carrying text and, when given, HTML. */
async function paste(page: Page, text: string, html = '') {
  await page.getByRole('textbox', { name: 'Document body' }).evaluate((target, [text, html]) => {
    const data = new DataTransfer()
    data.setData('text/plain', text!)
    if (html) data.setData('text/html', html)
    target.dispatchEvent(new ClipboardEvent('paste', { clipboardData: data, bubbles: true, cancelable: true }))
  }, [text, html])
}

test('pasting lines makes paragraphs', async ({ page }) => {
  const editor = await open(page, 'AB')
  await caret(page, 1)
  await paste(page, 'x\ny')
  await expect.poll(() => current(page)).toBe('Ax\n\nyB')
  await save(page, 'Ax\n\nyB')
  await expect(editor.locator('p')).toHaveText(['Ax', 'yB'])
})
test('pasting HTML keeps headings, lists, bold, italic and links', async ({ page }) => {
  const editor = await open(page, 'Intro x')
  await caret(page, 1)
  await paste(page, 'one\nHead\nbold and it\nlink\nend',
    '<p>one</p><h2>Head</h2><ul><li><b>bold</b> and <i>it</i></li><li><a href="https://example.com/">link</a></li></ul><p>end</p>')
  const body = 'Intro one\n\n== Head\n\n- *bold* and _it_\n- #link("https://example.com/")[link]\n\nendx'
  await expect.poll(() => current(page)).toBe(body)
  await save(page, body)
  await expect(editor.locator('h2')).toHaveText('Head')
  await expect(editor.locator('li')).toHaveText(['bold and it', 'link'])
  await expect(editor.locator('strong')).toHaveText('bold')
  await expect(editor.locator('em')).toHaveText('it')
  await expect(editor.locator('a')).toHaveAttribute('href', 'https://example.com/')
  await expect(editor.locator('p').first()).toHaveText('Intro one')
  await expect(editor.locator('p').last()).toHaveText('endx')
})
test('Ctrl+Shift+V pastes plain text', async ({ page }) => {
  const editor = await open(page, 'AB')
  await caret(page, 1)
  // The browser pastes the test's empty clipboard on the shortcut; the synthetic event stands in for that paste.
  await page.evaluate(() => window.addEventListener('paste', event => { if (event.isTrusted) { event.stopImmediatePropagation(); event.preventDefault() } }, { capture: true, once: true }))
  await page.keyboard.press('Control+Shift+V')
  await paste(page, 'x\ny', '<p><b>x</b></p><h1>y</h1>')
  await expect.poll(() => current(page)).toBe('Ax\n\nyB')
  await save(page, 'Ax\n\nyB')
  await expect(editor.locator('p')).toHaveText(['Ax', 'yB'])
  await expect(editor.locator('strong')).toHaveCount(0)
  await expect(editor.locator('h1')).toHaveCount(0)
})
test('pasted Typst-looking text stays text', async ({ page }) => {
  const editor = await open(page, 'AB')
  await caret(page, 1)
  await paste(page, '#set text(red) *x* $y$\n// note\n= Title')
  const body = 'A\\#set text(red) \\*x\\* \\$y\\$\n\n\\// note\n\n\\= TitleB'
  await expect.poll(() => current(page)).toBe(body)
  await save(page, body)
  await expect(editor.locator('p')).toHaveText(['A#set text(red) *x* $y$', '// note', '= TitleB'])
  await expect(editor.locator('h1, strong')).toHaveCount(0)
})
test('a Google Docs section pasted on an empty line keeps its heading', async ({ page }) => {
  const editor = await open(page, 'Start')
  await caret(page, 0)
  await page.keyboard.press('Enter')
  await paste(page, 'Trip notes\nDay one was long, see the map\nTent\nStove',
    '<meta charset="utf-8"><b style="font-weight:normal;" id="docs-internal-guid-1a2b3c"><h2 dir="ltr"><span style="font-size:16pt;font-weight:400;">Trip notes</span></h2><p dir="ltr"><span style="font-weight:700;">Day one</span><span style="font-weight:400;"> was </span><span style="font-style:italic;font-weight:400;">long</span><span style="font-weight:400;">, see </span><a href="https://example.org/map"><span style="color:#1155cc;text-decoration:underline;">the map</span></a></p><ul><li dir="ltr"><p dir="ltr"><span>Tent</span></p></li><li dir="ltr"><p dir="ltr"><span>Stove</span></p></li></ul></b>')
  const heading = editor.getByRole('heading', { name: 'Trip notes' })
  await expect(heading).toBeVisible()
  await expect(editor.locator('strong')).toHaveText('Day one')
  await expect(editor.locator('em')).toHaveText('long')
  await expect(editor.getByRole('link', { name: 'the map' })).toHaveAttribute('href', 'https://example.org/map')
  await expect(editor.locator('li')).toHaveText(['Tent', 'Stove'])
  await save(page, 'Start\n\n== Trip notes\n\n*Day one* was _long_, see #link("https://example.org/map")[the map]\n\n- Tent\n- Stove')
  await expect(heading).toBeVisible()
})
