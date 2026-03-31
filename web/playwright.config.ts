import { defineConfig } from '@playwright/test'
import { cpus } from 'os'

// Scale workers to available CPU — each worker + server needs ~2 cores
// for preview compilations to not 504 under load.
const CORES_PER_WORKER = 4
const MAX_WORKERS = 4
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
