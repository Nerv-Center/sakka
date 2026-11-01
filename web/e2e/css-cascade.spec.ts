import { readFileSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext, type Browser, type Page } from './fixtures'
import { finishBuildId, rebuild } from './_build'

// The order the stylesheets of a public page apply in. The baseline holds the
// computed styles of the built-in themes; CSS_BASELINE_CAPTURE=1 writes it
// instead of comparing against it.

const BASELINE_PATH = fileURLToPath(new URL('./data/css-cascade-baseline.json', import.meta.url))
const CAPTURE = process.env.CSS_BASELINE_CAPTURE === '1'

const THEMES = ['vanilla-base', 'editorial', 'terminal', 'codex']
const MODES = ['light', 'dark'] as const
const PAGES = ['/', '/blogs/example/', '/blogs/example/general/hello-world/']
const SELECTORS = ['body', '.site-header', '.post-body', '.space-card', '.post-card']
const PROPERTIES = ['color', 'background-color', 'font-family', 'font-size', 'border-radius', 'box-shadow']

/** Values the baseline recorded wrong, with the value they have since the fix. */
const FIXED_SINCE_BASELINE = [
  // Card shadows were the light ones on dark pages.
  ...['.space-card', '.post-card'].map((selector) => ({
    theme: 'vanilla-base', mode: 'dark', path: '/', selector, property: 'box-shadow',
    value: 'rgba(0, 0, 0, 0.3) 0px 1px 3px 0px',
  })),
]

/** theme -> mode -> page -> selector -> property -> value; null when the page has no such element. */
type Baseline = Record<string, Record<string, Record<string, Record<string, Record<string, string> | null>>>>

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect(buildId).toBeTruthy()
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

async function computedStyles(browser: Browser, baseURL: string | undefined, mode: 'light' | 'dark', path: string) {
  const page = await browser.newPage({ baseURL })
  await page.emulateMedia({ colorScheme: mode, reducedMotion: 'reduce' })
  await page.addInitScript((saved) => {
    try { localStorage.setItem('theme', saved) } catch { /* the OS setting applies */ }
  }, mode)
  await page.goto(path, { waitUntil: 'load' })
  const styles = await page.evaluate(({ selectors, properties }) => {
    // The terminal skin rounds the last block of a post. A post that another
    // test added on this server gives hello-world a post-nav after its body.
    const body = document.querySelector('.post-body')
    while (body?.nextElementSibling) body.nextElementSibling.remove()
    const out: Record<string, Record<string, string> | null> = {}
    for (const selector of selectors) {
      const el = document.querySelector(selector)
      if (!el) { out[selector] = null; continue }
      const style = getComputedStyle(el)
      out[selector] = Object.fromEntries(properties.map((p) => [p, style.getPropertyValue(p)]))
    }
    return out
  }, { selectors: SELECTORS, properties: PROPERTIES })
  await page.close()
  return styles
}

test.describe('Built-in theme styles', () => {
  let previous = ''
  let sections: unknown[] = []
  test.beforeAll(async ({ request }) => {
    // A recent-posts section puts post cards on the home page.
    const portal = await request.get('/api/portal/config')
    expect(portal.ok(), await portal.text()).toBe(true)
    sections = (await portal.json() as { sections: unknown[] }).sections
    const put = await request.put('/api/portal/config', { data: { sections: [...sections, { type: 'posts', source: 'recent' }] } })
    expect(put.ok(), await put.text()).toBe(true)

    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.default_theme']
    previous = typeof value === 'string' ? value : ''
  })

  test.afterAll(async ({ request }) => {
    expect((await request.put('/api/portal/config', { data: { sections } })).ok()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
  })

  test('built_in_themes_keep_their_computed_styles', async ({ browser, baseURL, request }) => {
    test.setTimeout(600_000)
    const actual: Baseline = {}
    for (const theme of THEMES) {
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
      actual[theme] = {}
      for (const mode of MODES) {
        actual[theme][mode] = {}
        for (const path of PAGES) {
          actual[theme][mode][path] = await computedStyles(browser, baseURL, mode, path)
        }
      }
    }
    if (CAPTURE) {
      writeFileSync(BASELINE_PATH, JSON.stringify(actual, null, 2) + '\n')
      return
    }
    const baseline = JSON.parse(readFileSync(BASELINE_PATH, 'utf8')) as Baseline
    for (const { theme, mode, path, selector, property, value } of FIXED_SINCE_BASELINE) {
      baseline[theme][mode][path]![selector]![property] = value
    }
    expect(actual).toEqual(baseline)
  })
})

/** Open `path` with the reader's saved light or dark choice and the same OS preference. */
async function openIn(page: Page, mode: 'light' | 'dark', path = '/') {
  await page.emulateMedia({ colorScheme: mode })
  await page.addInitScript((saved) => {
    try { localStorage.setItem('theme', saved) } catch { /* the OS setting applies */ }
  }, mode)
  await page.goto(path, { waitUntil: 'load' })
}

const rootVar = (page: Page, name: string) =>
  page.evaluate((n) => getComputedStyle(document.documentElement).getPropertyValue(n).trim(), name)

/** Create a section page from `document` (merged over a blank one) and publish it. */
async function publishSectionPage(request: APIRequestContext, slug: string, document: Record<string, unknown>) {
  const created = await request.post('/api/admin/pages', { data: { slug, title: 'Cascade', template: 'blank-sections' } })
  expect(created.ok(), await created.text()).toBe(true)
  const editor = await request.get(`/api/admin/pages/${slug}/editor`)
  expect(editor.ok(), await editor.text()).toBe(true)
  const state = await editor.json() as { revision: number, draft: { document: Record<string, unknown> } & Record<string, unknown> }
  const saved = await request.put(`/api/admin/pages/${slug}/editor`, {
    data: { draft: { ...state.draft, document: { ...state.draft.document, ...document } }, expected_revision: state.revision },
  })
  expect(saved.ok(), await saved.text()).toBe(true)
  const { revision } = await saved.json() as { revision: number }
  const published = await request.post(`/api/admin/pages/${slug}/publish`, { data: { expected_revision: revision } })
  expect(published.status(), await published.text()).toBe(202)
  const { id } = await published.json() as { id: string }
  await expect.poll(async () => (await (await request.get(`/api/admin/publications/${id}`)).json() as { status: string }).status, { timeout: 60_000 })
    .toBe('succeeded')
}

test.describe('Stylesheet order', () => {
  test('reader_font_setting_applies', async ({ page }) => {
    await page.goto('/', { waitUntil: 'load' })
    const sans = await page.evaluate(() => getComputedStyle(document.body).fontFamily)

    // The reader panel saves its choice; reader.js applies it on the next page.
    await page.evaluate(() => localStorage.setItem('reader-settings', JSON.stringify({ font: 'serif' })))
    await page.reload({ waitUntil: 'load' })
    await expect(page.locator('html')).toHaveAttribute('data-font', 'serif')
    const serif = await page.evaluate(() => getComputedStyle(document.body).fontFamily)
    expect(serif).not.toBe(sans)
    expect(serif.toLowerCase()).toContain('georgia')
  })

  test('dark_mode_keeps_elevated_card_shadow_dark', async ({ browser, baseURL, request }) => {
    const put = await request.put('/api/components/cards/config?theme=vanilla-base', { data: { set: { depth: 'elevated' } } })
    expect(put.ok(), await put.text()).toBe(true)
    try {
      await rebuild(request)
      const shadows: Record<string, string> = {}
      for (const mode of ['light', 'dark'] as const) {
        const page = await browser.newPage({ baseURL })
        await openIn(page, mode)
        shadows[mode] = await rootVar(page, '--shadow')
        await page.close()
      }
      expect(shadows.light).toBe('0 2px 8px rgb(0 0 0 / 12%)')
      expect(shadows.dark).toBe('0 2px 8px rgb(0 0 0 / 40%)')
    } finally {
      expect((await request.put('/api/components/cards/config?theme=vanilla-base', { data: { reset: ['depth'] } })).ok()).toBe(true)
      await rebuild(request)
    }
  })

  // The Shape and Layout settings always set --radius and --max-width; a
  // corner radius or content width saved in the theme editor still wins.
  for (const { name, token, value, variable } of [
    { name: 'saved_radius_override_beats_the_shape_setting', token: 'dimension.radius', value: '3px', variable: '--radius' },
    { name: 'saved_measure_override_beats_the_layout_width', token: 'dimension.measure', value: '40rem', variable: '--max-width' },
  ]) {
    test(name, async ({ page, request }) => {
      const put = await request.put('/api/themes/vanilla-base/tokens?scope=default', {
        data: { light: { [token]: value }, dark: {} },
      })
      expect(put.ok(), await put.text()).toBe(true)
      try {
        await page.goto('/', { waitUntil: 'load' })
        expect(await rootVar(page, variable)).toBe(value)
      } finally {
        expect((await request.put('/api/themes/vanilla-base/tokens?scope=default', { data: { light: {}, dark: {} } })).ok()).toBe(true)
      }
    })
  }

  test('page_section_css_beats_settings', async ({ page, request }) => {
    const slug = `e2e-cascade-${Date.now()}`
    try {
      await publishSectionPage(request, slug, {
        css: '& { --radius: 7px; }',
        css_enabled: true,
        sections: [{
          id: 'cascade', name: 'Cascade', type: 'text', title: 'Cascade',
          css: '& { --shadow: 0 0 1px red; }', css_enabled: true,
        }],
      })
      await page.goto(`/${slug}/`, { waitUntil: 'load' })
      // The Shape and Cards settings set --radius and --shadow on the root;
      // the page's and the section's own CSS win inside them.
      expect(await rootVar(page, '--radius')).toBe('0.5rem')
      const section = page.locator('[data-page-section="cascade"]')
      await expect(section).toBeAttached()
      expect(await section.evaluate((el) => getComputedStyle(el).getPropertyValue('--radius').trim())).toBe('7px')
      expect(await section.evaluate((el) => getComputedStyle(el).getPropertyValue('--shadow').trim())).toBe('0 0 1px red')
    } finally {
      await request.delete(`/api/admin/pages/${slug}`)
    }
  })
})

test.describe('A theme copied before the base theme used layers', () => {
  const THEME = 'e2e-unlayered-copy'
  let previous = ''
  test.beforeAll(async ({ request }) => {
    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const value = (await response.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previous = typeof value === 'string' && value !== THEME ? value : ''
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await request.delete(`/api/themes/${THEME}`)
  })

  test('saved_token_override_beats_an_unlayered_theme_stylesheet', async ({ page, request }) => {
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
    // Its whole style.css outside any layer, as copies of the base theme once were.
    const file = await request.put(`/api/themes/${THEME}/files/static/style.css`, {
      data: { content: ':root { --accent: #123456; }\nbody { color: var(--accent); }\n' },
    })
    expect(file.ok(), await file.text()).toBe(true)
    const tokens = await request.put(`/api/themes/${THEME}/tokens?scope=default`, {
      data: { light: { 'color.accent': '#c0ffee' }, dark: {} },
    })
    expect(tokens.ok(), await tokens.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))

    await openIn(page, 'light')
    expect(await rootVar(page, '--accent')).toBe('#c0ffee')
  })
})

/** Make `theme` the site default for the tests of a describe, and put back the previous default after. */
function withSiteDefault(theme: string) {
  let previous = ''
  test.beforeAll(async ({ request }) => {
    const response = await request.get('/api/settings/instance')
    expect(response.ok(), await response.text()).toBe(true)
    const value = (await response.json() as { values: Record<string, unknown> }).values['site.default_theme']
    previous = typeof value === 'string' && value !== theme ? value : ''
  })
  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
  })
}

test.describe('A user theme copied from the base theme', () => {
  const THEME = 'e2e-user-copy'
  withSiteDefault(THEME)
  test.beforeAll(async ({ request }) => {
    await request.delete(`/api/themes/${THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
  })
  test.afterAll(async ({ request }) => {
    await request.delete(`/api/themes/${THEME}`)
  })

  test('saved_radius_override_beats_unlayered_rules_appended_to_a_layered_copy', async ({ page, request }) => {
    // Authors were told unlayered rules appended to the copy override the theme.
    const file = await request.get(`/api/themes/${THEME}/files/static/style.css`)
    expect(file.ok(), await file.text()).toBe(true)
    const { content } = await file.json() as { content: string }
    const put = await request.put(`/api/themes/${THEME}/files/static/style.css`, {
      data: { content: `${content}\n:root { --radius: 4px; }\n` },
    })
    expect(put.ok(), await put.text()).toBe(true)
    const tokens = await request.put(`/api/themes/${THEME}/tokens?scope=default`, {
      data: { light: { 'dimension.radius': '3px' }, dark: {} },
    })
    expect(tokens.ok(), await tokens.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))

    await page.goto('/', { waitUntil: 'load' })
    expect(await rootVar(page, '--radius')).toBe('3px')
  })

  test('identity_skin_beats_more_specific_base_rules', async ({ page, request }) => {
    const put = await request.put(`/api/themes/${THEME}/files/identity.css`, { data: { content: 'h1 { font-size: 3rem; }\n' } })
    expect(put.ok(), await put.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))
    await rebuild(request)

    await page.goto('/blogs/example/general/hello-world/', { waitUntil: 'load' })
    expect(await page.locator('.post-header h1').evaluate((el) => getComputedStyle(el).fontSize)).toBe('48px')
  })
})

test.describe('The sticky header', () => {
  test.afterAll(async ({ request }) => {
    expect((await request.put('/api/layout', { data: { reset: ['sticky_nav'] } })).ok()).toBe(true)
    await rebuild(request)
  })

  for (const { theme, background, backdrop } of [
    { theme: 'codex', background: 'rgba(20, 14, 8, 0.72)', backdrop: 'blur(4px)' },
    { theme: 'vanilla-base', background: 'rgb(250, 250, 250)', backdrop: 'none' },
  ]) {
    test(`sticky_header_keeps_the_${theme}_background`, async ({ page, request }) => {
      const previous = await request.get('/api/settings/instance')
      const before = (await previous.json() as { values: Record<string, unknown> }).values['site.default_theme']
      expect((await request.put('/api/layout', { data: { sticky_nav: true } })).ok()).toBe(true)
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
      try {
        await openIn(page, 'light')
        const header = await page.locator('.site-header').evaluate((el) => {
          const s = getComputedStyle(el)
          return { position: s.position, background: s.backgroundColor, backdrop: s.backdropFilter }
        })
        expect(header).toEqual({ position: 'sticky', background, backdrop })
      } finally {
        await finishSave(request, await request.patch('/api/settings/instance', {
          data: { 'site.default_theme': typeof before === 'string' ? before : '' },
        }))
      }
    })
  }
})

test.describe('The sticky header of a theme without a header background', () => {
  const THEME = 'e2e-no-header-bg'
  withSiteDefault(THEME)
  test.afterAll(async ({ request }) => {
    expect((await request.put('/api/layout', { data: { reset: ['sticky_nav'] } })).ok()).toBe(true)
    await rebuild(request)
    await request.delete(`/api/themes/${THEME}`)
  })

  test('sticky_header_gets_an_opaque_fallback_background', async ({ page, request }) => {
    await request.delete(`/api/themes/${THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
    // Like copies of the old default theme: unlayered, and no rule for the header's background.
    const put = await request.put(`/api/themes/${THEME}/files/static/style.css`, {
      data: { content: 'body { margin: 0; font-family: sans-serif; }\n' },
    })
    expect(put.ok(), await put.text()).toBe(true)
    expect((await request.put('/api/layout', { data: { sticky_nav: true } })).ok()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))

    await openIn(page, 'light')
    const header = await page.locator('.site-header').evaluate((el) => {
      const s = getComputedStyle(el)
      return { position: s.position, background: s.backgroundColor }
    })
    expect(header).toEqual({ position: 'sticky', background: 'rgb(250, 250, 250)' })
  })
})

test('chapter_card_shows_the_animation_background', async ({ page, request }) => {
  const portal = await request.get('/api/portal/config')
  const { sections } = await portal.json() as { sections: unknown[] }
  const put = await request.put('/api/portal/config', { data: { sections: [{ type: 'spaces', card_style: 'chapter' }] } })
  expect(put.ok(), await put.text()).toBe(true)
  const space = await request.patch('/api/settings/space/example', { data: { card_source: 'animation', card_animation: 'aurora' } })
  expect(space.ok(), await space.text()).toBe(true)
  try {
    await rebuild(request)
    await page.goto(`/?_cb=${Date.now()}`, { waitUntil: 'load' })
    const media = page.locator('.space-card--chapter .card-media.fx-aurora').first()
    await expect(media).toBeAttached()
    expect(await media.evaluate((el) => getComputedStyle(el).backgroundColor)).toBe('rgb(10, 14, 26)')
  } finally {
    await request.patch('/api/settings/space/example', { data: { card_source: null, card_animation: null } })
    expect((await request.put('/api/portal/config', { data: { sections } })).ok()).toBe(true)
    await rebuild(request)
  }
})

test.describe('A theme copied before the base theme used a sublayer', () => {
  const THEME = 'e2e-theme-layer-copy'
  withSiteDefault(THEME)
  test.afterAll(async ({ request }) => {
    await request.delete(`/api/themes/${THEME}`)
  })

  test('section_page_defaults_beat_base_rules_of_an_older_copy', async ({ page, request }) => {
    await request.delete(`/api/themes/${THEME}`)
    await finishSave(request, await request.post('/api/themes', { data: { name: THEME, from: 'vanilla-base' } }))
    // Copies made before the theme.base sublayer import the base files straight into theme.
    const file = await request.get(`/api/themes/${THEME}/files/static/style.css`)
    expect(file.ok(), await file.text()).toBe(true)
    const { content } = await file.json() as { content: string }
    const put = await request.put(`/api/themes/${THEME}/files/static/style.css`, {
      data: { content: content.replaceAll('layer(theme.base)', 'layer(theme)') },
    })
    expect(put.ok(), await put.text()).toBe(true)
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': THEME } }))

    const slug = `e2e-gallery-${Date.now()}`
    try {
      await publishSectionPage(request, slug, {
        sections: [{
          id: 'gallery', name: 'Gallery', type: 'gallery', title: 'Gallery',
          images: [{ src: '/media/a.jpg', alt: 'A', caption: 'A' }],
        }],
      })
      await page.goto(`/${slug}/`, { waitUntil: 'load' })
      const figure = page.locator('.page-gallery figure').first()
      await expect(figure).toBeAttached()
      expect(await figure.evaluate((el) => getComputedStyle(el).margin)).toBe('0px')
    } finally {
      await request.delete(`/api/admin/pages/${slug}`)
    }
  })
})
