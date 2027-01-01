import { test, expect, type APIRequestContext, type Page } from './fixtures'
import { seedHoneypotHits } from './_helpers'

const SETTINGS_PATH = '/_kanri/admin/settings/bot-protection'
const LOGS_PATH = '/_kanri/admin/logs?category=honeypot'
const SETTINGS_ENDPOINT = '/api/settings/instance'
const HONEYPOT_IP = '198.51.100.189'
const CRAWLER_KEYS = [
  'crawler.policy',
  'crawler.seo_index',
  'crawler.ai_robots',
  'crawler.ai_403',
  'crawler.ai_xrobots',
  'crawler.honeypot',
  'crawler.tarpit',
] as const
const CRAWLER_DEFAULTS: Record<(typeof CRAWLER_KEYS)[number], unknown> = {
  'crawler.policy': 'standard',
  'crawler.seo_index': true,
  'crawler.ai_robots': true,
  'crawler.ai_403': false,
  'crawler.ai_xrobots': true,
  'crawler.honeypot': false,
  'crawler.tarpit': false,
}

async function crawlerSnapshot(request: APIRequestContext): Promise<Record<string, unknown>> {
  const response = await request.get(SETTINGS_ENDPOINT)
  if (!response.ok()) throw new Error(`${response.status()}: ${await response.text()}`)
  const body = await response.json() as { values: Record<string, unknown> }
  return Object.fromEntries(CRAWLER_KEYS.map(key => [key, body.values[key] ?? CRAWLER_DEFAULTS[key]]))
}

async function patchCrawler(request: APIRequestContext, values: Record<string, unknown>): Promise<void> {
  const response = await request.patch(SETTINGS_ENDPOINT, { data: values })
  expect(response.ok(), `${response.status()}: ${await response.text()}`).toBe(true)
}

async function restoreCrawler(request: APIRequestContext, snapshot: Record<string, unknown>): Promise<void> {
  const policy = snapshot['crawler.policy'] ?? 'standard'
  await patchCrawler(request, { ...snapshot, 'crawler.policy': 'custom' })
  if (policy !== 'custom') await patchCrawler(request, { 'crawler.policy': policy })
}

function waitForInstanceWrite(page: Page) {
  return page.waitForResponse(response =>
    response.request().method() === 'PATCH' && response.url().endsWith(SETTINGS_ENDPOINT),
  )
}

test('custom crawler policy persists and the UI shows the server-generated robots preview', async ({ page, request }) => {
  const before = await crawlerSnapshot(request)
  try {
    await patchCrawler(request, {
      'crawler.policy': 'custom',
      'crawler.seo_index': true,
      'crawler.ai_robots': true,
      'crawler.ai_403': false,
      'crawler.ai_xrobots': true,
      'crawler.honeypot': false,
      'crawler.tarpit': false,
    })
    await patchCrawler(request, { 'crawler.policy': 'standard' })

    await page.goto(SETTINGS_PATH)
    const policyWrite = waitForInstanceWrite(page)
    await page.getByTestId('radio-card-custom').click()
    expect((await policyWrite).ok()).toBe(true)
    await expect(page.getByTestId('radio-card-custom')).toBeChecked()

    const honeypot = page.locator('[data-setting-id="crawler.honeypot"]')
    await expect(honeypot.getByRole('switch')).not.toBeChecked()
    const flagWrite = waitForInstanceWrite(page)
    await honeypot.getByRole('switch').click()
    expect((await flagWrite).ok()).toBe(true)
    await expect(honeypot.getByRole('switch')).toBeChecked()

    await page.reload()
    await expect(page.getByTestId('radio-card-custom')).toBeChecked()
    await expect(page.locator('[data-setting-id="crawler.honeypot"]').getByRole('switch')).toBeChecked()

    const openWrite = waitForInstanceWrite(page)
    await page.getByTestId('radio-card-open').click()
    expect((await openWrite).ok()).toBe(true)
    await expect(page.getByTestId('radio-card-open')).toBeChecked()

    const customWrite = waitForInstanceWrite(page)
    await page.getByTestId('radio-card-custom').click()
    expect((await customWrite).ok()).toBe(true)
    await expect(page.getByTestId('radio-card-custom')).toBeChecked()
    await expect(page.locator('[data-setting-id="crawler.honeypot"]').getByRole('switch')).toBeChecked()

    const previewResponse = await request.get('/api/admin/crawlers/robots-preview')
    if (!previewResponse.ok()) throw new Error(`${previewResponse.status()}: ${await previewResponse.text()}`)
    const preview = await previewResponse.json() as {
      policy: string
      robots_txt: string
      effective: { honeypot: boolean }
    }
    expect(preview.policy).toBe('custom')
    expect(preview.effective.honeypot).toBe(true)

    await page.getByRole('button', { name: 'robots.txt', exact: true }).click()
    await expect(page.locator('pre')).toHaveText(preview.robots_txt)
    await expect(page.locator('pre')).toContainText('User-agent:')

    await page.getByRole('link', { name: 'View activity in Logs', exact: true }).click()
    await expect(page).toHaveURL(/\/admin\/logs\?category=honeypot$/)
    await expect(page.getByTestId('logs-tab-honeypot')).toHaveAttribute('aria-selected', 'true')
  } finally {
    await restoreCrawler(request, before)
  }
})

test('the direct honeypot Logs destination applies its filter and renders a real empty state', async ({ page }) => {
  await page.route('**/api/admin/logs?*', async route => {
    const query = new URL(route.request().url()).searchParams
    expect(query.get('category')).toBe('honeypot')
    expect(query.get('days')).toBe('30')
    const response = await route.fetch()
    const body = await response.json()
    await route.fulfill({
      response,
      json: { ...body, entries: [], total: 0, next_cursor: null, totals: { ...body.totals, honeypot: 0 } },
    })
  })

  await page.goto(LOGS_PATH)
  await expect(page).toHaveURL(/\/admin\/logs\?category=honeypot$/)
  await expect(page.locator('[data-row-key]')).toHaveCount(0)
  await expect(page.getByTestId('log-empty')).toBeVisible()
  await expect(page.getByTestId('logs-tab-honeypot')).toHaveAttribute('aria-selected', 'true')
  await expect(page.locator('.select-trigger').nth(1)).toContainText('Last 30 days')
})

test('a failed honeypot unblock keeps the seeded row available for retry', async ({ page, request }) => {
  seedHoneypotHits([{ ip: HONEYPOT_IP, user_agent: 'bot-protection-e2e/1.0', hits: 4 }])
  const deletePattern = `**/api/admin/honeypot/${HONEYPOT_IP}`
  await page.route(deletePattern, async route => {
    await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ error: 'test unblock failure' }) })
  })

  try {
    await page.goto(LOGS_PATH)
    const row = page.locator('[data-row-key]').filter({ hasText: HONEYPOT_IP })
    await expect(row).toBeVisible()
    await row.click()
    const detail = page.locator('[data-testid="log-detail"]')
    await detail.getByTestId('log-action').click()

    await expect(page.getByTestId('logs-action-error')).toContainText('test unblock failure')
    await expect(row).toBeVisible()
    const listed = await request.get('/api/admin/honeypot?limit=500')
    expect(listed.ok()).toBe(true)
    const body = await listed.json() as { entries: Array<{ ip: string }> }
    expect(body.entries.some(entry => entry.ip === HONEYPOT_IP)).toBe(true)
  } finally {
    await page.unroute(deletePattern)
    const cleanup = await request.delete(`/api/admin/honeypot/${HONEYPOT_IP}`)
    expect(cleanup.ok(), `${cleanup.status()}: ${await cleanup.text()}`).toBe(true)
  }
})

test('policy selection is keyboard-operable and fits 320px in light and dark modes', async ({ page, request }, testInfo) => {
  const before = await crawlerSnapshot(request)
  await page.setViewportSize({ width: 320, height: 900 })
  try {
    for (const colorScheme of ['light', 'dark'] as const) {
      await patchCrawler(request, { 'crawler.policy': 'standard' })
      await page.emulateMedia({ colorScheme })
      await page.goto(SETTINGS_PATH)

      const custom = page.getByTestId('radio-card-custom')
      await custom.focus()
      await expect(custom).toBeFocused()
      const write = waitForInstanceWrite(page)
      await page.keyboard.press('Space')
      expect((await write).ok()).toBe(true)
      await expect(custom).toBeChecked()

      const persisted = await crawlerSnapshot(request)
      expect(persisted['crawler.policy']).toBe('custom')
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
      expect(await page.locator('.bot-settings').evaluate(element => element.scrollWidth <= element.clientWidth)).toBe(true)
      await page.screenshot({
        path: testInfo.outputPath(`bot-protection-${colorScheme}-320.png`),
        fullPage: true,
        animations: 'disabled',
      })
    }
  } finally {
    await restoreCrawler(request, before)
  }
})
