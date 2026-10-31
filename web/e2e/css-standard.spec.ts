import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIRequestContext, APIResponse } from '@playwright/test'
import { test, expect } from './fixtures'
import { finishBuildId } from './_build'
import { publishHeroPortal } from './_portal'
import { deletePost, seedPost } from './_helpers'

// Checks public pages against the CSS standard exported by
// `cargo test -p sakka-css export_standard -- --ignored`.

async function finishSave(request: Parameters<typeof finishBuildId>[0], response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

interface Named { name: string; class: string }
interface StandardObject { name: string; class: string; parts: Named[]; variants: Named[] }
interface Standard { objects: StandardObject[]; legacy: { class: string; reason: string }[] }

const standard: Standard = JSON.parse(
  readFileSync(fileURLToPath(new URL('./data/css-standard.json', import.meta.url)), 'utf8'),
)

// Each object task adds the objects its pages must show, and the parts that
// must appear at least once. Keep one entry per page and extend it: two
// entries for the same path would repeat a describe title, which Playwright
// rejects.
// The logo, the footer links, the backdrop and the decoration layers are not
// required: the seeded pages do not render them by default. The backdrop and
// decoration parts are placed by the page layer of a later step, so checking
// where they sit is deferred; the logo has its own test below.
const SHELL_PARTS = [
  'site-header-nav', 'site-header-title', 'site-header-links', 'site-header-link',
  'site-header-menu-toggle', 'site-header-theme-toggle', 'site-header-search-trigger',
  'site-footer-text', 'site-footer-powered',
]
// The seeded spaces have no cover, so space cards show the nameplate and no
// media; the seeded post has no cover, so its card has no body or media.
const SPACE_CARD_PARTS = [
  'card-body', 'card-nameplate', 'card-nameplate-text', 'card-nameplate-tagline',
  'card-title', 'card-desc', 'card-footer',
]
export const REQUIRED_OBJECTS: { page: string; objects: string[]; parts?: string[] }[] = [
  {
    page: '/',
    objects: ['page', 'content', 'site-header', 'site-footer', 'card', 'card-list'],
    parts: [...SHELL_PARTS, ...SPACE_CARD_PARTS],
  },
  // The example blog's index shows its default grid post section.
  {
    page: '/blogs/example/',
    objects: ['page', 'content', 'site-header', 'site-footer', 'card', 'card-list'],
    parts: [...SHELL_PARTS, 'card-body', 'card-title', 'card-meta'],
  },
  {
    page: '/blogs/example/general/',
    objects: ['page', 'content', 'site-header', 'site-footer', 'card', 'card-list'],
    parts: [...SHELL_PARTS, 'card-title', 'card-meta'],
  },
  {
    page: '/blogs/',
    objects: ['page', 'content', 'site-header', 'site-footer', 'card', 'card-list'],
    parts: [...SHELL_PARTS, ...SPACE_CARD_PARTS],
  },
  {
    page: '/blogs/example/general/hello-world/',
    objects: ['page', 'content', 'site-header', 'site-footer'],
    parts: SHELL_PARTS,
  },
]

const HERO_SPACE = 'css-standard-hero'
const HERO_POSTS = ['css-standard-hero-one', 'css-standard-hero-two']

async function seedHeroSpace(request: APIRequestContext, name: string, hero: Record<string, unknown>) {
  const space = await request.post('/api/spaces', { data: { name, space_type: 'blog', visibility: 'public' } })
  expect(space.ok(), await space.text()).toBe(true)
  const { slug } = await space.json() as { slug: string }
  for (const post of HERO_POSTS) await seedPost(post, post, { space: slug })
  await publishHeroPortal(request, slug, hero)
  return slug
}

// Parts the page's scripts add beside the object, not inside it: the backdrop
// and the decoration layers sit next to the page background.
const SIBLING_PARTS = new Set(['sakka-page-backdrop', 'sakka-page-decoration'])

const standardClasses = new Set(
  standard.objects.flatMap((o) => [o.class, ...o.parts.map((p) => p.class), ...o.variants.map((v) => v.class)]),
)

// The admin bar is not themeable and stays outside the standard.
const EXCLUDED_PREFIXES = ['sakka-bar']

function isAllowed(cls: string): boolean {
  if (standardClasses.has(cls)) return true
  if (EXCLUDED_PREFIXES.some((p) => cls.startsWith(p))) return true
  return standard.legacy.some((l) =>
    l.class.endsWith('-*') ? cls.startsWith(l.class.slice(0, -1)) : cls === l.class,
  )
}

for (const { page: path, objects, parts = [] } of REQUIRED_OBJECTS) {
  const required = standard.objects.filter((o) => objects.includes(o.name))

  test.describe(`CSS standard on ${path}`, () => {
    test.beforeEach(async ({ page }) => {
      await page.goto(path, { waitUntil: 'load' })
    })

    test('every required object appears', async ({ page }) => {
      for (const name of objects) {
        await expect(page.locator(`.sakka-${name}`).first(), `sakka-${name}`).toBeAttached()
      }
    })

    test('every required part appears', async ({ page }) => {
      for (const name of parts) {
        await expect(page.locator(`.sakka-${name}`).first(), `sakka-${name}`).toBeAttached()
      }
    })

    test('every sakka class is in the standard', async ({ page }) => {
      const classes = await page.evaluate(() => {
        const found = new Set<string>()
        for (const el of document.querySelectorAll('[class]')) {
          for (const c of el.classList) if (c.startsWith('sakka-')) found.add(c)
        }
        return [...found]
      })
      expect(classes.filter((c) => !isAllowed(c))).toEqual([])
    })

    test('parts sit inside their object', async ({ page }) => {
      for (const o of required) {
        for (const part of o.parts.filter((p) => !SIBLING_PARTS.has(p.class))) {
          const outside = await page.evaluate(
            ({ partClass, objectClass }) =>
              [...document.querySelectorAll(`.${partClass}`)].filter((el) => !el.closest(`.${objectClass}`)).length,
            { partClass: part.class, objectClass: o.class },
          )
          expect(outside, `${part.class} outside ${o.class}`).toBe(0)
        }
      }
    })

    test('variants sit on their object', async ({ page }) => {
      for (const o of required) {
        for (const variant of o.variants) {
          const bare = await page.evaluate(
            ({ variantClass, objectClass }) =>
              [...document.querySelectorAll(`.${variantClass}`)].filter((el) => !el.classList.contains(objectClass)).length,
            { variantClass: variant.class, objectClass: o.class },
          )
          expect(bare, `${variant.class} without ${o.class}`).toBe(0)
        }
      }
    })
  })
}

// A saved site snippet that selects a legacy shell class keeps applying: the
// legacy classes stay in the markup next to the standard ones.
test.describe('Legacy shell selectors', () => {
  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.custom_snippets': '[]' } }))
  })

  test('legacy_snippet_selectors_still_match', async ({ page, request }) => {
    const snippets = [{
      id: crypto.randomUUID(), name: 'legacy-shell', type: 'css', enabled: true, sort_order: 0,
      code: '.site-header{outline:3px solid rgb(1, 2, 3)}',
    }]
    await finishSave(request, await request.patch('/api/settings/instance', {
      data: { 'site.custom_snippets': JSON.stringify(snippets) },
    }))
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const header = page.locator('.sakka-site-header')
    await expect(header).toBeAttached()
    expect(await header.evaluate((el) => {
      const s = getComputedStyle(el)
      return `${s.outlineWidth} ${s.outlineStyle} ${s.outlineColor}`
    })).toBe('3px solid rgb(1, 2, 3)')
    expect(await header.evaluate((el) => el.classList.contains('site-header'))).toBe(true)
    for (const legacy of ['.site-nav', '.site-title', '.nav-toggle', '.footer-title']) {
      await expect(page.locator(legacy), legacy).toBeAttached()
    }
  })
})

test.describe('A hero with a decorator', () => {
  test.beforeAll(async ({ request }) => {
    await seedHeroSpace(request, HERO_SPACE, { hero_style: 'focus', decorator: 'rune' })
  })

  test.afterAll(async ({ request }) => {
    for (const post of HERO_POSTS) await deletePost(post, { space: HERO_SPACE })
    await request.delete(`/api/spaces/${HERO_SPACE}`)
  })

  test('hero_scroll_cue_target_exists', async ({ page }) => {
    await page.goto(`/blogs/${HERO_SPACE}/`, { waitUntil: 'load' })
    const cue = page.locator('.hero-scroll-cue')
    await expect(cue).toBeAttached()
    expect(await cue.evaluate((el: HTMLAnchorElement) => document.querySelector(el.hash) !== null)).toBe(true)
    expect(await page.locator('#content').evaluate((el) => el.classList.contains('sakka-content'))).toBe(true)
  })
})

test('the menu toggle opens the site header links on a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 800 })
  await page.goto('/', { waitUntil: 'load' })
  const links = page.locator('.sakka-site-header-links')
  const toggle = page.locator('.sakka-site-header-menu-toggle')
  await expect(links).toBeHidden()
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')
  await expect(links).toBeVisible()
  await toggle.click()
  await expect(links).toBeHidden()
})

test.describe('A header with the logo on the right', () => {
  const LOGO = { 'header.logo_url': 'logo.png', 'header.logo_position': 'right' }
  const NO_LOGO = { 'header.logo_url': '', 'header.logo_position': '' }

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: NO_LOGO }))
  })

  test('logo_right_reverses_the_title', async ({ page, request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: LOGO }))
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const header = page.locator('.sakka-site-header')
    await expect(header).toHaveClass(/sakka-site-header--logo-right/)
    const title = page.locator('.sakka-site-header-title')
    await expect(title).toHaveClass(/site-title--logo-right/)
    await expect(title.locator('.sakka-site-header-logo')).toBeAttached()
    expect(await title.evaluate((el) => {
      const s = getComputedStyle(el)
      return `${s.display} ${s.flexDirection}`
    })).toBe('flex row-reverse')
  })
})
