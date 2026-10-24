import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId } from './_build'

// A child theme made before the shell moved onto the CSS standard keeps its
// own base.html, which has only the old class names, while it still gets the
// base theme's stylesheets and scripts. The fixture is that base.html as the
// base theme shipped it before the move.

const THEME = 'e2e-legacy-shell'
const LEGACY_BASE = readFileSync(fileURLToPath(new URL('./data/legacy-shell-base.html', import.meta.url)), 'utf8')

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

test.describe('A child theme with a base.html from before the CSS standard', () => {
  let previous = ''

  test.beforeAll(async ({ request }) => {
    const settings = await request.get('/api/settings/instance')
    const value = (await settings.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previous = typeof value === 'string' && value !== THEME ? value : ''
    await request.delete(`/api/themes/${THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'editorial' } }))
    const put = await request.put(`/api/themes/${THEME}/files/base.html`, { data: { content: LEGACY_BASE } })
    expect(put.ok(), await put.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await request.delete(`/api/themes/${THEME}`)
  })

  test('the header is laid out on a wide screen', async ({ page }) => {
    await page.setViewportSize({ width: 1280, height: 800 })
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    await expect(page.locator('.site-header')).toBeAttached()
    expect(await page.locator('.site-nav').evaluate((el) => getComputedStyle(el).display)).toBe('flex')
    expect(await page.locator('.site-nav ul').evaluate((el) => getComputedStyle(el).listStyleType)).toBe('none')
    await expect(page.locator('.nav-toggle')).toBeHidden()
  })

  test('the menu toggle opens the links on a narrow screen', async ({ page }) => {
    await page.setViewportSize({ width: 375, height: 800 })
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const links = page.locator('.site-nav ul')
    await expect(links).toBeHidden()
    await page.locator('.nav-toggle').click()
    await expect(links).toBeVisible()
    await page.locator('.nav-toggle').click()
    await expect(links).toBeHidden()
  })

  test('the search button opens the search', async ({ page }) => {
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    await page.locator('#search-trigger').click()
    await expect(page.locator('#search-overlay')).toBeVisible()
  })
})
