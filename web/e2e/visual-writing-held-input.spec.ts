import { test, expect, type Browser, type Page } from '@playwright/test'
import { createDocumentStore, paste, routeEditorApi, startFixtureServer } from './support/visual-writing'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
type Gate = { holding: boolean; revision?: number; release(): void }
type FixtureWindow = Window & { managedFixture: ManagedFixture; syntaxGate: Gate }
let server: Awaited<ReturnType<typeof startFixtureServer>>, baseURL: string
test.use({ channel: 'chromium' })
test.beforeAll(async () => { server = await startFixtureServer(output); baseURL = server.baseURL })
test.afterAll(async () => { await server.close() })

/**
 * Holds the parser worker's replies while `syntaxGate.holding` is set, as a parser that has not answered yet, and
 * delivers them in order on `release()`. `revision` is the revision of the last parse delivered.
 */
async function gateSyntaxReplies(page: Page) {
  await page.addInitScript(() => {
    const NativeWorker = window.Worker, queue: (() => void)[] = []
    const gate = { holding: false, revision: undefined as number | undefined,
      release() { gate.holding = false; for (const deliver of queue.splice(0)) deliver() } }
    ;(window as unknown as { syntaxGate: typeof gate }).syntaxGate = gate
    window.Worker = class extends NativeWorker {
      readonly wrappers = new Map<EventListenerOrEventListenerObject, EventListener>()
      addEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: boolean | AddEventListenerOptions) {
        if (type !== 'message' || !listener) { super.addEventListener(type, listener, options); return }
        const wrapper = (event: Event) => {
          const deliver = () => {
            const projection = (event as MessageEvent).data?.projection
            if (projection) gate.revision = projection.revision
            if (typeof listener === 'function') listener.call(this, event); else listener.handleEvent(event)
          }
          if (gate.holding) queue.push(deliver); else deliver()
        }
        this.wrappers.set(listener, wrapper)
        super.addEventListener(type, wrapper, options)
      }
      removeEventListener(type: string, listener: EventListenerOrEventListenerObject | null, options?: boolean | EventListenerOptions) {
        super.removeEventListener(type, (listener && this.wrappers.get(listener)) || listener, options)
      }
    }
  })
}
const source = (page: Page) => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)
/** Waits until the parse of the session's current revision has been delivered. */
async function caughtUp(page: Page) {
  await expect.poll(() => page.evaluate(() => {
    const scope = window as FixtureWindow
    return scope.syntaxGate.revision === scope.managedFixture.snapshot()?.revision
  })).toBe(true)
}
async function open(page: Page, body: string) {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=${encodeURIComponent(body)}`)
  const editor = page.getByRole('textbox', { name: 'Document body' })
  await expect(editor).toBeEditable({ timeout: 15_000 }); await caughtUp(page)
  return editor
}
type Step = (page: Page) => Promise<void>
/**
 * The body `steps` leave in a post opened on `body` with the caret placed by `place`: once with each parse
 * delivered before the next step, as for a writer slower than the parser, and once with every step sent while the
 * parser's replies are held, released after the last.
 */
async function outcomes(browser: Browser, body: string, place: Step, steps: Step[]) {
  // Each run has its own browser context and saved post: the post a run saves must not open in the next.
  const run = async (held: boolean) => {
    const context = await browser.newContext(), page = await context.newPage(), errors: string[] = []
    try {
      page.on('pageerror', error => errors.push(error.message))
      await routeEditorApi(page, createDocumentStore()); await gateSyntaxReplies(page)
      const editor = await open(page, body)
      await place(page); await caughtUp(page)
      if (held) await page.evaluate(() => { (window as FixtureWindow).syntaxGate.holding = true })
      for (const step of steps) { await step(page); if (!held) await caughtUp(page) }
      if (held) {
        await expect(editor).toBeEditable({ timeout: 15_000 })
        // The steps ran ahead of the parser: the last parse delivered is of an earlier revision.
        expect(await page.evaluate(() => {
          const scope = window as FixtureWindow
          return scope.syntaxGate.revision! < scope.managedFixture.snapshot()!.revision
        })).toBe(true)
        await page.evaluate(() => (window as FixtureWindow).syntaxGate.release())
      }
      await caughtUp(page)
      await expect(page.getByRole('status').filter({ hasText: 'This change needs Typst source' })).toHaveCount(0)
      expect(errors).toEqual([])
      return await source(page)
    } finally { await context.close() }
  }
  return { live: await run(false), held: await run(true) }
}
const typing = (text: string): Step => page => page.keyboard.type(text)
const pressing = (key: string): Step => page => page.keyboard.press(key)
const toolbar = (name: string): Step => page => page.getByRole('button', { name, exact: true }).click()
const inserting = (name: string): Step => async page => {
  await page.getByRole('button', { name: 'Insert', exact: true }).click()
  await page.getByRole('button', { name, exact: true }).click()
}
const at = (text: string, key: 'Home' | 'End'): Step => async page => {
  await page.getByRole('textbox', { name: 'Document body' }).locator('p', { hasText: text }).click()
  await page.keyboard.press(key)
}

test('text typed straight after Bulleted list arrives in the new item', async ({ browser }) => {
  const { live, held } = await outcomes(browser, 'First\n\nSecond', at('Second', 'Home'), [toolbar('Bulleted list'), typing('one')])
  expect(live).toBe('First\n\n- oneSecond')
  expect(held).toBe(live)
})
test('text typed straight after Quote arrives in the quote', async ({ browser }) => {
  const place: Step = async page => { await at('First', 'End')(page); await page.keyboard.press('Enter') }
  const { live, held } = await outcomes(browser, 'First', place, [inserting('Quote'), typing('said')])
  expect(live).toBe('First\n\n#quote[said]')
  expect(held).toBe(live)
})
test('text typed straight after Divider arrives after the divider', async ({ browser }) => {
  const place: Step = async page => { await at('First', 'End')(page); await page.keyboard.press('Enter') }
  const { live, held } = await outcomes(browser, 'First\n\nSecond', place, [inserting('Divider'), typing('next')])
  expect(live).toContain('#line(length: 100%)')
  expect(live).toContain('next')
  expect(held).toBe(live)
})
test('text typed straight after a paste arrives after the pasted text', async ({ browser }) => {
  const { live, held } = await outcomes(browser, 'First', at('First', 'End'), [page => paste(page, 'A\n\nB'), typing('x')])
  expect(live).toBe('FirstA\n\nBx')
  expect(held).toBe(live)
})
test('Ctrl+A and Delete pressed straight after Backspace delete everything', async ({ browser }) => {
  const { live, held } = await outcomes(browser, 'Hello world', at('Hello', 'End'),
    [pressing('Backspace'), pressing('Control+a'), pressing('Delete'), typing('New')])
  expect(live).toBe('New')
  expect(held).toBe(live)
})
test('arrows, Home and End between typed text move the caret as they were pressed', async ({ browser }) => {
  const { live, held } = await outcomes(browser, 'First\n\nSecond', at('Second', 'Home'),
    [toolbar('Bulleted list'), typing('ab'), pressing('ArrowLeft'), typing('X'), pressing('End'), typing('Y'), pressing('Home'), typing('Z')])
  expect(live).toBe('First\n\n- ZaXbSecondY')
  expect(held).toBe(live)
})

/**
 * A post opened on 'First\n\nSecond' with the caret at the start of Second, whose parser's replies are held from
 * then on, after Bulleted list: what is typed next waits for the parse of the new list.
 */
async function openHeld(page: Page) {
  await routeEditorApi(page, createDocumentStore()); await gateSyntaxReplies(page)
  await open(page, 'First\n\nSecond'); await at('Second', 'Home')(page); await caughtUp(page)
  await page.evaluate(() => { (window as FixtureWindow).syntaxGate.holding = true })
  await toolbar('Bulleted list')(page)
}
test('the footer shows Applying edits while typed text waits for a parse, amber from 3 s', async ({ browser }) => {
  const context = await browser.newContext(), page = await context.newPage()
  try {
    await openHeld(page); await page.keyboard.type('one')
    const status = page.locator('footer.editor-status').getByRole('status'), spinner = status.locator('.spinner')
    await expect(status).toHaveText('Applying edits')
    await expect(spinner).not.toHaveClass(/slow/)
    await expect(spinner).toHaveClass(/slow/)
    expect(await spinner.evaluate(element => getComputedStyle(element).borderTopColor)).toBe('rgb(154, 111, 30)')
    await page.evaluate(() => (window as FixtureWindow).syntaxGate.release())
    await expect(status).toHaveCount(0)
    await caughtUp(page)
    expect(await source(page)).toBe('First\n\n- oneSecond')
  } finally { await context.close() }
})
test('text dropped when the parser gives up can be read and copied from Show text', async ({ browser }) => {
  test.slow() // the parser gives up on a request after 10 s
  const context = await browser.newContext({ permissions: ['clipboard-read', 'clipboard-write'] }), page = await context.newPage()
  try {
    await openHeld(page)
    await page.keyboard.type('one'); await page.keyboard.press('Enter'); await page.keyboard.type('two')
    const alert = page.getByRole('alert').filter({ hasText: 'Last edits not applied.' })
    await expect(alert).toBeVisible({ timeout: 15_000 })
    await expect(page.locator('footer.editor-status').getByRole('status')).toHaveCount(0)
    await alert.getByRole('button', { name: 'Show text' }).click()
    const dialog = page.getByRole('dialog', { name: 'Edits not applied' })
    await expect(dialog.getByRole('textbox', { name: 'Text not applied' })).toHaveValue('one two')
    await expect(dialog).toContainText('Also not applied: 1 other edit, such as Enter or a toolbar command.')
    await dialog.getByRole('button', { name: 'Copy text' }).click()
    await expect(dialog.getByRole('button', { name: 'Copied' })).toBeVisible()
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe('one two')
    await dialog.getByRole('button', { name: 'Close', exact: true }).click()
    await expect(dialog).toHaveCount(0)
    await alert.getByRole('button', { name: 'Dismiss' }).click()
    await expect(alert).toHaveCount(0)
    expect(await source(page)).toBe('First\n\n- Second')
  } finally { await context.close() }
})
