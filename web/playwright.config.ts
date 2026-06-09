import { defineConfig } from '@playwright/test'
import { cpus } from 'os'

// The whole suite shares ONE test server (spawned in global-setup), so high
// parallelism makes preview compilations 504 and cascades toBeVisible
// timeouts. Cap at 2 workers; still scaled down further on low-core machines.
const CORES_PER_WORKER = 4
const MAX_WORKERS = 2
const cores = cpus().length
const workers = Math.min(MAX_WORKERS, Math.max(1, Math.floor(cores / CORES_PER_WORKER)))

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  retries: 0,
  fullyParallel: true,
  workers,
  use: {
    baseURL: `http://localhost:${process.env.TEST_PORT || 4445}`,
    headless: true,
    storageState: './e2e/.auth/state.json',
  },
  globalSetup: './e2e/global-setup.ts',
  globalTeardown: './e2e/global-teardown.ts',
  projects: [
    { name: 'chromium', use: { browserName: 'chromium' } },
  ],
})
