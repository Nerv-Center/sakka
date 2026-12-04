// Guard: every direct fetch() bypasses the contract-validation layer in
// request(), so each bypass must be a conscious, documented decision. A new
// fetch() call site fails here until it either routes through request() or
// is allowlisted below with its reason.
import { describe, it, expect } from 'vitest'
import { readdir, readFile } from 'node:fs/promises'
import { join, relative, dirname } from 'path'
import { fileURLToPath } from 'url'

const SRC = join(dirname(fileURLToPath(import.meta.url)), '..')

// path relative to src/ (forward slashes) -> why raw fetch is legitimate
const ALLOWED: Record<string, string> = {
  'api/http-request.ts': 'hosts the canonical request() cookie-auth and response-validation boundary',
  'api/hero-preview.ts': 'validates the HTML-fragment JSON response while preserving preview-local HTTP failure handling without redirecting the editor',
  'api/client.ts': 'its raw sites (FormData uploads, blob/text downloads, and endpoints that read the error body directly) all validate any JSON response via validateResponse',
  'api/media.ts': 'its raw sites (the FormData upload and the zip blob download) validate any JSON response via validateResponse',
  'composables/useAuth.ts': 'avoids the request()<->router circular dependency; request() redirects to /login on 401, which the login flow itself must not do',
  'editor/lspClient.ts': 'provisions a short-lived WS auth ticket for the LSP socket; the empty catch swallows any failure so LSP support silently stays off instead of request()\'s 401 handler redirecting the open editor away to /login',
  'composables/usePreviewFrame.ts': 'bounded preview requests validate JSON and report failures in place without redirecting the editor on 401',
  'components/ui/FixturePreview.vue': 'best-effort load of the server-rendered home-spaces partial for the theme preview fixture; any failure must silently leave the cache empty so the fixture falls back to static markup, not throw or redirect the admin out of the theme editor via request()\'s 401 handling',
}

async function walk(dir: string): Promise<string[]> {
  const entries = await readdir(dir, { withFileTypes: true, recursive: true })
  return entries
    .filter(d => d.isFile() && /\.(ts|vue)$/.test(d.name) && !/\.(test|spec)\.ts$/.test(d.name))
    .map(d => join(d.parentPath, d.name))
}

// Reads overlap in slices: each synchronous read over a mounted drive waits
// on its own round trip, so one file at a time makes the walk slow.
const READ_BATCH_SIZE = 64

async function readAll(files: string[]): Promise<string[]> {
  const texts: string[] = []
  for (let i = 0; i < files.length; i += READ_BATCH_SIZE) {
    texts.push(...await Promise.all(files.slice(i, i + READ_BATCH_SIZE).map(f => readFile(f, 'utf8'))))
  }
  return texts
}

describe('direct fetch() allowlist', () => {
  it('every fetch() call site is allowlisted with a reason', async () => {
    const offenders: string[] = []
    const files = await walk(SRC)
    const texts = await readAll(files)
    files.forEach((file, i) => {
      const rel = relative(SRC, file).replaceAll('\\', '/')
      if (!/\bfetch\s*\(/.test(texts[i]!)) return
      if (!(rel in ALLOWED)) offenders.push(rel)
    })
    expect(offenders, 'new direct fetch() call sites — route through request() or allowlist with a reason').toEqual([])
  })

  it('the allowlist has no stale entries', async () => {
    const rels = Object.keys(ALLOWED)
    const texts = await Promise.all(rels.map(rel => readFile(join(SRC, rel), 'utf8').catch(() => null)))
    const stale = rels.filter((_, i) => texts[i] === null || !/\bfetch\s*\(/.test(texts[i]!))
    expect(stale, 'allowlisted files no longer call fetch() — remove them').toEqual([])
  })
})
