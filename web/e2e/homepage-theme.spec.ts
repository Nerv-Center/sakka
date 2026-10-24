import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'

// The homepage theme is set in Settings, Appearance only (site.homepage_theme).

const THEME = 'e2e-homepage-theme'

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

test.describe('Homepage theme', () => {
  // The value before the test, put back afterwards (a stale THEME from an
  // aborted run counts as unset, so the theme can still be deleted).
  let previous = ''
  test.beforeAll(async ({ request }) => {
    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.homepage_theme']
    previous = typeof value === 'string' && value !== THEME ? value : ''
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.homepage_theme': previous } }))
    await request.delete(`/api/themes/${THEME}`)
  })

  test('the homepage renders with the theme the settings name, which then cannot be deleted', async ({ request }) => {
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
    expect(await (await request.get('/')).text()).not.toContain(`/static/themes/${THEME}/`)

    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.homepage_theme': THEME } }))

    expect(await (await request.get('/')).text()).toContain(`/static/themes/${THEME}/style.css`)
    const refused = await request.delete(`/api/themes/${THEME}`)
    expect(refused.status()).toBe(409)
    expect(await refused.text()).toContain('the homepage')
    expect((await request.get(`/static/themes/${THEME}/style.css`)).status()).toBe(200)
  })

  test('a homepage assignment is refused', async ({ request }) => {
    const refused = await request.put('/api/theme-assignments', { data: { scope: 'homepage', theme_slug: 'vanilla-base' } })
    expect(refused.status()).toBe(400)
    expect(await refused.text()).toContain('Settings, Appearance')
  })
})
