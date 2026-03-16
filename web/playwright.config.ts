import { defineConfig } from '@playwright/test'

export default defineConfig({
  testDir: './e2e',
  timeout: 30_000,
  retries: 0,
  fullyParallel: true,
  workers: 4,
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
