import { test, expect } from '@playwright/test'
import { createServer, type Server } from 'node:http'
import { readFile, writeFile } from 'node:fs/promises'
import { resolve, relative, extname } from 'node:path'
import type { AddressInfo } from 'node:net'

test.use({ channel: 'chromium', launchOptions: { args: ['--enable-blink-features=ForceEagerMeasureMemory'] } })

let server: Server
let baseURL: string
const output = process.env.SAKKA_EDITOR_SYNTAX_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_EDITOR_SYNTAX_FIXTURE to run this proof.')

test.beforeAll(async () => {
  server = createServer(async (req, res) => {
    try {
      const path = resolve(output, '.' + new URL(req.url ?? '/', 'http://localhost').pathname)
      if (relative(output, path).startsWith('..')) { res.writeHead(403).end(); return }
      const data = await readFile(path)
      res.writeHead(200, { 'Content-Type': ({ '.js': 'text/javascript', '.wasm': 'application/wasm', '.html': 'text/html' } as Record<string, string>)[extname(path)] ?? 'application/octet-stream',
        'Cross-Origin-Opener-Policy': 'same-origin', 'Cross-Origin-Embedder-Policy': 'require-corp' })
      res.end(data)
    } catch { res.writeHead(404).end() }
  })
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve))
  baseURL = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
})
test.afterAll(async () => { await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve())) })
test.beforeEach(async ({ page }) => {
  await page.goto(`${baseURL}/editor-syntax.html`)
  await page.evaluate(() => (window as any).syntaxProof.ready)
})

test('real worker preserves rapid source and cursor through delayed old replies', async ({ page }) => {
  const errors: string[] = []
  page.on('pageerror', error => errors.push(error.message))
  await page.evaluate(() => (window as any).syntaxProof.delay(true))
  await page.getByRole('textbox', { name: 'Source' }).focus()
  await page.keyboard.insertText('a')
  await page.keyboard.insertText('😀')
  await page.keyboard.insertText('#')
  await page.keyboard.insertText('b')
  const immediate = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(immediate.body).toBe('a😀#b')
  expect(immediate.cursor).toBe(5)
  expect(immediate.revision).toBe(4)
  await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).latest.revision).toBe(4)
  await page.waitForTimeout(800)
  const settled = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(settled.body).toBe('a😀#b')
  expect(settled.cursor).toBe(5)
  expect(settled.latest.byteLength).toBe(7)
  expect(settled.failures).toEqual([])
  expect(errors).toEqual([])
})

test('visual typing advances immediately through delayed real parser replies', async ({ page }) => {
  await page.evaluate(() => (window as any).syntaxProof.open('Hello'))
  await page.evaluate(() => (window as any).syntaxProof.delay(true))
  const result = await page.evaluate(() => (window as any).syntaxProof.visualBurst(['#', '😀', '!']))
  expect(result.cancelled).toMatchObject({ kind: 'rejected', code: 'stale_revision' })
  expect(result.after).toEqual(result.before)
  const immediate = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(immediate.body).toBe('Hello\\#😀!')
  expect(immediate.revision).toBe(3)
  expect(immediate.latest.revision).toBe(0)
  expect(immediate.visual.revision).toBe(3)
  expect(immediate.visualCursor).toBe(9)
  expect(immediate.selection).toMatchObject({ anchor: 12, head: 12 })
  await expect(page.getByLabel('Visual projection')).toHaveText('Hello#😀!')
  await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).latest.revision).toBe(3)
  await page.waitForTimeout(800)
  const after = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(after.body).toBe(immediate.body)
  expect(after.visual.revision).toBe(3)
  expect(after.visualCursor).toBe(9)
  expect(after.failures).toEqual([])
})

test('raw Unicode and mixed separators survive the real worker; large source falls back', async ({ page }) => {
  const source = '= Title\r\nHello 😀 e\u0301\r\n#let unknown(x) = [#x]\n'
  await page.evaluate(text => (window as any).syntaxProof.open(text), source)
  await page.evaluate(() => (window as any).syntaxProof.verifyRaw())
  expect((await page.evaluate(() => (window as any).syntaxProof.snapshot())).body).toBe(source)
  const large = await page.evaluate(() => (window as any).syntaxProof.open('x'.repeat(4 * 1024 * 1024)))
  expect(large.mode).toBe('source')
  expect(large.byteLength).toBe(4 * 1024 * 1024)
})

// Tagged @timing: scripts/_editor_browser.py runs these budgets after the other tests, with one worker.
test('parser proof measures desktop budgets on representative source', { tag: '@timing' }, async ({ page }, testInfo) => {
  const result = await page.evaluate(() => (window as any).syntaxProof.benchmark(100 * 1024, 30))
  const p95 = (values: number[]) => [...values].sort((a, b) => a - b)[Math.ceil(values.length * .95) - 1]!
  const environment = await page.evaluate(() => ({ userAgent: navigator.userAgent, cores: navigator.hardwareConcurrency }))
  const evidence = { ...environment, ...result, initialP95: p95(result.initial), incrementalP95: p95(result.incremental) }
  await testInfo.attach('parser-performance', { body: JSON.stringify(evidence, null, 2), contentType: 'application/json' })
  const workerInitial = result.metrics.filter((_: unknown, index: number) => index % 2 === 0).map((item: { elapsedMs: number }) => item.elapsedMs)
  const workerIncremental = result.metrics.filter((_: unknown, index: number) => index % 2 === 1).map((item: { elapsedMs: number }) => item.elapsedMs)
  Object.assign(evidence, { workerInitialP95: p95(workerInitial), workerIncrementalP95: p95(workerIncremental) })
  await writeFile(testInfo.outputPath('parser-performance.json'), JSON.stringify(evidence, null, 2))
  console.log(JSON.stringify({ initialP95: evidence.initialP95, incrementalP95: evidence.incrementalP95,
    workerInitialP95: p95(workerInitial), workerIncrementalP95: p95(workerIncremental), bytes: result.actualBytes }))
  expect(evidence.initialP95).toBeLessThanOrEqual(250)
  expect(evidence.incrementalP95).toBeLessThanOrEqual(30)
})

for (const [label, seed] of [
  ['literal', 'a '],
  ['paragraphs', 'Hello words and retained text.\n\n'],
]) {
  test(`parser memory after one MiB of ${label} stays within budget`, async ({ page }, testInfo) => {
    await page.evaluate(value => (window as any).syntaxProof.open(value.repeat(Math.floor(1024 * 1024 / value.length))), seed)
    const snapshot = await page.evaluate(() => (window as any).syntaxProof.snapshot())
    expect(snapshot.latest.mode).toBe('visual')
    const wasmBytes = snapshot.metrics.at(-1).wasmBytes
    console.log(JSON.stringify({ label, wasmBytes, phase: 'before-browser-memory-api' }))
    await writeFile(testInfo.outputPath('wasm-memory.json'), JSON.stringify({ label, wasmBytes }))
    expect(wasmBytes).toBeLessThanOrEqual(64 * 1024 * 1024)
    const memory = await page.evaluate(async () => {
      const perf = performance as Performance & { measureUserAgentSpecificMemory?: () => Promise<{ bytes: number; breakdown: unknown[] }> }
      return perf.measureUserAgentSpecificMemory ? await perf.measureUserAgentSpecificMemory() : null
    })
    await writeFile(testInfo.outputPath('parser-memory.json'), JSON.stringify({ label, wasmBytes, browserReportedEstimate: memory }, null, 2))
    console.log(JSON.stringify({ label, wasmBytes, browserReportedEstimate: memory }))
    expect(memory).not.toBeNull()
    const total = wasmBytes + memory!.bytes
    // Add committed linear memory, which Chromium's JS estimate omits.
    expect(total).toBeLessThanOrEqual(64 * 1024 * 1024)
  })
}

test('programmable source stays bounded whether projected or retired', async ({ page }, testInfo) => {
  const seed = '#let f(x) = [#x]\n#f(42)\n\n'
  const body = seed.repeat(Math.floor(1024 * 1024 / seed.length))
  await page.evaluate(text => (window as any).syntaxProof.beginMemory(text), body)
  await expect.poll(async () => {
    const value = await page.evaluate(() => (window as any).syntaxProof.snapshot())
    return value.heldFatal > 0 || value.budgetOutcomes.length > 0
  }).toBe(true)
  // A trapped worker is held alive until its memory has been measured.
  const memory = await page.evaluate(async () => (performance as any).measureUserAgentSpecificMemory())
  const before = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(before.terminated).toBe(false)
  const wasmBytes = Math.max(...before.metrics.map((metric: { wasmBytes: number }) => metric.wasmBytes))
  const workerJsEstimate = memory.breakdown.filter((item: any) => !item.attribution.length
    || item.attribution.some((owner: any) => owner.scope === 'DedicatedWorkerGlobalScope'))
    .reduce((sum: number, item: any) => sum + item.bytes, 0)
  await writeFile(testInfo.outputPath('programmable-memory.json'), JSON.stringify({ wasmBytes, workerJsEstimate, browserReportedEstimate: memory }, null, 2))
  expect(wasmBytes).toBeLessThanOrEqual(48 * 1024 * 1024)
  expect(wasmBytes + workerJsEstimate).toBeLessThanOrEqual(64 * 1024 * 1024)
  if (before.heldFatal) {
    await page.evaluate(() => (window as any).syntaxProof.releaseBudget())
    await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).sourceOnly).toBe(true)
    expect((await page.evaluate(() => (window as any).syntaxProof.snapshot())).terminated).toBe(true)
  } else expect(before.latest.mode).toBe('visual')
  expect((await page.evaluate(() => (window as any).syntaxProof.snapshot())).body).toBe(body)
})

test('capped parser retires with exact source and pending edits intact', async ({ page }, testInfo) => {
  const body = '#let data = (' + '[],'.repeat(349_500) + ')'
  await page.evaluate(text => (window as any).syntaxProof.beginBudget(text), body)
  await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).heldFatal).toBeGreaterThan(0)
  const before = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(before.terminated).toBe(false)
  const memory = await page.evaluate(async () => (performance as any).measureUserAgentSpecificMemory())
  const measured = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(measured.terminated).toBe(false)
  const wasmBytes = Math.max(...measured.metrics.map((metric: { wasmBytes: number }) => metric.wasmBytes))
  const workerJsEstimate = memory.breakdown.filter((item: any) => !item.attribution.length
    || item.attribution.some((owner: any) => owner.scope === 'DedicatedWorkerGlobalScope'))
    .reduce((sum: number, item: any) => sum + item.bytes, 0)
  await writeFile(testInfo.outputPath('capped-memory.json'), JSON.stringify({ wasmBytes, workerJsEstimate, browserReportedEstimate: memory }, null, 2))
  console.log(JSON.stringify({ wasmBytes, workerJsEstimate, combinedEstimate: wasmBytes + workerJsEstimate }))
  expect(wasmBytes).toBeLessThanOrEqual(48 * 1024 * 1024)
  expect(wasmBytes + workerJsEstimate).toBeLessThanOrEqual(64 * 1024 * 1024)
  await page.evaluate(() => (window as any).syntaxProof.releaseBudget())
  await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).budgetOutcomes.length).toBe(3)
  const fallback = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  const expected = body + '\n// retained later edit 9'
  expect(fallback.body).toBe(expected)
  expect(fallback.cursor).toBe(expected.length)
  expect(fallback.sourceOnly).toBe(true)
  expect(fallback.terminated).toBe(true)
  expect(fallback.budgetOutcomes).toEqual(['unavailable', 'unavailable', 'unavailable'])
  await page.getByRole('textbox', { name: 'Source' }).focus()
  await page.keyboard.insertText('x')
  const after = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(after.body).toBe(expected + 'x')
  expect(after.cursor).toBe(expected.length + 1)
  expect(after.sourceOnly).toBe(true)
})

test('reopening ordinary prose does not retain two syntax trees', async ({ page }) => {
  const body = 'Hello words and retained prose.\n\n'.repeat(31_000)
  for (let index = 0; index < 3; index++) {
    const projection = await page.evaluate(text => (window as any).syntaxProof.open(text, false), body)
    expect(projection.mode).toBe('visual')
  }
  const snapshot = await page.evaluate(() => (window as any).syntaxProof.snapshot())
  expect(snapshot.failures).toEqual([])
  expect(snapshot.metrics.every((metric: { wasmBytes: number }) => metric.wasmBytes <= 48 * 1024 * 1024)).toBe(true)
})

// Tagged @timing: scripts/_editor_browser.py runs these budgets after the other tests, with one worker.
for (const rate of [1, 4]) {
  test('actual source typing reaches the next frame within budget at ' + rate + 'x', { tag: '@timing' }, async ({ page }, testInfo) => {
    const cdp = await page.context().newCDPSession(page)
    await cdp.send('Emulation.setCPUThrottlingRate', { rate })
    const text = 'Hello words and source.\n\n'.repeat(4_000)
    await page.evaluate(body => (window as any).syntaxProof.open(body), text)
    await page.getByRole('textbox', { name: 'Source' }).focus()
    await page.keyboard.press('Control+End')
    await page.keyboard.type('abcdefghijklmnopqrstuvwxyz1234')
    await expect.poll(async () => (await page.evaluate(() => (window as any).syntaxProof.snapshot())).frames.length).toBeGreaterThanOrEqual(30)
    const snapshot = await page.evaluate(() => (window as any).syntaxProof.snapshot())
    const frames: number[] = snapshot.frames.slice(-30).sort((a: number, b: number) => a - b)
    const p95 = frames[Math.ceil(frames.length * .95) - 1]!
    await writeFile(testInfo.outputPath('typing-latency.json'), JSON.stringify({ rate, p95, frames }))
    console.log(JSON.stringify({ rate, typingFrameP95: p95 }))
    expect(snapshot.body).toBe(text + 'abcdefghijklmnopqrstuvwxyz1234')
    expect(p95).toBeLessThanOrEqual(rate === 1 ? 50 : 100)
  })
}

test('shipped worker proves table adapters without changing raw Typst', async ({ page }) => {
  const source = '#table(columns: 2, table.header([Name], [Value]), [Copenhagen], [0012])\r\n'
  const projection = await page.evaluate(source => (window as any).syntaxProof.open(source), source)
  const table = projection.nodes.find((node: any) => node.role === 'table')
  expect(table.table.kind).toBe('literal')
  expect(table.table.cells).toHaveLength(4)
  expect(projection.canAppendTable).toBe(true)
  expect((await page.evaluate(() => (window as any).syntaxProof.snapshot())).body).toBe(source)
})
