/**
 * Media privacy E2E tests — verify that the serve_media gate enforces
 * is_private correctly for both authenticated and anonymous access, and
 * that the PUT /api/media/visibility/{path} toggle makes the change live.
 *
 * Auth pattern: the current worker's admin sakka_session cookie, carried by
 * apiFetch()/cookie() (from ./_helpers) against that worker's isolated server.
 * Authenticated media reads inject the cookie explicitly; anonymous fetch calls
 * deliberately omit it to verify the 404 gate.
 *
 * Media is served at /media/{path}, not /api/media/.
 * Visibility toggle: PUT /api/media/visibility/{path}  (static-segment first).
 */

import { test, expect, workerServer } from './fixtures'
import { apiBase, apiFetch, cookie } from './_helpers'
import { deflateSync } from 'zlib'

/** Bare site origin for the current worker (media is served at /media/{path},
 *  not under /api). */
function siteBase(): string {
  return workerServer().baseURL
}

// Unique suffix so parallel runs don't collide on space names or filenames.
// Two playwright workers are separate processes; Date.now() alone can collide
// when both import this module in the same millisecond, producing identical
// space slugs and a UNIQUE-constraint 500 on the second create. Mixing in the
// process id makes each worker's slugs distinct.
const SUFFIX = `${Date.now()}-${process.pid}`

// Space slugs are auto-derived from names via slug::slugify on the server.
// "Media Privacy Private NNN" → "media-privacy-private-nnn"
// "Media Privacy Public NNN"  → "media-privacy-public-nnn"
const PRIVATE_SPACE_NAME = `Media Privacy Private ${SUFFIX}`
const PRIVATE_SPACE_SLUG = `media-privacy-private-${SUFFIX}`

const PUBLIC_SPACE_NAME = `Media Privacy Public ${SUFFIX}`
const PUBLIC_SPACE_SLUG = `media-privacy-public-${SUFFIX}`

// ── Minimal valid PNG (4x4 RGB) ──────────────────────────────────────────────
//
// The server strips and re-encodes images for sanitization, so the bytes must
// decode cleanly. Reuse the same approach as media.spec.ts.

function crc32(buf: Buffer): number {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i]
    for (let j = 0; j < 8; j++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
  }
  return (c ^ 0xffffffff) >>> 0
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4); len.writeUInt32BE(data.length)
  const t = Buffer.from(type, 'ascii')
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([t, data])))
  return Buffer.concat([len, t, data, crc])
}

const IHDR = Buffer.alloc(13)
IHDR.writeUInt32BE(4, 0); IHDR.writeUInt32BE(4, 4)
IHDR[8] = 8; IHDR[9] = 2  // 8-bit RGB
const rawPixels = Buffer.alloc(4 * 13)
for (let y = 0; y < 4; y++) for (let x = 0; x < 4; x++) { rawPixels[y * 13 + 1 + x * 3] = 255 }

const PNG_BYTES: Buffer = Buffer.concat([
  Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
  pngChunk('IHDR', IHDR),
  pngChunk('IDAT', deflateSync(rawPixels)),
  pngChunk('IEND', Buffer.alloc(0)),
])

// ── Space lifecycle ───────────────────────────────────────────────────────────

async function ensureSpace(name: string, visibility: 'public' | 'private'): Promise<void> {
  const res = await apiFetch('/spaces', {
    method: 'POST',
    body: JSON.stringify({ name, space_type: 'blog', visibility }),
  })
  // 409 = already exists from a prior run — that's fine.
  if (!res.ok && res.status !== 409) {
    throw new Error(`ensureSpace(${name}) failed: ${res.status} ${await res.text()}`)
  }
}

// ── Media upload + cleanup ────────────────────────────────────────────────────

/**
 * Upload a PNG to the given space and return the stored filename
 * (always "{spaceSlug}/{sanitized-name}").
 */
async function uploadToSpace(spaceSlug: string, filename: string): Promise<string> {
  const form = new FormData()
  form.append('space', spaceSlug)
  form.append('file', new Blob([PNG_BYTES], { type: 'image/png' }), filename)

  // Raw fetch (not apiFetch): multipart must set its own boundary, so we can't
  // force a JSON Content-Type. Carry the worker admin cookie explicitly.
  const res = await fetch(`${apiBase()}/media`, {
    method: 'POST',
    headers: { Cookie: cookie() },  // no Content-Type — let fetch set multipart boundary
    body: form,
  })
  if (!res.ok) {
    throw new Error(`upload failed: ${res.status} ${await res.text()}`)
  }
  return `${spaceSlug}/${filename}`
}

async function deleteMedia(storedPath: string): Promise<void> {
  await apiFetch(`/media/${encodeURIComponent(storedPath)}`, { method: 'DELETE' }).catch(() => {})
}

/** The upload's background variants briefly hold its filename claim. */
async function setVisibility(storedPath: string, isPrivate: boolean): Promise<void> {
  const deadline = Date.now() + 10_000
  for (;;) {
    const response = await apiFetch(`/media/visibility/${storedPath}`, {
      method: 'PUT', body: JSON.stringify({ is_private: isPrivate }),
    })
    const body = await response.json() as { is_private?: boolean; error?: string }
    // Retry only the documented busy claim. Permission failures, missing files,
    // uncertain storage and all other errors fail immediately with their body.
    if (response.status === 409 && body.error === 'file has an active operation or another owner' && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      continue
    }
    expect(response.status, JSON.stringify(body)).toBe(200)
    expect(body.is_private).toBe(isPrivate)
    return
  }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

test.describe('Media privacy gate', () => {
  test.beforeAll(async () => {
    await ensureSpace(PRIVATE_SPACE_NAME, 'private')
    await ensureSpace(PUBLIC_SPACE_NAME, 'public')
  })

  // ── Scenario 1: private-space file ───────────────────────────────────────

  test('private-space file: 200 for authenticated member, 404 for anonymous', async () => {
    const filename = `privacy-test-priv-${SUFFIX}.png`
    const storedPath = await uploadToSpace(PRIVATE_SPACE_SLUG, filename)

    try {
      // Authenticated member can fetch the file.
      const authedRes = await fetch(`${siteBase()}/media/${storedPath}`, {
        headers: { Cookie: cookie() },
      })
      expect(authedRes.status).toBe(200)
      const body = await authedRes.arrayBuffer()
      expect(body.byteLength).toBeGreaterThan(0)

      // Anonymous fetch (no cookie) is blocked — 404 (no existence oracle).
      const anonRes = await fetch(`${siteBase()}/media/${storedPath}`)
      expect(anonRes.status).toBe(404)
    } finally {
      await deleteMedia(storedPath)
    }
  })

  // ── Scenario 2: public-space file ────────────────────────────────────────

  test('public-space file: 200 for anyone including anonymous', async () => {
    const filename = `privacy-test-pub-${SUFFIX}.png`
    const storedPath = await uploadToSpace(PUBLIC_SPACE_SLUG, filename)

    try {
      // Anonymous fetch must succeed for public files.
      const anonRes = await fetch(`${siteBase()}/media/${storedPath}`)
      expect(anonRes.status).toBe(200)
      const body = await anonRes.arrayBuffer()
      expect(body.byteLength).toBeGreaterThan(0)
    } finally {
      await deleteMedia(storedPath)
    }
  })

  test('a public file flag cannot expose media from a private space', async () => {
    const storedPath = await uploadToSpace(PRIVATE_SPACE_SLUG, `privacy-override-${SUFFIX}.png`)
    try {
      await setVisibility(storedPath, false)
      expect((await fetch(`${siteBase()}/media/${storedPath}`)).status).toBe(404)
      expect((await fetch(`${siteBase()}/media/${storedPath}`, { headers: { Cookie: cookie() } })).status).toBe(200)
    } finally { await deleteMedia(storedPath) }
  })

  // ── Scenario 3: toggle round-trip ────────────────────────────────────────

  test('PUT visibility=false makes private file public; PUT visibility=true re-blocks it', async () => {
    const filename = `privacy-test-toggle-${SUFFIX}.png`
    const storedPath = await uploadToSpace(PUBLIC_SPACE_SLUG, filename)

    try {
      // Per-file privacy remains effective inside a public space.
      await setVisibility(storedPath, true)
      const anonBefore = await fetch(`${siteBase()}/media/${storedPath}`)
      expect(anonBefore.status).toBe(404)

      // Toggle to public.
      await setVisibility(storedPath, false)

      // Now the file is reachable anonymously.
      const anonAfterPublic = await fetch(`${siteBase()}/media/${storedPath}`)
      expect(anonAfterPublic.status).toBe(200)

      // Toggle back to private.
      await setVisibility(storedPath, true)

      // Anonymous is blocked again.
      const anonAfterPrivate = await fetch(`${siteBase()}/media/${storedPath}`)
      expect(anonAfterPrivate.status).toBe(404)

      // Authenticated member can still reach it.
      const authedFinal = await fetch(`${siteBase()}/media/${storedPath}`, {
        headers: { Cookie: cookie() },
      })
      expect(authedFinal.status).toBe(200)
    } finally {
      await deleteMedia(storedPath)
    }
  })
})
