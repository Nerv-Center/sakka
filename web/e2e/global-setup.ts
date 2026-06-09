import { execSync, spawn, type ChildProcess } from 'child_process'
import { cpSync, mkdtempSync, writeFileSync, mkdirSync, existsSync, createWriteStream } from 'fs'
import { tmpdir } from 'os'
import { join, resolve, dirname } from 'path'
import { fileURLToPath } from 'url'

const __filename = fileURLToPath(import.meta.url)
const __dirname = dirname(__filename)

const PORT = 4445
const ROOT = resolve(__dirname, '../..')

let serverProcess: ChildProcess | null = null
let tempDir: string | null = null

export default async function globalSetup() {
  // 1. Create temp project from scaffold
  tempDir = mkdtempSync(join(tmpdir(), 'sakka-e2e-'))
  const scaffoldDir = join(ROOT, 'engine', 'scaffold')
  cpSync(scaffoldDir, tempDir, { recursive: true })

  // Write a concrete sakka.toml with a proper base_url so WebAuthn RP
  // initialisation succeeds (hostname is required for the RP ID).
  // dev_mode = true opts into the unauthenticated __dev__ admin fallback —
  // required when api_token_hash is absent (test setup doesn't configure one).
  writeFileSync(
    join(tempDir, 'sakka.toml'),
    `title = "Test Blog"\nbase_url = "http://localhost:${PORT}"\ndescription = "E2E test blog"\n\n[git]\nenabled = true\n\n[server]\ndev_mode = true\n`,
  )

  // 2. Copy web/dist into the temp project so CMS is served
  const webDist = join(ROOT, 'web', 'dist')
  const targetDist = join(tempDir, 'web', 'dist')
  mkdirSync(join(tempDir, 'web'), { recursive: true })
  cpSync(webDist, targetDist, { recursive: true })

  // 3. Build the project first (creates public/ output)
  const binary = findBinary()
  execSync(`"${binary}" build`, { cwd: tempDir, stdio: 'pipe' })

  // 4. Start the server
  serverProcess = spawn(binary, ['serve', '-p', String(PORT)], {
    cwd: tempDir,
    stdio: 'pipe',
  })

  // Mirror the server's stdout+stderr to a stable file (outside the temp dir,
  // so it survives teardown) — when a test fails with a 500, the server-side
  // error is traceable here.
  const serverLogPath = join(tmpdir(), 'sakka-e2e-server.log')
  const serverLog = createWriteStream(serverLogPath)
  serverProcess.stdout?.pipe(serverLog)
  serverProcess.stderr?.pipe(serverLog)
  process.env.TEST_SERVER_LOG = serverLogPath

  // Store for teardown
  process.env.TEST_PORT = String(PORT)
  process.env.TEST_TEMP_DIR = tempDir
  process.env.TEST_SERVER_PID = String(serverProcess.pid)

  // 5. Wait for server to be ready
  await waitForServer(`http://localhost:${PORT}/api/settings`, 15_000)

  // 6. Bootstrap an admin user and store the session token in Playwright's
  //    storage state so every test context starts already logged in.
  //    The first registration is always allowed (bootstrap) and becomes admin.
  const BASE = `http://localhost:${PORT}/api`
  const CREDS = { username: 'e2e_admin', password: 'e2e_password_123' }

  const regRes = await fetch(`${BASE}/auth/register`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(CREDS),
  })
  const adminId =
    ((await regRes.json().catch(() => null)) as { user?: { id: number } } | null)?.user?.id ?? 1

  const loginRes = await fetch(`${BASE}/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(CREDS),
  })

  // Extract the session cookie from the Set-Cookie header.
  const setCookie = loginRes.headers.get('set-cookie') ?? ''
  const match = setCookie.match(/sakka_session=([^;]+)/)
  const sessionValue = match?.[1] ?? ''
  if (!sessionValue) {
    throw new Error('Login response did not include a sakka_session cookie')
  }

  // Playwright storage state: inject session cookie so all test pages start
  // authenticated. This replaces the old localStorage token injection.
  const authDir = join(__dirname, '.auth')
  mkdirSync(authDir, { recursive: true })
  writeFileSync(
    join(authDir, 'state.json'),
    JSON.stringify({
      cookies: [
        {
          name: 'sakka_session',
          value: sessionValue,
          domain: 'localhost',
          path: '/',
          httpOnly: true,
          secure: false,
          sameSite: 'Strict',
          expires: -1,
        },
      ],
      origins: [],
    }),
  )

  // The bootstrap admin is a SYSTEM admin, which does not auto-author in a space
  // (require_space_write is per-space). Grant a per-space writer role on the
  // scaffold space so the editor/content e2e can seed and edit posts.
  await fetch(`${BASE}/admin/spaces/example/permissions/${adminId}`, {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json', Cookie: `sakka_session=${sessionValue}` },
    body: JSON.stringify({ role: 'space-admin' }),
  }).catch(() => {})
}

function findBinary(): string {
  // Try common cargo target locations
  const candidates = [
    join(ROOT, 'target', 'release', 'sakka.exe'),
    join(ROOT, 'target', 'release', 'sakka'),
    join(ROOT, 'target', 'debug', 'sakka.exe'),
    join(ROOT, 'target', 'debug', 'sakka'),
  ]

  // Also check CARGO_TARGET_DIR or custom target dir
  const envTarget = process.env.CARGO_TARGET_DIR
  if (envTarget) {
    candidates.unshift(
      join(envTarget, 'release', 'sakka.exe'),
      join(envTarget, 'release', 'sakka'),
    )
  }

  // Check for ephemeral target dir (Windows with ramdisk)
  const ephemeralTarget = 'R:/Temp/Rust_Ephemeral_Environment/target'
  candidates.unshift(
    join(ephemeralTarget, 'release', 'sakka.exe'),
    join(ephemeralTarget, 'release', 'sakka'),
  )

  for (const c of candidates) {
    if (existsSync(c)) return c
  }

  // Fallback: build and use debug
  execSync('cargo build', { cwd: ROOT, stdio: 'inherit' })
  for (const c of candidates) {
    if (existsSync(c)) return c
  }
  throw new Error('Could not find sakka binary')
}

async function waitForServer(url: string, timeoutMs: number) {
  const start = Date.now()
  while (Date.now() - start < timeoutMs) {
    try {
      const res = await fetch(url)
      if (res.ok) return
    } catch {
      // not ready yet
    }
    await new Promise(r => setTimeout(r, 200))
  }
  throw new Error(`Server did not start within ${timeoutMs}ms`)
}
