import { test, expect } from './fixtures'

test('crawler policy protects content while browser clearance and editor recovery work', async ({ page, request, playwright, perWorkerServer }) => {
  test.setTimeout(150_000)
  // Playwright inherits the fixture's admin storage state unless explicitly cleared.
  const anonymous = { cookies: [], origins: [] }
  const bot = await playwright.request.newContext({ baseURL: perWorkerServer.baseURL, userAgent: 'GPTBot/1.4', storageState: anonymous })
  const visitor = await playwright.request.newContext({ baseURL: perWorkerServer.baseURL, userAgent: 'Mozilla/5.0', storageState: anonymous })
  const settings = '/api/settings/instance'
  const content = '/api/spaces/example/general/posts/hello-world'
  const before = await (await request.get(settings)).json() as { values: Record<string, unknown> }
  let trappedIp: string | undefined
  try {
    expect((await request.patch(settings, { data: { 'crawler.policy': 'restrictive' } })).ok()).toBe(true)
    // SQLite refreshes policy periodically. Poll sequentially, without reload/build loops.
    await expect.poll(async () => (await bot.get('/')).status(), { timeout: 70_000, intervals: [1000, 2000, 5000] }).toBe(403)
    for (const ua of ['GPTBot/1.4', 'Claude-SearchBot/1.0', 'Claude-User/1.0', 'Perplexity-User/1.0']) {
      expect((await bot.get(content, { headers: { 'User-Agent': ua } })).status()).toBe(403)
    }
    const robots = await bot.get('/robots.txt')
    expect(robots.status()).toBe(200)
    expect(robots.headers()['content-type']).toContain('text/plain')
    expect(await robots.text()).toContain('User-agent: Claude-SearchBot\nDisallow: /')
    expect(await robots.text()).toContain('Disallow: /_mamori/crawler-trap')
    const search = await visitor.get('/', { headers: { 'User-Agent': 'Googlebot/2.1' } })
    expect(search.status()).toBe(200)
    expect(await search.text()).not.toContain('<title>Verifying</title>')

    for (const cookie of ['_sk=0', 'unrelated_sk_suffix=anything', 'mamori_crawler_clearance=forged']) {
      const challenge = await visitor.get('/?keep=this', { headers: { Cookie: cookie } })
      expect(await challenge.text()).toContain('<title>Verifying</title>')
      expect(challenge.headers()['cache-control']).toBe('private, no-store')
    }
    await page.goto('/?keep=this')
    await expect(page.locator('#mamori-crawler-trap')).toHaveAttribute('href', '/_mamori/crawler-trap')
    await expect(page).toHaveURL(/\/?\?keep=this$/)
    const cookies = await page.context().cookies()
    expect(cookies.find(cookie => cookie.name === 'mamori_crawler_clearance')?.value).toMatch(/^v1\.\d+\.[0-9a-f]{64}$/)
    const cleared = await page.request.get('/?keep=this')
    expect(cleared.headers()['cache-control']).toBe('private, no-store')
    expect(await cleared.text()).not.toContain('<title>Verifying</title>')

    const editor = await request.get(content, { headers: { 'User-Agent': 'GPTBot/1.4' } })
    expect(editor.status()).toBe(200)
    expect(editor.headers()['cache-control']).toBe('private, no-store')
    expect((await bot.get(content, { headers: { Cookie: 'sakka_session=forged' } })).status()).toBe(403)
    const hitsBefore = await (await request.get('/api/admin/honeypot')).json() as { total: number }
    expect((await visitor.get('/.well-known/traffic-advice')).status()).toBe(404)
    const hitsAfter = await (await request.get('/api/admin/honeypot')).json() as { total: number }
    expect(hitsAfter.total).toBe(hitsBefore.total)

    expect((await visitor.get('/_mamori/crawler-trap')).status()).toBe(403)
    expect((await visitor.get(content)).status()).toBe(403)
    const hits = await (await request.get('/api/admin/honeypot')).json() as { entries: Array<{ ip: string; user_agent: string }> }
    trappedIp = hits.entries.find(entry => entry.user_agent === 'Mozilla/5.0')?.ip
    expect(trappedIp).toBeTruthy()
    const unblock = await request.delete(`/api/admin/honeypot/${encodeURIComponent(trappedIp!)}`)
    expect(unblock.ok()).toBe(true)
    expect((await unblock.json()).removed).toBe(true)
    trappedIp = undefined
    expect((await visitor.get(content)).status()).toBe(200)
    expect((await bot.get(content)).status()).toBe(403)
    await page.goto('/_kanri/admin/logs?category=honeypot')
    await expect(page.getByRole('heading', { name: 'Logs', exact: true })).toBeVisible()
  } finally {
    try {
      if (trappedIp) {
        const unblock = await request.delete(`/api/admin/honeypot/${encodeURIComponent(trappedIp)}`)
        expect(unblock.ok(), await unblock.text()).toBe(true)
      }
      const policy = before.values['crawler.policy'] ?? 'standard'
      const restored = await request.patch(settings, { data: { 'crawler.policy': policy } })
      expect(restored.ok(), await restored.text()).toBe(true)
      // SQLite reader middleware retains cached flags until its next 60-second
      // refresh. Wait for the saved policy's observable challenge state before
      // another spec inherits this worker, including Custom protection flags.
      const challenge = policy === 'restrictive' || policy === 'lockdown'
        || (policy === 'custom' && Boolean(before.values['crawler.honeypot'] || before.values['crawler.tarpit']))
      await expect.poll(async () => {
        const response = await visitor.get('/')
        return { status: response.status(), challenge: (await response.text()).includes('mamori_crawler_clearance=') }
      }, { timeout: 70_000, intervals: [1000, 2000, 5000] }).toEqual({ status: 200, challenge })
    } finally {
      await Promise.all([bot.dispose(), visitor.dispose()])
    }
  }
})
