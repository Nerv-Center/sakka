import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import type { APIResponse } from '@playwright/test'
import { test, expect, type APIRequestContext, type Page } from './fixtures'
import { finishBuildId, rebuild } from './_build'
import { removePortalSpace, seedPortalSpace } from './_portal'

// The built-in skins select every element by its old name and its standard
// name. On post and index pages, where the base theme's rules also carry both
// names, either name alone gives the look both give. Section styles in the base
// theme use the old names only, so on a space page the two selectors are compared
// by the elements they return.

const standard = JSON.parse(readFileSync(fileURLToPath(new URL('./data/css-standard.json', import.meta.url)), 'utf8')) as {
  legacy: { class: string; reason: string }[]
}

const SKINS = ['terminal', 'codex', 'editorial']
const SECTION_STYLES = ['grid', 'list', 'masonry', 'columns', 'hero', 'lead']
const POSTS = ['css-standard-skins-first', 'css-standard-skins-second', 'css-standard-skins-third']
const TEXT_PAGE = 'css-standard-skins-text'
const FLOOR_SEEN = 35

// A variable only the skin's own stylesheet defines.
const SKIN_VARIABLE: Record<string, string> = { terminal: '--tp-bg', codex: '--cx-gold', editorial: '--ed-paper' }

// Saved section CSS that sets text properties on the section itself. Page prose
// inherits them, apart from what the base theme's prose rules set on an element.
const SAVED_CSS = '& { color: rgb(1, 2, 3); font-size: 23px; font-family: Georgia; line-height: 37px; letter-spacing: 3px }'
const SAVED_TEXT = { color: 'rgb(1, 2, 3)', fontSize: '23px', fontFamily: 'Georgia', lineHeight: '37px', letterSpacing: '3px' }
type TextProperty = keyof typeof SAVED_TEXT
const ALL_TEXT = Object.keys(SAVED_TEXT) as TextProperty[]
const SAVED_REACHES: Record<string, TextProperty[]> = {
  p: ALL_TEXT,
  li: ALL_TEXT,
  strong: ALL_TEXT,
  em: ALL_TEXT,
  // The base theme sets the font family, size and line height of headings.
  h2: ['color', 'letterSpacing'],
  h3: ['color', 'letterSpacing'],
  // The base theme sets the colour of quotes.
  blockquote: ['fontSize', 'fontFamily', 'lineHeight', 'letterSpacing'],
}
const SAVED_BODY = '<h2>Two</h2><h3>Three</h3><p>Text <strong>bold</strong> <em>italic</em></p><ul><li>Item</li></ul><blockquote><p>Quote</p></blockquote>'

type Pair = [legacy: string, name: string]

const SHELL: Pair[] = [
  ['page-bg', 'sakka-page'],
  ['site-header', 'sakka-site-header'],
  ['site-nav', 'sakka-site-header-nav'],
  ['site-title', 'sakka-site-header-title'],
  ['nav-toggle', 'sakka-site-header-menu-toggle'],
  ['theme-toggle', 'sakka-site-header-theme-toggle'],
  ['search-trigger', 'sakka-site-header-search-trigger'],
  ['site-footer', 'sakka-site-footer'],
  ['footer-powered', 'sakka-site-footer-powered'],
]
const POST_PAGE: Pair[] = [
  ['post', 'sakka-post'],
  ['post-header', 'sakka-post-header'],
  ['breadcrumb', 'sakka-post-breadcrumb'],
  ['post-meta', 'sakka-post-meta'],
  ['read-time', 'sakka-post-read-time'],
  ['tags', 'sakka-post-tags'],
  ['tag', 'sakka-post-tag'],
  ['post-body', 'sakka-prose'],
  ['toc-float', 'sakka-toc'],
  ['toc-float-label', 'sakka-toc-label'],
]
// Only a post with neighbours has these, and hello-world has none.
const POST_NAV: Pair[] = [
  ['post-nav', 'sakka-post-nav'],
  ['post-nav-prev', 'sakka-post-nav-prev'],
  ['post-nav-next', 'sakka-post-nav-next'],
]
const SPACE_PAGE: Pair[] = [
  ...SECTION_STYLES.map((style): Pair => [`section--${style}`, `sakka-card-list--${style}`]),
  ['section-item', 'sakka-card'],
  ['item-title', 'sakka-card-title'],
  ['item-meta', 'sakka-card-meta'],
  ['item-desc', 'sakka-card-desc'],
  ['item-media', 'sakka-card-media'],
  ['item-eyebrow', 'sakka-card-eyebrow'],
  ['broadsheet-masthead', 'sakka-masthead'],
  ['dateline', 'sakka-masthead-dateline'],
]
const INDEX_PAGE: Pair[] = [
  ['space-header', 'sakka-space-header'],
  ['space-header-desc', 'sakka-space-header-desc'],
]

const SPACE_SELECTORS: Pair[] = [
  ...SPACE_PAGE.map(([old, name]): Pair => [`.${old}`, `.${name}`]),
  ['.footer-title', '.sakka-site-footer-text:has(+ .sakka-site-footer-powered)'],
  ['.content-wrap', '.sakka-content'],
]
// The seeded posts have no summary or cover, and no section here shows an eyebrow.
const SPACE_ABSENT = ['.item-desc', '.item-media', '.item-eyebrow']

async function finishSave(request: APIRequestContext, response: APIResponse) {
  expect(response.ok(), await response.text()).toBe(true)
  const { build_id: buildId } = await response.json() as { build_id?: string }
  expect((await finishBuildId(request, buildId!)).status).toBe('succeeded')
}

async function look(page: Page, pairs: Pair[]) {
  return page.evaluate((names) => {
    // A box's used height follows its content: the base theme's accordion rule
    // selects .post-body alone, so stripping that name changes the height of the
    // post around an accordion, not any rule on the post itself.
    const layout = new Set(['block-size', 'height', 'perspective-origin', 'transform-origin'])
    const read = (el: Element, pseudo?: string) => {
      const style = getComputedStyle(el, pseudo)
      const names = Array.from(style).filter((name) => !layout.has(name))
      return Object.fromEntries(names.map((name) => [name, style.getPropertyValue(name)]))
    }
    const out: Record<string, Record<string, string>> = {}
    for (const name of names) {
      for (const [index, el] of [...document.querySelectorAll(`[data-probe~="${name}"]`)].slice(0, 2).entries()) {
        out[`${name} ${index}`] = read(el)
        out[`${name} ${index} ::before`] = read(el, '::before')
        out[`${name} ${index} ::after`] = read(el, '::after')
      }
    }
    return out
  }, pairs.map(([, name]) => name))
}

async function expectSkinActive(page: Page, skin: string) {
  const value = await page.evaluate((name) => getComputedStyle(document.body).getPropertyValue(name), SKIN_VARIABLE[skin]!)
  expect(value, `${skin} is the page's theme`).not.toBe('')
}

/**
 * With either set of names stripped, every element keeps the look it has with
 * both. Each pair must find an element, apart from the names in `absent`.
 */
async function expectTwins(page: Page, skin: string, path: string, pairs: Pair[], absent: string[] = []) {
  for (const stripped of [0, 1] as const) {
    await page.goto(path, { waitUntil: 'networkidle' })
    await expectSkinActive(page, skin)
    await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important }' })
    const missing = await page.evaluate((list) => list.flatMap(([, name]) => {
      // Elements are marked before a name goes, so the same ones are read after it.
      const elements = [...document.querySelectorAll(`.${name}`)]
      for (const el of elements) el.setAttribute('data-probe', `${el.getAttribute('data-probe') ?? ''} ${name}`.trim())
      return elements.length ? [] : [name!]
    }), pairs)
    expect(missing, `${path} names with no element`).toEqual(absent)
    // The layout setting's post width selects .post-body alone, and no skin rule sets it.
    await page.evaluate(() => {
      for (const el of document.querySelectorAll<HTMLElement>('.post-body')) el.style.maxWidth = getComputedStyle(el).maxWidth
    })
    const both = await look(page, pairs)
    await page.evaluate((names) => {
      for (const name of names) {
        for (const el of document.querySelectorAll(`.${name}`)) el.classList.remove(name)
      }
    }, pairs.map((pair) => pair[stripped]))
    const after = await look(page, pairs)
    const changed = Object.entries(both).flatMap(([key, style]) => Object.entries(style).flatMap(([name, value]) => (
      after[key]?.[name] === value ? [] : [`${key} ${name}: ${value} became ${after[key]?.[name]}`]
    )))
    expect(changed, `${path} with the ${stripped ? 'standard' : 'old'} names stripped`).toEqual([])
  }
}

/** Each old selector and its twin return the same elements, and at least one unless named in `absent`. */
async function expectSameElements(page: Page, skin: string, path: string, pairs: Pair[], absent: string[]) {
  await page.goto(path, { waitUntil: 'networkidle' })
  await expectSkinActive(page, skin)
  const results = await page.evaluate((list) => list.map(([old, twin]) => {
    const olds = [...document.querySelectorAll(old!)]
    const twins = [...document.querySelectorAll(twin!)]
    return { old: old!, twin, olds: olds.length, same: olds.length === twins.length && olds.every((el) => twins.includes(el)) }
  }), pairs)
  expect(results.filter(({ same }) => !same), path).toEqual([])
  expect(results.filter(({ olds }) => olds === 0).map(({ old }) => old), `${path} selectors with no element`).toEqual(absent)
}

test.describe('Built-in skins', () => {
  let previous = ''
  let space = ''

  test.beforeAll(async ({ request }) => {
    const sections = [
      { id: 'masthead', name: 'Masthead', type: 'masthead' },
      ...SECTION_STYLES.map((style) => ({ id: style, name: style, type: 'posts', presentation: { kind: 'section', style } })),
      { id: 'saved', name: 'Saved', type: 'text', body: SAVED_BODY, css: SAVED_CSS, css_enabled: true },
    ]
    // A worker that restarts keeps its server, so the name is new each time.
    space = await seedPortalSpace(request, `CSS standard skins ${crypto.randomUUID().slice(0, 8)}`, POSTS, sections, 'Sample')
    const response = await request.get('/api/settings/instance')
    const { values } = await response.json() as { values: Record<string, unknown> }
    const value = values['site.default_theme']
    previous = typeof value === 'string' ? value : ''
    await request.delete(`/api/admin/pages/${TEXT_PAGE}`)
    const created = await request.post('/api/admin/pages', { data: { slug: TEXT_PAGE, title: 'Skins text', template: 'blank-block' } })
    expect(created.ok(), await created.text()).toBe(true)
    const updated = await request.put(`/api/admin/pages/${TEXT_PAGE}`, {
      data: {
        title: 'Skins text', mode: 'block', layout: 'default', in_nav: false, nav_order: 0,
        body: [{ type: 'text', heading: 'Text', body: '<p>First</p><p>Second</p>' }],
      },
    })
    expect(updated.ok(), await updated.text()).toBe(true)
    await rebuild(request)
  })

  test.afterAll(async ({ request }) => {
    await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': previous } }))
    await removePortalSpace(request, space, POSTS)
    await request.delete(`/api/admin/pages/${TEXT_PAGE}`)
  })

  for (const skin of SKINS) {
    test(`${skin}_selectors_match_their_old_twins`, async ({ page, request }) => {
      test.setTimeout(240_000)
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': skin } }))
      await expectTwins(page, skin, '/blogs/example/general/hello-world/', [...SHELL, ...POST_PAGE])
      await expectTwins(page, skin, `/blogs/${space}/general/${POSTS[1]}/`, POST_NAV)
      await expectSameElements(page, skin, `/blogs/${space}/`, SPACE_SELECTORS, SPACE_ABSENT)
      await expectTwins(page, skin, '/blogs/example/', [...SHELL, ...INDEX_PAGE])
    })
  }

  for (const theme of ['vanilla-base', ...SKINS]) {
    test(`${theme}_page_prose_keeps_saved_section_text_styles`, async ({ page, request }) => {
      test.setTimeout(120_000)
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
      await page.goto(`/blogs/${space}/`, { waitUntil: 'load' })
      const prose = page.locator('[data-page-section="saved"] .page-prose')
      for (const [element, properties] of Object.entries(SAVED_REACHES)) {
        const computed = await prose.locator(element).first().evaluate((el, names) => {
          const style = getComputedStyle(el) as unknown as Record<string, string>
          return Object.fromEntries(names.map((name) => [name, style[name]]))
        }, properties)
        const expected = Object.fromEntries(properties.map((name) => [name, SAVED_TEXT[name]]))
        expect.soft(computed, `${theme} ${element}`).toEqual(expected)
      }
    })

    test(`${theme}_first_letter_stays_on_posts`, async ({ page, request }) => {
      test.setTimeout(120_000)
      await finishSave(request, await request.patch('/api/settings/instance', { data: { 'site.default_theme': theme } }))
      const sizes = (el: Element) => [getComputedStyle(el).fontSize, getComputedStyle(el, '::first-letter').fontSize]
      await page.goto(`/${TEXT_PAGE}/`, { waitUntil: 'load' })
      const [size, letter] = await page.locator('.page-block--text.sakka-prose > p').first().evaluate(sizes)
      expect(letter, `${theme} page text block`).toBe(size)
    })
  }

  test('renamed_classes_sit_on_the_same_element_as_their_twin', async ({ page }) => {
    const renamed = standard.legacy.flatMap(({ class: old, reason }) => {
      const match = /^Old name of (\S+), kept on the same element\.$/.exec(reason)
      return match ? [[old, match[1]!]] : []
    })
    expect(renamed.length).toBeGreaterThan(100)
    const seen = new Set<string>()
    for (const path of ['/', '/blogs/', '/blogs/example/', '/blogs/example/general/', '/blogs/example/general/hello-world/', `/blogs/${space}/`]) {
      await page.goto(path, { waitUntil: 'networkidle' })
      const found = await page.evaluate((pairs) => pairs.flatMap(([old, name]) => {
        const elements = [...document.querySelectorAll(`.${CSS.escape(old!)}`)]
        return elements.length ? [{ old: old!, alone: elements.some((el) => !el.classList.contains(name!)) }] : []
      }), renamed)
      expect(found.filter(({ alone }) => alone).map(({ old }) => old), path).toEqual([])
      for (const { old } of found) seen.add(old)
    }
    console.log(`renamed names seen: ${seen.size} of ${renamed.length}`)
    expect(seen.size).toBeGreaterThanOrEqual(FLOOR_SEEN)
  })
})
