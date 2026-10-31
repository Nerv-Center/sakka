import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext } from './fixtures'
import { finishBuildId, rebuild } from './_build'
import { heroSection, removePortalSpace, seedPortalSpace } from './_portal'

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

// A child theme made before cards moved onto the CSS standard keeps its own
// partials/cards/card.html with only the old class names. The fixture is that
// partial as the base theme shipped it before the move. The list layout of the
// home spaces section is where the moved rules apply, so the test switches the
// section to it and compares the card with the one vanilla-base renders.

const CARD_THEME = 'e2e-legacy-card'
const LEGACY_CARD = readFileSync(fileURLToPath(new URL('./data/legacy-card.html', import.meta.url)), 'utf8')

async function listCardStyles(page: import('@playwright/test').Page) {
  await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
  const card = page.locator('.space-grid[data-layout="list"] > a').first()
  await expect(card).toBeAttached()
  return card.evaluate((el) => {
    const pick = (node: Element | null, props: string[]) => {
      if (!node) return null
      const s = getComputedStyle(node)
      return props.map((p) => `${p}: ${s.getPropertyValue(p)}`).join('; ')
    }
    return {
      card: pick(el, ['display', 'grid-template-columns', 'padding', 'max-height']),
      body: pick(el.querySelector('.card-body'), ['width', 'height']),
      title: pick(el.querySelector('.card-title'), ['display', 'font-size', 'font-weight']),
      nameplate: pick(el.querySelector('.card-nameplate'), ['display']),
    }
  })
}

test.describe('A child theme with a card.html from before the CSS standard', () => {
  let previousTheme = ''
  let previousSections: unknown[] = []

  test.beforeAll(async ({ request }) => {
    const settings = await request.get('/api/settings/instance')
    const value = (await settings.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previousTheme = typeof value === 'string' && value !== CARD_THEME ? value : ''
    const portal = await request.get('/api/portal/config')
    expect(portal.ok(), await portal.text()).toBe(true)
    previousSections = (await portal.json() as { sections: unknown[] }).sections
    const put = await request.put('/api/portal/config', { data: { sections: [{ type: 'spaces', layout: 'list' }] } })
    expect(put.ok(), await put.text()).toBe(true)
    await rebuild(request)
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previousTheme } }))
    await request.delete(`/api/themes/${CARD_THEME}`)
    await request.put('/api/portal/config', { data: { sections: previousSections } })
    await rebuild(request)
  })

  test('the list layout styles an old card like a current one', async ({ page, request }) => {
    const current = await listCardStyles(page)
    expect(current).toEqual({
      card: expect.stringContaining('display: grid'),
      body: 'width: 112px; height: 80px',
      title: 'display: block; font-size: 16px; font-weight: 700',
      nameplate: 'display: none',
    })

    await request.delete(`/api/themes/${CARD_THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: CARD_THEME, from: 'vanilla-base' } }))
    const put = await request.put(`/api/themes/${CARD_THEME}/files/partials/cards/card.html`, { data: { content: LEGACY_CARD } })
    expect(put.ok(), await put.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': CARD_THEME } }))

    expect(await listCardStyles(page)).toEqual(current)
    await expect(page.locator('.space-grid[data-layout="list"] > a.sakka-card--dominant')).toHaveCount(0)
  })
})

// A child theme made before the hero moved onto the CSS standard keeps its own
// partials/hero.html with only the old class names. The fixture is that partial
// as the base theme shipped it before the move. Its carousel gets the rules
// that moved to the standard names through their old selectors, and its slides
// are driven by the same script.

const HERO_THEME = 'e2e-legacy-hero'
const LEGACY_HERO = readFileSync(fileURLToPath(new URL('./data/legacy-hero.html', import.meta.url)), 'utf8')
const HERO_SPACE = 'legacy-hero-space'
const HERO_POSTS = ['legacy-hero-one', 'legacy-hero-two']

async function heroCarouselStyles(page: import('@playwright/test').Page) {
  await page.goto(`/blogs/${HERO_SPACE}/?_cb=${Date.now()}`, { waitUntil: 'load' })
  const read = (selector: string, property: string) => page.locator(selector).first()
    .evaluate((el, p) => getComputedStyle(el).getPropertyValue(p), property)
  return {
    slideMaxHeight: await read('.carousel-slide', 'max-height'),
    prevFontSize: await read('.carousel-prev', 'font-size'),
    dotsMinHeight: await read('.carousel-dots', 'min-height'),
  }
}

test.describe('A child theme with a hero.html from before the CSS standard', () => {
  let previousTheme = ''

  test.beforeAll(async ({ request }) => {
    const settings = await request.get('/api/settings/instance')
    const value = (await settings.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previousTheme = typeof value === 'string' && value !== HERO_THEME ? value : ''
    await removePortalSpace(request, HERO_SPACE, HERO_POSTS)
    expect(await seedPortalSpace(request, 'Legacy hero space', HERO_POSTS, [heroSection({ hero_style: 'carousel' })])).toBe(HERO_SPACE)
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previousTheme } }))
    await request.delete(`/api/themes/${HERO_THEME}`)
    await removePortalSpace(request, HERO_SPACE, HERO_POSTS)
  })

  test('its carousel looks like a current one and advances', async ({ page, request }) => {
    const current = await heroCarouselStyles(page)
    expect(current).toEqual({ slideMaxHeight: '500px', prevFontSize: '20px', dotsMinHeight: '44px' })

    await request.delete(`/api/themes/${HERO_THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: HERO_THEME, from: 'vanilla-base' } }))
    const put = await request.put(`/api/themes/${HERO_THEME}/files/partials/hero.html`, { data: { content: LEGACY_HERO } })
    expect(put.ok(), await put.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': HERO_THEME } }))

    expect(await heroCarouselStyles(page)).toEqual(current)
    await expect(page.locator('.sakka-hero-stage')).toHaveCount(0)
    const dots = page.locator('.carousel-dot')
    await expect(dots.first()).toHaveClass(/carousel-dot-active/)
    await page.locator('.carousel-next').click()
    await expect(dots.nth(1)).toHaveClass(/carousel-dot-active/)
    expect(await page.locator('.carousel-track').evaluate((el: HTMLElement) => el.style.transform)).toBe('translateX(-200%)')
  })
})
