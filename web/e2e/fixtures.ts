// Per-worker server isolation for the e2e suite.
//
// Mirrors what the Rust integration tests already do (a fresh migrated DB +
// router per test) — lifted to the WORKER level, since a real browser needs a
// real HTTP server + built site, too heavy to spin per test.
//
// Each Playwright worker gets its OWN sakka.exe on its own port, with its own
// temp project (DB + content + built static site) and its own admin session.
// No two workers share a database or a built site, so one worker's `/api/build`
// can never corrupt another worker's read — the root cause of the shared-server
// rotating flakes. Every spec imports `test`/`expect` from here instead of
// `@playwright/test`; `_helpers` reads the current worker's server via
// `workerServer()`.
import { test as base, expect } from '@playwright/test'
import { execFileSync, execSync, spawn, type ChildProcess } from 'child_process'
import { cpSync, mkdtempSync, writeFileSync, rmSync, existsSync, createWriteStream } from 'fs'
import { createServer } from 'net'
import { tmpdir } from 'os'
import { join, resolve, dirname, basename } from 'path'
import { fileURLToPath } from 'url'
import { isContractViolation } from '../src/api/contract-console'

const __dirname = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(__dirname, '../..')
const PORT_BASE = Number(process.env.SAKKA_E2E_PORT_BASE ?? 4700)
if (!Number.isInteger(PORT_BASE) || PORT_BASE < 1024 || PORT_BASE > 65000) throw new Error('Invalid SAKKA_E2E_PORT_BASE')

export interface WorkerServer {
  port: number
  baseURL: string
  sessionValue: string
  adminId: number
  /** Absolute path to the worker's SQLite database file (sakka.sqlite). */
  dbPath: string
}

/** Seed authority for the administrator of this disposable worker database. */
export function workerOperatorSql(adminId: number): string {
  if (!Number.isSafeInteger(adminId) || adminId <= 0) throw new Error('Invalid worker administrator ID')
  return `INSERT OR IGNORE INTO operator_permissions (user_id, assigned_at)
    SELECT id, unixepoch() FROM users WHERE id = ${adminId} AND role = 'admin';`
}

/** How long the sqlite3 tool waits for a lock, in milliseconds. A worker's
 *  server writes to the database file the specs seed; without a busy timeout
 *  the tool fails at once with "database is locked" while such a write is in
 *  progress. */
const SQLITE_BUSY_TIMEOUT_MS = 5000

/** Run `sql` against the SQLite file at `dbPath` with the sqlite3 tool and
 *  return what it prints. `flags` go before the file name, e.g. `['-json']`. */
export function runSqlite(dbPath: string, sql: string, flags: readonly string[] = []): string {
  return execFileSync('sqlite3', ['-cmd', `.timeout ${SQLITE_BUSY_TIMEOUT_MS}`, ...flags, dbPath],
    { input: sql, encoding: 'utf8' })
}

// Set by the auto worker fixture at worker start, before any test or beforeAll.
// Each Playwright worker is its own Node process, so this module-level value is
// per-worker — that's what lets `_helpers` (and beforeAll hooks) reach the
// right server without threading context through every call.
let _server: WorkerServer | null = null

/** The current worker's isolated server. Valid in tests and in
 *  beforeAll/afterAll/beforeEach (the fixture is `auto`, so it is set up before
 *  any of them run on the worker). */
export function workerServer(): WorkerServer {
  if (!_server) throw new Error('workerServer() called before the per-worker fixture initialized')
  return _server
}

function findBinary(): string {
  if (process.env.SAKKA_E2E_BINARY) {
    const binary = resolve(process.env.SAKKA_E2E_BINARY)
    if (!existsSync(binary)) throw new Error(`SAKKA_E2E_BINARY does not exist: ${binary}`)
    return binary
  }
  const candidates = [
    join(ROOT, 'target', 'release', 'sakka.exe'),
    join(ROOT, 'target', 'release', 'sakka'),
  ]
  const envTarget = process.env.CARGO_TARGET_DIR
  if (envTarget) candidates.unshift(join(envTarget, 'release', 'sakka.exe'), join(envTarget, 'release', 'sakka'))
  for (const c of candidates) if (existsSync(c)) return c
  throw new Error('Could not find a release sakka binary (build it: just release)')
}

// fetch waits up to 300 s for response headers, so a single request to a listener
// that accepts connections but never answers would outlast the start timeout.
const READY_REQUEST_TIMEOUT_MS = 5_000

export async function waitForServer(url: string, timeoutMs: number, startupFailure: () => Error | null) {
  const deadline = Date.now() + timeoutMs
  let lastAttempt = 'none'
  while (Date.now() < deadline) {
    const error = startupFailure()
    if (error) throw error
    const requestTimeoutMs = Math.max(1, Math.min(READY_REQUEST_TIMEOUT_MS, deadline - Date.now()))
    let ready = false
    try {
      const response = await fetch(url, { signal: AbortSignal.timeout(requestTimeoutMs) })
      ready = response.ok
      lastAttempt = `HTTP ${response.status}`
    } catch (fetchError) {
      const { name, cause } = fetchError as { name?: string; cause?: { code?: string } }
      lastAttempt = name === 'TimeoutError' ? `no response within ${requestTimeoutMs}ms` : cause?.code ?? String(fetchError)
    }
    if (ready) {
      const error = startupFailure()
      if (error) throw error
      return
    }
    await new Promise(r => setTimeout(r, 150))
  }
  throw new Error(`Server did not start within ${timeoutMs}ms at ${url} (last attempt: ${lastAttempt})`)
}

// A killed server that cannot finish exiting can keep its listening socket until
// reboot (seen on Windows when a firewall driver holds one of its connections).
// Connections to that socket are accepted or held but never answered, so a run
// that reuses the port waits on a server that is gone. Each worker therefore takes
// the first free port of base + workerIndex, + PORT_STRIDE, + 2 * PORT_STRIDE, ...
const PORT_STRIDE = 100
const PORT_ATTEMPTS = 20

/** True when nothing listens on 127.0.0.1:port, the address `sakka serve` binds. */
function portIsFree(port: number): Promise<boolean> {
  return new Promise(resolvePort => {
    const probe = createServer()
    probe.once('error', () => resolvePort(false))
    probe.listen(port, '127.0.0.1', () => probe.close(() => resolvePort(true)))
  })
}

export async function pickWorkerPort(workerIndex: number, base = PORT_BASE): Promise<number> {
  for (let attempt = 0; attempt < PORT_ATTEMPTS; attempt++) {
    const port = base + workerIndex + attempt * PORT_STRIDE
    if (port > 65535) break
    if (await portIsFree(port)) {
      if (attempt > 0) console.warn(`worker ${workerIndex}: port ${base + workerIndex} is in use, using ${port}`)
      return port
    }
  }
  throw new Error(`worker ${workerIndex}: no free port among ${PORT_ATTEMPTS} tried from ${base + workerIndex}`)
}

/** Stop this worker's child before deleting its own mkdtemp project. */
export async function cleanupWorkerServer(proc: ChildProcess | undefined, tempDir: string, exitTimeoutMs = 10_000): Promise<void> {
  const ownedDir = resolve(tempDir)
  if (dirname(ownedDir) !== resolve(tmpdir()) || !/^sakka-e2e-w\d+-/.test(basename(ownedDir))) {
    throw new Error(`Refusing to remove a non-worker temp directory: ${tempDir}`)
  }
  let notExited: string | null = null
  if (proc?.pid && proc.exitCode === null && proc.signalCode === null) {
    const exited = await new Promise<boolean>(resolveExit => {
      const timeout = setTimeout(() => resolveExit(false), exitTimeoutMs)
      proc.once('exit', () => { clearTimeout(timeout); resolveExit(true) })
      proc.kill()
    })
    // On Windows kill() is TerminateProcess, which the process cannot refuse, so
    // only a driver (such as a firewall holding one of its connections) or a
    // debugger can keep it from exiting. Such a process may already have closed
    // its files, so removing the project is still attempted.
    if (!exited) {
      notExited = process.platform === 'win32'
        ? `Worker process ${proc.pid} did not exit within ${exitTimeoutMs}ms of TerminateProcess; a driver or debugger is holding it`
        : `Worker process ${proc.pid} did not exit within ${exitTimeoutMs}ms of SIGTERM`
    }
  }
  try {
    rmSync(ownedDir, { recursive: true, force: true })
  } catch (error) {
    if (!notExited) throw error
    notExited += `; temp project left at ${ownedDir}`
  }
  if (notExited) throw new Error(notExited)
}

export async function startWorkerServer(workerIndex: number): Promise<{ server: WorkerServer; proc: ChildProcess; tempDir: string }> {
  const port = await pickWorkerPort(workerIndex)
  const tempDir = mkdtempSync(join(tmpdir(), `sakka-e2e-w${workerIndex}-`))
  let proc: ChildProcess | undefined

  try {
    cpSync(join(ROOT, 'engine', 'scaffold'), tempDir, { recursive: true })
    writeFileSync(
      join(tempDir, 'sakka.toml'),
      `title = "Test Blog"\nbase_url = "http://localhost:${port}"\ndescription = "E2E worker ${workerIndex}"\n\n[git]\nenabled = true\n\n[server]\ndev_mode = true\n`,
    )
    // The frontend is rust_embed-compiled into the sakka binary at cargo-build
    // time (CmsAssets, ../web/dist/), so the served binary ignores any web/dist on
    // disk here — no copy needed; rebuild the binary to pick up frontend changes.

    const binary = findBinary()
    execSync(`"${binary}" build`, { cwd: tempDir, stdio: 'pipe' })

    proc = spawn(binary, ['serve', '-p', String(port)], { cwd: tempDir, stdio: 'pipe' })
    let spawnError: Error | null = null
    proc.on('error', error => { spawnError = error })
    // Mirror server logs to a per-worker file for 500 tracing.
    const log = createWriteStream(join(tmpdir(), `sakka-e2e-w${workerIndex}.log`))
    proc.stdout?.pipe(log)
    proc.stderr?.pipe(log)

    const baseURL = `http://localhost:${port}`
    await waitForServer(`${baseURL}/api/settings`, 30_000, () =>
      spawnError ?? (proc!.exitCode !== null || proc!.signalCode !== null
        ? new Error(`worker ${workerIndex}: server exited before startup`) : null))

    // First registration bootstraps an admin.
    const creds = { username: 'e2e_admin', password: 'e2e_password_123' }
    const regRes = await fetch(`${baseURL}/api/auth/register`, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(creds),
    })
    const adminId = ((await regRes.json().catch(() => null)) as { user?: { id: number } } | null)?.user?.id ?? 1

    const loginRes = await fetch(`${baseURL}/api/auth/login`, {
      method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(creds),
    })
    const sessionValue = (loginRes.headers.get('set-cookie') ?? '').match(/sakka_session=([^;]+)/)?.[1] ?? ''
    if (!sessionValue) throw new Error(`worker ${workerIndex}: login returned no session cookie`)

    const dbPath = join(tempDir, 'sakka.sqlite')
    runSqlite(dbPath, workerOperatorSql(adminId))
    const capabilities = await fetch(`${baseURL}/api/auth/capabilities`, {
      headers: { Cookie: `sakka_session=${sessionValue}` },
    })
    if (!capabilities.ok || (await capabilities.json() as { operator?: boolean }).operator !== true) {
      throw new Error(`worker ${workerIndex}: operator setup failed`)
    }

    // A system admin does not auto-author; grant a per-space writer role on the
    // scaffold space. The RBAC delegation ceiling (default 'editor') binds every
    // caller — even a system admin — so a 'space-admin' grant is refused until
    // the space's own role_ceiling setting is raised first (the engine's
    // capability-matrix contract). Raise it via the instance-admin endpoint.
    const ceilingRes = await fetch(`${baseURL}/api/admin/spaces/example/invite-policy`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json', Cookie: `sakka_session=${sessionValue}` },
      body: JSON.stringify({ role_ceiling: 'space-admin' }),
    })
    if (!ceilingRes.ok) {
      throw new Error(`worker ${workerIndex}: raise role ceiling failed: ${ceilingRes.status} ${await ceilingRes.text()}`)
    }

    const grantRes = await fetch(`${baseURL}/api/admin/spaces/example/permissions/${adminId}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json', Cookie: `sakka_session=${sessionValue}` },
      body: JSON.stringify({ role: 'space-admin' }),
    })
    if (!grantRes.ok) {
      // A silent grant failure poisons every write in the worker with 403s far
      // from the cause — fail the worker loudly here instead.
      throw new Error(`worker ${workerIndex}: space-admin grant failed: ${grantRes.status} ${await grantRes.text()}`)
    }

    return { server: { port, baseURL, sessionValue, adminId, dbPath }, proc, tempDir }
  } catch (error) {
    try { await cleanupWorkerServer(proc, tempDir) } catch (cleanupError) {
      console.error(`worker ${workerIndex}: startup cleanup failed`, cleanupError)
    }
    throw error
  }
}

export const test = base.extend<object, { perWorkerServer: WorkerServer }>({
  // Playwright parses this fixture's dependencies from the destructured first
  // param; the empty pattern is required even with zero dependencies.
  // eslint-disable-next-line no-empty-pattern
  perWorkerServer: [async ({}, use, workerInfo) => {
    const { server, proc, tempDir } = await startWorkerServer(workerInfo.workerIndex)
    _server = server
    try { await use(server) } finally {
      _server = null
      await cleanupWorkerServer(proc, tempDir)
    }
  }, { scope: 'worker', auto: true }],

  // Each test's page + request target this worker's own server, authenticated as
  // this worker's own admin session.
  baseURL: async ({ perWorkerServer }, use) => {
    await use(perWorkerServer.baseURL)
  },
  storageState: async ({ perWorkerServer }, use) => {
    await use({
      cookies: [{
        name: 'sakka_session', value: perWorkerServer.sessionValue,
        domain: 'localhost', path: '/', httpOnly: true, secure: false, sameSite: 'Strict', expires: -1,
      }],
      origins: [],
    })
  },

  // Fail any spec whose page logs an API contract-validation error. E2E
  // runs the release binary (prod-log mode), where a wrong or too-strict
  // schema degrades silently for users — this assertion is what makes it
  // loud in CI, for every page obtained via this fixture. A page built by
  // hand (e.g. browser.newContext().newPage(), bypassing this override
  // entirely — Playwright only instantiates fixtures a test destructures)
  // is not covered; see security.spec.ts for the one such site.
  page: async ({ page }, use) => {
    const violations: string[] = []
    page.on('console', msg => {
      if (isContractViolation(msg.type(), msg.text())) violations.push(msg.text())
    })
    await use(page)
    expect(violations, 'API contract validation errors during this spec').toEqual([])
  },
})

export { expect }
// Re-export the common Playwright types so specs can swap the whole
// `from '@playwright/test'` import to `from './fixtures'` in one line.
export type { Page, Locator, APIRequestContext, BrowserContext, Request, Route } from '@playwright/test'
