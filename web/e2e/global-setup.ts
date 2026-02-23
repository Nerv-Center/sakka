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

  // Write a concrete sakka.toml (scaffold has template placeholder)
  writeFileSync(
    join(tempDir, 'sakka.toml'),
    `title = "Test Blog"\nbase_url = ""\ndescription = "E2E test blog"\n\n[git]\nenabled = true\n`,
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
  const ephemeralTarget = 'R:\\Temp\\Rust_Ephemeral_Environment\\target'
  candidates.unshift(
    join(ephemeralTarget, 'release', 'sakka.exe'),
    join(ephemeralTarget, 'release', 'sakka'),
  )

  for (const c of candidates) {
    if (existsSync(c)) return c
  }

  // Fallback: build and use debug
  execSync('cargo build', { cwd: join(ROOT, 'engine'), stdio: 'inherit' })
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
