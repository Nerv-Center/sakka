/**
 * Media privacy E2E tests — verify that the serve_media gate enforces
 * is_private correctly for both authenticated and anonymous access, and
 * that the PUT /api/media/visibility/{path} toggle makes the change live.
 *
 * Auth pattern: sakka_session cookie from globalSetup (.auth/state.json).
 * All Node-side fetch() calls inject the cookie explicitly; anonymous fetch
 * calls deliberately omit it to verify the 404 gate.
 *
 * Media is served at /media/{path}, not /api/media/.
 * Visibility toggle: PUT /api/media/visibility/{path}  (static-segment first).
 */

import { test, expect } from '@playwright/test'
import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'
import { deflateSync } from 'zlib'

const __dirname = dirname(fileURLToPath(import.meta.url))
const BASE_URL = `http://localhost:${process.env.TEST_PORT || 4445}`
const API = `${BASE_URL}/api`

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

// ── Auth helpers ──────────────────────────────────────────────────────────────

function sessionCookie(): string {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const cookie = (state.cookies as Array<{ name: string; value: string }>)
      .find(c => c.name === 'sakka_session')
    return cookie ? `sakka_session=${cookie.value}` : ''
  } catch {
    return ''
  }
}

function authHeaders(json = true): Record<string, string> {
  return {
    ...(json ? { 'Content-Type': 'application/json' } : {}),
    Cookie: sessionCookie(),
  }
}

// ── Space lifecycle ───────────────────────────────────────────────────────────

async function ensureSpace(name: string, visibility: 'public' | 'private'): Promise<void> {
  const res = await fetch(`${API}/spaces`, {
    method: 'POST',
    headers: authHeaders(),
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

  const res = await fetch(`${API}/media`, {
    method: 'POST',
    headers: { Cookie: sessionCookie() },  // no Content-Type — let fetch set multipart boundary
    body: form,
  })
  if (!res.ok) {
    throw new Error(`upload failed: ${res.status} ${await res.text()}`)
  }
  return `${spaceSlug}/${filename}`
}

async function deleteMedia(storedPath: string): Promise<void> {
  await fetch(`${API}/media/${encodeURIComponent(storedPath)}`, {
    method: 'DELETE',
    headers: authHeaders(false),
  }).catch(() => {})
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
      const authedRes = await fetch(`${BASE_URL}/media/${storedPath}`, {
        headers: { Cookie: sessionCookie() },
      })
      expect(authedRes.status).toBe(200)
      const body = await authedRes.arrayBuffer()
      expect(body.byteLength).toBeGreaterThan(0)

      // Anonymous fetch (no cookie) is blocked — 404 (no existence oracle).
      const anonRes = await fetch(`${BASE_URL}/media/${storedPath}`)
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
      const anonRes = await fetch(`${BASE_URL}/media/${storedPath}`)
      expect(anonRes.status).toBe(200)
      const body = await anonRes.arrayBuffer()
      expect(body.byteLength).toBeGreaterThan(0)
    } finally {
      await deleteMedia(storedPath)
    }
  })

  // ── Scenario 3: toggle round-trip ────────────────────────────────────────

  test('PUT visibility=false makes private file public; PUT visibility=true re-blocks it', async () => {
    const filename = `privacy-test-toggle-${SUFFIX}.png`
    const storedPath = await uploadToSpace(PRIVATE_SPACE_SLUG, filename)

    try {
      // Starting state: private space → is_private=true → 404 for anon.
      const anonBefore = await fetch(`${BASE_URL}/media/${storedPath}`)
      expect(anonBefore.status).toBe(404)

      // Toggle to public.
      const togglePublic = await fetch(`${API}/media/visibility/${storedPath}`, {
        method: 'PUT',
        headers: authHeaders(),
        body: JSON.stringify({ is_private: false }),
      })
      expect(togglePublic.status).toBe(200)
      const togglePublicBody = await togglePublic.json() as { is_private: boolean }
      expect(togglePublicBody.is_private).toBe(false)

      // Now the file is reachable anonymously.
      const anonAfterPublic = await fetch(`${BASE_URL}/media/${storedPath}`)
      expect(anonAfterPublic.status).toBe(200)

      // Toggle back to private.
      const togglePrivate = await fetch(`${API}/media/visibility/${storedPath}`, {
        method: 'PUT',
        headers: authHeaders(),
        body: JSON.stringify({ is_private: true }),
      })
      expect(togglePrivate.status).toBe(200)
      const togglePrivateBody = await togglePrivate.json() as { is_private: boolean }
      expect(togglePrivateBody.is_private).toBe(true)

      // Anonymous is blocked again.
      const anonAfterPrivate = await fetch(`${BASE_URL}/media/${storedPath}`)
      expect(anonAfterPrivate.status).toBe(404)

      // Authenticated member can still reach it.
      const authedFinal = await fetch(`${BASE_URL}/media/${storedPath}`, {
        headers: { Cookie: sessionCookie() },
      })
      expect(authedFinal.status).toBe(200)
    } finally {
      await deleteMedia(storedPath)
    }
  })
})
