import { execSync, spawn, type ChildProcess } from 'child_process'
import { cpSync, mkdtempSync, writeFileSync, mkdirSync, existsSync } from 'fs'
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
  writeFileSync(
    join(tempDir, 'sakka.toml'),
    `title = "Test Blog"\nbase_url = "http://localhost:${PORT}"\ndescription = "E2E test blog"\n\n[git]\nenabled = true\n\n[security]\nallow_custom_js = true\n`,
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

  await fetch(`${BASE}/auth/register`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(CREDS),
  })

  const loginRes = await fetch(`${BASE}/auth/login`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(CREDS),
  })
  const { token } = await loginRes.json() as { token: string }

  // 7. Create fixture posts used by multiple specs.  Done here (zero
  //    contention) rather than in beforeAll (races with 250 parallel tests).
  const authHeaders = { 'Content-Type': 'application/json', Authorization: `Bearer ${token}` }
  const fixtures = [
    {
      slug: 'spoiler-preview-test',
      title: 'Spoiler Preview Test',
      body: '#import "sakka.typ": spoiler\n\nText before #spoiler(style: "redacted")[secret text] text after.\n\n#spoiler[Blur content here.]\n',
    },
    {
      slug: 'block-drag-test',
      title: 'Block Drag Test',
      body: '#import "sakka.typ": spoiler\n\n= First Section\n\nParagraph under first.\n\n= Second Section\n\nParagraph under second.\n',
    },
  ]
  for (const fix of fixtures) {
    // Clean any leftovers
    await fetch(`${BASE}/spaces/example/general/posts/${fix.slug}`, { method: 'DELETE', headers: authHeaders }).catch(() => {})
    await fetch(`${BASE}/trash/example/general/${fix.slug}`, { method: 'DELETE', headers: authHeaders }).catch(() => {})
    await fetch(`${BASE}/spaces/example/general/posts`, {
      method: 'POST', headers: authHeaders,
      body: JSON.stringify({ title: fix.title, slug: fix.slug, body: fix.body, draft: false }),
    })
  }

  // Playwright storage state: inject sakka_token into localStorage for the
  // test origin so all test pages start authenticated.
  const authDir = join(__dirname, '.auth')
  mkdirSync(authDir, { recursive: true })
  writeFileSync(
    join(authDir, 'state.json'),
    JSON.stringify({
      cookies: [],
      origins: [
        {
          origin: `http://localhost:${PORT}`,
          localStorage: [{ name: 'sakka_token', value: token }],
        },
      ],
    }),
  )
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
