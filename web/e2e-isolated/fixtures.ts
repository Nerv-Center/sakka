// Per-worker server isolation for the e2e suite.
//
// Mirrors what the Rust integration tests already do (a fresh in-memory DB +
// router per test, via tower::oneshot) — but at the WORKER level, since a real
// browser needs a real HTTP server + built site, too heavy to spin per test.
//
// Each Playwright worker gets its OWN sakka.exe on its own port, with its own
// temp project (DB + content + built static site) and its own admin session.
// No two workers share a database or a built site, so one worker's `/api/build`
// can never corrupt another worker's search-index read — the root cause of the
// shared-server rotating flakes.
import { test as base, expect } from '@playwright/test'
import { execSync, spawn, type ChildProcess } from 'child_process'
import { cpSync, mkdtempSync, writeFileSync, mkdirSync, rmSync, existsSync } from 'fs'
import { tmpdir } from 'os'
import { join, resolve, dirname } from 'path'
import { fileURLToPath } from 'url'

const __dirname = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(__dirname, '../..')
const PORT_BASE = 4700

export interface WorkerServer {
  port: number
  baseURL: string
  sessionValue: string
  adminId: number
}

function findBinary(): string {
  const candidates = [
    'R:/Temp/Rust_Ephemeral_Environment/target/release/sakka.exe',
    'R:/Temp/Rust_Ephemeral_Environment/target/release/sakka',
    join(ROOT, 'target', 'release', 'sakka.exe'),
    join(ROOT, 'target', 'release', 'sakka'),
  ]
  const envTarget = process.env.CARGO_TARGET_DIR
  if (envTarget) candidates.unshift(join(envTarget, 'release', 'sakka.exe'), join(envTarget, 'release', 'sakka'))
  for (const c of candidates) if (existsSync(c)) return c
  throw new Error('Could not find a release sakka binary (build it: just release)')
}

async function waitForServer(url: string, timeoutMs: number) {
  const start = Date.now()
  while (Date.now() - start < timeoutMs) {
    try { const res = await fetch(url); if (res.ok) return } catch { /* not ready */ }
    await new Promise(r => setTimeout(r, 150))
  }
  throw new Error(`Server did not start within ${timeoutMs}ms at ${url}`)
}

async function startWorkerServer(workerIndex: number): Promise<{ server: WorkerServer; proc: ChildProcess; tempDir: string }> {
  const port = PORT_BASE + workerIndex
  const tempDir = mkdtempSync(join(tmpdir(), `sakka-e2e-w${workerIndex}-`))

  cpSync(join(ROOT, 'engine', 'scaffold'), tempDir, { recursive: true })
  writeFileSync(
    join(tempDir, 'sakka.toml'),
    `title = "Test Blog"\nbase_url = "http://localhost:${port}"\ndescription = "E2E worker ${workerIndex}"\n\n[git]\nenabled = true\n\n[server]\ndev_mode = true\n`,
  )
  mkdirSync(join(tempDir, 'web'), { recursive: true })
  cpSync(join(ROOT, 'web', 'dist'), join(tempDir, 'web', 'dist'), { recursive: true })

  const binary = findBinary()
  execSync(`"${binary}" build`, { cwd: tempDir, stdio: 'pipe' })

  const proc = spawn(binary, ['serve', '-p', String(port)], { cwd: tempDir, stdio: 'pipe' })
  const baseURL = `http://localhost:${port}`
  await waitForServer(`${baseURL}/api/settings`, 30_000)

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

  // A system admin does not auto-author; grant a per-space writer role on the scaffold space.
  await fetch(`${baseURL}/api/admin/spaces/example/permissions/${adminId}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json', Cookie: `sakka_session=${sessionValue}` },
    body: JSON.stringify({ role: 'space-admin' }),
  }).catch(() => {})

  return { server: { port, baseURL, sessionValue, adminId }, proc, tempDir }
}

export const test = base.extend<object, { workerServer: WorkerServer }>({
  workerServer: [async ({}, use, workerInfo) => {
    const { server, proc, tempDir } = await startWorkerServer(workerInfo.workerIndex)
    await use(server)
    try { proc.kill() } catch { /* already gone */ }
    try { rmSync(tempDir, { recursive: true, force: true }) } catch { /* best effort */ }
  }, { scope: 'worker' }],

  // Each test's page + request target this worker's own server, authenticated as
  // this worker's own admin session.
  baseURL: async ({ workerServer }, use) => {
    await use(workerServer.baseURL)
  },
  storageState: async ({ workerServer }, use) => {
    await use({
      cookies: [{
        name: 'sakka_session', value: workerServer.sessionValue,
        domain: 'localhost', path: '/', httpOnly: true, secure: false, sameSite: 'Strict', expires: -1,
      }],
      origins: [],
    })
  },
})

export { expect }
