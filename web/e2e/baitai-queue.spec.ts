// Baitai admin queue page e2e — render, diagnostics, retry round-trip.
//
// Queue history is seeded directly for deterministic status coverage. Retry
// validation still uses an authoritative media manifest row, just like a real
// uploaded source.
//
// Tests run serially: each test navigates the same page and (in the retry
// test) mutates a row — the serial order keeps assertions deterministic.
import { execFileSync } from 'child_process'
import { test, expect, workerServer } from './fixtures'
import { seedBaitaiJobs } from './_helpers'

// Page route under the /_kanri/ SPA base.
const BAITAI = '/_kanri/admin/baitai'

// ── Seed data ─────────────────────────────────────────────────────────────────
//
// Five rows that cover every status and all media kinds:
//   1. done   avif image
//   2. pending jxl image
//   3. processing video (with recent claimed_at so elapsed renders)
//   4. failed video (3 attempts, full error_log, so diagnostics panel fills)
//   5. pending blender (frame/format/engine params)

const NOW = Math.floor(Date.now() / 1000)

const ERROR_LOG = JSON.stringify([
  {
    attempt: 1,
    at: NOW - 400,
    stage: 'probe',
    exit_code: 1,
    summary: 'Could not open input stream',
    log: 'ffmpeg version 6.0\n[error] Could not open input stream\nConversion failed!',
  },
  {
    attempt: 2,
    at: NOW - 300,
    stage: 'transcode',
    exit_code: 1,
    summary: 'libx264 can\'t encode 10-bit HEVC directly',
    log: 'ffmpeg version 6.0\n[error] libx264 can\'t encode 10-bit HEVC directly\nConversion failed!',
  },
  {
    attempt: 3,
    at: NOW - 200,
    stage: 'transcode',
    exit_code: 1,
    summary: 'libx264 can\'t encode 10-bit HEVC directly',
    log: 'ffmpeg version 6.0\n[error] Out of memory allocating 8388608 bytes\nlibx264 can\'t encode 10-bit HEVC directly\nConversion failed!',
  },
])

const SEED_JOBS = [
  {
    media_filename: 'example/photo-done.png',
    space: 'example',
    backend: 'local',
    kind: 'avif' as const,
    quality: 80,
    params_json: null,
    status: 'done' as const,
    progress: 100,
    attempts: 1,
    last_error: null,
    error_log: null,
    created_at: NOW - 3600,
    claimed_at: NOW - 3500,
    completed_at: NOW - 3490,
  },
  {
    media_filename: 'example/photo-pending.png',
    space: 'example',
    backend: 'local',
    kind: 'jxl' as const,
    quality: 80,
    params_json: null,
    status: 'pending' as const,
    progress: 0,
    attempts: 0,
    last_error: null,
    error_log: null,
    created_at: NOW - 600,
    claimed_at: null,
    completed_at: null,
  },
  {
    media_filename: 'example/clip-processing.mp4',
    space: 'example',
    backend: 'local',
    kind: 'video' as const,
    quality: 0,
    params_json: JSON.stringify({ normalize: true, optimize: true, crf: 23, av1: false, max_height: 1080 }),
    status: 'processing' as const,
    progress: 42,
    attempts: 1,
    last_error: null,
    error_log: null,
    created_at: NOW - 120,
    claimed_at: NOW - 90,   // claimed 90s ago → elapsed ~1:30
    completed_at: null,
  },
  {
    media_filename: 'example/clip-failed.mp4',
    space: 'example',
    backend: 'local',
    kind: 'video' as const,
    quality: 0,
    params_json: JSON.stringify({ normalize: true, optimize: true, crf: 23, av1: false, max_height: 1080 }),
    status: 'failed' as const,
    progress: 0,
    attempts: 3,
    last_error: "libx264 can't encode 10-bit HEVC directly",
    error_log: ERROR_LOG,
    created_at: NOW - 500,
    claimed_at: null,
    completed_at: null,
  },
  {
    media_filename: 'example/scene.blend',
    space: 'example',
    backend: 'local',
    kind: 'blender' as const,
    quality: 0,
    params_json: JSON.stringify({ frame: 1, format: 'png', engine: null }),
    status: 'pending' as const,
    progress: 0,
    attempts: 0,
    last_error: null,
    error_log: null,
    created_at: NOW - 60,
    claimed_at: null,
    completed_at: null,
  },
]

// All tests share the same worker and must see the same seeded rows.
// Serial mode ensures the retry test (which flips a row to pending) doesn't
// race against the filter/diagnostics tests.
test.describe('Baitai admin queue', { tag: '@heavy' }, () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(() => {
    // Legacy queue fixtures intentionally omit newer encoding metadata, but a
    // retry must still resolve the source through the authoritative manifest.
    execFileSync('sqlite3', [workerServer().dbPath], {
      input: `
        INSERT OR REPLACE INTO media
          (filename, content_type, size, sha256, uploaded_at, uploaded_by, backend, is_private)
        VALUES
          ('example/clip-failed.mp4', 'video/mp4', 0, '', ${NOW - 600}, NULL, 'local', 0);
      `,
    })
    // Seed all five jobs into the worker's SQLite DB before any test runs.
    seedBaitaiJobs(SEED_JOBS)
  })

  test.afterAll(() => {
    // The worker server is reused by later specs. Remove both the seeded
    // jobs and the manifest row that would appear in the Media page.
    const filenames = SEED_JOBS
      .map(job => `'${job.media_filename.replaceAll("'", "''")}'`)
      .join(', ')
    execFileSync('sqlite3', [workerServer().dbPath], {
      input: `BEGIN;
        DELETE FROM baitai_jobs WHERE media_filename IN (${filenames});
        DELETE FROM media WHERE filename = 'example/clip-failed.mp4';
        COMMIT;`,
    })
  })

  // ── Test 1: page render + filter pills ───────────────────────────────────────

  test('renders the queue table with filter pills showing correct counts', async ({ page }) => {
    await page.goto(BAITAI)

    // The page header title must be visible.
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })

    // The encoder-online pill must be present (offline in tests — no worker running).
    await expect(page.getByText('Encoder offline')).toBeVisible()

    // Wait for the table to load (loading placeholder disappears).
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // All five seeded rows must render (filter = All).
    await expect(page.locator('tbody tr[data-testid="baitai-row"], tbody tr:has(td:has(.font-mono))')).toHaveCount(5)

    // Filter pills: All (5), Failed (≥1).
    // The "All" pill shows the count inline as a sibling span.
    const allPill = page.locator('[aria-label="Filter by status"] button', { hasText: 'All' })
    await expect(allPill).toBeVisible()
    await expect(allPill.locator('span.tabular-nums')).toContainText('5')

    const failedPill = page.locator('[aria-label="Filter by status"] button', { hasText: 'Failed' })
    await expect(failedPill).toBeVisible()
    await expect(failedPill.locator('span.tabular-nums')).toContainText('1')

    // Connection plumbing is not labeled as encoder availability.
    await expect(page.getByText(/live ·/)).toHaveCount(0)
    await expect(page.getByText('Jobs can still be queued.', { exact: false })).toBeVisible()

  })

  // ── Test 2: status filter ─────────────────────────────────────────────────────

  test('filter by Failed shows only the failed row', async ({ page }) => {
    await page.goto(BAITAI)
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // Click "Failed" filter pill.
    const failedPill = page.locator('[aria-label="Filter by status"] button', { hasText: 'Failed' })
    await failedPill.click()
    await expect(failedPill).toHaveAttribute('aria-pressed', 'true')

    // Exactly one row visible: the failed video job.
    const rows = page.locator('tbody tr:has(td:has(.font-mono))')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('clip-failed.mp4')

    // The row has a "Retry" button.
    await expect(rows.first().getByRole('button', { name: 'Retry' })).toBeVisible()
  })

  // ── Test 3: detail panel — diagnostics for the failed job ─────────────────────

  test('detail panel shows diagnostics for the failed video job', async ({ page }) => {
    await page.goto(BAITAI)
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // Click the failed row to open the detail panel.
    const failedRow = page.locator('tbody tr:has(td:has(.font-mono)):has-text("clip-failed.mp4")')
    await failedRow.click()

    // Panel header: "Job detail" + status badge.
    await expect(page.getByText('Job detail')).toBeVisible()
    await expect(page.locator('.rounded-xl').filter({ hasText: 'failed' }).last()).toBeVisible()

    // Col 3: "Why it failed" section must be visible.
    await expect(page.getByText('Why it failed')).toBeVisible()

    // Exit code + stage badge (last attempt: exit 1, stage: transcode).
    // Use text content directly — the badge is the only element containing "exit".
    await expect(page.getByText(/exit \d+, stage:/)).toBeVisible()
    await expect(page.getByText(/exit \d+, stage:/)).toContainText('exit 1')
    await expect(page.getByText(/exit \d+, stage:/)).toContainText('stage: transcode')

    // Plain-language summary from the last attempt (the big <div> in "Why it failed").
    await expect(page.locator('div.text-sm.text-admin-fg.font-medium.mb-3')).toContainText(
      "libx264 can't encode 10-bit HEVC directly",
    )

    // Attempt timeline: all 3 entries visible.
    // The timeline section header says "Attempts: 3 of 3 (exhausted)".
    await expect(page.getByText(/Attempts: 3 of 3/)).toBeVisible()
    // Each entry has "Attempt N" as bold text inside the timeline.
    await expect(page.getByText('Attempt 1')).toBeVisible()
    await expect(page.getByText('Attempt 2')).toBeVisible()
    await expect(page.getByText('Attempt 3')).toBeVisible()

    // Full log block contains the sentinel string from the latest attempt.
    await expect(page.locator('pre.bg-slate-900')).toContainText('Conversion failed!')
  })

  // ── Test 4: retry round-trip ──────────────────────────────────────────────────

  test('retry resets the failed job to pending and the row badge updates', async ({ page }) => {
    await page.goto(BAITAI)
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // Filter to Failed so only the target row is visible.
    const failedPill = page.locator('[aria-label="Filter by status"] button', { hasText: 'Failed' })
    await failedPill.click()

    // Click the failed row to open the detail panel.
    const failedRow = page.locator('tbody tr:has(td:has(.font-mono)):has-text("clip-failed.mp4")')
    await failedRow.click()
    await expect(page.getByText('Why it failed')).toBeVisible()

    // Click "↻ Retry job" in the detail panel (more prominent than the table Retry).
    const retryBtn = page.getByRole('button', { name: /Retry job/ })
    const retryResp = page.waitForResponse(r =>
      r.url().includes('/baitai/jobs/') && r.url().includes('/retry') && r.request().method() === 'POST',
    )
    await retryBtn.click()
    await retryResp

    // After the page refetches, the job should no longer appear under "Failed".
    // The failed filter now shows 0 — the row disappears.
    await expect(page.locator('tbody tr:has(td:has(.font-mono)):has-text("clip-failed.mp4")')).not.toBeVisible({ timeout: 10_000 })

    // Verify via API: the job is now pending.
    const apiResp = await page.request.get('/api/admin/baitai/jobs?limit=50')
    expect(apiResp.ok()).toBe(true)
    const body = await apiResp.json() as { jobs: Array<{ media_filename: string; status: string }> }
    const job = body.jobs.find(j => j.media_filename === 'example/clip-failed.mp4')
    expect(job?.status).toBe('pending')
  })

  // ── Test 5: blender job — kind tag + detail panel chips ─────────────────────

  test('blender job appears with BLENDER kind tag and shows param chips in the detail panel', async ({ page }) => {
    await page.goto(BAITAI)
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // The blender row must be visible with a BLENDER kind tag.
    const blenderRow = page.locator('tbody tr:has(td:has(.font-mono)):has-text("scene.blend")')
    await expect(blenderRow).toBeVisible()
    await expect(blenderRow).toContainText('BLENDER')

    // Click the row to open the detail panel.
    await blenderRow.click()
    await expect(page.getByText('Job detail')).toBeVisible()

    // Encode settings section must appear with per-kind chips.
    await expect(page.getByText('Encode settings')).toBeVisible()

    // Each param key→value pair must render as a chip.
    await expect(page.locator('.flex.flex-wrap.gap-1\\.5').first().locator('span', { hasText: /Frame:/ })).toBeVisible()
    await expect(page.locator('.flex.flex-wrap.gap-1\\.5').first().locator('span', { hasText: /Output format:/ })).toBeVisible()

    // The kind filter "Blender" pill must exist and filter to just the blender row.
    await page.getByRole('button', { name: 'Filter by kind' }).click()
    await page.getByRole('option', { name: 'Blender', exact: true }).click()
    const rows = page.locator('tbody tr:has(td:has(.font-mono))')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('scene.blend')
  })

  // ── Test 6: dock toggle + preview toggle ──────────────────────────────────────

  test('dock right/bottom toggle changes layout, preview toggle hides media', async ({ page }) => {
    await page.setViewportSize({ width: 1600, height: 1000 })
    await page.goto(BAITAI)
    await expect(page.getByRole('heading', { name: 'Encoding' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading encoder queue...')).not.toBeVisible({ timeout: 10_000 })

    // Click any row to open the detail panel.
    const firstRow = page.locator('tbody tr:has(td:has(.font-mono))').first()
    await firstRow.click()
    await expect(page.getByText('Job detail')).toBeVisible()

    // ── Dock toggle ──────────────────────────────────────────────────────────

    const dockGroup = page.locator('[aria-label="Detail panel position"]')
    const dockRight = dockGroup.getByTitle('Dock right')
    const dockBottom = dockGroup.getByTitle('Dock bottom')

    // Click "Dock right" → the main content wrapper should be flex-row.
    await dockRight.click()
    await expect(dockRight).toHaveAttribute('aria-pressed', 'true')
    // The jobs table + panel wrapper switches between flex-row and flex-col.
    // It's a direct child of the .px-8 padding container; use that context.
    const innerWrapper = page.locator('.encoding-workspace')
    await expect(innerWrapper).toHaveClass(/flex-row/)

    // ── Preview toggle (performed while docked right, panel header is in-viewport) ───

    // Preview is on by default — the aspect-video preview area is visible.
    await expect(page.locator('.aspect-video')).toBeVisible()

    // The preview toggle button is in the panel header. When docked right, the
    // panel is beside the table and its header fits in the viewport.
    const previewToggle = page.locator('button[title="Hide preview"]')
    await expect(previewToggle).toBeVisible({ timeout: 5_000 })
    await previewToggle.click()

    // The preview-hidden state shows the "preview hidden" text.
    await expect(page.locator('.aspect-video span').filter({ hasText: 'preview hidden' })).toBeVisible()

    // Turn preview back on.
    const previewOnBtn = page.locator('button[title="Show preview"]')
    await previewOnBtn.click()
    await expect(page.locator('.aspect-video span').filter({ hasText: 'preview hidden' })).not.toBeVisible()

    // ── Switch to bottom dock ───────────────────────────────────────────────────

    await dockBottom.click()
    await expect(dockBottom).toHaveAttribute('aria-pressed', 'true')
    await expect(innerWrapper).toHaveClass(/flex-col/)
  })
})
