// Guards for requests that do not go through request():
// - Every request has to name the user it was made for, so only the files in
//   SENDS reach the network themselves; everything else calls apiFetch() or
//   request().
// - apiFetch() leaves the answer to its caller, past the contract validation
//   in request(), so each file that calls it is listed in UNVALIDATED.
import { describe, it, expect } from 'vitest'
import { readdir, readFile } from 'node:fs/promises'
import { join, relative, dirname } from 'path'
import { fileURLToPath } from 'url'

const SRC = join(dirname(fileURLToPath(import.meta.url)), '..')

// Both lists: path relative to src/ (forward slashes) -> why.
const SENDS: Record<string, string> = {
  'api/http-request.ts': 'hosts apiFetch(), which names the user',
  'composables/useAuth.ts': 'asks /auth/me who is signed in now, so it must name nobody, and a 401 must not open the sign-in page that asks it too',
  'api/media-upload.ts': 'an XMLHttpRequest reports upload progress; it sets the header from expectedUserHeaders()',
  'composables/useBaitaiQueue.ts': 'an EventSource cannot send headers; it only reads the queue',
}
const SEND = /\bfetch\s*\(|\bnew (?:XMLHttpRequest|EventSource)\b|\bsendBeacon\s*\(/

const UNVALIDATED: Record<string, string> = {
  'api/http-request.ts': 'requestResponse() reads the error body; request() validates the answer',
  'api/client.ts': 'FormData uploads, blob downloads, and endpoints that read the error body directly; any JSON answer goes through validateResponse',
  'api/media.ts': 'the FormData upload and the zip download; any JSON answer goes through validateResponse',
  'composables/useAuth.ts': 'the sign-out answer has no body',
  'editor/lspClient.ts': 'provisions a short-lived ticket for the LSP socket; a failure leaves LSP support off instead of sending the open editor to /login',
  'composables/usePreviewFrame.ts': 'preview requests validate JSON and report failures in place instead of leaving the editor on a 401',
  'components/ui/FixturePreview.vue': 'best-effort load of the home-spaces partial for the preview fixture; any failure falls back to static markup',
}
const UNVALIDATED_CALL = /\bapiFetch\s*\(/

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

describe.each([
  { name: 'a request sent without apiFetch()', calls: SEND, allowed: SENDS },
  { name: 'an answer read past request()', calls: UNVALIDATED_CALL, allowed: UNVALIDATED },
])('$name', ({ calls, allowed }) => {
  it('is listed with a reason', async () => {
    const files = await walk(SRC)
    const texts = await readAll(files)
    const found = files.map(file => relative(SRC, file).replaceAll('\\', '/')).filter((_, i) => calls.test(texts[i]!))
    expect(found.filter(rel => !(rel in allowed)), 'new call sites: route them through request(), or list them with a reason').toEqual([])
  })

  it('has no stale entries in its list', async () => {
    const rels = Object.keys(allowed)
    const texts = await Promise.all(rels.map(rel => readFile(join(SRC, rel), 'utf8').catch(() => null)))
    expect(rels.filter((_, i) => texts[i] === null || !calls.test(texts[i]!)), 'listed files without such a call: remove them').toEqual([])
  })
})
