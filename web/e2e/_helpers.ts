// Shared helpers for the Playwright e2e suite.
//
// Worker-aware: every value is read lazily from the current worker's isolated
// server (fixtures.ts `workerServer()`), so the same helper works on any worker
// and in before/afterAll hooks. The bootstrap admin is a SYSTEM admin granted
// `space-admin` on the `example` scaffold space, so it can author there.
import { execSync } from 'child_process'
import { workerServer } from './fixtures'

/**
 * Raise a space's delegation ceiling so a grant above the default 'editor'
 * cap can succeed. The RBAC ceiling binds every caller — a system admin
 * included — via `PUT /admin/spaces/{space}/invite-policy` (instance-admin
 * only; a space-admin cannot raise their own space's ceiling).
 *
 * Throws on a failed raise instead of returning the raw Response — a caller
 * that forgot to check `.ok` would otherwise proceed as if the ceiling were
 * raised when it wasn't, silently reintroducing the failure mode this
 * helper's HTTP switch was meant to remove.
 */
export async function raiseRoleCeiling(spaceSlug: string, role: string) {
  const res = await apiFetch(`/admin/spaces/${spaceSlug}/invite-policy`, {
    method: 'PUT',
    body: JSON.stringify({ role_ceiling: role }),
  })
  if (!res.ok) {
    throw new Error(`raiseRoleCeiling(${spaceSlug}, ${role}): ${res.status} ${await res.text()}`)
  }
  return res
}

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

// ── Baitai (media encoder queue) seed helpers ─────────────────────────────────
//
// baitai_jobs has no CREATE API — jobs come from media uploads processed by
// the encoder worker. For e2e seeding we insert directly into the worker's
// SQLite DB via the sqlite3 CLI (available in PATH on both CI and dev machines).
// This function runs synchronously in beforeAll/beforeEach so the rows are in
// place before the page load.

export interface BaitaiSeedJob {
  media_filename: string
  space: string | null
  backend: string
  kind: 'avif' | 'jxl' | 'video' | 'blender'
  quality: number
  params_json: string | null
  status: 'pending' | 'processing' | 'done' | 'failed'
  progress: number
  attempts: number
  last_error: string | null
  /** JSON string for the error_log column (array of AttemptFailure objects). */
  error_log: string | null
  /** Unix timestamp for created_at (default: now). */
  created_at?: number
  /** Unix timestamp for claimed_at (set for processing jobs). */
  claimed_at?: number | null
  /** Unix timestamp for completed_at (set for done jobs). */
  completed_at?: number | null
}

/** Escape a SQL string value (single-quote → two single-quotes). */
function sqlStr(v: string | null): string {
  if (v === null) return 'NULL'
  return `'${v.replace(/'/g, "''")}'`
}

/**
 * Seed baitai_jobs rows directly into the worker's SQLite DB.
 * Must be called inside beforeAll/beforeEach (the per-worker fixture is already
 * set up at that point). Existing rows for the given filenames are deleted first
 * to keep each test run clean.
 */
export function seedBaitaiJobs(jobs: BaitaiSeedJob[]): void {
  const { dbPath } = workerServer()
  const now = Math.floor(Date.now() / 1000)

  const statements = jobs.flatMap(j => {
    const fn = j.media_filename
    const deleteStmt = `DELETE FROM baitai_jobs WHERE media_filename = ${sqlStr(fn)};`
    const insertStmt = [
      'INSERT INTO baitai_jobs',
      '  (media_filename, space, backend, kind, quality, params_json,',
      '   status, progress, attempts, last_error, error_log,',
      '   created_at, claimed_at, completed_at)',
      'VALUES',
      `  (${sqlStr(fn)}, ${sqlStr(j.space)}, ${sqlStr(j.backend)}, ${sqlStr(j.kind)},`,
      `   ${j.quality}, ${sqlStr(j.params_json)},`,
      `   ${sqlStr(j.status)}, ${j.progress}, ${j.attempts},`,
      `   ${sqlStr(j.last_error)}, ${sqlStr(j.error_log)},`,
      `   ${j.created_at ?? now}, ${j.claimed_at ?? 'NULL'}, ${j.completed_at ?? 'NULL'});`,
    ].join('\n')
    return [deleteStmt, insertStmt]
  })

  const sql = statements.join('\n')
  execSync(`sqlite3 "${dbPath}"`, { input: sql })
}
