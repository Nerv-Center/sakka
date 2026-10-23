import { test, expect } from './fixtures'

// Saving component settings or the page background must reach the public site
// without anyone starting a build by hand.

const THEME = 'vanilla-base'
// The large card shadow the "elevated" cards depth writes into the stylesheet.
const ELEVATED_SHADOW = /0 8px 24px (rgb\(0 0 0 ?\/ ?18%\)|#0000002e)/

test.describe('Theme saves are live', () => {
  test.afterEach(async ({ request }) => {
    await request.put(`/api/components/cards/config?theme=${THEME}`, { data: { reset: ['depth'] } })
    await request.put(`/api/themes/${THEME}/background?scope=default`, { data: {} })
  })

  test('a cards depth save reaches the public stylesheet', async ({ request }) => {
    const stylesheet = async () => (await request.get(`/static/themes/${THEME}/style.css`)).text()
    expect(await stylesheet()).not.toMatch(ELEVATED_SHADOW)

    const saved = await request.put(`/api/components/cards/config?theme=${THEME}`, {
      data: { set: { depth: 'elevated' } },
    })
    expect(saved.ok()).toBe(true)

    await expect.poll(stylesheet, { timeout: 30_000 }).toMatch(ELEVATED_SHADOW)
  })

  test('a background effect save reaches the public site', async ({ request }) => {
    const saved = await request.put(`/api/themes/${THEME}/background?scope=default`, {
      data: { effect: 'grain' },
    })
    expect(saved.ok()).toBe(true)

    await expect.poll(async () => {
      const res = await request.get('/static/bg-config.js')
      return res.ok() ? res.text() : ''
    }, { timeout: 30_000 }).toContain('"effect":"grain"')
  })
})
