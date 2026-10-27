import { test, expect } from '@playwright/test'
import { createServer, type Server } from 'node:http'
import { readFile } from 'node:fs/promises'
import { resolve, relative, extname } from 'node:path'
import type { AddressInfo } from 'node:net'
import type { RecoveryProof } from './fixtures/editor-recovery'
type ProofWindow = Window & { recoveryProof: RecoveryProof }

test.use({ channel: 'chromium' })
let server: Server, baseURL: string
const output = process.env.SAKKA_EDITOR_SYNTAX_FIXTURE ?? ''
test.skip(!output, 'Build the recorded editor fixture and set SAKKA_EDITOR_SYNTAX_FIXTURE to run this proof.')
test.beforeAll(async () => {
  server = createServer(async (request, response) => {
    try {
      const path = resolve(output, '.' + new URL(request.url ?? '/', 'http://localhost').pathname)
      if (relative(output, path).startsWith('..')) { response.writeHead(403).end(); return }
      const bytes = await readFile(path)
      response.writeHead(200, { 'Content-Type': ({ '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css' } as Record<string, string>)[extname(path)] ?? 'application/octet-stream',
        'Access-Control-Allow-Origin': '*', 'Cache-Control': 'no-store' })
      response.end(bytes)
    } catch { response.writeHead(404).end() }
  })
  await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve))
  baseURL = `http://127.0.0.1:${(server.address() as AddressInfo).port}`
})
test.afterAll(async () => { await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve())) })
test.beforeEach(async ({ page }) => { await page.goto(`${baseURL}/editor-recovery.html`); await expect(page.locator('#ready')).toHaveText('Ready') })

test('native IndexedDB preserves a pending create through page reload and exact idempotent retry', async ({ page }) => {
  const errors: string[] = []; page.on('pageerror', error => errors.push(error.message))
  const first = await page.evaluate(() => (window as ProofWindow).recoveryProof.beginUnknown())
  expect(first.write.saved).toBe(true)
  expect(first.beforeDispatch.pendingSave).toEqual(first.calls[0])
  expect(first.calls[0]?.creation).toEqual({ category: 'blog', slug: 'proof' })
  expect(first.record.snapshot.document.body).toBe('a\r\n😀b!')
  expect(first.record.snapshot.document.metadata.title).toBe('Later')
  expect(first.record.snapshot.document.tableSources[0]?.snapshot.csvUtf8).toBe('a,b\n')
  expect(first.result).toEqual({ kind: 'failed', saved: 'unknown' })
  await page.reload(); await expect(page.locator('#ready')).toHaveText('Ready')
  expect(await page.evaluate(() => (window as ProofWindow).recoveryProof.inspect())).toEqual(first.record)
  const resumed = await page.evaluate(() => (window as ProofWindow).recoveryProof.resume())
  expect(resumed.calls).toEqual(first.calls)
  expect(resumed.blocked).toEqual({ kind: 'failed', code: 'unresolved' })
  expect(resumed.result).toMatchObject({ kind: 'saved', saved: true, ack: { dirty: true, localRevision: 0, serverRevision: '12' }, recovery: { saved: true } })
  expect(resumed.stored?.pendingSave).toBeUndefined()
  expect(resumed.stored?.snapshot).toEqual(resumed.snapshot)
  expect(resumed.stored?.snapshot.document.body).toBe('a\r\n😀b!')
  expect(resumed.stored?.snapshot.document.metadata.title).toBe('Later')
  expect(resumed.stored?.snapshot.document.frontmatter.raw).toContain('server retained')
  expect(resumed.old).toBeUndefined()
  expect(resumed.denied).toBe('scope')
  expect(errors).toEqual([])
})

test('real opaque-origin IndexedDB denial reports SecurityError and retains exact memory recovery', async ({ page }) => {
  await page.evaluate(url => {
    const frame = document.createElement('iframe'); frame.setAttribute('sandbox', 'allow-scripts'); frame.src = url; document.body.append(frame)
  }, `${baseURL}/editor-recovery.html`)
  const frame = page.frameLocator('iframe')
  await expect(frame.locator('#ready')).toHaveText('Ready')
  const child = page.frames().find(candidate => candidate !== page.mainFrame())!
  const result = await child.evaluate(() => (window as ProofWindow).recoveryProof.unavailable())
  expect(result.result).toMatchObject({ operation: 'save', saved: false, error: { name: 'SecurityError' }, fallback: { saved: true, storage: 'memory' } })
  expect(result.fallback?.snapshot.document.body).toBe('opaque\r\n😀')
  expect(result.fallback?.snapshot.document.frontmatter.raw).toContain('unknown = "keep"')
})
