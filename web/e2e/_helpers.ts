// Shared helpers for the Playwright e2e suite.
//
// Worker-aware: every value is read lazily from the current worker's isolated
// server (fixtures.ts `workerServer()`), so the same helper works on any worker
// and in before/afterAll hooks. The bootstrap admin is a SYSTEM admin granted
// `space-admin` on the `example` scaffold space, so it can author there.
import { randomBytes } from 'crypto'
import { writeFileSync } from 'fs'
import { dirname, join } from 'path'
import { deflateSync } from 'zlib'
import type { Locator, Page } from '@playwright/test'
import { expect, runSqlite, workerServer } from './fixtures'

/**
 * Resize the viewport, then wait three animation frames before the caller
 * measures layout. The workspace navigation chooses between its sidebar and
 * its top strip from a ResizeObserver, and editors observe their width the
 * same way. Those callbacks and the Vue updates they trigger run in the frames
 * after the resize, so measuring straight away can read the old layout.
 */
export async function resizeViewport(page: Page, size: { width: number; height: number }) {
  await page.setViewportSize(size)
  await page.evaluate(() => new Promise<void>(resolve =>
    requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))))
}

/**
 * Choose files in the Media page's upload panel. The field is disabled until
 * the page knows where uploads go. Playwright sets files on a disabled field
 * too, and the page then ignores them.
 */
export async function chooseMediaFiles(page: Page, files: Parameters<Locator['setInputFiles']>[0]) {
  const field = page.locator('input[type="file"]')
  await expect(field).toBeEnabled()
  await field.setInputFiles(files)
}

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

/**
 * Create a notes space with a `general` category, owned by the bootstrap admin.
 * A 409 means an earlier run made it. Notes open in the Typst editor at /write.
 */
export async function ensureNotesSpace(slug: string, name: string) {
  const response = await apiFetch('/spaces', { method: 'POST', body: JSON.stringify({ name, slug, space_type: 'notes' }) })
  if (!response.ok && response.status !== 409) {
    throw new Error(`ensureNotesSpace(${slug}) failed: ${response.status} ${await response.text()}`)
  }
}

export interface SeedPostOptions {
  space?: string
  category?: string
  body?: string
  draft?: boolean
}

/** Create an exact fixture, clearing both earlier live and trashed copies first. */
export async function seedPost(slug: string, title: string, opts: SeedPostOptions = {}) {
  const space = opts.space ?? 'example'
  const category = opts.category ?? 'general'
  await purgePost(slug, { space, category })
  const response = await apiFetch(`/spaces/${space}/${category}/posts`, {
    method: 'POST',
    body: JSON.stringify({
      title, slug, body: opts.body ?? `= ${title}\n\nContent.\n`, draft: opts.draft ?? false,
    }),
  })
  if (!response.ok) throw new Error(`seedPost(${slug}) failed: ${response.status} ${await response.text()}`)
}

/**
 * Overwrite a post's file the way an edit outside sakka would, with a
 * settings block closed by `----` instead of `---`. The visual editor cannot
 * read that file, so /write opens the post in the Typst editor. Defaults to
 * `example/general`.
 */
export function makePostUnreadable(slug: string, title: string, body: string, { space = 'example', category = 'general' }: { space?: string; category?: string } = {}) {
  const date = new Date().toISOString().slice(0, 10)
  writeFileSync(
    join(dirname(workerServer().dbPath), 'content', space, category, `${slug}.typ`),
    `---\ntitle = ${JSON.stringify(title)}\ndate = "${date}"\ndraft = true\n----\n${body}`,
  )
}

/** Create a draft post through the API, then make its file unreadable to the visual editor (`makePostUnreadable`). */
export async function seedUnreadablePost(slug: string, title: string, body: string, opts: Omit<SeedPostOptions, 'body' | 'draft'> = {}) {
  const space = opts.space ?? 'example'
  const category = opts.category ?? 'general'
  await seedPost(slug, title, { space, category, draft: true })
  makePostUnreadable(slug, title, body, { space, category })
}

/**
 * Delete a post and its trashed copy, and fail unless the server answers 200 or
 * 404 (already gone). Defaults to `example/general`.
 */
export async function purgePost(
  slug: string,
  { space = 'example', category = 'general' }: { space?: string; category?: string } = {},
) {
  const trash = `/trash/${space}/${category}/${slug}`
  // A previous trashed copy prevents soft-deleting the next live copy, so the
  // trash is emptied before and after the delete.
  for (const path of [trash, `/spaces/${space}/${category}/posts/${slug}`, trash]) {
    const removed = await apiFetch(path, { method: 'DELETE' })
    if (!removed.ok && removed.status !== 404) {
      throw new Error(`purgePost(${slug}): DELETE ${path} answered ${removed.status} ${await removed.text()}`)
    }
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

/**
 * Delete a media file such as `example/photo.png`, and fail unless the server
 * answers 200 or 404 (already gone). An upload makes its image variants in the
 * background and holds the file until they finish, so a delete in that time
 * answers 409; that answer is retried for up to 10 s.
 */
export async function deleteMedia(stored: string) {
  const deadline = Date.now() + 10_000
  for (;;) {
    const response = await apiFetch(`/media/${encodeURIComponent(stored)}`, { method: 'DELETE' })
    const body = await response.text()
    if (response.status === 409 && Date.now() < deadline) {
      await new Promise(resolve => setTimeout(resolve, 100))
      continue
    }
    if (response.status !== 200 && response.status !== 404) {
      throw new Error(`deleteMedia(${stored}) failed: ${response.status} ${body}`)
    }
    return
  }
}

/**
 * Icons inside `root` that are displayed but have no size, as `parent > classes`.
 * An icon class draws its icon as a mask over the element's own box, so an icon
 * with no size draws nothing. Icons hidden with display: none are left out.
 */
export async function blankIcons(root: Locator): Promise<string[]> {
  return root.evaluate(el =>
    [...el.querySelectorAll('[class^="i-"], [class*=" i-"]')]
      .filter(icon => icon.checkVisibility())
      .filter(icon => { const box = icon.getBoundingClientRect(); return box.width === 0 || box.height === 0 })
      .map(icon => `${icon.parentElement?.tagName.toLowerCase()} > ${icon.className}`))
}

/**
 * Controls inside `root` that are displayed and under 44px in either direction,
 * as `tag "name" WxH`: buttons other than switches, inputs other than radios,
 * and selects. A tap on a label acts on the input inside it, so such an input
 * is measured by its label.
 */
export async function smallTouchTargets(root: Locator): Promise<string[]> {
  return root.evaluate(el =>
    [...el.querySelectorAll('button:not([role="switch"]), input:not([type="radio"]), select')]
      .map(control => (control.tagName === 'INPUT' && control.closest('label')) || control)
      .filter(control => { const box = control.getBoundingClientRect(); return box.width > 0 && (box.width < 44 || box.height < 44) })
      .map(control => {
        const box = control.getBoundingClientRect()
        const name = control.getAttribute('aria-label') ?? control.getAttribute('placeholder') ?? control.textContent?.trim() ?? ''
        return `${control.tagName.toLowerCase()} "${name}" ${Math.round(box.width)}x${Math.round(box.height)}`
      }))
}

/**
 * The colour an admin colour token such as `--admin-fg` resolves to in the
 * current colour scheme, read from a probe element added inside `within`, the
 * page body by default.
 */
export async function tokenColour(page: Page, name: string, within: Locator = page.locator('body')): Promise<string> {
  return within.evaluate((root, variable) => {
    const probe = document.createElement('span')
    probe.style.color = `var(${variable})`
    root.append(probe)
    const colour = getComputedStyle(probe).color
    probe.remove()
    return colour
  }, name)
}

/** Grant a per-space role to a user (a system-admin action). Defaults to `example`. */
export async function seedSpaceRole(userId: number, role: string, space = 'example') {
  return apiFetch(`/admin/spaces/${space}/permissions/${userId}`, {
    method: 'PUT',
    body: JSON.stringify({ role }),
  })
}

// ── Test images ─────────────────────────────────────────────────────────────

function crc32(buf: Buffer): number {
  let c = 0xffffffff
  for (let i = 0; i < buf.length; i++) {
    c ^= buf[i]
    for (let j = 0; j < 8; j++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0)
  }
  return (c ^ 0xffffffff) >>> 0
}

function pngChunk(type: string, data: Buffer): Buffer {
  const length = Buffer.alloc(4); length.writeUInt32BE(data.length)
  const name = Buffer.from(type, 'ascii')
  const crc = Buffer.alloc(4); crc.writeUInt32BE(crc32(Buffer.concat([name, data])))
  return Buffer.concat([length, name, data, crc])
}

/**
 * A valid black 8-bit RGB PNG of the given size. The server decodes and
 * re-encodes every image upload, so test uploads need bytes that decode.
 */
export function png(width: number, height: number): Buffer<ArrayBuffer> {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(width, 0); header.writeUInt32BE(height, 4)
  header[8] = 8; header[9] = 2 // 8-bit RGB
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', header),
    // Each row is a filter byte and three bytes per pixel, all zero.
    pngChunk('IDAT', deflateSync(Buffer.alloc((1 + width * 3) * height))),
    pngChunk('IEND', Buffer.alloc(0)),
  ])
}

/**
 * An 8-bit RGB PNG of random pixels, `side` pixels square (840 gives about
 * 2 MB). The server re-encodes image uploads, and random pixels do not
 * compress, so the stored file stays about as large as this one.
 */
export function noisePng(side: number): Buffer {
  const header = Buffer.alloc(13)
  header.writeUInt32BE(side, 0); header.writeUInt32BE(side, 4)
  header[8] = 8; header[9] = 2 // 8-bit RGB
  const rows = randomBytes((1 + side * 3) * side)
  for (let y = 0; y < side; y++) rows[y * (1 + side * 3)] = 0 // filter byte: none
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    pngChunk('IHDR', header),
    pngChunk('IDAT', deflateSync(rows)),
    pngChunk('IEND', Buffer.alloc(0)),
  ])
}

/** Drop a PNG with the given bytes onto the top of `target`, as a file dragged from the desktop. */
export async function dropPng(page: Page, target: Locator, name: string, bytes: Buffer) {
  const dataTransfer = await page.evaluateHandle(({ base64, name }) => {
    const binary = atob(base64), data = new Uint8Array(binary.length)
    for (let i = 0; i < binary.length; i++) data[i] = binary.charCodeAt(i)
    const transfer = new DataTransfer()
    transfer.items.add(new File([data], name, { type: 'image/png' }))
    return transfer
  }, { base64: bytes.toString('base64'), name })
  const box = (await target.boundingBox())!, at = { clientX: box.x + 10, clientY: box.y + 3 }
  await target.dispatchEvent('dragenter', { dataTransfer, ...at })
  await target.dispatchEvent('dragover', { dataTransfer, ...at })
  await target.dispatchEvent('drop', { dataTransfer, ...at })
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
  runSqlite(dbPath, sql)
}

// ── Firewall connection-log seed helper ────────────────────────────────────
//
// connection_log lives in a SEPARATE SQLite file (firewall.sqlite, next to
// sakka.sqlite in the worker's project dir) — sakka-db/src/firewall.rs
// isolates security state so it can be backed up/rotated independently of
// content data. Same delete-then-insert sqlite3-CLI pattern as
// seedBaitaiJobs above, just pointed at the other file. Columns verified
// against firewall-migrations-sqlite/0002_connection_log.sql.

export interface ConnectionLogSeedEntry {
  ip: string
  /** 'reputation' | 'tor' | 'vpn' | 'geo' — drives the row's severity in logs/adapters.ts. */
  reason: string
  score?: number | null
  provider: string
  country?: string | null
  /** Defaults to 1. */
  hits?: number
  /** Any string Date.parse() accepts; defaults to now. */
  first_seen?: string
  last_seen?: string
}

function firewallDbPath(): string {
  return join(dirname(workerServer().dbPath), 'firewall.sqlite')
}

/**
 * Seed connection_log rows directly into the worker's firewall.sqlite.
 * Must be called inside beforeAll/beforeEach, after the per-worker server
 * (and hence firewall.sqlite, created by sakka_db::firewall::init on
 * startup) exists. Existing rows for the given (ip, reason) pairs are
 * deleted first — the table's real unique index is on (ip, reason).
 */
export function seedConnectionLog(entries: ConnectionLogSeedEntry[]): void {
  const nowIso = new Date().toISOString()

  const statements = entries.flatMap(e => {
    const deleteStmt = `DELETE FROM connection_log WHERE ip = ${sqlStr(e.ip)} AND reason = ${sqlStr(e.reason)};`
    const insertStmt = [
      'INSERT INTO connection_log',
      '  (ip, reason, score, provider, country, hits, first_seen, last_seen)',
      'VALUES',
      `  (${sqlStr(e.ip)}, ${sqlStr(e.reason)}, ${e.score ?? 'NULL'}, ${sqlStr(e.provider)}, ${sqlStr(e.country ?? null)},`,
      `   ${e.hits ?? 1}, ${sqlStr(e.first_seen ?? nowIso)}, ${sqlStr(e.last_seen ?? nowIso)});`,
    ].join('\n')
    return [deleteStmt, insertStmt]
  })

  runSqlite(firewallDbPath(), statements.join('\n'))
}

// ── Firewall allow/blocklist seed helper ────────────────────────────────────
//
// allowlist/blocklist live in the same separate firewall.sqlite as
// connection_log above (sakka-db isolates all firewall/security state from
// content data) — columns verified against
// firewall-migrations-sqlite/0001_firewall.sql. Same delete-then-insert
// sqlite3-CLI pattern as seedConnectionLog, just against the two manual-rule
// tables instead. Used by firewall.spec.ts to seed a bulk rule set (hundreds
// of rows) far faster than driving the add-rule modal that many times over.

export interface FirewallRuleSeedEntry {
  ip: string
  verdict: 'allow' | 'block'
  /** allowlist.note or blocklist.reason, depending on `verdict`. Defaults to ''. */
  note?: string
  /** Any string SQLite accepts for the TEXT column; omit to use the table's
   *  own `strftime('%Y-%m-%dT%H:%M:%SZ', 'now')` default — pass an explicit
   *  ISO-Z string only where relative recency matters (e.g. guaranteeing a
   *  row sorts into the first page of a `created_at DESC` list). */
  created_at?: string
}

/**
 * Seed allowlist/blocklist rows directly into the worker's firewall.sqlite.
 * Must be called inside beforeAll/beforeEach, after the per-worker server
 * exists. Existing rows for the given ips are deleted first — both tables'
 * real unique index is on `ip` (shared across verdicts is not enforced at
 * the DB level since they're separate tables, but a seed re-run for the same
 * ip+verdict must still replace rather than conflict on the UNIQUE(ip)
 * index within that one table).
 */
export function seedFirewallRules(entries: FirewallRuleSeedEntry[]): void {
  const statements = entries.flatMap(e => {
    const table = e.verdict === 'allow' ? 'allowlist' : 'blocklist'
    const noteColumn = e.verdict === 'allow' ? 'note' : 'reason'
    const deleteStmt = `DELETE FROM ${table} WHERE ip = ${sqlStr(e.ip)};`
    const columns = e.created_at ? `(ip, ${noteColumn}, created_at)` : `(ip, ${noteColumn})`
    const values = e.created_at
      ? `(${sqlStr(e.ip)}, ${sqlStr(e.note ?? '')}, ${sqlStr(e.created_at)})`
      : `(${sqlStr(e.ip)}, ${sqlStr(e.note ?? '')})`
    const insertStmt = `INSERT INTO ${table} ${columns} VALUES ${values};`
    return [deleteStmt, insertStmt]
  })

  runSqlite(firewallDbPath(), statements.join('\n'))
}

// ── Honeypot seed helper ────────────────────────────────────────────────────
//
// Unlike connection_log, honeypot_hits lives in the main content DB
// (workerServer().dbPath) — see migrations-sqlite/0030_honeypot_hits.sql.

export interface HoneypotSeedEntry {
  ip: string
  user_agent: string
  /** Defaults to 1. */
  hits?: number
  /** Unix seconds; defaults to now. */
  first_seen?: number
  last_seen?: number
}

/**
 * Seed honeypot_hits rows directly into the worker's SQLite DB. Same
 * delete-then-insert pattern as seedBaitaiJobs; `ip` is the table's primary
 * key so a rerun for the same IP replaces rather than conflicts.
 */
export function seedHoneypotHits(entries: HoneypotSeedEntry[]): void {
  const { dbPath } = workerServer()
  const now = Math.floor(Date.now() / 1000)

  const statements = entries.flatMap(e => {
    const deleteStmt = `DELETE FROM honeypot_hits WHERE ip = ${sqlStr(e.ip)};`
    const insertStmt = [
      'INSERT INTO honeypot_hits (ip, user_agent, hits, first_seen, last_seen)',
      'VALUES',
      `  (${sqlStr(e.ip)}, ${sqlStr(e.user_agent)}, ${e.hits ?? 1}, ${e.first_seen ?? now}, ${e.last_seen ?? now});`,
    ].join('\n')
    return [deleteStmt, insertStmt]
  })

  runSqlite(dbPath, statements.join('\n'))
}
