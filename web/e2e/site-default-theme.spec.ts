import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'

// The site default theme is set in Settings, Appearance only (site.default_theme).

const THEME = 'e2e-site-default'

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

/** Whether a public page renders with `theme` (its token sheet names it). */
async function rendersWith(request: APIRequestContext, path: string, theme: string) {
  const response = await request.get(path)
  expect(response.ok(), path).toBe(true)
  return (await response.text()).includes(`theme-tokens.css?theme=${theme}&`)
}

test.describe('Site default theme', () => {
  // The value before the test, put back afterwards (a stale THEME from an
  // aborted run counts as unset, so the theme can still be deleted).
  let previous = ''
  test.beforeAll(async ({ request }) => {
    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.default_theme']
    previous = typeof value === 'string' && value !== THEME ? value : ''
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await request.delete(`/api/themes/${THEME}`)
  })

  test('pages and spaces without their own theme render with the settings default', async ({ page, request }) => {
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
    expect(await rendersWith(request, '/blogs/example/', THEME)).toBe(false)

    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))

    // A space without its own theme, and a page outside any space.
    expect(await rendersWith(request, '/blogs/example/', THEME)).toBe(true)
    expect(await rendersWith(request, '/', THEME)).toBe(true)

    await page.goto('/_kanri/admin/themes')
    const card = (slug: string) => page.locator('.theme-card').filter({ has: page.locator('.theme-name', { hasText: new RegExp(`^${slug}$`) }) })
    await expect(card(THEME).getByRole('link', { name: 'Instance default' })).toHaveAttribute('href', /\/admin\/settings\/appearance$/)
    await expect(card('vanilla-base').getByRole('link', { name: 'Instance default' })).toHaveCount(0)

    const refused = await request.delete(`/api/themes/${THEME}`)
    expect(refused.status()).toBe(409)
    expect(await refused.text()).toContain('the site default')
  })

  test('a default assignment is refused', async ({ request }) => {
    const refused = await request.put('/api/theme-assignments', { data: { scope: 'default', theme_slug: 'vanilla-base' } })
    expect(refused.status()).toBe(400)
    expect(await refused.text()).toContain('The default theme is set in Settings, Appearance.')
  })
})
