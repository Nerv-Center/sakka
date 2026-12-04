// Firewall redesign e2e — three tabs (Dashboard/Rules/Automated) sharing one
// page component, instant-apply everywhere (no SaveFooter), a three-state
// hero (OFF / NOT PROTECTING / PROTECTED), and a lazily-loaded Rules list.
//
// Every test sets its own preconditions via direct API calls before driving
// the UI (rather than relying on a previous test's leftover mutation) so the
// file tolerates Playwright's own retry (config: retries: 1) and doesn't
// silently depend on declaration order beyond what's noted per-test. `mode:
// 'serial'` still applies: several tests share this worker's one DB and would
// race each other's mutations if run concurrently.
import { test, expect, type Page } from './fixtures'
import { seedFirewallRules, apiFetch } from './_helpers'

const FW = '/_kanri/admin/firewall'
const FW_RULES = '/_kanri/admin/firewall/rules'
const FW_AUTOMATED = '/_kanri/admin/firewall/automated'

// TEST-NET-1 (192.0.2.0/24, RFC 5737) for the bulk block seed; TEST-NET-3
// (203.0.113.0/24, already used by the pre-redesign version of this file) for
// the bulk allow seed and one-off IPs. Distinct from logs.spec.ts's
// TEST-NET-2 (198.51.100.0/24) so the two specs can never collide on an IP
// even when they share a worker.
const BLOCK_IP = (n: number) => `192.0.2.${n}`
const ALLOW_IP = (n: number) => `203.0.113.${n}`

const BLOCK_SEED_COUNT = 250
const ALLOW_SEED_COUNT = 5
const BLOCK_MARKER_IP = BLOCK_IP(BLOCK_SEED_COUNT) // the newest block row — always sorts into page 1
const MARKER_NOTE = 'e2e-search-marker-rule'
const FLIP_IP = BLOCK_IP(253) // outside the .1-.250 bulk range; seeded live, not via the bulk seed
const MODAL_ADD_IP = ALLOW_IP(201) // outside the .1-.5 bulk range

async function patchInstance(page: Page, patch: Record<string, unknown>) {
  const res = await page.request.patch('/api/settings/instance', { data: patch })
  expect(res.ok(), `PATCH /settings/instance ${JSON.stringify(patch)} -> ${res.status()}`).toBe(true)
}

async function getInstanceValues(page: Page): Promise<Record<string, unknown>> {
  const res = await page.request.get('/api/settings/instance')
  const json = await res.json() as { values: Record<string, unknown> }
  return json.values
}

async function allowlistIps(page: Page): Promise<string[]> {
  const res = await page.request.get('/api/admin/firewall/allowlist?limit=500&offset=0')
  const json = await res.json() as { entries: Array<{ ip: string }> }
  return json.entries.map(e => e.ip)
}

test.describe('Firewall', () => {
  test.describe.configure({ mode: 'serial' })

  // Read before the bulk seed runs so the Rules-at-scale assertions below are
  // deltas off whatever this worker's DB already held (e.g. logs.spec.ts's
  // own single allowlist row, if it happens to share this worker) rather than
  // assuming a pristine 0/0 — mirrors logs.spec.ts's own search-narrowing
  // defense against the same cross-spec-file sharing.
  let baselineAllowTotal = 0
  let baselineBlockTotal = 0

  test.beforeAll(async () => {
    const [allowRes, blockRes] = await Promise.all([
      apiFetch('/admin/firewall/allowlist?limit=1&offset=0'),
      apiFetch('/admin/firewall/blocklist?limit=1&offset=0'),
    ])
    baselineAllowTotal = ((await allowRes.json()) as { total: number }).total
    baselineBlockTotal = ((await blockRes.json()) as { total: number }).total

    // The marker is the only row that needs an explicit, guaranteed-newest
    // created_at — everything else can take the table's own default, since
    // `useFirewallRules`'s 200-row window only ever needs to include ALL of
    // the marker (searched for) and doesn't care about filler ordering among
    // itself.
    const newestFirst = new Date(Date.now() + 3_600_000).toISOString().slice(0, 19) + 'Z'

    seedFirewallRules([
      ...Array.from({ length: BLOCK_SEED_COUNT - 1 }, (_, i) => ({
        ip: BLOCK_IP(i + 1), verdict: 'block' as const, note: 'e2e bulk filler rule',
      })),
      { ip: BLOCK_MARKER_IP, verdict: 'block' as const, note: MARKER_NOTE, created_at: newestFirst },
      ...Array.from({ length: ALLOW_SEED_COUNT }, (_, i) => ({
        ip: ALLOW_IP(i + 1), verdict: 'allow' as const, note: 'e2e bulk allow seed',
      })),
    ])
  })

  // ── 1. Tab navigation ──────────────────────────────────────────────────

  test('tab navigation: all three tabs render at their routes, and a deep link to Automated lands on that tab', async ({ page }) => {
    await page.goto(FW)
    await expect(page.getByTestId('fw-tab-dashboard')).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('fw-tab-dashboard')).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('fw-hero')).toBeVisible()

    await page.getByTestId('fw-tab-rules').click()
    await expect(page).toHaveURL(/\/admin\/firewall\/rules$/)
    await expect(page.getByTestId('fw-tab-rules')).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('fw-rule-add')).toBeVisible()

    await page.getByTestId('fw-tab-automated').click()
    await expect(page).toHaveURL(/\/admin\/firewall\/automated$/)
    await expect(page.getByTestId('fw-tab-automated')).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('fw-master-switch')).toBeVisible()

    // A true full navigation (not a client-side route change) straight to
    // the Automated child route must land there directly, never falling
    // back to the dashboard's empty-path child.
    await page.goto(FW_AUTOMATED)
    await expect(page.getByTestId('fw-tab-automated')).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByTestId('fw-master-switch')).toBeVisible()
  })

  // ── 2. Three-state hero ─────────────────────────────────────────────────

  test('hero: OFF -> NOT PROTECTING -> PROTECTED as the master switch and a protection method turn on', async ({ page }) => {
    // Explicit reset (not just "assume a fresh worker") so this test is also
    // safe under Playwright's own retry, which reruns the test body but not
    // beforeAll.
    await patchInstance(page, { 'security.ip_reputation_enabled': false })
    await page.request.delete('/api/settings/instance/secrets/security.abuseipdb_key').catch(() => {})

    await page.goto(FW)
    const hero = page.getByTestId('fw-hero')
    // Hero state is asserted via DashboardTab.vue's own state-carrying CSS
    // classes (ck-name--off / ck-name--not-protecting / neither for
    // protected) rather than the rendered "Off"/"Not protecting"/"Protected"
    // copy, so a future copy change can't break this test.
    await expect(hero).toHaveClass(/\bck-name--off\b/)

    await page.getByTestId('fw-hero-switch').click()
    await expect(page.getByTestId('fw-hero-switch')).toHaveAttribute('aria-checked', 'true')
    await expect(hero).toHaveClass(/\bck-name--not-protecting\b/)

    // Activate protection without a real network fetch. Enabling
    // security.block_tor or security.block_vpn instead would make
    // IpReputationChecker::new perform a genuine synchronous
    // TorExitList/VpnList::refresh() network call at rebuild — the engine's
    // own hot-apply regression tests (settings_scoped.rs) deliberately avoid
    // exactly that for the same flakiness reason and use a provider key
    // instead, since IpReputationConfig::has_any_provider() alone is enough
    // for has_any_protection() with zero network I/O at construction time.
    const secretRes = await page.request.put('/api/settings/instance/secrets/security.abuseipdb_key', {
      data: { value: 'e2e-fake-abuseipdb-key' },
    })
    expect(secretRes.ok()).toBe(true)

    await page.reload()
    await expect(hero).not.toHaveClass(/\bck-name--(off|not-protecting)\b/)
  })

  // ── 3. Instant apply + no SaveFooter ────────────────────────────────────

  test('Automated: selecting Strict instant-applies the threshold, survives reload, and no tab ever shows a SaveFooter', async ({ page }) => {
    await patchInstance(page, { 'security.ip_reputation_enabled': true })
    const secretRes = await page.request.put('/api/settings/instance/secrets/security.abuseipdb_key', {
      data: { value: 'e2e-fake-abuseipdb-key' },
    })
    expect(secretRes.ok()).toBe(true)

    await page.goto(FW_AUTOMATED)
    const strictRadio = page.getByTestId('fw-level-strict')
    const thresholdPatch = page.waitForResponse(r =>
      r.url().includes('/settings/instance') && r.request().method() === 'PATCH',
    )
    // The level radios are a visually-hidden native <input> behind a styled
    // dot (see AutomatedTab.vue's own doc comment on the pattern) — force
    // bypasses Playwright's visibility actionability check and dispatches a
    // real click straight at the input, the same DOM node a screen-reader
    // or keyboard activation would ultimately toggle.
    await strictRadio.click({ force: true })
    await thresholdPatch
    await expect(strictRadio).toBeChecked()

    await page.reload()
    await expect(page.getByTestId('fw-level-strict')).toBeChecked()

    const values = await getInstanceValues(page)
    expect(values['security.ip_reputation_threshold']).toBe(65)

    for (const path of [FW, FW_RULES, FW_AUTOMATED]) {
      await page.goto(path)
      await expect(page.getByText('Unsaved changes', { exact: true })).toHaveCount(0)
    }
  })

  // ── 4a. Rules at scale: totals + lazy loading ───────────────────────────

  test('Rules: header total and the lazy-loaded window match a 250+5 bulk seed', async ({ page }) => {
    await page.goto(FW_RULES)

    const grandTotal = baselineAllowTotal + ALLOW_SEED_COUNT + baselineBlockTotal + BLOCK_SEED_COUNT
    const firstWindow = Math.min(baselineAllowTotal + ALLOW_SEED_COUNT, 200)
      + Math.min(baselineBlockTotal + BLOCK_SEED_COUNT, 200)

    await expect(page.getByTestId('fw-rules-total')).toContainText(String(grandTotal))
    await expect(page.getByTestId('fw-rules-loaded')).toContainText(`${firstWindow} of ${grandTotal}`)
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(firstWindow)

    // Scroll the lazily-loaded sentinel into view — a real browser
    // IntersectionObserver, not a synthetic event, so this only works
    // against the actual Chromium runtime (not vitest/happy-dom, which is
    // why RulesTab.test.ts stubs IntersectionObserver instead).
    await page.getByTestId('fw-rules-loaded').scrollIntoViewIfNeeded()
    await expect(page.getByTestId('fw-rules-loaded')).toHaveCount(0, { timeout: 15_000 })
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(grandTotal)
  })

  // ── 4b. Rules at scale: search + filter ─────────────────────────────────

  test('Rules: search narrows to the seeded marker; the Allow filter narrows to allow-only rows', async ({ page }) => {
    await page.goto(FW_RULES)
    await expect(page.getByTestId('fw-rule-row').first()).toBeVisible()

    await page.getByTestId('fw-rule-search').fill(MARKER_NOTE)
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(1)
    await expect(page.getByTestId('fw-rule-row')).toContainText(BLOCK_MARKER_IP)

    await page.getByTestId('fw-rule-search').fill('')
    await page.getByTestId('fw-rule-filter').getByRole('radio', { name: 'Allow', exact: true }).click()

    const expectedAllow = baselineAllowTotal + ALLOW_SEED_COUNT
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(expectedAllow)
    await expect(page.getByTestId('fw-rule-verdict').first().locator('span').first()).toHaveClass(/badge--allow/)
  })

  // ── 4c. Add via modal + verdict flip round-trip ─────────────────────────

  test('Rules: adding a rule via the modal persists; removing it persists; flipping a block rule to allow persists', async ({ page }) => {
    // Defensive cleanup for a Playwright retry re-running just this test.
    await page.request.delete(`/api/admin/firewall/blocklist/${FLIP_IP}`).catch(() => {})
    await page.request.delete(`/api/admin/firewall/allowlist/${FLIP_IP}`).catch(() => {})
    await page.request.delete(`/api/admin/firewall/blocklist/${MODAL_ADD_IP}`).catch(() => {})
    await page.request.delete(`/api/admin/firewall/allowlist/${MODAL_ADD_IP}`).catch(() => {})

    // The flip target is seeded live through the real endpoint (not the bulk
    // sqlite seed) so its created_at is "now" — guaranteed newest, so it
    // always lands in the first loaded window regardless of the 250-row
    // bulk seed — and so a retry starts from a clean, known 'block' state.
    const seedRes = await page.request.post('/api/admin/firewall/blocklist', {
      data: { ip: FLIP_IP, note: 'e2e-flip-target' },
    })
    expect(seedRes.ok()).toBe(true)

    await page.goto(FW_RULES)
    await expect(page.getByTestId('fw-rule-row').first()).toBeVisible()

    // ── Add via modal ──
    await page.getByTestId('fw-rule-add').click()
    await page.getByTestId('fw-rule-modal-ip').fill(MODAL_ADD_IP)
    await page.getByTestId('fw-rule-modal-note').fill('e2e modal add')
    await page.getByTestId('fw-rule-modal-verdict').getByRole('radio', { name: 'Allow', exact: true }).click()
    const addResp = page.waitForResponse(r =>
      r.url().includes('/firewall/allowlist') && r.request().method() === 'POST',
    )
    await page.getByTestId('fw-rule-modal-commit').click()
    await addResp
    await expect(page.getByTestId('fw-rule-modal-commit')).toHaveCount(0) // modal closed on success

    await page.getByTestId('fw-rule-search').fill(MODAL_ADD_IP)
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(1)
    await expect(page.getByTestId('fw-rule-row')).toContainText(MODAL_ADD_IP)

    expect((await allowlistIps(page)).includes(MODAL_ADD_IP)).toBe(true)

    // ── Remove ── the row's remove control is hover-revealed (opacity:0 by
    // default, see RulesTab.vue's .rule-rm CSS) — .hover() first mirrors the
    // real gesture rather than relying on Playwright's click also moving the
    // pointer there as a side effect.
    const addedRow = page.getByTestId('fw-rule-row')
    await addedRow.hover()
    const removeResp = page.waitForResponse(r =>
      r.url().includes(`/firewall/allowlist/${MODAL_ADD_IP}`) && r.request().method() === 'DELETE',
    )
    await addedRow.getByTestId('fw-rule-remove').click()
    await removeResp
    await expect(page.getByTestId('fw-rule-row')).toHaveCount(0)

    expect((await allowlistIps(page)).includes(MODAL_ADD_IP)).toBe(false)

    // ── Verdict flip: block -> allow ──
    await page.getByTestId('fw-rule-search').fill(FLIP_IP)
    const flipRow = page.getByTestId('fw-rule-row')
    await expect(flipRow).toHaveCount(1)
    const verdictBadge = flipRow.getByTestId('fw-rule-verdict').locator('span').first()
    await expect(verdictBadge).toHaveClass(/badge--block/)

    const flipResp = page.waitForResponse(r =>
      r.url().includes('/firewall/move-to-allow') && r.request().method() === 'POST',
    )
    await flipRow.getByTestId('fw-rule-verdict').click()
    await flipResp
    await expect(verdictBadge).toHaveClass(/badge--allow/)

    expect((await allowlistIps(page)).includes(FLIP_IP)).toBe(true)
  })

  // ── 5. Countries ─────────────────────────────────────────────────────────

  test('Countries: unset shows the setup link; a configured path opens the sheet and CN persists', async ({ page }) => {
    await patchInstance(page, {
      'security.ip_reputation_enabled': true,
      'geoip.mmdb_path': '',
      'geoip.blocked_countries': '',
    })

    await page.goto(FW_AUTOMATED)
    const countriesRow = page.getByTestId('fw-countries-row')
    await expect(countriesRow).toHaveAttribute('href', /\/admin\/settings\/integrations$/)
    await expect(countriesRow).toContainText('Set up in Settings')

    // A fake, non-existent MMDB path is safe here: geoip.mmdb_path is a
    // plain Str-typed setting with no filesystem check at write time, and
    // IpReputationChecker::new falls back to "no GeoIP enforcement" (logging
    // a warning) if the file doesn't load at checker-construction time — see
    // ip_reputation.rs's GeoIpDb::load match arm.
    await patchInstance(page, { 'geoip.mmdb_path': '/tmp/e2e-fake-geoip.mmdb' })
    await page.reload()

    await page.getByTestId('fw-countries-row').click()
    await expect(page.getByTestId('fw-countries-sheet')).toBeVisible()

    const blockedPatch = page.waitForResponse(r =>
      r.url().includes('/settings/instance') && r.request().method() === 'PATCH',
    )
    await page.getByTestId('fw-countries-blocked-input').fill('CN')
    await page.getByTestId('fw-countries-blocked-input').press('Enter')
    await blockedPatch
    await expect(page.getByTestId('fw-countries-blocked-chip')).toContainText('CN')

    await page.getByTestId('fw-countries-done').click()

    const values = await getInstanceValues(page)
    expect(values['geoip.blocked_countries']).toBe('CN')
  })

  // ── 6. Kill-switch sync ──────────────────────────────────────────────────

  test('kill-switch sync: toggling master on Dashboard is reflected on the Automated tab, and back', async ({ page }) => {
    await patchInstance(page, { 'security.ip_reputation_enabled': true })

    await page.goto(FW)
    const heroSwitch = page.getByTestId('fw-hero-switch')
    await expect(heroSwitch).toHaveAttribute('aria-checked', 'true')

    const offPatch = page.waitForResponse(r =>
      r.url().includes('/settings/instance') && r.request().method() === 'PATCH',
    )
    await heroSwitch.click()
    await offPatch
    await expect(heroSwitch).toHaveAttribute('aria-checked', 'false')

    await page.goto(FW_AUTOMATED)
    const masterSwitch = page.getByTestId('fw-master-switch')
    await expect(masterSwitch).toHaveAttribute('aria-checked', 'false')

    const onPatch = page.waitForResponse(r =>
      r.url().includes('/settings/instance') && r.request().method() === 'PATCH',
    )
    await masterSwitch.click()
    await onPatch
    await expect(masterSwitch).toHaveAttribute('aria-checked', 'true')

    await page.goto(FW)
    await expect(page.getByTestId('fw-hero-switch')).toHaveAttribute('aria-checked', 'true')
  })
})
