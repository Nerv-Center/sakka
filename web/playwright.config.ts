import { defineConfig } from '@playwright/test'
import { cpus } from 'os'

// Per-worker server isolation (e2e/fixtures.ts): each worker spawns its OWN
// sakka.exe with its own DB + built site, so nothing is shared between workers.
// That removes the cross-worker contention that made the shared single server
// 504 above ~4 workers and rotate flakes, so we can run far higher. There is no
// globalSetup / global storageState / global baseURL — the per-worker fixture
// provides baseURL + storageState. Override workers on the CLI: `--workers=N`.
// Each worker is a full server + browser + initial site build, and the
// build-heavy specs spike CPU — so budget ~4 cores per worker. Packing tighter
// starves a worker badly enough that its page (and the reader-search modal) goes
// ~100x slower and times out. Override on the CLI: `--workers=N`.
const workers = Math.min(5, Math.max(2, Math.floor(cpus().length / 4)))

export default defineConfig({
  testDir: './e2e',
  timeout: 120_000, // the first test per worker pays the fixture's build+spawn+bootstrap
  // The shared-state rotating flakes are gone (per-worker isolation fixed them
  // architecturally). One retry absorbs only the irreducible environmental
  // variance — a worker briefly CPU-starved by a sibling's build spike, slowing
  // its page enough to time out. The test passes alone and on retry; this is not
  // masking a spec bug or shared state.
  retries: 1,
  fullyParallel: true,
  workers,
  use: {
    headless: true,
  },
  projects: [
    { name: 'chromium', use: { browserName: 'chromium' } },
  ],
})
