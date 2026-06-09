// Shared helpers for the Playwright e2e suite.
//
// Worker-aware: every value is read lazily from the current worker's isolated
// server (fixtures.ts `workerServer()`), so the same helper works on any worker
// and in before/afterAll hooks. The bootstrap admin is a SYSTEM admin granted
// `space-admin` on the `example` scaffold space, so it can author there.
import { workerServer } from './fixtures'

/** Base API URL for the current worker's server (e.g. http://localhost:4703/api). */
export function apiBase(): string {
  return `${workerServer().baseURL}/api`
}

/** The current worker's admin session cookie. */
export function cookie(): string {
  return `sakka_session=${workerServer().sessionValue}`
}

/** Authenticated fetch against the current worker's API — carries the session cookie. */
export function apiFetch(path: string, init: RequestInit = {}) {
  return fetch(`${apiBase()}${path}`, {
    ...init,
    headers: {
      'Content-Type': 'application/json',
      Cookie: cookie(),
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
 * and on a 409 (re-delete + retry). Defaults to `example/general`.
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
