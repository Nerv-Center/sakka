// Shared helpers for the Playwright e2e suite.
//
// The bootstrap admin (created in global-setup) is a SYSTEM admin and is
// granted `space-admin` on the `example` scaffold space, so it can author
// posts there. Authoring needs a per-space write role — a system admin does
// NOT auto-author (require_space_write is per-space). Seeding through these
// helpers carries that session cookie so writes succeed.
//
// Use these instead of re-declaring a local `createPost`/`api`/`authCookie`
// in each spec. They use node `fetch` (not Playwright's `request` fixture) so
// they work in module scope and in before/afterAll hooks.

import { readFileSync } from 'fs'
import { join, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))

/** Base URL of the test server's API (port comes from global-setup). */
export const API = `http://localhost:${process.env.TEST_PORT || 4445}/api`

/** The bootstrap admin's session cookie, read from Playwright's stored auth state. */
export function cookie(): string {
  try {
    const state = JSON.parse(readFileSync(join(__dirname, '.auth', 'state.json'), 'utf-8'))
    const c = (state.cookies as Array<{ name: string; value: string }>)
      .find(c => c.name === 'sakka_session')
    return c ? `sakka_session=${c.value}` : ''
  } catch {
    return ''
  }
}

const COOKIE = cookie()

/** Authenticated fetch against the API — carries the admin session cookie. */
export function apiFetch(path: string, init: RequestInit = {}) {
  return fetch(`${API}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      Cookie: COOKIE,
      ...(init.headers as Record<string, string> ?? {}),
    },
  })
}

export interface SeedPostOptions {
  space?: string
  category?: string
  body?: string
  draft?: boolean
}

/**
 * Create a post, deleting any pre-existing row first. Retries on SQLite-busy
 * and on a 409 (re-delete + retry) so it is safe under the 2-worker pool.
 * Defaults to `example/general`.
 */
export async function seedPost(slug: string, title: string, opts: SeedPostOptions = {}) {
  const space = opts.space ?? 'example'
  const category = opts.category ?? 'general'
  const base = `/spaces/${space}/${category}/posts`
  await apiFetch(`${base}/${slug}`, { method: 'DELETE' }).catch(() => {})
  for (let attempt = 0; attempt < 3; attempt++) {
    await new Promise(r => setTimeout(r, 200 * (attempt + 1)))
    const res = await apiFetch(base, {
      method: 'POST',
      body: JSON.stringify({
        title,
        slug,
        body: opts.body ?? `= ${title}\n\nContent.\n`,
        draft: opts.draft ?? false,
      }),
    })
    if (res.ok) return
    if (res.status === 409) {
      await apiFetch(`${base}/${slug}`, { method: 'DELETE' }).catch(() => {})
      continue
    }
    if (attempt === 2) throw new Error(`seedPost(${slug}) failed: ${res.status}`)
  }
}

/** Delete a post and its trashed copy (best-effort; ignores errors). Defaults to `example/general`. */
export async function deletePost(
  slug: string,
  opts: { space?: string; category?: string } = {},
) {
  const space = opts.space ?? 'example'
  const category = opts.category ?? 'general'
  await apiFetch(`/spaces/${space}/${category}/posts/${slug}`, { method: 'DELETE' }).catch(() => {})
  await apiFetch(`/trash/${space}/${category}/${slug}`, { method: 'DELETE' }).catch(() => {})
}

/** Grant a per-space role to a user (a system-admin action). Defaults to `example`. */
export async function seedSpaceRole(userId: number, role: string, space = 'example') {
  return apiFetch(`/admin/spaces/${space}/permissions/${userId}`, {
    method: 'PUT',
    body: JSON.stringify({ role }),
  })
}
