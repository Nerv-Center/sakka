import { test, expect } from './fixtures'

test('collection observation saves independently, records findings, and never blocks content', async ({ page, request, playwright, perWorkerServer }, testInfo) => {
  const endpoint = '/api/settings/instance'
  const defaults: Record<string, unknown> = {
    'crawler.observation_mode': 'observe',
    'crawler.observation_requests': 240,
    'crawler.observation_documents': 60,
    'crawler.observation_mib': 20,
    'crawler.observation_concurrent': 8,
  }
  const settings = await (await request.get(endpoint)).json() as { values: Record<string, unknown> }
  const before = Object.fromEntries(Object.entries(defaults).map(([key, value]) => [key, settings.values[key] ?? value]))
  const visitor = await playwright.request.newContext({
    baseURL: perWorkerServer.baseURL, userAgent: 'observation-e2e/1.0',
    storageState: { cookies: [], origins: [] },
  })
  try {
    expect((await request.patch(endpoint, { data: { ...defaults, 'crawler.observation_mode': 'off' } })).ok()).toBe(true)
    expect((await request.patch(endpoint, { data: { 'crawler.observation_mode': 'observe', 'crawler.observation_requests': 1 } })).ok()).toBe(true)
    for (let count = 0; count < 3; count++) {
      const content = await visitor.get('/api/spaces/example/general/posts/hello-world?ignored=not-logged')
      expect(content.status()).toBe(200)
      expect((await content.json()).body).toBeTruthy()
    }
    await expect.poll(async () => {
      const entries = await (await request.get('/api/admin/audit?limit=500&offset=0')).json() as Array<{ action: string; detail?: string }>
      return entries.some(entry => entry.action === 'crawler.observation' && JSON.parse(entry.detail ?? '{}').reason === 'requests')
    }, { timeout: 10_000 }).toBe(true)
    const status = await (await request.get('/api/admin/crawlers/observation')).json()
    expect(status.observation.observed_responses).toBeGreaterThanOrEqual(3)
    expect(status.providers).toHaveLength(4)

    await page.goto('/_kanri/admin/settings/bot-protection')
    const observer = page.locator('[data-setting-id="crawler-observation"]')
    await expect(observer.getByTestId('observation-status')).toBeVisible()
    await observer.getByTestId('observation-limits-toggle').getByRole('button').click()
    const requests = observer.locator('[data-setting-id="crawler.observation_requests"] input')
    await expect(requests).toHaveValue('1')
    const save = page.waitForResponse(response => response.request().method() === 'PATCH' && response.url().endsWith(endpoint))
    await requests.fill('2')
    expect((await save).ok()).toBe(true)
    await page.reload()
    await observer.getByTestId('observation-limits-toggle').getByRole('button').click()
    await expect(requests).toHaveValue('2')
    await page.screenshot({ path: testInfo.outputPath('observation-settings.png'), fullPage: true })
    await observer.getByRole('link').click()
    await expect(page).toHaveURL(/category=audit&search=crawler.observation/)
    const finding = page.locator('[data-row-key]').filter({ hasText: 'Threshold exceeded' }).first()
    await expect(finding).toBeVisible()
    await finding.click()
    await expect(page.getByTestId('log-action')).toHaveCount(0)
    await page.screenshot({ path: testInfo.outputPath('observation-logs.png'), fullPage: true })
    await page.setViewportSize({ width: 320, height: 900 })
    await page.goto('/_kanri/admin/settings/bot-protection')
    await expect(observer.getByTestId('observation-status')).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true)
    await observer.scrollIntoViewIfNeeded()
    await page.screenshot({ path: testInfo.outputPath('observation-mobile.png') })
  } finally {
    await request.patch(endpoint, { data: before })
    await visitor.dispose()
  }
})
