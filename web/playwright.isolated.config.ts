import { defineConfig } from '@playwright/test'
import { cpus } from 'os'

// Per-worker server isolation (see e2e-isolated/fixtures.ts). There is NO shared
// server and NO global-setup — each worker spawns its own sakka.exe with its own
// DB + built site. Because nothing is shared, we can run far past the
// shared-server's ~2-4 worker ceiling. Override on the CLI: `--workers=N`.
const workers = Math.min(8, Math.max(2, cpus().length - 2))

export default defineConfig({
  testDir: './e2e-isolated',
  timeout: 90_000, // first test per worker pays the fixture's build+spawn+bootstrap
  retries: 0,
  fullyParallel: true,
  workers,
  use: {
    headless: true,
    // baseURL + storageState are provided per-worker by the fixture.
  },
  projects: [{ name: 'chromium', use: { browserName: 'chromium' } }],
})
