import { test, expect, type Page } from '@playwright/test'
import { createHash } from 'node:crypto'
import { createServer, type Server } from 'node:http'
import { readFile, writeFile } from 'node:fs/promises'
import { extname, relative, resolve } from 'node:path'
import type { AddressInfo } from 'node:net'
import type { ManagedFixture } from './fixtures/visual-writing-editor'
import type { DocumentDraft } from '../src/editor/visual/document-types'
const output = process.env.SAKKA_MANAGED_EDITOR_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_MANAGED_EDITOR_FIXTURE to run this proof.')
type FixtureWindow = Window & { managedFixture: ManagedFixture }
let server: Server, baseURL: string
test.use({ channel: 'chromium' })
test.beforeAll(async () => {
  server = createServer(async (request, response) => {
    try {
      const path = resolve(output, '.' + new URL(request.url ?? '/', 'http://localhost').pathname)
      if (relative(output, path).startsWith('..')) { response.writeHead(403).end(); return }
      const bytes = await readFile(path)
      response.writeHead(200, { 'Content-Type': ({ '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' } as Record<string, string>)[extname(path)] ?? 'application/octet-stream', 'Cache-Control': 'no-store' }); response.end(bytes)
    } catch { response.writeHead(404).end() }
  })
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve)); baseURL = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
})
test.afterAll(async () => { await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve())) })
test.beforeEach(async ({ page }) => {
  await page.route('**/api/**', async route => {
    const url = new URL(route.request().url()), payload = route.request().postDataJSON()
    if (url.pathname.endsWith('/preview-context')) { await route.fulfill({ json: { dependencyFingerprint: 'actual-fixture-context' } }); return }
    if (url.pathname.endsWith('/preview')) { await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: '<!doctype html><p>Compiled article</p>', diagnostics: [] } }); return }
    if (url.pathname.endsWith('/post-documents') && route.request().method() === 'POST') {
      await route.fulfill({ json: { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: payload.category, slug: payload.slug }, draftRevision: '1', publishedRevision: null, document: payload.document, schedule: null, status: { state: 'draft', scheduledFor: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false } }); return
    }
    if (/\/post-documents\/[^/]+$/.test(url.pathname) && route.request().method() === 'PUT') {
      await route.fulfill({ json: { postId: '22222222-2222-4222-8222-222222222222', location: { space: 'blog', category: 'journal', slug: 'a-story' }, draftRevision: '2', publishedRevision: null, document: payload.document, schedule: null, status: { state: 'draft', scheduledFor: null, draftDiffers: false, liveChanged: false, live: null, draftSavedAt: 0 }, liveVersion: null, addressFollowsTitle: false } }); return
    }
    if (url.pathname.includes('/preferences')) { await route.fulfill({ json: { preferences: {} } }); return }
    await route.fulfill({ json: [] })
  })
})
test('real managed shell edits in both modes, shares undo and keeps source syntax and toolbar visible', async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable(); await body.click(); await page.keyboard.press('Control+Home'); await page.keyboard.insertText('A ')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toMatch(/^A Hello world/)
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  const source = page.getByRole('textbox', { name: 'Typst source', exact: true })
  await expect(source).toBeVisible(); await source.click(); await page.keyboard.press('Control+Home'); await page.keyboard.press('Shift+ArrowRight')
  await page.getByRole('button', { name: 'Bold', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toMatch(/^\*A\* Hello/)
  await expect(page.getByRole('toolbar', { name: 'Text formatting' })).toBeVisible()
  expect(await source.locator('span[class]').count()).toBeGreaterThan(0)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toMatch(/^A Hello/)
  await page.getByRole('button', { name: 'Show writing', exact: true }).click(); await expect(body).toBeEditable()
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toMatch(/^Hello world\r\n/)
  await page.screenshot({ path: resolve(output, 'managed-desktop-light.png') })
  expect(errors).toEqual([])
})
test('new articles remain local through typing and reload, then create once on Save', async ({ page }) => {
  const creates: DocumentDraft[] = []
  page.on('request', request => { if (request.method() === 'POST' && new URL(request.url()).pathname.endsWith('/post-documents')) creates.push(request.postDataJSON().document) })
  await page.goto(`${baseURL}/visual-writing-editor.html`)
  await page.getByRole('textbox', { name: 'Article title', exact: true }).fill('My recovered article')
  const body = page.getByRole('textbox', { name: 'Document body' }); await expect(body).toBeEditable(); await body.fill('A local paragraph')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toBe('A local paragraph')
  await expect(page.getByRole('status').filter({ hasText: 'Saved on this device' })).toBeVisible()
  expect(creates).toEqual([])
  await page.reload(); await expect(page.getByRole('textbox', { name: 'Article title', exact: true })).toHaveValue('My recovered article')
  await page.getByRole('button', { name: 'Save draft', exact: true }).click()
  await expect.poll(() => creates.length).toBe(1)
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.saved()?.postId)).toBeTruthy()
  expect(creates[0]?.body).toBe('A local paragraph')
})
test('table dialog inserts a literal table and remains contained at phone width in both themes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto(`${baseURL}/visual-writing-editor.html`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('button', { name: 'Insert', exact: true }).click(); await page.getByRole('button', { name: 'Table', exact: true }).click()
  await page.getByRole('button', { name: 'Insert table', exact: true }).click()
  await expect(page.getByRole('table', { name: 'Editable table data' })).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Bold', exact: true })).toBeVisible()
  await page.screenshot({ path: resolve(output, 'managed-phone-light.png') })
  await page.emulateMedia({ colorScheme: 'dark', reducedMotion: 'reduce' })
  await page.screenshot({ path: resolve(output, 'managed-phone-dark.png') })
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true)
})
test('100 KiB visual typing stays immediate on desktop and at four times CPU throttling', async ({ page, browserName }) => {
  test.setTimeout(120_000)
  const cdp = await page.context().newCDPSession(page)
  const results: { rate: number; bytes: number; samples: number[]; p95: number; sourceImmediate: boolean; browser: string }[] = []
  for (const rate of [1, 4]) {
    await page.goto(`${baseURL}/visual-writing-editor.html?existing&large`)
    const body = page.getByRole('textbox', { name: 'Document body' }); await expect(body).toBeEditable()
    const bytes = await page.evaluate(() => new TextEncoder().encode((window as FixtureWindow).managedFixture.snapshot()!.document.body).length)
    expect(bytes).toBeGreaterThanOrEqual(100 * 1024)
    await body.click({ position: { x: 15, y: 10 } }); await page.keyboard.press('Control+Home')
    await cdp.send('Emulation.setCPUThrottlingRate', { rate })
    const samples: number[] = []; let sourceImmediate = true
    for (let index = 0; index < 35; index++) {
      await page.evaluate(() => {
        const scope = window as FixtureWindow & { inputMeasurement: Promise<{ ms: number; immediate: boolean }> }
        scope.inputMeasurement = new Promise(resolve => {
          document.querySelector('.tiptap')!.addEventListener('beforeinput', () => {
            const start = performance.now(), before = scope.managedFixture.snapshot()!.revision
            requestAnimationFrame(() => resolve({ ms: performance.now() - start, immediate: scope.managedFixture.snapshot()!.revision > before }))
          }, { once: true, capture: true })
        })
      })
      await page.keyboard.type('x')
      const sample = await page.evaluate(() => (window as FixtureWindow & { inputMeasurement: Promise<{ ms: number; immediate: boolean }> }).inputMeasurement)
      if (index >= 5) samples.push(sample.ms)
      sourceImmediate &&= sample.immediate
    }
    const p95 = [...samples].sort((a, b) => a - b)[Math.ceil(samples.length * .95) - 1]!
    results.push({ rate, bytes, samples, p95, sourceImmediate, browser: browserName })
    await cdp.send('Emulation.setCPUThrottlingRate', { rate: 1 })
    expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body.startsWith('x'.repeat(35)))).toBe(true)
  }
  await writeFile(resolve(output, 'managed-input-latency.json'), JSON.stringify({ measuredAt: new Date().toISOString(), browserVersion: page.context().browser()?.version(), results }, null, 2))
  for (const result of results) { expect(result.sourceImmediate).toBe(true); expect(result.p95).toBeLessThanOrEqual(result.rate === 1 ? 50 : 100) }
})
test('native source IME commits before immediate Save and a mode switch followed by visual typing', async ({ page }) => {
  const updates: DocumentDraft[] = []
  page.on('request', request => { if (request.method() === 'PUT' && /\/post-documents\/[^/]+$/.test(new URL(request.url()).pathname)) updates.push(request.postDataJSON().document) })
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  const source = page.getByRole('textbox', { name: 'Typst source', exact: true })
  await source.click(); await page.keyboard.press('Control+Home')
  const cdp = await page.context().newCDPSession(page)
  await cdp.send('Input.imeSetComposition', { text: '日本', selectionStart: 2, selectionEnd: 2 })
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toMatch(/^Hello/)
  await source.evaluate(element => element.addEventListener('compositionend', () => {
    const button = [...document.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Save draft')!
    button.click()
  }, { once: true }))
  await cdp.send('Input.insertText', { text: '日本' })
  await expect.poll(() => updates.length).toBe(1)
  expect(updates[0]!.body).toMatch(/^日本Hello/)
  await expect(page.getByRole('status').filter({ hasText: 'All changes saved' })).toBeVisible()
  await source.click(); await page.keyboard.press('Control+Home')
  await cdp.send('Input.imeSetComposition', { text: '中文', selectionStart: 2, selectionEnd: 2 })
  await source.evaluate(element => element.addEventListener('compositionend', () => {
    const button = [...document.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Show writing')!
    button.click()
  }, { once: true }))
  await cdp.send('Input.insertText', { text: '中文' })
  const body = page.getByRole('textbox', { name: 'Document body' }); await expect(body).toBeVisible(); await expect(body).toBeEditable()
  await body.click(); await page.keyboard.press('Control+Home'); await page.keyboard.insertText('B ')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toMatch(/^B 中文日本Hello/)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toMatch(/^中文日本Hello/)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toMatch(/^日本Hello/)
})

test('preview compile failure visibly retains the last successful whole-article output', async ({ page }) => {
  let fail = false
  await page.route('**/api/post-documents/*/preview', async route => {
    const payload = route.request().postDataJSON()
    await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: fail ? null : '<!doctype html><p>Last successful article</p>', diagnostics: fail ? [{ message: 'Unknown function', severity: 'error' }] : [] } })
  })
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(page.getByText('Preview up to date', { exact: true })).toBeVisible()
  await expect(page.frameLocator('iframe').getByText('Last successful article')).toBeVisible()
  expect(await page.locator('iframe').getAttribute('sandbox')).toBe('')
  await page.getByRole('button', { name: 'Close article preview', exact: true }).click()
  await page.getByRole('textbox', { name: 'Document body' }).press('Control+Home'); await page.keyboard.insertText('Later ')
  fail = true; await page.getByRole('button', { name: 'Preview', exact: true }).click()
  await expect(page.getByText('Preview failed. Showing the last successful preview.', { exact: true })).toBeVisible()
  await expect(page.frameLocator('iframe').getByText('Last successful article')).toBeVisible()
  await page.getByText('Preview errors', { exact: true }).click(); await expect(page.getByText('Unknown function', { exact: true })).toBeVisible()
})

test('synced table refresh failure retains CSV, explicit Retry updates it, and shared undo restores it', async ({ page }) => {
  let calls = 0
  await page.route('**/api/spaces/blog/table-sources/*/snapshot', async route => {
    calls++
    if (calls === 1) { await route.fulfill({ status: 503, json: { error: 'Data source is unavailable' } }); return }
    const payload = route.request().postDataJSON(), csvUtf8 = 'City,Visits\nAarhus,18\n'
    await route.fulfill({ json: { target: payload.target, bindingId: payload.bindingId, connectionId: '55555555-5555-4555-8555-555555555555', connectionRevision: '1', startingSnapshot: payload.startingSnapshot,
      snapshot: { id: '33333333-3333-4333-8333-333333333333', csvUtf8, sha256: createHash('sha256').update(csvUtf8).digest('hex'), fetchedAt: '2020-10-27T12:00:00Z' }, expiresAt: '2099-10-27T10:00:00Z' } })
  })
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&synced`)
  const table = page.getByRole('table', { name: 'Synced table data' })
  await expect(table).toContainText('Copenhagen'); await expect(table).toHaveAttribute('aria-readonly', 'true')
  await page.getByRole('button', { name: 'Refresh', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Retry', exact: true })).toBeVisible(); await expect(table).toContainText('Copenhagen')
  await page.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(table).toContainText('Aarhus'); expect(calls).toBe(2)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect(table).toContainText('Copenhagen')
})
test('visual table insertion uses the current paragraph caret with the real parser proof', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  const body = page.getByRole('textbox', { name: 'Document body' }); await expect(body).toBeEditable()
  const before = await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)
  await body.click(); await page.keyboard.press('Control+Home')
  for (let index = 0; index < 6; index++) await page.keyboard.press('ArrowRight')
  await page.getByRole('button', { name: 'Insert', exact: true }).click(); await page.getByRole('button', { name: 'Table', exact: true }).click()
  await page.getByRole('button', { name: 'Insert table', exact: true }).click()
  await expect(page.getByRole('table', { name: 'Editable table data' })).toBeVisible()
  const after = await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)
  expect(after.startsWith('Hello \r\n\r\n#table(')).toBe(true)
  expect(after.endsWith(before.slice(6))).toBe(true)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toBe(before)
})

test('uncertain deletion retries the captured request and leaves only after observed completion', async ({ page }) => {
  const requests: { expectedRevision: string; requestId: string }[] = []
  let complete = false
  await page.route('**/api/post-documents/*', async route => {
    if (route.request().method() !== 'DELETE') { await route.fallback(); return }
    requests.push(route.request().postDataJSON())
    if (requests.length === 1) { await route.abort('connectionreset'); return }
    await route.fulfill({ status: 202, json: { id: 'delete-operation', revision: 1, status: 'queued', details: null } })
  })
  await page.route('**/api/post-documents/*/publications/delete-operation', route => route.fulfill({ json: { id: 'delete-operation', revision: 1, status: complete ? 'succeeded' : 'building', details: null } }))
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('complementary', { name: 'Sakka navigation' }).getByRole('button', { name: 'Article settings', exact: true }).click()
  page.once('dialog', dialog => dialog.accept())
  await page.getByRole('button', { name: 'Delete article', exact: true }).click()
  await expect(page.getByRole('status').filter({ hasText: 'Deletion not confirmed' })).toBeVisible()
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.backEvents())).toBe(0)
  await page.getByRole('button', { name: 'Retry', exact: true }).click()
  await expect(page.getByRole('status').filter({ hasText: 'Deletion queued' })).toBeVisible()
  expect(requests).toHaveLength(2); expect(requests[1]).toEqual(requests[0]); expect(requests[0]!.expectedRevision).toBe('1'); expect(requests[0]!.requestId).toMatch(/^[a-f0-9-]{36}$/)
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.backEvents())).toBe(0)
  await expect(page.getByRole('status').filter({ hasText: 'Deleting article' })).toBeVisible()
  complete = true
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.backEvents())).toBe(1)
})

test('Versions starts with the newest source and scrolling loads older revisions without restoring the draft', async ({ page }) => {
  const pages: (string | null)[] = [], previewBodies: string[] = []
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  const current = await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document)
  const entries = Array.from({ length: 55 }, (_, index) => ({ revision: String(55 - index), createdAt: 1793090000 + index, createdBy: 7, sourceHash: 'hash', location: { space: 'blog', category: 'journal', slug: 'a-story' } }))
  await page.route('**/api/post-documents/*/history?*', async route => {
    const before = new URL(route.request().url()).searchParams.get('before'); pages.push(before)
    await route.fulfill({ json: entries.filter(entry => !before || BigInt(entry.revision) < BigInt(before)).slice(0, 50) })
  })
  await page.route('**/api/post-documents/*/history/**', async route => {
    const path = new URL(route.request().url()).pathname, revision = path.match(/\/history\/(\d+)/)![1]!
    await route.fulfill({ json: path.endsWith('/document') ? { ...current, body: `Historical ${revision}` } : { ...entries.find(entry => entry.revision === revision)!, rawPost: `Exact Typst source ${revision}\r\n` } })
  })
  await page.route('**/api/post-documents/*/preview', async route => {
    const payload = route.request().postDataJSON(); previewBodies.push(payload.document.body)
    await route.fulfill({ json: { localRevision: payload.localRevision, dependencyKey: payload.dependencyKey, dependencyFingerprint: 'actual-fixture-context', html: `<!doctype html><p>${payload.document.body}</p>`, diagnostics: [] } })
  })

  await page.getByRole('button', { name: 'Versions', exact: true }).click()
  await expect(page.getByLabel('Saved Typst source')).toContainText('Exact Typst source 55')
  const list = page.getByRole('navigation', { name: 'Saved versions' })
  await expect(list.getByRole('button')).toHaveCount(50)
  await list.evaluate(element => { element.scrollTop = element.scrollHeight })
  await expect(list.getByRole('button')).toHaveCount(55)
  expect(pages).toEqual([null, '6'])
  await list.getByRole('button', { name: /^Version 1 / }).click()
  await expect(page.getByLabel('Saved Typst source')).toContainText('Exact Typst source 1')
  await page.getByRole('button', { name: 'Preview', exact: true }).last().click()
  await expect(page.frameLocator('iframe[title="Saved article preview"]').getByText('Historical 1')).toBeVisible()
  expect(previewBodies.at(-1)).toBe('Historical 1')
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document)).toEqual(current)
})
test('unsupported visual insertion points report the rejection inside the open table dialog', async ({ page }) => {
  await page.goto(`${baseURL}/visual-writing-editor.html?existing`)
  const body = page.getByRole('textbox', { name: 'Document body' }); await expect(body).toBeEditable()
  const before = await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)
  await body.getByRole('heading', { name: 'A heading' }).click()
  await page.getByRole('button', { name: 'Insert', exact: true }).click(); await page.getByRole('button', { name: 'Table', exact: true }).click()
  await page.getByRole('button', { name: 'Insert table', exact: true }).click()
  await expect(page.getByRole('dialog', { name: 'Insert table' }).getByRole('alert')).toContainText('could not be inserted here')
  expect(await page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!.document.body)).toBe(before)
})

for (const example of [
  { body: '= ab', separator: '\n\n', blocks: 'h1, p' },
  { body: '- ab', separator: '\n- ', blocks: 'ul' },
  { body: '+ ab', separator: '\n+ ', blocks: 'ol' },
  { body: '7. ab', separator: '\n8. ', blocks: 'ol' },
  { body: '#quote([ab])', separator: '\n\n', blocks: 'blockquote, p' },
  { body: '*ab*', separator: '\n\n', blocks: 'p' },
  { body: '_ab_', separator: '\n\n', blocks: 'p' },
  { body: '`ab`', separator: '\n\n', blocks: 'p' },
  { body: '#link("https://example.test")[ab]', separator: '\n\n', blocks: 'p' },
]) test(`Enter continues writing after ${example.body} through a real parser reply`, async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  await observeSyntaxReplies(page)
  await page.goto(`${baseURL}/visual-writing-editor.html`)
  await expect(page.getByRole('textbox', { name: 'Document body' })).toBeEditable()
  await page.getByRole('button', { name: 'Show Typst', exact: true }).click()
  const source = page.getByRole('textbox', { name: 'Typst source', exact: true })
  await source.click(); await page.keyboard.press('Control+A'); await page.keyboard.insertText(example.body)
  const snapshot = () => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()!)
  await expect.poll(async () => (await snapshot()).document.body).toBe(example.body)
  await expect.poll(async () => page.evaluate(() => (window as FixtureWindow & { syntaxRevision?: number }).syntaxRevision === (window as FixtureWindow).managedFixture.snapshot()?.revision)).toBe(true)
  await page.getByRole('button', { name: 'Show writing', exact: true }).click()
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable(); await body.click(); await page.keyboard.press('Control+End'); await page.keyboard.press('Enter')
  const split = example.body + example.separator
  await expect.poll(async () => (await snapshot()).document.body).toBe(split)
  await expect.poll(async () => page.evaluate(() => (window as FixtureWindow & { syntaxRevision?: number }).syntaxRevision === (window as FixtureWindow).managedFixture.snapshot()?.revision)).toBe(true)
  await page.keyboard.insertText('#😀')
  await expect.poll(async () => (await snapshot()).document.body).toBe(split + '\\#😀')
  await expect.poll(async () => page.evaluate(() => (window as FixtureWindow & { syntaxRevision?: number }).syntaxRevision === (window as FixtureWindow).managedFixture.snapshot()?.revision)).toBe(true)
  await page.keyboard.insertText('Z')
  await expect.poll(async () => (await snapshot()).document.body).toBe(split + '\\#😀Z')
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(async () => (await snapshot()).document.body).toBe(split)
  await page.getByRole('button', { name: 'Undo', exact: true }).click()
  await expect.poll(async () => (await snapshot()).document.body).toBe(example.body)
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  await page.getByRole('button', { name: 'Redo', exact: true }).click()
  await expect.poll(async () => (await snapshot()).document.body).toBe(split + '\\#😀Z')
  expect(errors).toEqual([])
})

test('Enter splits nested formatting and keeps opaque Unicode source exact in the running editor', async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  const original = '*a _bc_ d*\r\n\r\n#custom[保留😀]'
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=${encodeURIComponent(original)}`)
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toBe(original)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable(); await body.click(); await page.keyboard.press('Control+Home')
  await page.keyboard.press('ArrowRight'); await page.keyboard.press('ArrowRight'); await page.keyboard.press('ArrowRight')
  await page.keyboard.press('Enter'); await page.keyboard.insertText('X')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toBe('*a _b_*\r\n\r\n*_Xc_ d*\r\n\r\n#custom[保留😀]')
  await expect(body.locator(':scope > p')).toHaveCount(2)
  await expect(body.locator('[data-source-opaque]')).toHaveCount(1)
  expect(errors).toEqual([])
})

async function observeSyntaxReplies(page: Page) {
  await page.addInitScript(() => {
    const NativeWorker = window.Worker
    window.Worker = class extends NativeWorker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options)
        this.addEventListener('message', event => {
          if (event.data.projection) (window as Window & { syntaxRevision?: number }).syntaxRevision = event.data.projection.revision
        })
      }
    }
  })
}
async function waitForSyntax(page: Page) {
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow & { syntaxRevision?: number }).syntaxRevision === (window as FixtureWindow).managedFixture.snapshot()?.revision)).toBe(true)
}

for (const example of [
  { name: 'heading before another paragraph', body: '= ab\r\n\r\nnext', selector: 'h1', expected: '= ab\r\n\r\nX\r\n\r\nnext' },
  { name: 'empty item in the middle of a list', body: '- a\n- \n- c', selector: 'ul:nth-of-type(2)', expected: '- a\n\nX\n- c' },
]) test(`Enter retains the new paragraph caret after ${example.name}`, async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  await observeSyntaxReplies(page)
  await page.goto(`${baseURL}/visual-writing-editor.html?existing&body=${encodeURIComponent(example.body)}`)
  const body = page.getByRole('textbox', { name: 'Document body' })
  await expect(body).toBeEditable(); await waitForSyntax(page)
  await body.locator(example.selector).click(); await page.keyboard.press('End'); await page.keyboard.press('Enter')
  await waitForSyntax(page)
  await page.keyboard.insertText('X')
  await expect.poll(() => page.evaluate(() => (window as FixtureWindow).managedFixture.snapshot()?.document.body)).toBe(example.expected)
  expect(errors).toEqual([])
})
