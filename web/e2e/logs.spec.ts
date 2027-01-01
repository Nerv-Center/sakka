// Unified Logs page e2e — merged feed render, severity filter and category
// tabs, row expansion, and the firewall row's move-to-allowlist round-trip.
//
// Seeds one row per source so every assertion is grounded in real data
// instead of rows a sibling spec sharing this worker's server might leave
// behind:
//   - audit:    a real admin write (raiseRoleCeiling) — audit rows only come
//               from handlers that call sakka_db::audit::log, and
//               firewall_handler::add_allowlist (the obvious pick) does NOT
//               call it, so this reuses the one endpoint already proven to
//               log an entry (space_invite_policy_handler::set_invite_policy,
//               action SPACE_CEILING_UPDATE) instead.
//   - encode:   seedBaitaiJobs with a terminal status.
//   - firewall: seedConnectionLog (new helper in _helpers.ts) — a raw INSERT
//               into the separate firewall.sqlite, columns verified against
//               firewall-migrations-sqlite/0002_connection_log.sql.
//   - honeypot: seedHoneypotHits (new helper in _helpers.ts) — a raw INSERT
//               into the main DB, columns verified against
//               migrations-sqlite/0030_honeypot_hits.sql.
import { test, expect } from './fixtures'
import { seedBaitaiJobs, seedConnectionLog, seedHoneypotHits, raiseRoleCeiling } from './_helpers'

const LOGS = '/_kanri/admin/logs'

// TEST-NET-2 (198.51.100.0/24, RFC 5737) — distinct from the TEST-NET-3
// range firewall.spec.ts already uses for its own allowlist round-trip, so
// the two specs can never collide on an IP even when they share a worker.
const FIREWALL_IP = '198.51.100.77'
const HONEYPOT_IP = '198.51.100.88'
const ENCODE_FILE = 'example/logs-e2e-encode-failed.mp4'

test.describe('Unified Logs page', () => {
  test.describe.configure({ mode: 'serial' })

  test.beforeAll(async () => {
    // Audit: idempotent re-raise of the ceiling the worker bootstrap already
    // set to 'space-admin' for the 'example' space — a genuine admin write
    // that logs a fresh SPACE_CEILING_UPDATE row, and safe to repeat because
    // it writes the SAME value already in effect, so it can never
    // destabilize a sibling spec file sharing this worker's server.
    await raiseRoleCeiling('example', 'space-admin')

    // Encode: only terminal-status jobs surface in the encode log category.
    seedBaitaiJobs([{
      media_filename: ENCODE_FILE,
      space: 'example',
      backend: 'local',
      kind: 'video',
      quality: 0,
      params_json: null,
      status: 'failed',
      progress: 0,
      attempts: 2,
      last_error: 'e2e seeded failure',
      error_log: null,
      created_at: Math.floor(Date.now() / 1000) - 120,
      claimed_at: null,
      // The newest time, so the row is on the first page of 50 whatever the
      // other specs of this worker have just logged.
      completed_at: Math.floor(Date.now() / 1000),
    }])

    // Firewall: reason 'reputation' maps to 'error' and carries the move-to-allowlist action.
    const nowIso = new Date().toISOString().replace(/\.\d{3}Z$/, 'Z')
    seedConnectionLog([{
      ip: FIREWALL_IP,
      reason: 'reputation',
      score: 92,
      provider: 'e2e-test-provider',
      country: 'DE',
      hits: 3,
      first_seen: nowIso,
      last_seen: nowIso,
    }])

    // Honeypot: rounds out all four categories and provides an unblock action.
    seedHoneypotHits([{
      ip: HONEYPOT_IP,
      user_agent: 'e2e-test-bot/1.0',
      hits: 5,
    }])
  })

  // ── Test 1: page render — a row from every seeded source ────────────────────

  test('renders the merged feed with a row from every seeded source', async ({ page }) => {
    await page.goto(LOGS)
    await expect(page.getByRole('heading', { name: 'Logs' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading logs...')).not.toBeVisible({ timeout: 10_000 })

    await expect(page.locator('[data-row-key]').filter({ hasText: FIREWALL_IP })).toBeVisible()
    await expect(page.locator('[data-row-key]').filter({ hasText: HONEYPOT_IP })).toBeVisible()
    await expect(page.locator('[data-row-key]').filter({ hasText: ENCODE_FILE })).toBeVisible()
    // The worker bootstrap raises this same ceiling once already, plus our
    // own beforeAll call above — at least one row is guaranteed, hence .first().
    await expect(page.locator('[data-row-key]').filter({ hasText: 'Changed the role ceiling of space example' }).first()).toBeVisible()

    // Only severity and time window use dropdowns; the tabs are the only category control.
    await expect(page.locator('.select-trigger')).toHaveCount(2)
    await expect(page.locator('[data-testid^="logs-tab-"]')).toHaveCount(5)
  })

  // ── Test 2: severity dropdown + category tabs, AND semantics ──────────

  test('severity and the category tabs narrow the feed with AND semantics', async ({ page }) => {
    await page.goto(LOGS)
    await expect(page.getByRole('heading', { name: 'Logs' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading logs...')).not.toBeVisible({ timeout: 10_000 })

    const rows = page.locator('[data-row-key]')
    // Search narrows to just the seeded firewall row so every count below is
    // exact regardless of what a sibling spec sharing this worker's DB
    // leaves behind (the audit/encode categories are not immune to that).
    await page.getByTestId('filter-search').fill(FIREWALL_IP)
    await expect(rows).toHaveCount(1)

    const severityTrigger = page.locator('.select-trigger').nth(0)

    // Severity=Warning excludes it — reason 'reputation' maps to 'error'.
    await severityTrigger.click()
    await page.getByTestId('ms-option').filter({ hasText: 'Warning' }).click()
    await severityTrigger.click() // close
    await expect(rows).toHaveCount(0)
    await expect(page.getByTestId('log-empty')).toBeVisible()

    // Switch to severity=Error -> the row reappears.
    await severityTrigger.click()
    await page.getByTestId('ms-option').filter({ hasText: 'Warning' }).click() // untoggle
    await page.getByTestId('ms-option').filter({ hasText: 'Error' }).click()   // toggle on
    await severityTrigger.click() // close
    await expect(rows).toHaveCount(1)

    // Category=Honeypot excludes it even though severity still matches —
    // proves the two dimensions compose with AND, not just each in isolation.
    await page.getByTestId('logs-tab-honeypot').click()
    await expect(rows).toHaveCount(0)

    // Category=Firewall -> the row reappears.
    await page.getByTestId('logs-tab-firewall').click()
    await expect(rows).toHaveCount(1)
    await expect(rows).toContainText(FIREWALL_IP)
  })

  test('category tabs show one category at a time by keyboard and All resets it', async ({ page }, testInfo) => {
    await page.emulateMedia({ colorScheme: 'dark' })
    await page.setViewportSize({ width: 493, height: 1000 })
    await page.goto(LOGS)
    const all = page.getByTestId('logs-tab-all')
    const audit = page.getByTestId('logs-tab-audit')
    const firewall = page.getByTestId('logs-tab-firewall')
    await expect(all).toHaveAttribute('aria-selected', 'true')
    await all.focus()
    await page.keyboard.press('ArrowRight')
    await expect(audit).toHaveAttribute('aria-selected', 'true')
    await page.keyboard.press('ArrowRight')
    await expect(firewall).toHaveAttribute('aria-selected', 'true')
    await expect(audit).toHaveAttribute('aria-selected', 'false')
    await expect(page).toHaveURL(/category=firewall/)
    await expect(page.locator('[data-row-key]').filter({ hasText: FIREWALL_IP })).toBeVisible()
    await expect(page.locator('[data-row-key]').filter({ hasText: ENCODE_FILE })).toHaveCount(0)
    await page.screenshot({ path: testInfo.outputPath('logs-category-tabs.png') })
    await all.click()
    await expect(all).toHaveAttribute('aria-selected', 'true')
    await expect(firewall).toHaveAttribute('aria-selected', 'false')
    await expect(page).toHaveURL(/\/admin\/logs$/)
    await expect(page.locator('[data-row-key]').filter({ hasText: ENCODE_FILE })).toBeVisible()
  })

  // ── Test 3: row expansion reveals detail fields ──────────────────────────────

  test('expanding the firewall row reveals its detail fields and action', async ({ page }) => {
    await page.goto(LOGS)
    await expect(page.getByRole('heading', { name: 'Logs' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading logs...')).not.toBeVisible({ timeout: 10_000 })

    await page.getByTestId('filter-search').fill(FIREWALL_IP)
    const row = page.locator('[data-row-key]')
    await expect(row).toHaveCount(1)
    await expect(row).toHaveAttribute('aria-expanded', 'false')

    // Collapsed: the detail region doesn't exist yet (v-if unmounts it, not
    // just hides it) — the shared detail region inside the expanded table row.
    const detail = page.locator('[data-testid="log-detail"]')
    await expect(detail).toHaveCount(0)

    await row.click()
    await expect(row).toHaveAttribute('aria-expanded', 'true')

    await expect(detail).toBeVisible()
    await expect(detail).toContainText('reputation')
    await expect(detail).toContainText('92')
    await expect(detail).toContainText('e2e-test-provider')
    await expect(detail.getByTestId('log-action')).toHaveText('Move to allowlist')
  })

  // Column widths follow the timestamp text, so any cell boundary can sit at
  // the row's centre, where test 3 clicks. A click on a boundary must reach
  // the row: a gap between cells belongs to the table, not to the row.
  test('a click on the boundary between two cells toggles the row', async ({ page }) => {
    await page.goto(LOGS)
    await expect(page.getByRole('heading', { name: 'Logs' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading logs...')).not.toBeVisible({ timeout: 10_000 })

    await page.getByTestId('filter-search').fill(FIREWALL_IP)
    const row = page.locator('[data-row-key]')
    await expect(row).toHaveCount(1)
    await expect(row).toHaveAttribute('aria-expanded', 'false')

    const cells = row.locator('td')
    const count = await cells.count()
    expect(count).toBeGreaterThan(1)
    let expanded = false
    for (let i = 0; i < count - 1; i++) {
      // Measured before every click: opening the detail row can move the columns.
      const left = (await cells.nth(i).boundingBox())!
      const right = (await cells.nth(i + 1).boundingBox())!
      await page.mouse.click((left.x + left.width + right.x) / 2, left.y + left.height / 2)
      expanded = !expanded
      await expect(row, `click between cells ${i + 1} and ${i + 2}`).toHaveAttribute('aria-expanded', String(expanded))
    }
  })

  // ── Test 4: move-to-allowlist round-trip ─────────────────────────────────────

  test('move-to-allowlist removes the firewall row and adds the IP to the allowlist', async ({ page }) => {
    // Defensive cleanup: allowlist.ip is UNIQUE, so a prior failed attempt or
    // a Playwright retry re-running this test would 500 on a second insert —
    // the same guard firewall.spec.ts uses before its own allowlist add.
    await page.request.delete(`/api/admin/firewall/allowlist/${FIREWALL_IP}`).catch(() => {})

    await page.goto(LOGS)
    await expect(page.getByRole('heading', { name: 'Logs' })).toBeVisible({ timeout: 15_000 })
    await expect(page.getByText('Loading logs...')).not.toBeVisible({ timeout: 10_000 })

    await page.getByTestId('filter-search').fill(FIREWALL_IP)
    const row = page.locator('[data-row-key]')
    await expect(row).toHaveCount(1)
    await row.click()

    const actionBtn = page.locator('[data-testid="log-detail"]').getByTestId('log-action')
    const moveResp = page.waitForResponse(r =>
      r.url().includes('/firewall/move-to-allow') && r.request().method() === 'POST',
    )
    await actionBtn.click()
    const resp = await moveResp
    expect(resp.ok()).toBe(true)

    // Optimistic drop — the row leaves the feed without a refetch, and no
    // action-error banner appears.
    await expect(row).toHaveCount(0)
    await expect(page.getByTestId('logs-action-error')).toHaveCount(0)

    // Verify via API: the IP actually landed in the allowlist (persistence,
    // not just the client-side optimistic removal).
    const allowRes = await page.request.get('/api/admin/firewall/allowlist')
    expect(allowRes.ok()).toBe(true)
    const allowed = await allowRes.json() as { entries: Array<{ ip: string }> }
    expect(allowed.entries.some(e => e.ip === FIREWALL_IP)).toBe(true)
  })
})

test.describe('Logs pages', () => {
  test.describe.configure({ mode: 'serial' })

  const PAGED_LOGS = LOGS + '?category=honeypot&search=e2e-paging'
  const AGENT = 'e2e-paging/1.0'
  const ROWS = '[data-row-key]'
  const NEWEST = '198.51.100.159'
  const OLDEST = '198.51.100.100'
  const AFTER_OPEN = '198.51.100.160'

  test.beforeAll(() => {
    const start = Math.floor(Date.now() / 1000) - 600
    seedHoneypotHits(Array.from({ length: 60 }, (_, index) => ({
      ip: '198.51.100.' + (100 + index), user_agent: AGENT,
      first_seen: start + index, last_seen: start + index,
    })))
  })

  test('page 2 shows older entries than page 1', async ({ page }) => {
    await page.goto(PAGED_LOGS)
    const rows = page.locator(ROWS)
    await expect(rows).toHaveCount(50)
    await expect(rows.first()).toContainText(NEWEST)
    await expect(page.getByText('1–50 of 60 log entries')).toBeVisible()
    const firstKeys = await rows.evaluateAll(elements => elements.map(element => element.getAttribute('data-row-key')))
    await page.getByRole('button', { name: 'Next page' }).click()
    await expect(rows).toHaveCount(10)
    await expect(rows.last()).toContainText(OLDEST)
    const secondKeys = await rows.evaluateAll(elements => elements.map(element => element.getAttribute('data-row-key')))
    expect(secondKeys.filter(key => firstKeys.includes(key))).toEqual([])
  })

  test('changing the severity goes back to page 1', async ({ page }) => {
    await page.goto(PAGED_LOGS)
    const rows = page.locator(ROWS)
    await page.getByRole('button', { name: 'Next page' }).click()
    await expect(rows).toHaveCount(10)
    await page.locator('.select-trigger').first().click()
    await page.getByTestId('ms-option').filter({ hasText: 'Warning' }).click()
    await expect(page.getByText('Page 1 of 2')).toBeVisible()
    await expect(rows.first()).toContainText(NEWEST)
  })

  test('an entry added after opening an oldest-first list appears only in a fresh list', async ({ page }) => {
    await page.goto(PAGED_LOGS)
    const rows = page.locator(ROWS)
    await expect(rows).toHaveCount(50)
    await page.getByRole('button', { name: 'Time', exact: true }).click()
    await expect(rows.first()).toContainText(OLDEST)
    const firstKeys = await rows.evaluateAll(elements => elements.map(element => element.getAttribute('data-row-key')))
    // The test runner and worker server share a clock. Wait for a later whole
    // second than the opened list, as the database stores honeypot times in seconds.
    const openedAtSecond = Math.floor(Date.now() / 1000)
    await expect.poll(() => Math.floor(Date.now() / 1000)).toBeGreaterThan(openedAtSecond)
    const timestamp = Math.floor(Date.now() / 1000)
    seedHoneypotHits([{ ip: AFTER_OPEN, user_agent: AGENT, first_seen: timestamp, last_seen: timestamp }])
    await page.getByRole('button', { name: 'Next page' }).click()
    await expect(rows).toHaveCount(10)
    await expect(rows.last()).toContainText(NEWEST)
    const secondKeys = await rows.evaluateAll(elements => elements.map(element => element.getAttribute('data-row-key')))
    expect(secondKeys.filter(key => firstKeys.includes(key))).toEqual([])
    expect(secondKeys).not.toContain('honeypot:' + AFTER_OPEN)

    await page.reload()
    await expect(page.getByText('1–50 of 61 log entries')).toBeVisible()
    await expect(rows.first()).toContainText(AFTER_OPEN)
  })
})
