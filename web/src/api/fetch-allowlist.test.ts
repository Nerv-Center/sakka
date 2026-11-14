// Guard: every direct fetch() bypasses the contract-validation layer in
// request(), so each bypass must be a conscious, documented decision. A new
// fetch() call site fails here until it either routes through request() or
// is allowlisted below with its reason.
import { describe, it, expect } from 'vitest'
import { readdirSync, readFileSync } from 'fs'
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

function walk(dir: string): string[] {
  return readdirSync(dir, { withFileTypes: true, recursive: true })
    .filter(d => d.isFile() && /\.(ts|vue)$/.test(d.name) && !/\.(test|spec)\.ts$/.test(d.name))
    .map(d => join(d.parentPath, d.name))
}

describe('direct fetch() allowlist', () => {
  it('every fetch() call site is allowlisted with a reason', () => {
    const offenders: string[] = []
    for (const file of walk(SRC)) {
      const rel = relative(SRC, file).replaceAll('\\', '/')
      if (!/\bfetch\s*\(/.test(readFileSync(file, 'utf8'))) continue
      if (!(rel in ALLOWED)) offenders.push(rel)
    }
    expect(offenders, 'new direct fetch() call sites — route through request() or allowlist with a reason').toEqual([])
  })

  it('the allowlist has no stale entries', () => {
    const stale = Object.keys(ALLOWED).filter(rel => {
      try { return !/\bfetch\s*\(/.test(readFileSync(join(SRC, rel), 'utf8')) } catch { return true }
    })
    expect(stale, 'allowlisted files no longer call fetch() — remove them').toEqual([])
  })
})
